//! Движок предпросмотра Controller (этапы 5.2.1 и 6.2).
//!
//! PowerPoint экспортирует существующий COM-мост `ppt::Host` без запуска
//! слайд-шоу; PDF страницы поступают из отдельного renderer без COM.
//! Здесь живёт независимая от показа очередь, ограниченный кэш и состояния
//! изображений. Состояние группового показа не дублируется: целевую позицию
//! задаёт `ShowCoordinator`, движок лишь готовит картинки для него.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Версия формата кэша. Входит в ключ, чтобы старые картинки не смешивались
/// с новыми правилами экспорта.
// v2: инвалидация записей, которые могли быть созданы при ошибочном
// заимствовании активного COM-документа другого материала (FIX №6.5.5).
pub const PREVIEW_CACHE_VERSION: u32 = 2;

pub const LARGE_SIZE: PreviewSize = PreviewSize {
    width: 1920,
    height: 1080,
};
pub const THUMB_SIZE: PreviewSize = PreviewSize {
    width: 320,
    height: 180,
};
pub const RASTER_EXPORT_VERSION: u32 = 1;

/// Ограничение очереди незапущенных запросов.
pub const MAX_QUEUE: usize = 64;
/// Ограничение одновременно загруженных текстур.
pub const MAX_TEXTURES: usize = 40;
/// Ограничение памяти текстур (RGBA, приблизительно).
pub const MAX_TEXTURE_BYTES: usize = 96 * 1024 * 1024;
/// Ограничение дискового кэша предпросмотра Controller.
#[allow(dead_code)]
pub const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;
#[allow(dead_code)]
pub const MAX_CACHE_FILES: usize = 5000;
/// Сколько файлов максимум удаляем за один тик GUI, чтобы не блокировать кадр.
pub const CACHE_EVICT_PER_TICK: usize = 4;
/// Ограничение декодирования: до 64 Мпикс и стороны 8192.
pub const MAX_DECODE_PIXELS: u64 = 64 * 1024 * 1024;
pub const MAX_DECODE_SIDE: u32 = 8192;
const PREVIEW_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Страховка от потерянного ответа COM: запрос не должен навсегда оставлять
/// export_inflight и состояние Generating у текущего слайда.
const PREVIEW_EXPORT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CLOSE_RETRIES: u8 = 3;
const CLOSE_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_millis(500),
    Duration::from_millis(1000),
];

const CACHE_DIR: &str = "preview-cache";
const CACHE_VERSION_DIR: &str = "v2";
const PART_SUFFIX: &str = ".part.jpg";
/// Собственный префикс снимков исходника. Полное имя обязательно содержит
/// уникальное пространство имён процесса/профиля и номер запроса, поэтому
/// два экземпляра Presentator и разные профили не пересекаются.
pub(crate) const SNAPSHOT_PREFIX: &str = ".presentator-preview-";
// Автоматическая очистка снимков в каталоге пользовательской презентации
// намеренно отсутствует: файл может принадлежать другому компьютеру/профилю
// или использоваться COM. Удаляются только файлы, созданные этим процессом.

/// Проверенный неизменяемый снимок исходника. `source_fingerprint` снят после
/// копирования: по нему диагностический предпросмотр замечает замену исходника.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedSnapshot {
    pub sha256: String,
    pub source_fingerprint: Option<(u64, SystemTime)>,
    /// Отпечаток опубликованного файла в момент создания. Позволяет отличить
    /// свой снимок от другого обычного файла, подставленного по тому же пути.
    pub snapshot_fingerprint: Option<(u64, SystemTime)>,
    /// Файл снимка создан этим worker-запросом. Только такие файлы разрешено
    /// удалять обработчику результата.
    pub created: bool,
}

/// Размер рамки, в которую вписывается слайд с сохранением пропорций.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PreviewSize {
    pub width: u32,
    pub height: u32,
}

impl PreviewSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PreviewImageFormat {
    Jpeg,
    Png,
}

impl PreviewImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }

    pub fn com_filter(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG",
            Self::Png => "PNG",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PreviewPurpose {
    Operator,
    Raster,
}

/// Профиль полноразмерного экспорта. Новые профили добавляются константами,
/// поэтому идентификатор и схема остаются частью ключа кэша.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RasterProfile {
    pub id: &'static str,
    pub bounds: PreviewSize,
    pub format: PreviewImageFormat,
    pub version: u32,
}

pub const RASTER_1920X1080_PNG: RasterProfile = RasterProfile {
    id: "raster-1920x1080",
    bounds: LARGE_SIZE,
    format: PreviewImageFormat::Png,
    version: RASTER_EXPORT_VERSION,
};

/// Идентичность изображения: исходник, слайд, назначение, профиль размера,
/// формат и версия схемы. Старый конструктор сохраняет JPEG-пути предпросмотра.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PreviewKey {
    pub sha256: String,
    pub slide: u32,
    pub size: PreviewSize,
    pub version: u32,
    pub purpose: PreviewPurpose,
    pub profile: &'static str,
    pub format: PreviewImageFormat,
}

impl PreviewKey {
    pub fn new(sha256: &str, slide: u32, size: PreviewSize, version: u32) -> Self {
        Self {
            sha256: normalize_sha(sha256),
            slide: slide.max(1),
            size,
            version,
            purpose: PreviewPurpose::Operator,
            profile: "operator-preview",
            format: PreviewImageFormat::Jpeg,
        }
    }

    pub fn for_raster(sha256: &str, slide: u32, profile: RasterProfile) -> Self {
        Self {
            sha256: normalize_sha(sha256),
            slide: slide.max(1),
            size: profile.bounds,
            version: profile.version,
            purpose: PreviewPurpose::Raster,
            profile: profile.id,
            format: profile.format,
        }
    }

    pub fn is_raster(&self) -> bool {
        self.purpose == PreviewPurpose::Raster
    }

    /// Имя файла не содержит путей и не зависит от платформы.
    pub fn cache_stem(&self) -> String {
        if !self.is_raster() {
            return format!(
                "{}-s{:05}-{}x{}-v{}",
                self.sha256, self.slide, self.size.width, self.size.height, self.version
            );
        }
        format!(
            "{}-s{:05}-{}-{}x{}-{}-v{}",
            self.sha256,
            self.slide,
            self.profile,
            self.size.width,
            self.size.height,
            self.format.extension(),
            self.version
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterImageMetadata {
    pub sha256: String,
    pub slide: u32,
    pub total_slides: u32,
    pub width: u32,
    pub height: u32,
    pub path: PathBuf,
    pub image_sha256: String,
    pub file_size: u64,
    /// Отпечаток файла в конце проверки SHA-256; staging создаётся только
    /// для того же неизменённого файла.
    pub modified: SystemTime,
}

/// Проверенный SHA-256 либо детерминированное имя для тестового/неполного
/// значения. Рабочие материалы всегда приходят с настоящим SHA-256.
fn normalize_sha(value: &str) -> String {
    let lower = value.trim().to_ascii_lowercase();
    if lower.len() == 64 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        lower
    } else {
        let digest = Sha256::digest(value.as_bytes());
        crate::fleet::transfer::hex(&digest)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewState {
    NotRequested,
    Queued,
    Generating,
    Ready,
    Failed(String),
    Unavailable(String),
}

impl PreviewState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NotRequested => "не запрошено",
            Self::Queued => "в очереди",
            Self::Generating => "готовится",
            Self::Ready => "готово",
            Self::Failed(_) => "ошибка",
            Self::Unavailable(_) => "недоступно",
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(e) | Self::Unavailable(e) => Some(e),
            _ => None,
        }
    }
}

/// Активный материал предпросмотра. Список презентаций остаётся у Controller;
/// здесь только идентичность и путь уже выбранного материала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewMaterial {
    pub sha256: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewPriority {
    Current = 0,
    Next = 1,
    Previous = 2,
    Other = 3,
    Thumbnail = 4,
}

impl PreviewPriority {
    fn rank(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewAction {
    /// Открыть документ без слайд-шоу.
    Open {
        generation: u64,
        request_id: u64,
        path: PathBuf,
        /// Подтверждённый SHA-256 материала: идентичность содержимого, а не
        /// только путь временного снимка или оригинала.
        sha256: String,
    },
    /// Экспортировать слайд через COM в временный файл выбранного формата.
    Export {
        generation: u64,
        request_id: u64,
        slide: u32,
        width: u32,
        height: u32,
        format: PreviewImageFormat,
        path: PathBuf,
    },
    /// Закрыть принадлежащий предпросмотру документ.
    Close { generation: u64, request_id: u64 },
    /// Прочитать готовый файл предпросмотра в фоновом worker.
    Decode {
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
    },
    /// Полностью проверить PNG и вычислить метаданные без создания текстуры.
    VerifyRaster {
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
        expected_size: (u32, u32),
        total_slides: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewCacheStats {
    pub files: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewStats {
    pub cache: PreviewCacheStats,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub textures: usize,
    pub texture_bytes: usize,
}

/// Путь дискового кэша текущего профиля. Он отделён от кэша материалов
/// Agent (`cache/objects`, `cache/incoming`).
pub fn cache_dir_for_profile() -> PathBuf {
    crate::profile::data_dir().join(CACHE_DIR)
}

/// Ограниченный дисковый кэш изображений предпросмотра.
pub struct PreviewCache {
    root: PathBuf,
    max_bytes: u64,
    max_files: usize,
    files: HashMap<PathBuf, CacheFile>,
    total_bytes: u64,
}

#[derive(Clone, Debug)]
struct CacheFile {
    size: u64,
    modified: SystemTime,
}

impl PreviewCache {
    #[allow(dead_code)]
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, String> {
        Self::open_with_limits(root, MAX_CACHE_BYTES, MAX_CACHE_FILES)
    }

    /// Постоянный кэш Controller: подготовленные миниатюры материалов списка
    /// не вытесняются по возрасту/объёму. RAM/GPU-лимиты остаются в движке.
    pub fn open_unbounded(root: impl Into<PathBuf>) -> Result<Self, String> {
        Self::open_with_limits(root, u64::MAX, usize::MAX)
    }

    pub fn open_with_limits(
        root: impl Into<PathBuf>,
        max_bytes: u64,
        max_files: usize,
    ) -> Result<Self, String> {
        Self::open_with_limits_inner(root, max_bytes, max_files, true)
    }

    /// Открыть существующий кэш без удаления `.part` и старых каталогов:
    /// используется фоновой подготовкой, чтобы не мешать текущему экспорту.
    pub fn open_unbounded_quiet(root: impl Into<PathBuf>) -> Result<Self, String> {
        Self::open_with_limits_inner(root, u64::MAX, usize::MAX, false)
    }

    fn open_with_limits_inner(
        root: impl Into<PathBuf>,
        max_bytes: u64,
        max_files: usize,
        cleanup: bool,
    ) -> Result<Self, String> {
        let root = root.into();
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("не удалось создать кэш предпросмотра {}: {e}", root.display()))?;
        if !plain_dir(&root) {
            return Err(format!(
                "кэш предпросмотра не является обычным каталогом: {}",
                root.display()
            ));
        }
        // Кэш другого формата не используется: ключ уже содержит версию,
        // но старые каталоги только занимают место.
        if cleanup {
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let plain_entry_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
                    if plain_entry_dir
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with('v') && n != CACHE_VERSION_DIR)
                    {
                        let _ = std::fs::remove_dir_all(&path);
                    }
                }
            }
        }
        let mut cache = Self {
            root,
            max_bytes,
            max_files,
            files: HashMap::new(),
            total_bytes: 0,
        };
        cache.scan()?;
        if cleanup {
            cache.remove_part_files();
        }
        // Стартовое вытеснение ограничено, чтобы не задерживать запуск GUI;
        // остаток добирается короткими порциями в tick().
        cache.enforce_limits_bounded(&HashSet::new(), 128);
        Ok(cache)
    }

    fn scan(&mut self) -> Result<(), String> {
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if dir == self.root => {
                    return Err(format!("не удалось прочитать кэш предпросмотра: {e}"));
                }
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() {
                    stack.push(path);
                } else if kind.is_file() && is_preview_file(&path) {
                    let Ok(meta) = entry.metadata() else { continue };
                    if meta.len() == 0 {
                        continue;
                    }
                    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    self.total_bytes = self.total_bytes.saturating_add(meta.len());
                    self.files.insert(path, CacheFile { size: meta.len(), modified });
                }
            }
        }
        Ok(())
    }

    fn remove_part_files(&mut self) {
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() {
                    stack.push(path);
                } else if kind.is_file()
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(PART_SUFFIX) || n.ends_with(".part.png"))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, key: &PreviewKey) -> PathBuf {
        let bucket = &key.sha256[..2.min(key.sha256.len())];
        self.root.join(CACHE_VERSION_DIR).join(bucket).join(format!(
            "{}.{}",
            key.cache_stem(),
            key.format.extension()
        ))
    }

    /// Создать каталог и вернуть итоговый путь. Мост сам пишет временный
    /// `.part.jpg` и переименовывает его только после успешного экспорта.
    /// Вложенные symlink/reparse-каталоги не допускаются.
    pub fn prepare_path(&self, key: &PreviewKey) -> Result<PathBuf, String> {
        let path = self.path(key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("не удалось создать каталог кэша предпросмотра: {e}"))?;
            let mut current = Some(parent);
            while let Some(dir) = current {
                if !plain_dir(dir) {
                    return Err(format!(
                        "каталог кэша предпросмотра не является обычным: {}",
                        dir.display()
                    ));
                }
                if dir == self.root {
                    break;
                }
                current = dir.parent();
            }
        }
        Ok(path)
    }

    /// Готовый файл. `.part.jpg` никогда не считается изображением.
    pub fn lookup(&mut self, key: &PreviewKey) -> Option<PathBuf> {
        let path = self.path(key);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                self.forget(&path);
                return None;
            }
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
            self.forget(&path);
            let _ = std::fs::remove_file(&path);
            return None;
        }
        let size = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if let Some(old) = self.files.get(&path) {
            self.total_bytes = self.total_bytes.saturating_sub(old.size);
        }
        self.total_bytes = self.total_bytes.saturating_add(size);
        self.files.insert(path.clone(), CacheFile { size, modified });
        Some(path)
    }

    /// Отметить фактически записанный файл и выдержать лимиты.
    pub fn note_written(&mut self, key: &PreviewKey) -> Option<PathBuf> {
        let path = self.path(key);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                self.forget(&path);
                return None;
            }
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
            return None;
        }
        self.forget(&path);
        let size = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        self.total_bytes = self.total_bytes.saturating_add(size);
        self.files.insert(path.clone(), CacheFile { size, modified });
        self.enforce_limits_bounded(&HashSet::new(), CACHE_EVICT_PER_TICK);
        Some(path)
    }

    pub fn remove(&mut self, key: &PreviewKey) {
        let path = self.path(key);
        match std::fs::remove_file(&path) {
            Ok(()) => self.forget(&path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => self.forget(&path),
            Err(_) => {}
        }
    }

    #[allow(dead_code)]
    pub fn contains(&mut self, key: &PreviewKey) -> bool {
        self.lookup(key).is_some()
    }

    fn forget(&mut self, path: &Path) {
        if let Some(old) = self.files.remove(path) {
            self.total_bytes = self.total_bytes.saturating_sub(old.size);
        }
    }

    /// Удалить самые старые файлы, кроме защищённых (текущий/следующий).
    /// Возвращает число удалённых файлов.
    #[allow(dead_code)]
    pub fn enforce_limits(&mut self, protected: &HashSet<PathBuf>) -> usize {
        self.enforce_limits_bounded(protected, usize::MAX)
    }

    /// Ограниченная порция вытеснения: не блокирует GUI на тысячах файлов.
    /// Политика диска — самый старый mtime (не LRU); LRU действует для текстур.
    pub fn enforce_limits_bounded(
        &mut self,
        protected: &HashSet<PathBuf>,
        max_remove: usize,
    ) -> usize {
        let mut removed = 0;
        let mut skipped: HashSet<PathBuf> = HashSet::new();
        while (self.total_bytes > self.max_bytes || self.files.len() > self.max_files)
            && removed < max_remove
        {
            let victim = self
                .files
                .iter()
                .filter(|(path, _)| !protected.contains(*path) && !skipped.contains(*path))
                .min_by_key(|(_, file)| file.modified)
                .map(|(path, _)| path.clone());
            let Some(path) = victim else { break };
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    removed += 1;
                    self.forget(&path);
                }
                Err(_) => {
                    // Занятый файл не считается удалённым и не занижает учёт.
                    skipped.insert(path);
                }
            }
        }
        removed
    }

    pub fn is_over_limit(&self) -> bool {
        self.total_bytes > self.max_bytes || self.files.len() > self.max_files
    }

    #[allow(dead_code)]
    pub fn set_limits(&mut self, max_bytes: u64, max_files: usize) {
        self.max_bytes = max_bytes;
        self.max_files = max_files;
    }

    /// Безопасно очистить только управляемый каталог кэша предпросмотра.
    pub fn clear(&mut self) -> Result<(), String> {
        self.files.clear();
        self.total_bytes = 0;
        if self.root.exists() {
            if !plain_dir(&self.root) {
                return Err(format!(
                    "кэш предпросмотра не является обычным каталогом: {}",
                    self.root.display()
                ));
            }
            std::fs::remove_dir_all(&self.root)
                .map_err(|e| format!("не удалось очистить кэш предпросмотра: {e}"))?;
        }
        std::fs::create_dir_all(&self.root)
            .map_err(|e| format!("не удалось создать кэш предпросмотра: {e}"))?;
        Ok(())
    }

    pub fn stats(&self) -> PreviewCacheStats {
        PreviewCacheStats {
            files: self.files.len(),
            bytes: self.total_bytes,
        }
    }
}

fn is_preview_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("jpg")
            || e.eq_ignore_ascii_case("jpeg")
            || e.eq_ignore_ascii_case("png")
    })
}

/// Обычный каталог, а не symlink/reparse point: очистка кэша не должна
/// уводить удаление за пределы управляемого профиля.
fn plain_dir(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if !meta.file_type().is_dir() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt as _;
        if meta.file_type().is_symlink_dir() {
            return false;
        }
    }
    true
}

/// Размер экспорта: вписать слайд с сохранением пропорций в рамку.
pub fn fit_size(box_size: PreviewSize, aspect: f32) -> (u32, u32) {
    let aspect = if aspect.is_finite() && aspect > 0.01 {
        aspect
    } else {
        box_size.width as f32 / box_size.height.max(1) as f32
    };
    let box_aspect = box_size.width as f32 / box_size.height.max(1) as f32;
    if aspect >= box_aspect {
        let width = box_size.width.max(1);
        let height = ((width as f32 / aspect).round() as u32).max(1);
        (width, height)
    } else {
        let height = box_size.height.max(1);
        let width = ((height as f32 * aspect).round() as u32).max(1);
        (width, height)
    }
}

struct TextureEntry {
    handle: TextureHandle,
    bytes: usize,
    last_used: u64,
}

#[derive(Clone, Copy)]
struct RequestMeta {
    priority: PreviewPriority,
    seq: u64,
}

#[derive(Clone)]
struct InflightExport {
    generation: u64,
    request_id: u64,
    key: PreviewKey,
    sent_at: Instant,
}

#[derive(Clone)]
struct InflightDecode {
    generation: u64,
    request_id: u64,
    key: PreviewKey,
}

#[derive(Clone)]
struct PendingDecode {
    generation: u64,
    request_id: u64,
    key: PreviewKey,
    path: PathBuf,
}

#[derive(Clone)]
struct PendingRasterVerify {
    generation: u64,
    request_id: u64,
    key: PreviewKey,
    path: PathBuf,
    expected_size: (u32, u32),
    total_slides: u32,
}

/// Физически открытый/закрываемый COM-документ предпросмотра. Живёт отдельно
/// от желаемого материала: смена материала не забывает незавершённую операцию.
enum PreviewDocument {
    Opening {
        generation: u64,
        request_id: u64,
        sent_at: Instant,
    },
    Open {
        generation: u64,
        total: u32,
        aspect: f32,
    },
    Closing {
        generation: u64,
        request_id: u64,
        attempts: u8,
        sent_at: Instant,
    },
    Unconfirmed {
        generation: u64,
        error: String,
        attempts: u8,
        retry_at: Instant,
    },
}

impl PreviewDocument {
    fn generation(&self) -> u64 {
        match self {
            Self::Opening { generation, .. }
            | Self::Open { generation, .. }
            | Self::Closing { generation, .. }
            | Self::Unconfirmed { generation, .. } => *generation,
        }
    }
}

enum OpenState {
    Idle,
    Queued,
    Ready,
    Unavailable(String),
}

/// Движок предпросмотра. Не запускает показ и не хранит состояние группы:
/// только выбранный материал, целевой слайд и готовность изображений.
pub struct PreviewEngine {
    cache: PreviewCache,
    material: Option<PreviewMaterial>,
    generation: u64,
    target_slide: u32,
    total_slides: Option<u32>,
    aspect: Option<f32>,
    /// Желаемое состояние материала (не физического документа).
    open: OpenState,
    /// Физический документ: сохраняется до подтверждённого закрытия своего поколения.
    document: Option<PreviewDocument>,
    com_available: bool,
    /// Встроенный PowerPoint уже показывает текущий слайд: полноразмерные
    /// статические запросы не нужны, готовим только миниатюры ленты.
    thumbnail_only: bool,
    /// Запросы миниатюр из уже подготовленного дискового кэша не требуют
    /// COM-документа. В этом режиме движок не открывает/не заимствует
    /// Presentation и не экспортирует отсутствующие файлы.
    cache_only: bool,
    /// Пока идёт интенсивная навигация, COM-экспорт необязательных превью
    /// уступает место Goto/Close. Уже выполняющийся экспорт не прерывается.
    defer_optional_exports: bool,
    defer_logged: bool,
    request_seq: u64,
    export_inflight: Option<InflightExport>,
    decode_inflight: Option<InflightDecode>,
    pending_decode: Option<PendingDecode>,
    raster_verify_inflight: Option<InflightDecode>,
    pending_raster_verify: Option<PendingRasterVerify>,
    close_error: Option<String>,
    /// Запросы повторной подготовки повреждённых cache-only миниатюр.
    repair_requests: HashSet<String>,
    cache_clear_pending: bool,
    cache_clear_done: bool,
    requests: BTreeMap<PreviewKey, RequestMeta>,
    raster_requests: HashSet<PreviewKey>,
    raster_metadata: HashMap<PreviewKey, RasterImageMetadata>,
    states: HashMap<PreviewKey, PreviewState>,
    textures: HashMap<PreviewKey, TextureEntry>,
    texture_clock: u64,
    /// Только видимый диапазон прокручиваемой ленты, не накопительный список.
    thumbnail_range: Option<(u32, u32)>,
    retries: HashMap<PreviewKey, u8>,
    cache_hits: u64,
    cache_misses: u64,
    last_cache_hit: Option<PreviewKey>,
    last_error: Option<String>,
}

impl PreviewEngine {
    pub fn new(cache: PreviewCache) -> Self {
        Self {
            cache,
            material: None,
            generation: 0,
            target_slide: 1,
            total_slides: None,
            aspect: None,
            open: OpenState::Idle,
            document: None,
            com_available: true,
            thumbnail_only: false,
            cache_only: false,
            defer_optional_exports: false,
            defer_logged: false,
            request_seq: 0,
            export_inflight: None,
            decode_inflight: None,
            pending_decode: None,
            raster_verify_inflight: None,
            pending_raster_verify: None,
            close_error: None,
            repair_requests: HashSet::new(),
            cache_clear_pending: false,
            cache_clear_done: false,
            requests: BTreeMap::new(),
            raster_requests: HashSet::new(),
            raster_metadata: HashMap::new(),
            states: HashMap::new(),
            textures: HashMap::new(),
            texture_clock: 0,
            thumbnail_range: None,
            retries: HashMap::new(),
            cache_hits: 0,
            cache_misses: 0,
            last_cache_hit: None,
            last_error: None,
        }
    }

    pub fn cache(&self) -> &PreviewCache {
        &self.cache
    }

    pub fn material(&self) -> Option<&PreviewMaterial> {
        self.material.as_ref()
    }

    /// Локальный показ того же материала закрыл собственный документ
    /// предпросмотра в COM-мосте. Материал, диск и GPU-текстуры сохраняются;
    /// меняется только поколение физического документа, чтобы следующий Open
    /// заимствовал активный показ и не публиковал запоздавшие результаты.
    pub fn rebind_document_for_active_show(&mut self) -> bool {
        if self.material.is_none() {
            return false;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.document = None;
        self.open = OpenState::Idle;
        self.export_inflight = None;
        self.close_error = None;
        self.defer_optional_exports = false;
        self.defer_logged = false;
        true
    }

    pub fn target_slide(&self) -> Option<u32> {
        self.material.as_ref().map(|_| self.target_slide)
    }

    pub fn total_slides(&self) -> Option<u32> {
        self.total_slides
    }

    pub fn next_slide(&self) -> Option<u32> {
        let total = self.total_slides?;
        (self.target_slide < total).then_some(self.target_slide + 1)
    }

    fn material_is_image(&self) -> bool {
        self.material.as_ref().is_some_and(|material| {
            crate::material::MaterialKind::from_name(&material.name)
                == Some(crate::material::MaterialKind::Image)
        })
    }

    pub fn is_ready(&self) -> bool {
        if self.cache_only && self.total_slides.is_some() {
            return true;
        }
        if self.material_is_image() {
            // Одиночное изображение не требует COM-документа.
            return matches!(self.open, OpenState::Ready);
        }
        matches!(
            self.document.as_ref(),
            Some(PreviewDocument::Open { generation, .. }) if *generation == self.generation
        ) && matches!(self.open, OpenState::Ready)
    }

    pub fn cache_clear_pending(&self) -> bool {
        self.cache_clear_pending
    }

    /// Забрать SHA материалов, для которых cache-only JPEG повреждён. App
    /// пометит manifest неполным и поставит материал в существующую очередь
    /// подготовки, не создавая второго движка.
    pub fn take_repair_requests(&mut self) -> Vec<String> {
        self.repair_requests.drain().collect()
    }

    pub fn take_cache_clear_done(&mut self) -> bool {
        std::mem::take(&mut self.cache_clear_done)
    }

    pub fn unavailable_reason(&self) -> Option<&str> {
        match &self.open {
            OpenState::Unavailable(reason) => Some(reason),
            _ => None,
        }
    }

    pub fn close_error(&self) -> Option<&str> {
        self.close_error.as_deref().or(match &self.document {
            Some(PreviewDocument::Unconfirmed { error, .. }) => Some(error.as_str()),
            _ => None,
        })
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn last_cache_hit(&self) -> Option<&PreviewKey> {
        self.last_cache_hit.as_ref()
    }

    pub fn stats(&self) -> PreviewStats {
        PreviewStats {
            cache: self.cache.stats(),
            cache_hits: self.cache_hits,
            cache_misses: self.cache_misses,
            textures: self.textures.len(),
            texture_bytes: self.textures.values().map(|t| t.bytes).sum(),
        }
    }

    pub fn state(&self, key: &PreviewKey) -> PreviewState {
        let state = self
            .states
            .get(key)
            .cloned()
            .unwrap_or(PreviewState::NotRequested);
        if key.is_raster()
            && state == PreviewState::Ready
            && !self.raster_metadata.get(key).is_some_and(|metadata| {
                snapshot_is_regular_file(&metadata.path)
            })
        {
            return PreviewState::NotRequested;
        }
        state
    }

    pub fn pending_export_key(&self, generation: u64, request_id: u64) -> Option<PreviewKey> {
        self.export_inflight.as_ref().and_then(|inflight| {
            (inflight.generation == generation && inflight.request_id == request_id)
                .then(|| inflight.key.clone())
        })
    }

    pub fn key_for(&self, slide: u32, size: PreviewSize) -> Option<PreviewKey> {
        let material = self.material.as_ref()?;
        Some(PreviewKey::new(
            &material.sha256,
            slide,
            size,
            PREVIEW_CACHE_VERSION,
        ))
    }

    pub fn current_key(&self) -> Option<PreviewKey> {
        self.key_for(self.target_slide, LARGE_SIZE)
    }

    pub fn next_key(&self) -> Option<PreviewKey> {
        self.next_slide()
            .and_then(|slide| self.key_for(slide, LARGE_SIZE))
    }

    pub fn thumbnail_key(&self, slide: u32) -> Option<PreviewKey> {
        self.key_for(slide, THUMB_SIZE)
    }

    pub fn raster_key(&self, slide: u32, profile: RasterProfile) -> Option<PreviewKey> {
        let material = self.material.as_ref()?;
        Some(PreviewKey::for_raster(&material.sha256, slide, profile))
    }

    /// Запросить один полноразмерный PNG без экспорта остальной презентации.
    pub fn request_raster_slide(&mut self, slide: u32) -> Option<PreviewKey> {
        self.request_raster_slide_with_profile(slide, RASTER_1920X1080_PNG)
    }

    pub fn request_raster_slide_with_profile(
        &mut self,
        slide: u32,
        profile: RasterProfile,
    ) -> Option<PreviewKey> {
        if slide == 0 || self.total_slides.is_some_and(|total| slide > total) {
            return None;
        }
        if self.material.as_ref().is_none_or(|material| {
            crate::material::MaterialKind::from_name(&material.name)
                != Some(crate::material::MaterialKind::PowerPoint)
        }) {
            return None;
        }
        let key = self.raster_key(slide, profile)?;
        if self.states.get(&key) == Some(&PreviewState::Ready)
            && self.state(&key) == PreviewState::NotRequested
        {
            self.states.remove(&key);
            self.raster_metadata.remove(&key);
        }
        self.raster_requests.insert(key.clone());
        let priority = self.raster_priority_for(&key);
        self.queue_key(key.clone(), priority);
        self.enforce_queue_limit();
        Some(key)
    }

    /// Метаданные доступны только после полной проверки готового файла.
    #[cfg(test)]
    pub(crate) fn raster_request_priority(&self, key: &PreviewKey) -> Option<PreviewPriority> {
        self.requests.get(key).map(|meta| meta.priority)
    }

    pub fn raster_image(&self, key: &PreviewKey) -> Option<&RasterImageMetadata> {
        if self.state(&key) != PreviewState::Ready || !self.raster_requests.contains(key) {
            return None;
        }
        self.raster_metadata.get(key)
    }

    /// Явно изменить приоритет до следующей автоматической переоценки цели.
    pub fn set_raster_priority(&mut self, key: &PreviewKey, priority: PreviewPriority) -> bool {
        if !self.raster_requests.contains(key) {
            return false;
        }
        if let Some(request) = self.requests.get_mut(key) {
            request.priority = priority;
        }
        true
    }

    /// Отменить ожидание. Уже выполняющийся COM-вызов завершится, но его
    /// результат останется только в дисковом кэше и не будет опубликован.
    pub fn cancel_raster_request(&mut self, key: &PreviewKey) {
        self.raster_requests.remove(key);
        self.requests.remove(key);
        self.states.remove(key);
        self.raster_metadata.remove(key);
        if self
            .pending_raster_verify
            .as_ref()
            .is_some_and(|job| job.key == *key)
        {
            self.pending_raster_verify = None;
        }
    }

    /// Текстурa с обновлением LRU. Вызывается GUI при отрисовке. Если текстура
    /// вытеснена, `Ready` понижается: изображение остаётся в дисковом кэше и
    /// будет загружено снова без COM-экспорта.
    pub fn texture(&mut self, key: &PreviewKey) -> Option<&TextureHandle> {
        self.texture_clock = self.texture_clock.saturating_add(1);
        let clock = self.texture_clock;
        if let Some(entry) = self.textures.get_mut(key) {
            entry.last_used = clock;
        } else if self.states.get(key) == Some(&PreviewState::Ready) {
            if self.requests.contains_key(key) {
                self.states.insert(key.clone(), PreviewState::Queued);
            } else {
                self.states.remove(key);
            }
        }
        self.textures.get(key).map(|entry| &entry.handle)
    }

    #[allow(dead_code)]
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn texture_bytes(&self) -> usize {
        self.textures.values().map(|t| t.bytes).sum()
    }

    /// Выбрать материал. Тот же материал с тем же путём не сбрасывает кэш
    /// и уже готовые изображения. Физический COM-документ не забывается:
    /// при смене материала он будет подтверждённо закрыт.
    pub fn select_material(&mut self, sha256: &str, name: &str, path: impl Into<PathBuf>) {
        let sha256 = normalize_sha(sha256);
        let path = path.into();
        if let Some(current) = &self.material {
            if current.sha256 == sha256 && current.path == path && current.name == name {
                if matches!(self.open, OpenState::Unavailable(_)) {
                    self.open = OpenState::Queued;
                    self.last_error = None;
                }
                return;
            }
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.material = Some(PreviewMaterial {
            sha256,
            name: name.to_string(),
            path,
        });
        self.target_slide = 1;
        let image = crate::material::MaterialKind::from_name(
            &self.material.as_ref().map(|material| material.name.clone()).unwrap_or_default(),
        ) == Some(crate::material::MaterialKind::Image);
        self.total_slides = image.then_some(1);
        self.aspect = None;
        // Для изображения COM-документ не нужен и не должен задерживать
        // декодирование. Старый документ PPTX/PDF закроется в tick отдельно.
        self.open = if image { OpenState::Ready } else { OpenState::Queued };
        if image {
            crate::jlog!(
                "[Preview] IMAGE_PREVIEW_REQUEST sha={} path={} generation={}",
                self.material.as_ref().map_or("", |material| material.sha256.as_str()),
                self.material.as_ref().map_or_else(|| "?".into(), |material| material.path.display().to_string()),
                self.generation
            );
        }
        // export_inflight относится к прежнему поколению: его результат будет
        // учтён в кэше, но не опубликован для нового материала.
        self.decode_inflight = None;
        self.pending_decode = None;
        self.raster_verify_inflight = None;
        self.pending_raster_verify = None;
        self.requests.clear();
        self.raster_requests.clear();
        self.raster_metadata.clear();
        self.states.clear();
        self.textures.clear();
        self.thumbnail_range = None;
        self.retries.clear();
        self.cache_hits = 0;
        self.cache_misses = 0;
        self.last_cache_hit = None;
        self.last_error = None;
        if image {
            // COM-Open для изображения отсутствует, поэтому очередь
            // декодирования создаётся сразу.
            self.refresh_requests();
        }
    }

    pub fn clear_material(&mut self) {
        if self.material.is_none() {
            return;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.material = None;
        self.total_slides = None;
        self.aspect = None;
        self.open = OpenState::Idle;
        self.decode_inflight = None;
        self.pending_decode = None;
        self.raster_verify_inflight = None;
        self.pending_raster_verify = None;
        self.requests.clear();
        self.raster_requests.clear();
        self.raster_metadata.clear();
        self.states.clear();
        self.textures.clear();
        self.thumbnail_range = None;
        self.retries.clear();
    }

    pub fn set_target(&mut self, slide: u32) {
        let slide = slide.max(1);
        let slide = self
            .total_slides
            .map_or(slide, |total| slide.min(total.max(1)));
        if slide != self.target_slide {
            self.target_slide = slide;
            self.refresh_requests();
        }
    }

    /// Текущий видимый диапазон ленты (для виртуализации и диагностики).
    #[allow(dead_code)] // используется тестами окна оператора
    pub fn thumbnail_range(&self) -> Option<(u32, u32)> {
        self.thumbnail_range
    }

    /// Видимый диапазон прокручиваемой ленты. Заменяет прежний, не накапливается.
    pub fn set_thumbnail_range(&mut self, from: u32, to: u32) {
        let (from, to) = (from.max(1), to.max(from));
        let (from, to) = match self.total_slides {
            Some(total) => (from.min(total.max(1)), to.min(total.max(1))),
            None => (from, to),
        };
        if self.thumbnail_range == Some((from, to)) {
            return;
        }
        self.thumbnail_range = Some((from, to));
        self.refresh_requests();
    }

    #[cfg(test)]
    pub fn is_thumbnail_only(&self) -> bool {
        self.thumbnail_only
    }

    /// Локальный показ имеет приоритет. Предпросмотр закрывает свой документ
    /// и ждёт подтверждения освобождения.
    pub fn set_thumbnail_only(&mut self, thumbnail_only: bool) {
        if self.thumbnail_only == thumbnail_only {
            return;
        }
        self.thumbnail_only = thumbnail_only;
        // Снимаем ещё не начатые полноразмерные запросы, сохраняя миниатюры.
        if thumbnail_only {
            self.requests
                .retain(|key, _| key.size != LARGE_SIZE || key.is_raster());
            self.states.retain(|key, state| {
                *state != PreviewState::Queued || self.requests.contains_key(key)
            });
            crate::jlog!(
                "[Preview] PREVIEW_FULLSIZE_REQUEST_SUPPRESSED mode=thumbnail_only"
            );
        }
        self.refresh_requests();
    }

    /// Разрешить только чтение готовых файлов из дискового кэша. COM-документ
    /// не открывается и не заимствуется; отсутствующие миниатюры остаются в
    /// очереди ожидания подготовки.
    pub fn set_cache_only(&mut self, cache_only: bool) {
        if self.cache_only == cache_only {
            return;
        }
        self.cache_only = cache_only;
        if cache_only {
            if self.document.is_some() {
                self.generation = self.generation.wrapping_add(1).max(1);
                self.document = None;
                self.export_inflight = None;
                self.open = if self.total_slides.is_some() {
                    OpenState::Ready
                } else {
                    OpenState::Idle
                };
            }
            crate::jlog!("[Preview] THUMBNAIL_CACHE_ONLY mode=on");
        }
        self.refresh_requests();
    }

    pub fn cache_only(&self) -> bool {
        self.cache_only
    }

    /// Выбрать материал, количество элементов которого уже известно из
    /// постоянного manifest. Не требует COM и не сбрасывает дисковый кэш.
    pub fn select_material_with_total(
        &mut self,
        sha256: &str,
        name: &str,
        path: impl Into<PathBuf>,
        total: u32,
    ) {
        self.select_material(sha256, name, path);
        if total > 0 {
            self.total_slides = Some(total);
            self.open = OpenState::Ready;
            if self.cache_only {
                let _ = self.suspend_for_preparation();
                self.total_slides = Some(total);
                self.open = OpenState::Ready;
            }
            self.refresh_requests();
        }
    }

    /// Отдать COM-документ предпросмотра фоновой подготовке, сохранив
    /// материал, готовые состояния и текстуры.
    pub fn suspend_for_preparation(&mut self) -> bool {
        if self.material.is_none() {
            return false;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.document = None;
        self.open = if self.total_slides.is_some() {
            OpenState::Ready
        } else {
            OpenState::Idle
        };
        self.export_inflight = None;
        self.close_error = None;
        self.defer_optional_exports = false;
        self.defer_logged = false;
        true
    }

    /// Отложить COM-экспорт необязательных превью на время навигации.
    /// Обязательный Raster и изображения без COM не затрагиваются.
    #[allow(dead_code)] // зарезервировано для будущего операторского окна
    pub fn set_defer_optional_exports(&mut self, defer: bool) {
        if self.defer_optional_exports != defer {
            self.defer_optional_exports = defer;
            if !defer {
                self.defer_logged = false;
                // Пока навигация шла, запрос мог законно ждать в мосте.
                // Отсчёт страховочного тайм-аута начинается после её окончания.
                if let Some(inflight) = self.export_inflight.as_mut() {
                    inflight.sent_at = Instant::now();
                }
            }
        }
    }

    pub fn set_com_available(&mut self, available: bool) {
        if self.com_available == available {
            return;
        }
        self.com_available = available;
        if available && self.material.is_some() {
            if matches!(self.open, OpenState::Unavailable(_)) {
                // Локальный показ завершился: даём предпросмотру новую попытку.
                self.open = OpenState::Queued;
                self.last_error = None;
            }
            if self.document.is_none() && !matches!(self.open, OpenState::Unavailable(_)) {
                self.open = OpenState::Queued;
            }
            // После восстановления PowerPoint заново запрашиваем то, что
            // ранее не удалось из-за потери COM.
            self.retry_failed();
        } else if !available {
            // Не оставлять export_inflight навсегда после потери runtime.
            if let Some(inflight) = self.export_inflight.take() {
                let reason = "PowerPoint временно недоступен; экспорт предпросмотра отменён";
                self.last_error = Some(reason.into());
                self.fail(&inflight.key, reason);
            }
        }
    }

    /// Закрыть документ и забыть материал (закрытие группы/программы).
    /// Физический документ остаётся учтённым до подтверждённого Closed.
    pub fn shutdown(&mut self) {
        self.com_available = false;
        self.clear_material();
    }

    /// Очистить дисковый кэш. При активном Export/Decode/Verify очистка
    /// откладывается, чтобы не удалить файл во время чтения или записи.
    pub fn clear_cache(&mut self) -> Result<(), String> {
        if self.cache_io_active() {
            self.cache_clear_pending = true;
            return Ok(());
        }
        self.cache.clear()?;
        self.after_cache_clear();
        Ok(())
    }

    fn cache_io_active(&self) -> bool {
        self.export_inflight.is_some()
            || self.decode_inflight.is_some()
            || self.pending_decode.is_some()
            || self.raster_verify_inflight.is_some()
            || self.pending_raster_verify.is_some()
    }

    fn after_cache_clear(&mut self) {
        self.cache_hits = 0;
        self.cache_misses = 0;
        self.last_cache_hit = None;
        self.pending_decode = None;
        self.decode_inflight = None;
        self.pending_raster_verify = None;
        self.raster_verify_inflight = None;
        self.raster_metadata.clear();
        for state in self.states.values_mut() {
            if matches!(state, PreviewState::Ready | PreviewState::Generating) {
                *state = PreviewState::NotRequested;
            }
        }
        self.textures.clear();
        self.cache_clear_pending = false;
        self.cache_clear_done = true;
    }

    fn finish_pending_cache_clear(&mut self) {
        if !self.cache_clear_pending {
            return;
        }
        if !self.cache_io_active() {
            if let Err(error) = self.cache.clear() {
                self.last_error = Some(format!("не удалось очистить кэш предпросмотра: {error}"));
                self.cache_clear_pending = false;
            } else {
                self.after_cache_clear();
            }
        }
    }

    pub fn on_open(
        &mut self,
        generation: u64,
        request_id: u64,
        result: Result<(usize, f64, f64), String>,
    ) {
        let matches_opening = matches!(
            self.document,
            Some(PreviewDocument::Opening {
                generation: doc_generation,
                request_id: doc_request,
                ..
            }) if doc_generation == generation && doc_request == request_id
        );
        let no_tracked_document = self.document.is_none();
        if !matches_opening && !(no_tracked_document && result.is_ok()) {
            return;
        }
        match result {
            Ok((slides, width, height)) => {
                let slides = slides.max(1) as u32;
                let aspect = if width > 0.0 && height > 0.0 {
                    (width / height) as f32
                } else {
                    16.0 / 9.0
                };
                self.document = Some(PreviewDocument::Open { generation, total: slides, aspect });
                if generation == self.generation {
                    self.total_slides = Some(slides);
                    self.aspect = Some(aspect);
                    self.target_slide = self.target_slide.min(slides);
                    self.open = OpenState::Ready;
                    self.close_error = None;
                    self.last_error = None;
                    self.refresh_requests();
                }
                // Иначе это позднее открытие уже неактуального материала:
                // документ сохранён в учёте и будет закрыт tick().
            }
            Err(error) => {
                // Ошибка Open не доказывает, что частично открытый документ
                // освобождён. Сохраняем неопределённое состояние и пробуем
                // подтверждённое Close, а не начинаем новый Open.
                self.document = Some(PreviewDocument::Unconfirmed {
                    generation,
                    error: error.clone(),
                    attempts: 0,
                    retry_at: Instant::now(),
                });
                if generation == self.generation {
                    self.total_slides = None;
                    self.aspect = None;
                    self.open = OpenState::Unavailable(error.clone());
                    self.last_error = Some(error.clone());
                    if let Some(key) = self.key_for(self.target_slide, LARGE_SIZE) {
                        if !matches!(self.states.get(&key), Some(PreviewState::Ready)) {
                            self.states.insert(key, PreviewState::Unavailable(error.clone()));
                        }
                    }
                    for key in self.requests.keys() {
                        // Временная ошибка Open не должна уничтожать уже
                        // готовые миниатюры и их GPU-текстуры. Недоступным
                        // помечается только незавершённый запрос.
                        if matches!(self.states.get(key), Some(PreviewState::Ready)) {
                            continue;
                        }
                        self.states
                            .insert(key.clone(), PreviewState::Unavailable(error.clone()));
                    }
                    self.requests.clear();
                }
            }
        }
    }

    pub fn on_export(
        &mut self,
        generation: u64,
        request_id: u64,
        result: Result<(), String>,
    ) {
        let Some(inflight) = self.export_inflight.clone() else { return };
        if inflight.generation != generation || inflight.request_id != request_id {
            return;
        }
        self.export_inflight = None;

        // Файл завершившегося экспорта учитывается в кэше даже если цель
        // успела смениться: иначе лимит диска и статистика становятся ложными.
        let written = if result.is_ok() {
            self.cache.note_written(&inflight.key)
        } else {
            None
        };
        if self.cache_clear_pending {
            self.finish_pending_cache_clear();
            self.states.remove(&inflight.key);
            return;
        }

        if generation != self.generation || !self.is_wanted(&inflight.key) {
            self.states.remove(&inflight.key);
            return;
        }
        match result {
            Ok(()) => match written {
                Some(path) => {
                    if self.cache_clear_pending {
                        self.states.remove(&inflight.key);
                        return;
                    }
                    let request_id = self.next_request_id();
                    self.states
                        .insert(inflight.key.clone(), PreviewState::Generating);
                    if inflight.key.is_raster() {
                        let expected_size =
                            fit_size(inflight.key.size, self.aspect.unwrap_or(16.0 / 9.0));
                        self.pending_raster_verify = Some(PendingRasterVerify {
                            generation,
                            request_id,
                            key: inflight.key,
                            path,
                            expected_size,
                            total_slides: self.total_slides.unwrap_or(1),
                        });
                    } else {
                        self.pending_decode = Some(PendingDecode {
                            generation,
                            request_id,
                            key: inflight.key,
                            path,
                        });
                    }
                }
                None => {
                    self.fail(&inflight.key, "экспортированный файл не найден");
                }
            },
            Err(error) => {
                self.last_error = Some(error.clone());
                self.fail(&inflight.key, &error);
            }
        }
    }

    pub fn on_rendered(
        &mut self,
        generation: u64,
        request_id: u64,
        ctx: &Context,
        key: &PreviewKey,
        result: Result<ColorImage, String>,
    ) {
        let Some(inflight) = self.export_inflight.clone() else { return };
        if inflight.generation != generation || inflight.request_id != request_id || inflight.key != *key {
            return;
        }
        self.export_inflight = None;
        if self.cache_clear_pending {
            self.finish_pending_cache_clear();
        }
        if generation != self.generation
            || self.material.as_ref().is_none_or(|material| material.sha256 != key.sha256)
            || !self.is_wanted(key)
        {
            self.states.remove(key);
            return;
        }
        match result {
            Ok(image) => {
                if self.insert_texture(ctx, key.clone(), image) {
                    self.states.insert(key.clone(), PreviewState::Ready);
                    self.retries.remove(key);
                    self.last_error = None;
                } else {
                    self.fail(key, "изображение предпросмотра больше лимита памяти");
                }
            }
            Err(error) => {
                self.last_error = Some(error.clone());
                self.fail(key, &error);
            }
        }
    }

    pub fn cancel_rendered(&mut self, generation: u64) {
        if self.export_inflight.as_ref().is_some_and(|inflight| inflight.generation == generation) {
            if let Some(inflight) = self.export_inflight.take() {
                self.states.remove(&inflight.key);
            }
        }
    }

    pub fn on_decode(
        &mut self,
        generation: u64,
        request_id: u64,
        ctx: &Context,
        key: &PreviewKey,
        result: Result<ColorImage, String>,
    ) {
        let image = self.material_is_image();
        let Some(inflight) = self.decode_inflight.clone() else {
            crate::jlog!(
                "[Preview] IMAGE_RESULT_DISCARDED generation={generation} request={request_id} reason=no_inflight"
            );
            return;
        };
        if inflight.generation != generation
            || inflight.request_id != request_id
            || inflight.key != *key
        {
            crate::jlog!(
                "[Preview] IMAGE_RESULT_DISCARDED generation={generation} request={request_id} reason=stale_inflight inflight_gen={} inflight_request={}",
                inflight.generation,
                inflight.request_id
            );
            return;
        }
        self.decode_inflight = None;
        if !image
            && !self.cache_only
            && !matches!(
                self.document,
                Some(PreviewDocument::Open { generation: document_generation, .. })
                    if document_generation == generation
            )
        {
            // Close/замена уже начались: поздний кадр не должен появиться.
            crate::jlog!(
                "[Preview] IMAGE_RESULT_DISCARDED generation={generation} request={request_id} reason=document_not_open"
            );
            self.states.remove(key);
            return;
        }
        if self.cache_clear_pending {
            self.finish_pending_cache_clear();
            return;
        }
        if generation != self.generation
            || self.material.as_ref().is_none_or(|m| m.sha256 != key.sha256)
        {
            crate::jlog!(
                "[Preview] IMAGE_RESULT_DISCARDED generation={generation} request={request_id} key_sha={} current_gen={} reason=material_changed",
                key.sha256,
                self.generation
            );
            self.states.remove(key);
            return;
        }
        if !self.is_wanted(key) {
            crate::jlog!(
                "[Preview] IMAGE_RESULT_DISCARDED generation={generation} request={request_id} slide={} reason=not_wanted",
                key.slide
            );
            self.states.remove(key);
            return;
        }
        match result {
            Ok(image_data) => {
                let size = image_data.size;
                if self.insert_texture(ctx, key.clone(), image_data) {
                    crate::jlog!(
                        "[Preview] IMAGE_TEXTURE_READY sha={} slide={} generation={} {}x{}",
                        key.sha256,
                        key.slide,
                        generation,
                        size[0],
                        size[1]
                    );
                    self.states.insert(key.clone(), PreviewState::Ready);
                    self.retries.remove(key);
                    self.last_error = None;
                } else {
                    self.fail(key, "изображение предпросмотра больше лимита памяти");
                }
            }
            Err(error) => {
                crate::jlog!(
                    "[Preview] IMAGE_DECODE_FAILED sha={} slide={} generation={} reason={error}",
                    key.sha256,
                    key.slide,
                    generation
                );
                self.cache.remove(key);
                if self.cache_only {
                    // Повреждённый файл не декодируем повторно каждый кадр.
                    // Возвращаем ключ в ожидание и просим подготовку заново.
                    self.repair_requests.insert(key.sha256.clone());
                    self.states.insert(key.clone(), PreviewState::Queued);
                    self.last_error = Some(format!(
                        "файл миниатюры повреждён, назначена повторная подготовка: {error}"
                    ));
                } else {
                    let attempt = self.retries.entry(key.clone()).or_insert(0);
                    if *attempt == 0 {
                        *attempt = 1;
                        self.states.insert(key.clone(), PreviewState::Queued);
                        if self.is_wanted(key) {
                            let priority = self.priority_for(key);
                            self.queue_key(key.clone(), priority);
                        }
                        self.last_error = Some(format!(
                            "изображение предпросмотра повреждено, повторная подготовка: {error}"
                        ));
                    } else {
                        self.fail(key, &error);
                    }
                }
            }
        }
        self.finish_pending_cache_clear();
    }

    pub fn on_raster_verified(
        &mut self,
        generation: u64,
        request_id: u64,
        key: &PreviewKey,
        result: Result<RasterImageMetadata, String>,
    ) {
        let Some(inflight) = self.raster_verify_inflight.clone() else {
            return;
        };
        if inflight.generation != generation
            || inflight.request_id != request_id
            || inflight.key != *key
        {
            return;
        }
        self.raster_verify_inflight = None;
        if !self.cache_only
            && !matches!(
                self.document,
                Some(PreviewDocument::Open { generation: document_generation, .. })
                    if document_generation == generation
            )
        {
            self.states.remove(key);
            return;
        }
        if self.cache_clear_pending {
            self.finish_pending_cache_clear();
            return;
        }
        if generation != self.generation
            || self
                .material
                .as_ref()
                .is_none_or(|m| m.sha256 != key.sha256)
            || !self.is_wanted(key)
        {
            self.states.remove(key);
            self.raster_metadata.remove(key);
            return;
        }
        match result {
            Ok(metadata)
                if metadata.sha256 == key.sha256
                    && metadata.slide == key.slide
                    && Some(metadata.total_slides) == self.total_slides =>
            {
                self.raster_metadata.insert(key.clone(), metadata);
                self.states.insert(key.clone(), PreviewState::Ready);
                self.requests.remove(key);
                self.retries.remove(key);
                self.last_error = None;
                self.refresh_requests();
            }
            Ok(_) => {
                self.cache.remove(key);
                self.fail(
                    key,
                    "метаданные полноразмерного изображения не совпадают с запросом",
                );
            }
            Err(error) => {
                self.cache.remove(key);
                let attempt = self.retries.entry(key.clone()).or_insert(0);
                if *attempt == 0 {
                    *attempt = 1;
                    self.states.insert(key.clone(), PreviewState::Queued);
                    let priority = self.priority_for(key);
                    self.queue_key(key.clone(), priority);
                    self.last_error = Some(format!(
                        "полноразмерное изображение повреждено, повторная подготовка: {error}"
                    ));
                } else {
                    self.fail(key, &error);
                }
            }
        }
        self.finish_pending_cache_clear();
    }

    /// Worker предпросмотра недоступен: незавершённые операции не должны
    /// навсегда остаться в Generating.
    pub fn on_worker_down(&mut self, reason: &str) {
        self.pending_decode = None;
        self.pending_raster_verify = None;
        if let Some(inflight) = self.decode_inflight.take() {
            self.fail(&inflight.key, reason);
        }
        if let Some(inflight) = self.raster_verify_inflight.take() {
            self.fail(&inflight.key, reason);
        }
        self.last_error = Some(reason.to_string());
    }

    /// Явный повтор подготовки изображений после ошибки экспорта/декодирования.
    pub fn retry_failed(&mut self) {
        if self.material.is_none() {
            return;
        }
        let failed: Vec<PreviewKey> = self
            .states
            .iter()
            .filter(|(_, state)| matches!(state, PreviewState::Failed(_)))
            .map(|(key, _)| key.clone())
            .collect();
        for key in failed {
            self.states.remove(&key);
            self.retries.remove(&key);
        }
        self.last_error = None;
        self.refresh_requests();
    }

    /// Ручной повтор закрытия зависшего документа (после исчерпания попыток).
    pub fn retry_close(&mut self) {
        if let Some(PreviewDocument::Unconfirmed {
            generation,
            error,
            ..
        }) = &self.document
        {
            self.document = Some(PreviewDocument::Unconfirmed {
                generation: *generation,
                error: error.clone(),
                attempts: 0,
                retry_at: Instant::now(),
            });
            self.close_error = None;
        }
    }

    pub(self) fn fail(&mut self, key: &PreviewKey, error: &str) {
        self.states
            .insert(key.clone(), PreviewState::Failed(error.to_string()));
    }

    fn insert_texture(&mut self, ctx: &Context, key: PreviewKey, image: ColorImage) -> bool {
        let bytes = image.size[0]
            .saturating_mul(image.size[1])
            .saturating_mul(4);
        if bytes > MAX_TEXTURE_BYTES {
            return false;
        }
        let name = format!("preview-{}", key.cache_stem());
        let handle = ctx.load_texture(name, image, TextureOptions::LINEAR);
        self.texture_clock = self.texture_clock.saturating_add(1);
        self.textures.insert(
            key.clone(),
            TextureEntry {
                handle,
                bytes,
                last_used: self.texture_clock,
            },
        );
        self.enforce_texture_limits(&key);
        true
    }

    fn enforce_texture_limits(&mut self, protect: &PreviewKey) {
        let current = self.current_key();
        let next = self.next_key();
        let mut evicted = Vec::new();
        while self.textures.len() > MAX_TEXTURES || self.texture_bytes() > MAX_TEXTURE_BYTES {
            let victim = self
                .textures
                .iter()
                .filter(|(key, _)| {
                    *key != protect
                        && current.as_ref() != Some(*key)
                        && next.as_ref() != Some(*key)
                })
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone());
            let Some(victim) = victim else { break };
            self.textures.remove(&victim);
            evicted.push(victim);
        }
        for key in evicted {
            if self.states.get(&key) == Some(&PreviewState::Ready) {
                if self.requests.contains_key(&key) {
                    self.states.insert(key, PreviewState::Queued);
                } else {
                    self.states.remove(&key);
                }
            }
        }
    }

    fn refresh_requests(&mut self) {
        if self.material.is_none() {
            return;
        }
        let total = self.total_slides;
        let target = self.target_slide;
        let next = total.and_then(|total| (target < total).then_some(target + 1));
        let thumb_from = target.saturating_sub(2).max(1);
        let thumb_to = total.map_or(target.saturating_add(2), |total| {
            target.saturating_add(2).min(total)
        });
        let visible = self.thumbnail_range;
        let raster = &self.raster_requests;

        self.requests.retain(|key, _| {
            if key.is_raster() {
                raster.contains(key)
            } else if key.size == LARGE_SIZE {
                key.slide == target || next == Some(key.slide)
            } else {
                (key.slide >= thumb_from && key.slide <= thumb_to)
                    || visible.is_some_and(|(from, to)| key.slide >= from && key.slide <= to)
            }
        });
        // Запросы, которые ещё не начинали готовиться, снимаем при смене цели.
        self.states.retain(|key, state| {
            *state != PreviewState::Queued || self.requests.contains_key(key)
        });
        if !self.thumbnail_only {
            self.queue_request(target, LARGE_SIZE, PreviewPriority::Current);
            if let Some(next) = next {
                self.queue_request(next, LARGE_SIZE, PreviewPriority::Next);
            }
        }
        let raster_keys: Vec<PreviewKey> = self.raster_requests.iter().cloned().collect();
        for key in raster_keys {
            let priority = self.raster_priority_for(&key);
            self.queue_key(key, priority);
        }
        if self.material_is_image() {
            // FIX №6.5.1: в Controller изображение показывается одной ячейкой
            // вертикальной ленты. Классический полноразмерный кадр нужен только
            // вне thumbnail-only.
            if self.thumbnail_only {
                self.queue_request(1, THUMB_SIZE, PreviewPriority::Thumbnail);
            }
        } else {
            for slide in thumb_from..=thumb_to {
                self.queue_request(slide, THUMB_SIZE, PreviewPriority::Thumbnail);
            }
            if let Some((from, to)) = visible {
                for slide in from..=to {
                    self.queue_request(slide, THUMB_SIZE, PreviewPriority::Thumbnail);
                }
            }
        }
        self.enforce_queue_limit();
    }

    fn queue_request(&mut self, slide: u32, size: PreviewSize, priority: PreviewPriority) {
        let Some(key) = self.key_for(slide, size) else {
            return;
        };
        self.queue_key(key, priority);
    }

    fn queue_key(&mut self, key: PreviewKey, priority: PreviewPriority) {
        if let OpenState::Unavailable(reason) = &self.open {
            self.states.insert(key, PreviewState::Unavailable(reason.clone()));
            return;
        }
        if matches!(
            self.states.get(&key),
            Some(PreviewState::Ready | PreviewState::Failed(_) | PreviewState::Unavailable(_))
        ) {
            return;
        }
        match self.requests.get_mut(&key) {
            Some(meta) => {
                // Приоритет должен и повышаться, и понижаться: бывший Current
                // при переходе назад становится Next, а не остаётся первым.
                meta.priority = priority;
            }
            None => {
                self.request_seq = self.request_seq.saturating_add(1);
                self.requests.insert(key.clone(), RequestMeta { priority, seq: self.request_seq });
                self.states.entry(key).or_insert(PreviewState::Queued);
            }
        }
    }

    fn enforce_queue_limit(&mut self) {
        while self.requests.len() > MAX_QUEUE {
            let victim = self
                .requests
                .iter()
                .filter(|(key, _)| {
                    self.current_key().as_ref() != Some(*key)
                        && self.next_key().as_ref() != Some(*key)
                        && !(key.is_raster()
                            && self.raster_priority_for(key).rank()
                                <= PreviewPriority::Previous.rank())
                })
                .max_by_key(|(key, meta)| {
                    (
                        meta.priority.rank(),
                        key.slide.abs_diff(self.target_slide),
                        std::cmp::Reverse(meta.seq),
                    )
                })
                .map(|(key, _)| key.clone());
            let Some(victim) = victim else { break };
            self.requests.remove(&victim);
            if self.states.get(&victim) == Some(&PreviewState::Queued) {
                self.states.remove(&victim);
            }
        }
    }

    fn is_wanted(&self, key: &PreviewKey) -> bool {
        if key.is_raster() {
            self.raster_requests.contains(key)
        } else if key.size == LARGE_SIZE {
            key.slide == self.target_slide || self.next_slide() == Some(key.slide)
        } else {
            let near = key.slide.abs_diff(self.target_slide) <= 2;
            let visible = self
                .thumbnail_range
                .is_some_and(|(from, to)| key.slide >= from && key.slide <= to);
            near || visible
        }
    }

    fn raster_priority_for(&self, key: &PreviewKey) -> PreviewPriority {
        if key.slide == self.target_slide {
            PreviewPriority::Current
        } else if self.next_slide() == Some(key.slide) {
            PreviewPriority::Next
        } else if key.slide.checked_add(1) == Some(self.target_slide) {
            PreviewPriority::Previous
        } else {
            PreviewPriority::Other
        }
    }

    fn priority_for(&self, key: &PreviewKey) -> PreviewPriority {
        if key.is_raster() {
            self.raster_priority_for(key)
        } else if key.size == LARGE_SIZE {
            if key.slide == self.target_slide {
                PreviewPriority::Current
            } else {
                PreviewPriority::Next
            }
        } else {
            PreviewPriority::Thumbnail
        }
    }

    fn next_queued(&self) -> Option<(PreviewKey, RequestMeta)> {
        self.requests
            .iter()
            .filter(|(key, _)| matches!(self.states.get(*key), None | Some(PreviewState::Queued)))
            .min_by_key(|(key, meta)| {
                (
                    meta.priority.rank(),
                    key.slide.abs_diff(self.target_slide),
                    meta.seq,
                )
            })
            .map(|(key, meta)| (key.clone(), *meta))
    }

    /// Ближайший запрос, для которого уже есть готовый файл. Используется в
    /// cache-only режиме: COM не нужен, а отсутствующие файлы не блокируют
    /// декодирование готовых.
    fn next_queued_cached(&mut self) -> Option<(PreviewKey, RequestMeta)> {
        let mut queued: Vec<(PreviewKey, RequestMeta)> = self
            .requests
            .iter()
            .filter(|(key, _)| matches!(self.states.get(*key), None | Some(PreviewState::Queued)))
            .map(|(key, meta)| (key.clone(), *meta))
            .collect();
        queued.sort_by_key(|(key, meta)| {
            (
                meta.priority.rank(),
                key.slide.abs_diff(self.target_slide),
                meta.seq,
            )
        });
        for (key, meta) in queued {
            if self.cache.lookup(&key).is_some() {
                return Some((key, meta));
            }
        }
        None
    }

    /// Следующее действие для Controller. `tick_at` нужен детерминированным
    /// тестам тайм-аутов и повторных закрытий.
    pub fn tick(&mut self) -> Vec<PreviewAction> {
        self.tick_at(Instant::now())
    }

    pub fn tick_at(&mut self, now: Instant) -> Vec<PreviewAction> {
        let mut actions = Vec::new();
        self.finish_pending_cache_clear();
        let image = self.material_is_image();
        if image && matches!(self.open, OpenState::Queued | OpenState::Unavailable(_)) {
            self.open = OpenState::Ready;
            self.total_slides = Some(1);
        }

        // Физический документ имеет приоритет перед желаемым материалом.
        match &self.document {
            Some(PreviewDocument::Opening { sent_at, .. }) if now.saturating_duration_since(*sent_at) >= PREVIEW_CLOSE_TIMEOUT => {
                let generation = self.document.as_ref().map_or(0, PreviewDocument::generation);
                self.document = Some(PreviewDocument::Unconfirmed {
                    generation,
                    error: "нет подтверждения открытия документа предпросмотра".into(),
                    attempts: 0,
                    retry_at: now,
                });
            }
            Some(PreviewDocument::Closing { generation, attempts, sent_at, .. })
                if now.saturating_duration_since(*sent_at) >= PREVIEW_CLOSE_TIMEOUT =>
            {
                let generation = *generation;
                let attempts = *attempts;
                self.document = Some(PreviewDocument::Unconfirmed {
                    generation,
                    error: "нет подтверждения закрытия документа предпросмотра".into(),
                    attempts,
                    retry_at: now,
                });
            }
            _ => {}
        }

        if let Some(PreviewDocument::Unconfirmed { generation, attempts, retry_at, .. }) = &self.document {
            let generation = *generation;
            let attempts = *attempts;
            let retry_at = *retry_at;
            if attempts < MAX_CLOSE_RETRIES && now >= retry_at {
                let request_id = self.next_request_id();
                let attempts = attempts.saturating_add(1);
                self.document = Some(PreviewDocument::Closing {
                    generation,
                    request_id,
                    attempts,
                    sent_at: now,
                });
                actions.push(PreviewAction::Close { generation, request_id });
                if !image {
                    return actions;
                }
            } else if !image {
                // Исчерпаны попытки или ещё рано: новый Open запрещён.
                return actions;
            }
        }

        if !image
            && matches!(
                self.document.as_ref(),
                Some(PreviewDocument::Opening { .. } | PreviewDocument::Closing { .. })
            )
        {
            return actions;
        }

        if let Some(PreviewDocument::Open { generation, total, aspect }) = &self.document {
            let generation = *generation;
            let total = *total;
            let aspect = *aspect;
            let desired = self.material.is_some() && self.com_available && generation == self.generation;
            if !desired {
                let request_id = self.next_request_id();
                self.document = Some(PreviewDocument::Closing {
                    generation,
                    request_id,
                    attempts: 1,
                    sent_at: now,
                });
                if self.material.is_none() {
                    self.open = OpenState::Idle;
                }
                actions.push(PreviewAction::Close { generation, request_id });
                if !image {
                    return actions;
                }
            }
            if generation == self.generation && !matches!(self.open, OpenState::Unavailable(_)) {
                self.total_slides = Some(total);
                self.aspect = Some(aspect);
                self.open = OpenState::Ready;
            }
        }

        if image {
            // Изображение декодируется без COM и не ждёт закрытия старого
            // документа предпросмотра.
            self.open = OpenState::Ready;
            self.total_slides = Some(1);
        } else if self.document.is_none() && !self.cache_only {
            if !self.com_available || self.material.is_none() {
                self.open = OpenState::Idle;
                return actions;
            }
            if matches!(self.open, OpenState::Unavailable(_)) {
                return actions;
            }
            let generation = self.generation;
            let request_id = self.next_request_id();
            let (path, sha256) = self
                .material
                .as_ref()
                .map(|material| (material.path.clone(), material.sha256.clone()))
                .unwrap_or_default();
            self.document = Some(PreviewDocument::Opening { generation, request_id, sent_at: now });
            self.open = OpenState::Queued;
            actions.push(PreviewAction::Open { generation, request_id, path, sha256 });
            return actions;
        }

        if !self.is_ready() && !image {
            return actions;
        }

        // Декодирование не блокирует новый COM-экспорт, но одновременно
        // выполняется только один Decode: иначе более новый запрос перекрывал
        // бы результат предыдущего и оставлял его в Generating навсегда.
        if let Some(pending) = self.pending_decode.take() {
            if self.decode_inflight.is_some() {
                self.pending_decode = Some(pending);
                return actions;
            }
            self.decode_inflight = Some(InflightDecode {
                generation: pending.generation,
                request_id: pending.request_id,
                key: pending.key.clone(),
            });
            actions.push(PreviewAction::Decode {
                generation: pending.generation,
                request_id: pending.request_id,
                key: pending.key,
                path: pending.path,
            });
            return actions;
        }

        if let Some(pending) = self.pending_raster_verify.take() {
            if self.raster_verify_inflight.is_some() {
                self.pending_raster_verify = Some(pending);
                return actions;
            }
            self.raster_verify_inflight = Some(InflightDecode {
                generation: pending.generation,
                request_id: pending.request_id,
                key: pending.key.clone(),
            });
            actions.push(PreviewAction::VerifyRaster {
                generation: pending.generation,
                request_id: pending.request_id,
                key: pending.key,
                path: pending.path,
                expected_size: pending.expected_size,
                total_slides: pending.total_slides,
            });
            return actions;
        }

        if !self.defer_optional_exports {
            let expired = self.export_inflight.as_ref().is_some_and(|inflight| {
                now.saturating_duration_since(inflight.sent_at) >= PREVIEW_EXPORT_TIMEOUT
            });
            if expired {
                if let Some(inflight) = self.export_inflight.take() {
                    let error = format!(
                        "нет подтверждения экспорта слайда {} за {} с",
                        inflight.key.slide,
                        PREVIEW_EXPORT_TIMEOUT.as_secs()
                    );
                    crate::jlog!(
                        "[Preview] EXPORT_TIMEOUT generation={} request={} slide={} key={}",
                        inflight.generation,
                        inflight.request_id,
                        inflight.key.slide,
                        inflight.key.cache_stem()
                    );
                    self.last_error = Some(error.clone());
                    if self.is_wanted(&inflight.key) {
                        self.fail(&inflight.key, &error);
                    } else {
                        self.states.remove(&inflight.key);
                    }
                }
            }
        }
        if self.export_inflight.is_some() {
            return actions;
        }

        let Some((key, meta)) = (if self.cache_only {
            self.next_queued_cached()
        } else {
            self.next_queued()
        }) else {
            self.evict_cache_bounded();
            return actions;
        };
        let image_without_com = self.material.as_ref().is_some_and(|material| {
            crate::material::MaterialKind::from_name(&material.name)
                == Some(crate::material::MaterialKind::Image)
        });
        if self.defer_optional_exports
            && !image_without_com
            && !key.is_raster()
            && self.cache.lookup(&key).is_none()
        {
            if !self.defer_logged {
                self.defer_logged = true;
                crate::jlog!(
                    "[Preview] PREVIEW_DEFERRED_FOR_NAVIGATION key={} slide={} priority={:?}",
                    key.cache_stem(),
                    key.slide,
                    meta.priority
                );
            }
            self.evict_cache_bounded();
            return actions;
        }
        if let Some(path) = self.cache.lookup(&key) {
            if (!key.is_raster() && self.decode_inflight.is_some())
                || (key.is_raster() && self.raster_verify_inflight.is_some())
            {
                return actions;
            }
            self.cache_hits = self.cache_hits.saturating_add(1);
            self.last_cache_hit = Some(key.clone());
            crate::jlog!(
                "[Preview] cache hit slide={} {}x{} {}",
                key.slide,
                key.size.width,
                key.size.height,
                key.format.extension()
            );
            let request_id = self.next_request_id();
            let generation = self.generation;
            self.states.insert(key.clone(), PreviewState::Generating);
            let inflight = InflightDecode {
                generation,
                request_id,
                key: key.clone(),
            };
            if key.is_raster() {
                self.raster_verify_inflight = Some(inflight);
                actions.push(PreviewAction::VerifyRaster {
                    generation,
                    request_id,
                    key: key.clone(),
                    path,
                    expected_size: fit_size(key.size, self.aspect.unwrap_or(16.0 / 9.0)),
                    total_slides: self.total_slides.unwrap_or(1),
                });
            } else {
                self.decode_inflight = Some(inflight);
                actions.push(PreviewAction::Decode {
                    generation,
                    request_id,
                    key,
                    path,
                });
            }
            return actions;
        }

        // Статическое изображение декодирует существующий PreviewWorker прямо
        // из проверенного снимка/исходника: COM и PDF renderer не участвуют.
        if let Some(path) = self
            .material
            .as_ref()
            .filter(|material| {
                crate::material::MaterialKind::from_name(&material.name)
                    == Some(crate::material::MaterialKind::Image)
            })
            .map(|material| material.path.clone())
        {
            let request_id = self.next_request_id();
            let generation = self.generation;
            self.states.insert(key.clone(), PreviewState::Generating);
            self.decode_inflight = Some(InflightDecode {
                generation,
                request_id,
                key: key.clone(),
            });
            crate::jlog!(
                "[Preview] IMAGE_DECODE_STARTED sha={} slide={} generation={} path={}",
                key.sha256,
                key.slide,
                generation,
                path.display()
            );
            actions.push(PreviewAction::Decode { generation, request_id, key, path });
            return actions;
        }

        let aspect = self.aspect.unwrap_or(16.0 / 9.0);
        let (width, height) = fit_size(key.size, aspect);
        let path = match self.cache.prepare_path(&key) {
            Ok(path) => path,
            Err(error) => {
                self.last_error = Some(error.clone());
                self.fail(&key, &error);
                return actions;
            }
        };
        let request_id = self.next_request_id();
        let generation = self.generation;
        self.cache_misses = self.cache_misses.saturating_add(1);
        crate::jlog!(
            "[Preview] queue export slide={} {}x{} {} misses={}",
            key.slide,
            width,
            height,
            key.format.extension(),
            self.cache_misses
        );
        self.states.insert(key.clone(), PreviewState::Generating);
        self.export_inflight = Some(InflightExport {
            generation,
            request_id,
            key: key.clone(),
            sent_at: now,
        });
        actions.push(PreviewAction::Export {
            generation,
            request_id,
            slide: key.slide,
            width,
            height,
            format: key.format,
            path,
        });
        actions
    }

    fn evict_cache_bounded(&mut self) {
        if !self.cache.is_over_limit() {
            return;
        }
        let mut protected = HashSet::new();
        if let Some(key) = self.current_key() {
            protected.insert(self.cache.path(&key));
        }
        if let Some(key) = self.next_key() {
            protected.insert(self.cache.path(&key));
        }
        self.cache
            .enforce_limits_bounded(&protected, CACHE_EVICT_PER_TICK);
    }

    fn next_request_id(&mut self) -> u64 {
        self.request_seq = self.request_seq.saturating_add(1);
        self.request_seq
    }

    pub fn on_close(&mut self, generation: u64, request_id: u64, result: Result<(), String>) {
        let Some(PreviewDocument::Closing {
            generation: doc_generation,
            request_id: doc_request,
            attempts,
            ..
        }) = self.document.as_ref()
        else {
            return;
        };
        let doc_generation = *doc_generation;
        let doc_request = *doc_request;
        let attempts = *attempts;
        if doc_generation != generation || doc_request != request_id {
            return;
        }
        match result {
            Ok(()) => {
                self.document = None;
                self.close_error = None;
                if self.material.is_none() {
                    self.open = OpenState::Idle;
                } else if generation == self.generation
                    && self.com_available
                    && !matches!(self.open, OpenState::Unavailable(_))
                {
                    self.open = OpenState::Queued;
                }
            }
            Err(error) => {
                let attempts = attempts.saturating_add(1);
                let delay = CLOSE_RETRY_DELAYS
                    .get(attempts.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or(Duration::from_secs(3600));
                self.close_error = Some(error.clone());
                self.last_error = Some(error.clone());
                self.document = Some(PreviewDocument::Unconfirmed {
                    generation,
                    error,
                    attempts,
                    retry_at: Instant::now() + delay,
                });
            }
        }
    }
}

enum WorkerJob {
    Decode {
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
    },
    VerifyRaster {
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
        expected_size: (u32, u32),
        total_slides: u32,
    },
    #[allow(dead_code)] // используется unit-тестами отмены worker
    Hash { request_id: u64, path: PathBuf, cancel: Arc<AtomicBool> },
    Snapshot {
        request_id: u64,
        source: PathBuf,
        snapshot: PathBuf,
        expected: Option<String>,
        cancel: Arc<AtomicBool>,
    },
    AnalyzePptx(crate::pptx_analysis_app::AnalysisRequest),
    Stop,
}

const WORKER_QUEUE: usize = 8;

struct WorkerExitGuard {
    out: Sender<crate::render::Out>,
    normal: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

impl Drop for WorkerExitGuard {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if !self.normal.load(Ordering::SeqCst) {
            let _ = self.out.send(crate::render::Out::PreviewWorkerDown {
                reason: "worker предпросмотра завершился неожиданно".into(),
            });
        }
    }
}

/// Один фоновый поток для чтения/декодирования картинок и SHA-256. Канал
/// ограничен; отмена отдельного хеширования не завершает поток, а лишь
/// пропускает задачу. Новое хеширование вытесняет устаревшие запросы.
pub struct PreviewWorker {
    tx: Option<mpsc::SyncSender<WorkerJob>>,
    join: Option<std::thread::JoinHandle<()>>,
    cancel: Arc<AtomicBool>,
    latest_hash: Arc<std::sync::Mutex<Option<u64>>>,
    alive: Arc<AtomicBool>,
    out: Sender<crate::render::Out>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl PreviewWorker {
    pub fn new(
        out: Sender<crate::render::Out>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            tx: None,
            join: None,
            cancel: Arc::new(AtomicBool::new(false)),
            latest_hash: Arc::new(std::sync::Mutex::new(None)),
            alive: Arc::new(AtomicBool::new(false)),
            out,
            wake: Arc::new(wake),
        }
    }

    fn ensure(&mut self) {
        if self.tx.is_some() {
            let finished = self.join.as_ref().is_some_and(|join| join.is_finished());
            if !finished {
                return;
            }
            // Поток завершился неожиданно: подтверждаем join и запускаем новый
            // worker, иначе запросы навсегда оставались бы без результата.
            self.tx = None;
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
            self.alive.store(false, Ordering::SeqCst);
        }
        if self.join.is_some() {
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
        self.cancel.store(false, Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel(WORKER_QUEUE);
        let out = self.out.clone();
        let wake = self.wake.clone();
        let cancel = self.cancel.clone();
        let latest_hash = self.latest_hash.clone();
        let alive = self.alive.clone();
        self.alive.store(true, Ordering::SeqCst);
        let join = std::thread::Builder::new()
            .name("preview-worker".into())
            .spawn(move || {
                let normal = Arc::new(AtomicBool::new(false));
                let _guard = WorkerExitGuard {
                    out: out.clone(),
                    normal: normal.clone(),
                    alive,
                };
                loop {
                    if cancel.load(Ordering::SeqCst) {
                        normal.store(true, Ordering::SeqCst);
                        break;
                    }
                    let job = match rx.recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    };
                    match job {
                        WorkerJob::Stop => {
                            normal.store(true, Ordering::SeqCst);
                            break;
                        }
                        WorkerJob::Decode { generation, request_id, key, path } => {
                            if cancel.load(Ordering::SeqCst) {
                                normal.store(true, Ordering::SeqCst);
                                break;
                            }
                            let image = decode_preview_image(&path, key.size);
                            let _ = out.send(crate::render::Out::PreviewDecoded {
                                generation,
                                request_id,
                                key,
                                result: image,
                            });
                            wake();
                        }
                        WorkerJob::VerifyRaster {
                            generation,
                            request_id,
                            key,
                            path,
                            expected_size,
                            total_slides,
                        } => {
                            if cancel.load(Ordering::SeqCst) {
                                normal.store(true, Ordering::SeqCst);
                                break;
                            }
                            let result = verify_raster_image(
                                &key,
                                &path,
                                expected_size,
                                total_slides,
                                &cancel,
                            );
                            let _ = out.send(crate::render::Out::PreviewRasterVerified {
                                generation,
                                request_id,
                                key,
                                result,
                            });
                            wake();
                        }
                        WorkerJob::Hash {
                            request_id,
                            path,
                            cancel: job_cancel,
                        } => {
                            if cancel.load(Ordering::SeqCst) {
                                normal.store(true, Ordering::SeqCst);
                                break;
                            }
                            let stale = latest_hash
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .is_some_and(|latest| latest != request_id);
                            if stale || job_cancel.load(Ordering::SeqCst) {
                                // Отмена одной задачи: worker продолжает жить.
                                let _ = out.send(crate::render::Out::PreviewHash {
                                    request_id,
                                    path,
                                    result: Err("хеширование отменено".into()),
                                });
                                wake();
                                continue;
                            }
                            let result =
                                crate::fleet::transfer::sha256_file_cancellable(&path, &job_cancel);
                            let _ = out.send(crate::render::Out::PreviewHash {
                                request_id,
                                path,
                                result,
                            });
                            wake();
                        }
                        WorkerJob::Snapshot {
                            request_id,
                            source,
                            snapshot,
                            expected,
                            cancel: job_cancel,
                        } => {
                            if cancel.load(Ordering::SeqCst) {
                                normal.store(true, Ordering::SeqCst);
                                break;
                            }
                            let stale = latest_hash
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .is_some_and(|latest| latest != request_id);
                            if stale || job_cancel.load(Ordering::SeqCst) {
                                let _ = out.send(crate::render::Out::PreviewSnapshot {
                                    request_id,
                                    source,
                                    snapshot,
                                    result: Err("проверка исходника отменена".into()),
                                });
                                wake();
                                continue;
                            }
                            let result = prepare_snapshot(
                                &source,
                                &snapshot,
                                expected.as_deref(),
                                &job_cancel,
                            );
                            let _ = out.send(crate::render::Out::PreviewSnapshot {
                                request_id,
                                source,
                                snapshot,
                                result,
                            });
                            wake();
                        }
                        WorkerJob::AnalyzePptx(request) => {
                            if cancel.load(Ordering::SeqCst) {
                                normal.store(true, Ordering::SeqCst);
                                break;
                            }
                            let (sha256, result) = std::panic::catch_unwind(
                                std::panic::AssertUnwindSafe(|| {
                                    crate::pptx_analysis_app::analyze_request(&request, &cancel)
                                }),
                            )
                            .unwrap_or_else(|_| {
                                (
                                    request.expected_sha256.clone().unwrap_or_default(),
                                    Err("внутренняя ошибка анализа PPTX".into()),
                                )
                            });
                            let _ = out.send(crate::render::Out::PptxAnalyzed {
                                request,
                                sha256,
                                result,
                            });
                            wake();
                        }
                    }
                }
            });
        match join {
            Ok(join) => {
                self.tx = Some(tx);
                self.join = Some(join);
            }
            Err(error) => {
                self.alive.store(false, Ordering::SeqCst);
                let _ = self.out.send(crate::render::Out::PreviewWorkerDown {
                    reason: format!("не удалось запустить worker предпросмотра: {error}"),
                });
                (self.wake)();
            }
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn decode(
        &mut self,
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
    ) -> bool {
        self.ensure();
        self.tx.as_ref().is_some_and(|tx| {
            tx.try_send(WorkerJob::Decode {
                generation,
                request_id,
                key,
                path,
            })
            .is_ok()
        })
    }

    pub fn verify_raster(
        &mut self,
        generation: u64,
        request_id: u64,
        key: PreviewKey,
        path: PathBuf,
        expected_size: (u32, u32),
        total_slides: u32,
    ) -> bool {
        self.ensure();
        self.tx.as_ref().is_some_and(|tx| {
            tx.try_send(WorkerJob::VerifyRaster {
                generation,
                request_id,
                key,
                path,
                expected_size,
                total_slides,
            })
            .is_ok()
        })
    }

    #[allow(dead_code)] // используется unit-тестами отмены worker
    pub fn hash(&mut self, request_id: u64, path: PathBuf, cancel: Arc<AtomicBool>) -> bool {
        self.ensure();
        *self
            .latest_hash
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(request_id);
        self.tx.as_ref().is_some_and(|tx| {
            tx.try_send(WorkerJob::Hash { request_id, path, cancel }).is_ok()
        })
    }

    /// Создать проверенный неизменяемый снимок рядом с исходником. Снимок
    /// сохраняет относительные ссылки PowerPoint (та же папка) и не меняет оригинал.
    pub fn snapshot(
        &mut self,
        request_id: u64,
        source: PathBuf,
        snapshot: PathBuf,
        expected: Option<String>,
        cancel: Arc<AtomicBool>,
    ) -> bool {
        self.ensure();
        *self
            .latest_hash
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(request_id);
        self.tx.as_ref().is_some_and(|tx| {
            tx.try_send(WorkerJob::Snapshot {
                request_id,
                source,
                snapshot,
                expected,
                cancel,
            })
            .is_ok()
        })
    }

    pub fn analyze_pptx(&mut self, request: crate::pptx_analysis_app::AnalysisRequest) -> bool {
        self.ensure();
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(WorkerJob::AnalyzePptx(request)).is_ok())
    }

    /// Завершить worker и подтвердить фактический выход. Используется
    /// `ShutdownBarrier`: GUI не ждёт поток синхронно.
    pub fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.cancel.store(true, Ordering::SeqCst);
        *self
            .latest_hash
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(WorkerJob::Stop);
        }
        let join = self.join.take()?;
        let (done_tx, done) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("preview-stop".into())
            .spawn(move || {
                let _ = join.join();
                let _ = done_tx.send(());
            });
        Some(done)
    }

    /// Синхронное завершение для тестов и `on_exit`.
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        *self
            .latest_hash
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(WorkerJob::Stop);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn source_fingerprint(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.len(), meta.modified().ok()?))
}

fn prepare_snapshot(
    source: &Path,
    snapshot: &Path,
    expected: Option<&str>,
    cancel: &AtomicBool,
) -> Result<PreparedSnapshot, String> {
    let meta = std::fs::symlink_metadata(source)
        .map_err(|e| format!("исходник предпросмотра недоступен: {e}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("исходник предпросмотра не является обычным файлом".into());
    }
    // Никогда не перезаписываем существующий путь: имя снимка уникально, но
    // чужой файл или symlink/reparse point с тем же именем не наш ресурс.
    if std::fs::symlink_metadata(snapshot).is_ok() {
        return Err("снимок предпросмотра уже существует; чужой файл не перезаписывается".into());
    }

    let before = source_fingerprint(source)
        .ok_or_else(|| "не удалось прочитать отпечаток исходника".to_string())?;
    let part = snapshot_part_path(snapshot);
    let mut src = std::fs::File::open(source)
        .map_err(|e| format!("не удалось открыть исходник предпросмотра: {e}"))?;
    // create_new: если имя занято (в том числе symlink), ничего не трогаем.
    let mut dst = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
    {
        Ok(file) => file,
        Err(error) => {
            return Err(format!("не удалось создать временный снимок: {error}"));
        }
    };
    let copied = std::io::copy(&mut src, &mut dst);
    drop(dst);
    if let Err(error) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(format!("не удалось скопировать исходник: {error}"));
    }
    if cancel.load(Ordering::SeqCst) {
        let _ = std::fs::remove_file(&part);
        return Err("создание снимка отменено".into());
    }
    // Снимок достоверен только для того состояния файла, которое было до и
    // после копирования. Иначе PowerPoint может показать несохранённые или
    // частично записанные данные под чужим SHA-256.
    let after = source_fingerprint(source);
    if after != Some(before) {
        let _ = std::fs::remove_file(&part);
        return Err("исходник изменился во время создания снимка".into());
    }
    let sha = match crate::fleet::transfer::sha256_file_cancellable(&part, cancel) {
        Ok(sha) => sha,
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            return Err(error);
        }
    };
    if let Some(expected) = expected {
        if !sha.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&part);
            return Err("SHA-256 исходника изменился при создании снимка".into());
        }
    }
    publish_snapshot(&part, snapshot)?;
    // Опубликованный путь обязан остаться обычным файлом: symlink/reparse
    // point не считается достоверным снимком.
    let published = std::fs::symlink_metadata(snapshot)
        .map_err(|e| format!("снимок предпросмотра недоступен после публикации: {e}"))?;
    if !published.is_file() || published.file_type().is_symlink() {
        let _ = std::fs::remove_file(snapshot);
        return Err("опубликованный снимок не является обычным файлом".into());
    }
    Ok(PreparedSnapshot {
        sha256: sha,
        source_fingerprint: after,
        snapshot_fingerprint: source_fingerprint(snapshot),
        created: true,
    })
}

fn snapshot_part_path(snapshot: &Path) -> PathBuf {
    let mut part = snapshot.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

/// Публикация без перезаписи. `hard_link` на Windows атомарно отказывает,
/// если имя уже занято; `rename` — запасной путь для файловых систем без
/// жёстких ссылок, но только после повторной проверки отсутствия цели.
fn publish_snapshot(part: &Path, snapshot: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(snapshot).is_ok() {
        let _ = std::fs::remove_file(part);
        return Err("снимок предпросмотра уже существует; чужой файл не перезаписывается".into());
    }
    // Только атомарная публикация без перезаписи. rename после проверки
    // существования цели небезопасен: конкурентный файл может появиться между
    // проверкой и переименованием.
    match std::fs::hard_link(part, snapshot) {
        Ok(()) => {
            let _ = std::fs::remove_file(part);
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::remove_file(part);
            Err(format!(
                "безопасная публикация снимка без перезаписи невозможна: {error}"
            ))
        }
    }
}

/// Удалять можно только обычный файл, а не symlink/reparse point.
pub(crate) fn snapshot_is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
}

fn decode_preview_image(path: &Path, bounds: PreviewSize) -> Result<ColorImage, String> {
    let (width, height) =
        image::image_dimensions(path).map_err(|e| format!("не удалось прочитать изображение: {e}"))?;
    if !preview_dimensions_allowed(width, height) {
        return Err(format!(
            "недопустимый размер изображения {width}x{height} ({} пикселей)",
            u64::from(width) * u64::from(height)
        ));
    }
    let image = image::open(path).map_err(|e| format!("не удалось прочитать изображение: {e}"))?;
    let mut rgba = image.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    // Фактический кадр ограничиваем не только общим лимитом текстуры, но и
    // запрошенной рамкой: миниатюра ленты не должна декодироваться/занимать
    // память как полноразмерное превью. Увеличение не выполняется.
    let max_texels = (MAX_TEXTURE_BYTES / 4) as u64;
    let pixels = u64::from(width) * u64::from(height);
    let fits_bounds = width <= bounds.width.max(1) && height <= bounds.height.max(1);
    if pixels > max_texels || width > 4096 || height > 4096 || !fits_bounds {
        let by_pixels = (max_texels as f64 / pixels as f64).sqrt();
        let by_side = 4096.0 / f64::from(width.max(height));
        let by_width = f64::from(bounds.width.max(1)) / f64::from(width);
        let by_height = f64::from(bounds.height.max(1)) / f64::from(height);
        let scale = by_pixels
            .min(by_side)
            .min(by_width)
            .min(by_height)
            .min(1.0);
        let new_width = ((f64::from(width) * scale).round() as u32).max(1);
        let new_height = ((f64::from(height) * scale).round() as u32).max(1);
        rgba = image::imageops::resize(
            &rgba,
            new_width,
            new_height,
            image::imageops::FilterType::Triangle,
        );
        crate::jlog!(
            "[Preview] IMAGE_DOWNSCALED {}x{} -> {}x{}",
            width,
            height,
            new_width,
            new_height
        );
    }
    let (width, height) = (rgba.width(), rgba.height());
    crate::jlog!(
        "[Preview] IMAGE_DECODE_COMPLETED {}x{} bytes={}",
        width,
        height,
        rgba.as_raw().len()
    );
    Ok(ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

pub(crate) fn verify_raster_image(
    key: &PreviewKey,
    path: &Path,
    expected_size: (u32, u32),
    total_slides: u32,
    cancel: &AtomicBool,
) -> Result<RasterImageMetadata, String> {
    let before = source_fingerprint(path)
        .ok_or_else(|| "полноразмерное изображение недоступно".to_string())?;
    if !snapshot_is_regular_file(path) {
        return Err("полноразмерное изображение не является обычным файлом".into());
    }
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("не удалось открыть экспортированное изображение: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("не удалось определить формат изображения: {e}"))?;
    let expected_format = match key.format {
        PreviewImageFormat::Jpeg => image::ImageFormat::Jpeg,
        PreviewImageFormat::Png => image::ImageFormat::Png,
    };
    if reader.format() != Some(expected_format) {
        return Err(format!(
            "формат изображения не совпадает с профилем {}",
            key.format.extension()
        ));
    }
    let decoded = reader
        .decode()
        .map_err(|e| format!("не удалось полностью прочитать изображение: {e}"))?;
    let (width, height) = (decoded.width(), decoded.height());
    if !preview_dimensions_allowed(width, height) {
        return Err(format!("недопустимый размер изображения {width}x{height}"));
    }
    if (width, height) != expected_size {
        return Err(format!(
            "размер изображения {width}x{height} не совпадает с ожидаемым {}x{}",
            expected_size.0, expected_size.1
        ));
    }
    let image_sha256 = crate::fleet::transfer::sha256_file_cancellable(path, cancel)?;
    if source_fingerprint(path) != Some(before) {
        return Err("изображение изменилось во время проверки".into());
    }
    Ok(RasterImageMetadata {
        sha256: key.sha256.clone(),
        slide: key.slide,
        total_slides: total_slides.max(1),
        width,
        height,
        path: path.to_path_buf(),
        image_sha256,
        file_size: before.0,
        modified: before.1,
    })
}

pub(crate) fn preview_dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_DECODE_SIDE
        && height <= MAX_DECODE_SIDE
        && u64::from(width) * u64::from(height) <= MAX_DECODE_PIXELS
}

#[cfg(test)]
mod tests;

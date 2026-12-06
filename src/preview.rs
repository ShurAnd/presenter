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
#[allow(dead_code)]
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
    #[allow(dead_code)]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

#[allow(dead_code)]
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
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RasterProfile {
    pub id: &'static str,
    pub bounds: PreviewSize,
    pub format: PreviewImageFormat,
    pub version: u32,
}

#[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    /// Дисковое изображение готово, но текстура могла быть вытеснена.
    #[allow(dead_code)]
    pub fn image_cached(&mut self, key: &PreviewKey) -> bool {
        self.cache.contains(key)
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

    #[allow(dead_code)]
    pub fn raster_key(&self, slide: u32, profile: RasterProfile) -> Option<PreviewKey> {
        let material = self.material.as_ref()?;
        Some(PreviewKey::for_raster(&material.sha256, slide, profile))
    }

    /// Запросить один полноразмерный PNG без экспорта остальной презентации.
    #[allow(dead_code)]
    pub fn request_raster_slide(&mut self, slide: u32) -> Option<PreviewKey> {
        self.request_raster_slide_with_profile(slide, RASTER_1920X1080_PNG)
    }

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    pub fn raster_state(&self, slide: u32, profile: RasterProfile) -> PreviewState {
        self.raster_key(slide, profile)
            .map(|key| self.state(&key))
            .unwrap_or(PreviewState::NotRequested)
    }

    /// Метаданные доступны только после полной проверки готового файла.
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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

    /// Запросить только один видимый слайд (удобно для точечной диагностики).
    #[allow(dead_code)]
    pub fn request_thumbnail(&mut self, slide: u32) {
        self.set_thumbnail_range(slide, slide);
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
mod tests {
    use super::*;
    use eframe::egui::ColorImage;
    use std::sync::atomic::AtomicU64;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_DIR.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "presentator_preview_{tag}_{}_{n}",
            std::process::id()
        ))
    }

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

    #[test]
    fn static_image_preview_uses_decode_without_com_export() {
        let mut engine = test_engine("image-static");
        engine.select_material(&sha('i'), "photo.png", "photo.png");
        let (generation, request_id, key) = match engine.tick().into_iter().next().expect("Decode action") {
            PreviewAction::Decode { generation, request_id, key, .. } => (generation, request_id, key),
            other => panic!("image preview must decode without Open/COM, got {other:?}"),
        };
        assert_eq!(key.slide, 1);
        engine.on_decode(generation, request_id, &Context::default(), &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn optional_export_is_deferred_while_operator_navigation_is_busy() {
        let mut engine = test_engine("defer-nav");
        open(&mut engine, &sha('a'), 10);
        engine.set_defer_optional_exports(true);
        assert!(
            engine.tick().is_empty(),
            "Current/Next экспорт уступает навигации"
        );
        engine.set_defer_optional_exports(false);
        assert!(
            engine
                .tick()
                .iter()
                .any(|action| matches!(action, PreviewAction::Export { .. })),
            "после навигации экспорт возобновляется"
        );
    }

    #[test]
    fn rapid_image_switch_discards_stale_and_publishes_current() {
        let mut engine = test_engine("image-ab");
        let ctx = Context::default();
        engine.select_material(&sha('a'), "a.jpg", "a.jpg");
        let (old_gen, old_req, old_key) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key, .. } => {
                (generation, request_id, key)
            }
            other => panic!("expected A decode, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.jpg", "b.jpg");
        let (new_gen, new_req, new_key) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key, .. } => {
                (generation, request_id, key)
            }
            other => panic!("expected B decode, got {other:?}"),
        };
        engine.on_decode(old_gen, old_req, &ctx, &old_key, Ok(image()));
        assert_ne!(engine.state(&old_key), PreviewState::Ready);
        assert_eq!(engine.state(&new_key), PreviewState::Generating);
        engine.on_decode(new_gen, new_req, &ctx, &new_key, Ok(image()));
        assert_eq!(engine.state(&new_key), PreviewState::Ready);
    }

    #[test]
    fn image_decode_does_not_wait_for_previous_com_document_close() {
        let mut engine = test_engine("image-after-ppt");
        engine.select_material(&sha('p'), "deck.pptx", "deck.pptx");
        let (ppt_gen, open_req) = match engine.tick().into_iter().next().expect("Open action") {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(ppt_gen, open_req, Ok((10, 16.0, 9.0)));
        engine.select_material(&sha('i'), "photo.jpg", "photo.jpg");
        let actions = engine.tick();
        assert!(
            actions.iter().any(|action| matches!(action, PreviewAction::Close { .. })),
            "старый COM-документ закрывается"
        );
        let (generation, request_id, key) = actions
            .into_iter()
            .find_map(|action| match action {
                PreviewAction::Decode { generation, request_id, key, .. } => {
                    Some((generation, request_id, key))
                }
                _ => None,
            })
            .expect("изображение декодируется, не дожидаясь Close старого документа");
        engine.on_decode(generation, request_id, &Context::default(), &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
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
    fn export_size_preserves_slide_aspect() {
        assert_eq!(fit_size(LARGE_SIZE, 16.0 / 9.0), (1920, 1080));
        assert_eq!(fit_size(LARGE_SIZE, 4.0 / 3.0), (1440, 1080));
        assert_eq!(fit_size(THUMB_SIZE, 4.0 / 3.0), (240, 180));
        assert_eq!(fit_size(THUMB_SIZE, 16.0 / 9.0), (320, 180));
        assert_eq!(fit_size(LARGE_SIZE, 1.0), (1080, 1080));
        assert_eq!(fit_size(LARGE_SIZE, 2.0), (1920, 960));
        assert_eq!(fit_size(LARGE_SIZE, 9.0 / 16.0), (608, 1080));
    }

    #[test]
    fn raster_key_separates_profile_format_version_and_source() {
        let base = PreviewKey::for_raster(&sha('a'), 2, RASTER_1920X1080_PNG);
        let other_profile = RasterProfile {
            id: "raster-1280x720",
            bounds: PreviewSize::new(1280, 720),
            ..RASTER_1920X1080_PNG
        };
        assert_ne!(
            base,
            PreviewKey::for_raster(&sha('b'), 2, RASTER_1920X1080_PNG)
        );
        assert_ne!(
            base,
            PreviewKey::for_raster(&sha('a'), 3, RASTER_1920X1080_PNG)
        );
        assert_ne!(base, PreviewKey::for_raster(&sha('a'), 2, other_profile));
        assert_ne!(
            base,
            PreviewKey::for_raster(
                &sha('a'),
                2,
                RasterProfile {
                    version: RASTER_EXPORT_VERSION + 1,
                    ..RASTER_1920X1080_PNG
                },
            )
        );
        assert_ne!(
            base,
            PreviewKey::for_raster(
                &sha('a'),
                2,
                RasterProfile {
                    format: PreviewImageFormat::Jpeg,
                    ..RASTER_1920X1080_PNG
                },
            )
        );
        assert!(base.cache_stem().contains("raster-1920x1080"));
        assert!(base.cache_stem().contains("-png-v1"));
        let operator = PreviewKey::new(&sha('a'), 2, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        assert_ne!(base.cache_stem(), operator.cache_stem());
        assert_eq!(
            operator.cache_stem(),
            format!(
                "{}-s00002-1920x1080-v{PREVIEW_CACHE_VERSION}",
                sha('a')
            )
        );
    }

    #[test]
    fn raster_export_returns_verified_metadata_without_texture() {
        let mut engine = test_engine("raster-metadata");
        open(&mut engine, &sha('a'), 3);
        let key = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        assert_eq!(engine.request_raster_slide(1), Some(key.clone()));
        assert_eq!(engine.requests.len(), 1, "одинаковые запросы объединены");
        export_raster_and_ready(&mut engine);
        let metadata = engine.raster_image(&key).unwrap();
        assert_eq!(metadata.sha256, sha('a'));
        assert_eq!((metadata.slide, metadata.total_slides), (1, 3));
        assert_eq!((metadata.width, metadata.height), (1920, 1080));
        assert_eq!(metadata.path.extension().unwrap(), "png");
        assert_eq!(
            metadata.file_size,
            std::fs::metadata(&metadata.path).unwrap().len()
        );
        assert_eq!(
            metadata.image_sha256,
            crate::fleet::transfer::sha256_file_cancellable(
                &metadata.path,
                &AtomicBool::new(false),
            )
            .unwrap()
        );
        assert_eq!(engine.state(&key), PreviewState::Ready);
        assert_eq!(engine.texture_count(), 0);
        assert!(engine
            .raster_image(&engine.current_key().unwrap())
            .is_none());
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
    fn changed_source_sha_never_reuses_raster_key() {
        let mut engine = test_engine("raster-sha");
        open(&mut engine, &sha('a'), 3);
        let old = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        export_raster_and_ready(&mut engine);
        open(&mut engine, &sha('b'), 3);
        let new = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        assert_ne!(old, new);
        assert_ne!(engine.cache().path(&old), engine.cache().path(&new));
        export_raster_and_ready(&mut engine);
        assert_eq!(engine.raster_image(&new).unwrap().sha256, sha('b'));
        assert!(engine.raster_image(&old).is_none());
    }

    #[test]
    fn stale_or_canceled_raster_results_are_not_published() {
        let mut engine = test_engine("raster-stale");
        open(&mut engine, &sha('a'), 3);
        engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        let (generation, request_id, key, path) = next_export(&mut engine);
        write_png(&path, 1920, 1080);
        engine.select_material(&sha('b'), "deck.pptx", "deck.pptx");
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        assert!(engine.raster_image(&key).is_none());

        let mut engine = test_engine("raster-cancel");
        open(&mut engine, &sha('a'), 3);
        engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        let (generation, request_id, key, path) = next_export(&mut engine);
        write_png(&path, 1920, 1080);
        engine.on_export(generation, request_id, Ok(()));
        engine.cancel_raster_request(&key);
        assert!(
            engine.tick().is_empty(),
            "отменённая проверка не запускается"
        );
        assert_eq!(engine.state(&key), PreviewState::NotRequested);
        assert!(engine.raster_image(&key).is_none());
    }

    #[test]
    fn raster_priorities_follow_current_next_previous_then_others() {
        let mut engine = test_engine("raster-priority");
        open(&mut engine, &sha('a'), 10);
        engine.set_target(5);
        let keys: Vec<PreviewKey> = [4, 5, 6, 10]
            .into_iter()
            .map(|slide| engine.request_raster_slide(slide).unwrap())
            .collect();
        only_raster_requests(&mut engine);
        assert_eq!(engine.requests.len(), 4);
        assert_eq!(
            engine.requests[&keys[0]].priority,
            PreviewPriority::Previous
        );
        assert_eq!(engine.requests[&keys[1]].priority, PreviewPriority::Current);
        assert_eq!(engine.requests[&keys[2]].priority, PreviewPriority::Next);
        assert_eq!(engine.requests[&keys[3]].priority, PreviewPriority::Other);
        for expected in [5, 6, 4, 10] {
            let (key, _) = engine.next_queued().unwrap();
            assert_eq!(key.slide, expected);
            engine.requests.remove(&key);
        }
        engine.set_target(6);
        assert_eq!(engine.requests[&keys[2]].priority, PreviewPriority::Current);
        assert_eq!(
            engine.requests[&keys[1]].priority,
            PreviewPriority::Previous
        );
        assert!(engine.set_raster_priority(&keys[3], PreviewPriority::Next));
        assert_eq!(engine.requests[&keys[3]].priority, PreviewPriority::Next);
        engine.cancel_raster_request(&keys[3]);
        assert!(!engine.raster_requests.contains(&keys[3]));
        assert!(!engine.set_raster_priority(&keys[3], PreviewPriority::Current));
    }

    #[test]
    fn raster_queue_is_bounded_and_backfilled_after_ready() {
        let mut engine = test_engine("raster-queue");
        open(&mut engine, &sha('a'), 100);
        for slide in 1..=100 {
            engine.request_raster_slide(slide).unwrap();
        }
        only_raster_requests(&mut engine);
        assert_eq!(engine.raster_requests.len(), 100);
        assert!(engine.requests.len() <= MAX_QUEUE);
        let before = engine.requests.len();
        let ready = export_raster_and_ready(&mut engine);
        assert_eq!(ready.slide, 1);
        assert!(engine.requests.len() <= MAX_QUEUE);
        assert!(
            engine.requests.len() > before,
            "освободившееся место заполнено следующими запрошенными слайдами"
        );
    }

    #[test]
    fn raster_verifier_rejects_wrong_dimensions_format_and_partial_file() {
        let dir = temp_dir("raster-verify");
        std::fs::create_dir_all(&dir).unwrap();
        let key = PreviewKey::for_raster(&sha('a'), 1, RASTER_1920X1080_PNG);
        let wrong = dir.join("wrong.png");
        write_png(&wrong, 100, 100);
        assert!(
            verify_raster_image(&key, &wrong, (1920, 1080), 1, &AtomicBool::new(false),).is_err()
        );
        let jpeg = dir.join("actual.jpg");
        write_jpeg(&jpeg);
        let disguised = dir.join("disguised.png");
        std::fs::copy(jpeg, &disguised).unwrap();
        let error =
            verify_raster_image(&key, &disguised, (8, 8), 1, &AtomicBool::new(false)).unwrap_err();
        assert!(error.contains("формат"), "{error}");

        let mut cache = PreviewCache::open(&dir).unwrap();
        let path = cache.prepare_path(&key).unwrap();
        let part = PathBuf::from(format!("{}.part.png", path.display()));
        std::fs::write(&part, b"incomplete").unwrap();
        assert!(!cache.contains(&key));
        drop(cache);
        let _cache = PreviewCache::open(&dir).unwrap();
        assert!(!part.exists());
    }

    #[test]
    fn raster_worker_verifies_png_asynchronously_and_stops() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let path = temp_dir("raster-worker").join("slide.png");
        write_png(&path, 1920, 1080);
        let key = PreviewKey::for_raster(&sha('w'), 2, RASTER_1920X1080_PNG);
        assert!(worker.verify_raster(7, 8, key.clone(), path, (1920, 1080), 5));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::render::Out::PreviewRasterVerified {
                    generation: 7,
                    request_id: 8,
                    key: actual,
                    result,
                }) => {
                    assert_eq!(actual, key);
                    let metadata = result.unwrap();
                    assert_eq!((metadata.width, metadata.height), (1920, 1080));
                    assert_eq!(metadata.total_slides, 5);
                    break;
                }
                Ok(crate::render::Out::PreviewWorkerDown { reason }) => {
                    panic!("worker down: {reason}")
                }
                Ok(_) => continue,
                Err(error) => panic!("raster verification timeout: {error}"),
            }
        }
        worker.stop();
        assert!(!worker.is_alive());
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
    fn active_show_rebind_keeps_material_states_and_textures() {
        let mut engine = test_engine("rebind");
        let generation = open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let ctx = Context::default();
        assert!(engine.insert_texture(&ctx, key.clone(), image()));
        engine.states.insert(key.clone(), PreviewState::Ready);
        let material = engine.material().cloned().unwrap();
        assert!(engine.rebind_document_for_active_show());
        assert_eq!(engine.material(), Some(&material), "материал и SHA не меняются");
        assert_ne!(engine.generation, generation, "поколение документа обновлено");
        assert!(engine.document.is_none());
        assert!(engine.textures.contains_key(&key), "GPU-текстура сохраняется");
        assert_eq!(engine.state(&key), PreviewState::Ready, "готовая миниатюра сохраняется");
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn changed_material_sha_creates_a_new_key_and_export() {
        let mut engine = test_engine("sha");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let first = export_and_ready(&mut engine, &ctx);
        open(&mut engine, &sha('b'), 10);
        let (_, _, changed, _) = next_export(&mut engine);
        assert_ne!(first, changed);
        assert_eq!(changed.sha256, sha('b'));
        assert_eq!(engine.stats().cache_misses, 1);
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
    fn partially_written_file_is_not_ready_and_is_cleaned() {
        let dir = temp_dir("part");
        let key = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let path = {
            let cache = PreviewCache::open(&dir).unwrap();
            cache.prepare_path(&key).unwrap()
        };
        let part = PathBuf::from(format!("{}.part.jpg", path.display()));
        std::fs::write(&part, b"incomplete").unwrap();
        let mut cache = PreviewCache::open(&dir).unwrap();
        assert!(!cache.contains(&key), ".part не считается готовым изображением");
        assert!(!part.exists(), "частичный файл удалён при открытии кэша");
    }

    #[test]
    fn current_slide_has_priority_over_next_and_thumbnails() {
        let mut engine = test_engine("priority");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let current = export_and_ready(&mut engine, &ctx);
        assert_eq!(current.slide, 1);
        let (_, _, next, _) = next_export(&mut engine);
        assert_eq!((next.slide, next.size), (2, LARGE_SIZE));
    }

    #[test]
    fn rapid_target_change_ignores_stale_export_and_starts_new_current() {
        let mut engine = test_engine("rapid-target");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, stale, _) = next_export(&mut engine);
        assert_eq!(stale.slide, 1);
        engine.set_target(3);
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&stale), PreviewState::Ready);
        let (_, _, fresh, _) = next_export(&mut engine);
        assert_eq!(fresh.slide, 3);
        assert_eq!(engine.state(&fresh), PreviewState::Generating);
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
    fn stale_generation_results_do_not_change_new_material_state() {
        let mut engine = test_engine("stale");
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        let (old_generation, old_request) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.select_material(&sha('b'), "deck.pptx", "deck.pptx");
        assert!(
            engine.tick().is_empty(),
            "новый материал не открывается, пока Open A не завершён"
        );
        engine.on_open(old_generation, old_request, Ok((20, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), None, "старый Open не задаёт слайды B");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (close_generation, close_request) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        assert_eq!(close_generation, old_generation);
        engine.on_close(close_generation, close_request, Ok(()));
        let (new_generation, new_request) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        assert_ne!(old_generation, new_generation);
        engine.on_open(new_generation, new_request, Ok((5, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), Some(5));
        let key = engine.current_key().unwrap();
        assert_eq!(key.sha256, sha('b'));
    }

    #[test]
    fn queue_is_bounded_and_keeps_current_slide() {
        let mut engine = test_engine("queue");
        open(&mut engine, &sha('a'), 300);
        engine.set_thumbnail_range(1, 300);
        assert_eq!(engine.thumbnail_range, Some((1, 300)), "диапазон заменяется, не накапливается");
        assert!(engine.requests.len() <= MAX_QUEUE, "очередь ограничена");
        let current = engine.current_key().unwrap();
        assert!(engine.requests.contains_key(&current), "текущий слайд не вытесняется");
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
    fn export_error_marks_failed_without_false_ready() {
        let mut engine = test_engine("export-error");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, key, _) = next_export(&mut engine);
        engine.on_export(generation, request_id, Err("PowerPoint занят".into()));
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let next = engine.tick().into_iter().next().expect("next request");
        assert!(
            matches!(next, PreviewAction::Export { .. }),
            "ошибка одного слайда не останавливает очередь"
        );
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
    fn temporary_open_error_keeps_ready_thumbnails_and_textures() {
        let mut engine = test_engine("open-error-retains");
        let generation = open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let ctx = Context::default();
        assert!(engine.insert_texture(&ctx, key.clone(), image()));
        engine.states.insert(key.clone(), PreviewState::Ready);
        engine.requests.insert(
            key.clone(),
            RequestMeta {
                priority: PreviewPriority::Thumbnail,
                seq: 0,
            },
        );
        let request_id = engine.next_request_id();
        engine.document = Some(PreviewDocument::Opening {
            generation,
            request_id,
            sent_at: Instant::now(),
        });
        engine.on_open(
            generation,
            request_id,
            Err("временная занятость COM".into()),
        );
        assert_eq!(
            engine.state(&key),
            PreviewState::Ready,
            "готовая миниатюра не переводится в Unavailable"
        );
        assert!(engine.textures.contains_key(&key), "текстура сохраняется");
    }

    #[test]
    fn unavailable_powerpoint_marks_images_unavailable() {
        let mut engine = test_engine("unavailable");
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(generation, request_id, Err("PowerPoint недоступен".into()));
        let key = engine.current_key().unwrap();
        assert!(matches!(engine.state(&key), PreviewState::Unavailable(_)));
        assert_eq!(engine.unavailable_reason(), Some("PowerPoint недоступен"));
        let close = engine.tick().into_iter().next().expect("Close after failed Open");
        let (close_generation, close_request) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(close_generation, close_request, Ok(()));
        assert!(engine.tick().is_empty(), "без PowerPoint экспорт не начинается");
        // Повторный выбор того же материала — новая явная попытка.
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn thumbnail_only_image_requests_one_thumbnail_not_large_preview() {
        let mut engine = test_engine("image-thumb");
        engine.set_thumbnail_only(true);
        engine.select_material(&sha('i'), "photo.png", "photo.png");
        let actions = engine.tick_at(Instant::now());
        let decode = actions
            .iter()
            .find_map(|action| match action {
                PreviewAction::Decode { key, .. } => Some(key),
                _ => None,
            })
            .expect("изображение декодируется без COM");
        assert_eq!(decode.size, THUMB_SIZE);
        assert!(
            engine
                .requests
                .keys()
                .all(|key| key.size != LARGE_SIZE),
            "полноразмерный кадр Controller не запрашивается"
        );
    }

    #[test]
    fn thumbnail_only_mode_skips_large_current_and_next_exports() {
        let mut engine = test_engine("thumb-only");
        engine.set_thumbnail_only(true);
        let _ = open(&mut engine, &sha('a'), 10);
        let (_, _, key, _) = next_export(&mut engine);
        assert_eq!(key.size, THUMB_SIZE, "во встроенном режиме экспортируется миниатюра");
        assert!(
            engine
                .requests
                .keys()
                .all(|key| key.size == THUMB_SIZE || key.is_raster()),
            "полноразмерные Current/Next не ставятся в очередь"
        );
        engine.set_thumbnail_only(false);
        assert!(
            engine.requests.keys().any(|key| key.size == LARGE_SIZE),
            "после выхода из встроенного режима полноразмерный запрос возвращается"
        );
    }

    #[test]
    fn closing_during_generation_ignores_late_result() {
        let mut engine = test_engine("shutdown");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, key, _) = next_export(&mut engine);
        engine.clear_material();
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let actions = engine.tick();
        assert!(
            actions.iter().any(|action| matches!(action, PreviewAction::Close { .. })),
            "при закрытии принадлежащий предпросмотру документ закрывается"
        );
    }

    #[test]
    fn unconfirmed_close_is_retried_and_never_reopens_on_unknown_state() {
        let mut engine = test_engine("close-retry");
        open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(generation, request_id, Err("COM занят".into()));
        assert!(engine.close_error().is_some());
        engine.retry_close();
        engine.set_com_available(true);
        let action = engine.tick().into_iter().next().expect("Close retry");
        assert!(matches!(action, PreviewAction::Close { .. }), "повторный Close, не Open");
        let (generation, request_id) = match action {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            _ => unreachable!(),
        };
        engine.on_close(generation, request_id, Ok(()));
        assert!(engine.close_error().is_none());
        let action = engine.tick().into_iter().next().expect("Open after close");
        assert!(matches!(action, PreviewAction::Open { .. }));
    }

    #[test]
    fn preview_close_requires_matching_generation_and_request() {
        let mut engine = test_engine("close-generation");
        let generation = open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (close_gen, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert_eq!(close_gen, generation);
        engine.on_close(close_gen + 1, request_id, Ok(()));
        assert!(engine.close_error().is_none(), "чужое поколение не подтверждает закрытие");
        engine.on_close(close_gen, request_id + 1, Ok(()));
        assert!(engine.close_error().is_none(), "чужой request_id не подтверждает закрытие");
        engine.on_close(close_gen, request_id, Ok(()));
        assert!(engine.close_error().is_none());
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
    fn preview_worker_stops_during_queued_hash() {
        let (tx, _rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let path = temp_dir("worker-hash").join("material.bin");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![7u8; 4 * 1024 * 1024]).unwrap();
        assert!(worker.hash(
            1,
            path,
            Arc::new(AtomicBool::new(false))
        ));
        let started = std::time::Instant::now();
        worker.stop();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "worker завершается при закрытии программы"
        );
    }

    fn write_bytes(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn wait_worker_hash(
        rx: &mpsc::Receiver<crate::render::Out>,
        wanted: u64,
        timeout: Duration,
    ) -> Result<String, String> {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::render::Out::PreviewHash { request_id, result, .. }) if request_id == wanted => {
                    return result;
                }
                Ok(crate::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("timeout waiting for hash {wanted}: {error}"),
            }
        }
    }

    #[test]
    fn canceled_hash_a_does_not_kill_worker_and_b_succeeds() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let a = temp_dir("worker-cancel-a").join("a.pptx");
        let b = temp_dir("worker-cancel-b").join("b.pptx");
        write_bytes(&a, b"a");
        write_bytes(&b, b"b");
        let cancel_a = Arc::new(AtomicBool::new(true));
        assert!(worker.hash(1, a, cancel_a));
        assert!(worker.hash(2, b, Arc::new(AtomicBool::new(false))));
        let result = wait_worker_hash(&rx, 2, Duration::from_secs(5));
        assert!(result.is_ok(), "B must succeed after canceled A: {result:?}");
        assert!(worker.is_alive());
        worker.stop();
        assert!(!worker.is_alive());
    }

    #[test]
    fn cancel_during_hash_keeps_worker_available_for_decode() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let big = temp_dir("worker-cancel-big").join("big.bin");
        write_bytes(&big, &vec![7u8; 32 * 1024 * 1024]);
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(worker.hash(10, big, cancel.clone()));
        std::thread::sleep(Duration::from_millis(2));
        cancel.store(true, Ordering::SeqCst);
        let result = wait_worker_hash(&rx, 10, Duration::from_secs(10));
        assert!(result.is_err(), "cancellation must be reported as error");
        assert!(worker.is_alive(), "per-job cancellation must not stop worker");

        let image_path = temp_dir("worker-after-cancel").join("ok.jpg");
        write_jpeg(&image_path);
        let key = PreviewKey::new(&sha('k'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        assert!(worker.decode(3, 4, key.clone(), image_path));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::render::Out::PreviewDecoded { request_id: 4, key: got, result: Ok(_), .. }) => {
                    assert_eq!(got, key);
                    break;
                }
                Ok(crate::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("decode after cancellation timed out: {error}"),
            }
        }
        worker.stop();
    }

    #[test]
    fn rapid_three_hash_requests_merge_to_latest() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let a = temp_dir("worker-abc-a").join("a.bin");
        let b = temp_dir("worker-abc-b").join("b.bin");
        let c = temp_dir("worker-abc-c").join("c.bin");
        write_bytes(&a, &vec![1u8; 1024 * 1024]);
        write_bytes(&b, &vec![2u8; 1024 * 1024]);
        write_bytes(&c, b"c");
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(worker.hash(21, a, cancel.clone()));
        assert!(worker.hash(22, b, cancel.clone()));
        cancel.store(true, Ordering::SeqCst);
        assert!(worker.hash(23, c, Arc::new(AtomicBool::new(false))));
        let result = wait_worker_hash(&rx, 23, Duration::from_secs(5));
        assert!(result.is_ok(), "latest request must succeed: {result:?}");
        worker.stop();
    }


    #[test]
    fn material_change_while_open_a_in_flight_closes_late_document_before_b() {
        let mut engine = test_engine("open-a-then-b");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        assert!(engine.tick().is_empty(), "B waits for Open A result");
        engine.on_open(old_gen, old_req, Ok((20, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), None, "A must not define B");
        let (close_gen, close_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        assert_eq!(close_gen, old_gen);
        engine.on_close(close_gen, close_req, Ok(()));
        let (new_gen, new_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(new_gen, new_req, Ok((5, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), Some(5));
    }

    #[test]
    fn reset_selection_during_open_a_closes_late_document() {
        let mut engine = test_engine("reset-open-a");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A, got {other:?}"),
        };
        engine.clear_material();
        engine.on_open(old_gen, old_req, Ok((10, 10.0, 5.625)));
        let close = engine.tick().into_iter().next().expect("Close late A");
        let (gen, req) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert_eq!(gen, old_gen);
        engine.on_close(gen, req, Ok(()));
        assert!(engine.tick().is_empty(), "nothing to reopen after reset");
        assert!(engine.document.is_none());
    }

    #[test]
    fn a_b_a_during_export_reuses_late_file_without_publishing_it() {
        let mut engine = test_engine("aba-export");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (bg, br) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(bg, br, Ok((10, 10.0, 5.625)));
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let close = engine.tick().into_iter().next().expect("Close B");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close B, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (ag, ar) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A again, got {other:?}"),
        };
        engine.on_open(ag, ar, Ok((10, 10.0, 5.625)));
        write_jpeg(&path);
        engine.on_export(gen, req, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let action = engine.tick().into_iter().next().expect("cache decode for A");
        match action {
            PreviewAction::Decode { key: decoded, .. } => assert_eq!(decoded, key),
            other => panic!("late export must be reused from cache, got {other:?}"),
        }
        assert!(engine.stats().cache_hits >= 1);
    }

    #[test]
    fn close_failed_during_replacement_blocks_new_open_until_retry() {
        let mut engine = test_engine("replacement-close-failed");
        open(&mut engine, &sha('a'), 10);
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close A") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Err("COM занят".into()));
        assert!(engine.close_error().is_some());
        assert!(engine.tick().is_empty(), "no Open B on unconfirmed close");
        engine.retry_close();
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close retry") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close retry, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn shutdown_closes_document_and_does_not_reopen() {
        let mut engine = test_engine("shutdown-doc");
        open(&mut engine, &sha('a'), 10);
        engine.shutdown();
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close on shutdown") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.document.is_none());
        assert!(engine.tick().is_empty());
    }

    #[test]
    fn local_show_priority_closes_and_resumes_preview_after_confirmation() {
        let mut engine = test_engine("local-priority");
        open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close for local show") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert!(engine.tick().is_empty(), "no exports while local show is active");
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.tick().is_empty(), "preview remains paused");
        engine.set_com_available(true);
        let (og, or) = match engine.tick().into_iter().next().expect("Reopen preview") {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(og, or, Ok((10, 10.0, 5.625)));
        assert!(engine.is_ready());
    }

    #[test]
    fn material_change_after_export_before_decode_ignores_old_decode() {
        let mut engine = test_engine("decode-after-export");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        write_jpeg(&path);
        engine.on_export(gen, req, Ok(()));
        let pending = engine.pending_decode.clone().expect("pending decode");
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        assert!(engine.pending_decode.is_none());
        engine.on_decode(
            pending.generation,
            pending.request_id,
            &ctx,
            &pending.key,
            Ok(image()),
        );
        assert_ne!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn old_decode_a_does_not_complete_new_a_after_a_b_a() {
        let mut engine = test_engine("decode-aba");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected Decode A, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (bg, br) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(bg, br, Ok((10, 10.0, 5.625)));
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let close = engine.tick().into_iter().next().expect("Close B");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close B, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (ag, ar) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A again, got {other:?}"),
        };
        engine.on_open(ag, ar, Ok((10, 10.0, 5.625)));
        let (new_gen, new_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected new Decode, got {other:?}"),
        };
        engine.on_decode(old_gen, old_req, &ctx, &key, Ok(image()));
        assert_ne!(engine.state(&key), PreviewState::Ready, "old request ignored");
        engine.on_decode(new_gen, new_req, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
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
    fn visible_thumbnail_range_is_replaced_not_accumulated() {
        let mut engine = test_engine("thumb-range");
        open(&mut engine, &sha('a'), 100);
        engine.set_thumbnail_range(1, 10);
        assert_eq!(engine.thumbnail_range, Some((1, 10)));
        engine.set_thumbnail_range(50, 60);
        assert_eq!(engine.thumbnail_range, Some((50, 60)));
        assert!(
            engine.requests.keys().all(|key| {
                key.size == LARGE_SIZE
                    || key.slide <= 3
                    || (50..=60).contains(&key.slide)
            }),
            "no intermediate thumbnail tasks for invisible slides"
        );
        assert!(engine.requests.len() <= MAX_QUEUE);
        engine.set_target(100);
        engine.set_target(1);
        assert!(engine.current_key().is_some());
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
    fn retry_failed_requeues_export_without_reselecting_material() {
        let mut engine = test_engine("retry-failed");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, _) = next_export(&mut engine);
        engine.on_export(gen, req, Err("PowerPoint занят".into()));
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        engine.retry_failed();
        let action = engine.tick().into_iter().next().expect("retry export");
        match action {
            PreviewAction::Export { .. } => {}
            other => panic!("expected Export retry, got {other:?}"),
        }
    }

    #[test]
    fn losing_com_cancels_inflight_export_and_retries_after_recovery() {
        let mut engine = test_engine("com-lost-export");
        open(&mut engine, &sha('a'), 10);
        let (_gen, _req, key, _path) = next_export(&mut engine);
        engine.set_com_available(false);
        assert!(engine.export_inflight.is_none(), "export_inflight освобождён");
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        engine.set_com_available(true);
        let action = engine
            .tick()
            .into_iter()
            .find(|action| matches!(action, PreviewAction::Export { .. }));
        assert!(action.is_some(), "после восстановления запрос поставлен заново");
    }

    #[test]
    fn lost_export_is_failed_after_timeout_and_does_not_block_forever() {
        let mut engine = test_engine("export-timeout");
        open(&mut engine, &sha('a'), 10);
        let (_gen, _req, key, _path) = next_export(&mut engine);
        engine.set_defer_optional_exports(true);
        let deferred_at = Instant::now();
        assert!(
            engine.tick_at(deferred_at + PREVIEW_EXPORT_TIMEOUT * 2).is_empty(),
            "во время навигации экспорт намеренно отложен"
        );
        assert!(engine.export_inflight.is_some());
        engine.set_defer_optional_exports(false);
        let after_timeout = Instant::now() + PREVIEW_EXPORT_TIMEOUT + Duration::from_secs(1);
        let _ = engine.tick_at(after_timeout);
        assert!(
            engine
                .export_inflight
                .as_ref()
                .is_none_or(|inflight| inflight.key != key),
            "потерянный запрос не остаётся выполняющимся"
        );
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        // Следующий tick не зависает на старом запросе.
        let _ = engine.tick_at(after_timeout + Duration::from_secs(1));
    }

    #[test]
    fn priority_demotes_former_current_to_next() {
        let mut engine = test_engine("priority-demote");
        open(&mut engine, &sha('a'), 10);
        engine.set_target(2);
        let current = engine.current_key().unwrap();
        assert_eq!(engine.requests.get(&current).map(|m| m.priority), Some(PreviewPriority::Current));
        engine.set_target(1);
        let old = engine.key_for(2, LARGE_SIZE).unwrap();
        assert_eq!(engine.requests.get(&old).map(|m| m.priority), Some(PreviewPriority::Next));
    }


    #[test]
    fn decode_dimensions_are_bounded_before_allocation() {
        assert!(preview_dimensions_allowed(1920, 1080));
        assert!(!preview_dimensions_allowed(0, 100));
        assert!(!preview_dimensions_allowed(9000, 10));
        assert!(!preview_dimensions_allowed(9000, 9000));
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
    fn worker_unavailable_fails_inflight_decode() {
        let mut engine = test_engine("worker-down");
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        let _ = (gen, req);
        engine.on_worker_down("worker завершился");
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        assert!(engine.decode_inflight.is_none());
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


    #[test]
    fn unexpected_worker_channel_close_reports_unavailable() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let file = temp_dir("worker-channel-down").join("x.bin");
        write_bytes(&file, b"x");
        assert!(worker.hash(31, file, Arc::new(AtomicBool::new(false))));
        let _ = wait_worker_hash(&rx, 31, Duration::from_secs(5));
        worker.tx.take(); // имитируем неожиданную потерю канала
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::render::Out::PreviewWorkerDown { reason }) => {
                    assert!(!reason.is_empty());
                    break;
                }
                Ok(_) => continue,
                Err(error) => panic!("worker down event missing: {error}"),
            }
        }
        assert!(!worker.is_alive());
        worker.stop();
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
    fn local_show_open_error_can_be_retried_after_show_ends() {
        let mut engine = test_engine("local-open-retry");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.set_com_available(false);
        engine.on_open(gen, req, Err("локальный показ PowerPoint активен".into()));
        let close = engine.tick().into_iter().next().expect("Close after rejected Open");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        engine.set_com_available(true);
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn open_a_in_flight_then_local_show_priority_closes_after_result() {
        let mut engine = test_engine("local-open-inflight");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.set_com_available(false);
        engine.on_open(gen, req, Ok((10, 10.0, 5.625)));
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close after Open") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.tick().is_empty());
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


    #[test]
    fn two_rapid_exports_both_finish_decoding() {
        let mut engine = test_engine("double-decode");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let (gen1, req1, key1, path1) = next_export(&mut engine);
        write_jpeg(&path1);
        engine.on_export(gen1, req1, Ok(()));
        let (dg1, dr1) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key1);
                (generation, request_id)
            }
            other => panic!("expected first Decode, got {other:?}"),
        };
        // Второй экспорт завершается, пока первое изображение ещё декодируется.
        let (gen2, req2, key2, path2) = next_export(&mut engine);
        write_jpeg(&path2);
        engine.on_export(gen2, req2, Ok(()));
        assert!(
            engine.tick().is_empty(),
            "second decode waits for the first result"
        );
        engine.on_decode(dg1, dr1, &ctx, &key1, Ok(image()));
        assert_eq!(engine.state(&key1), PreviewState::Ready);
        let (dg2, dr2) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key2);
                (generation, request_id)
            }
            other => panic!("expected second Decode, got {other:?}"),
        };
        engine.on_decode(dg2, dr2, &ctx, &key2, Ok(image()));
        assert_eq!(engine.state(&key2), PreviewState::Ready);
    }


    fn wait_worker_snapshot(
        rx: &mpsc::Receiver<crate::render::Out>,
        wanted: u64,
        timeout: Duration,
    ) -> Result<PreparedSnapshot, String> {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::render::Out::PreviewSnapshot { request_id, result, .. }) if request_id == wanted => {
                    return result;
                }
                Ok(crate::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("timeout waiting for snapshot {wanted}: {error}"),
            }
        }
    }

    #[test]
    fn snapshot_worker_copies_and_verifies_source() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let source = temp_dir("snapshot-source").join("deck.pptx");
        write_bytes(&source, b"presentation bytes");
        let sha = crate::fleet::transfer::sha256_file_cancellable(&source, &AtomicBool::new(false)).unwrap();
        let snapshot = source.parent().unwrap().join(".copy.pptx");
        assert!(worker.snapshot(
            41,
            source.clone(),
            snapshot.clone(),
            Some(sha.clone()),
            Arc::new(AtomicBool::new(false)),
        ));
        let result = wait_worker_snapshot(&rx, 41, Duration::from_secs(5)).unwrap();
        assert_eq!(result.sha256, sha);
        assert_eq!(result.source_fingerprint, source_fingerprint(&source));
        assert_eq!(std::fs::read(&snapshot).unwrap(), b"presentation bytes");
        worker.stop();
    }

    #[test]
    fn snapshot_does_not_overwrite_existing_foreign_file() {
        let dir = temp_dir("snapshot-foreign");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let snapshot = dir.join(".presentator-preview-ns-1-a-deck.pptx");
        write_bytes(&snapshot, b"user bytes");
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "чужой файл не перезаписывается");
        assert_eq!(std::fs::read(&snapshot).unwrap(), b"user bytes");
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn canceled_snapshot_removes_only_its_part_file() {
        let dir = temp_dir("snapshot-cancel");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let snapshot = dir.join(".presentator-preview-ns-2-a-deck.pptx");
        let cancel = AtomicBool::new(true);
        let result = prepare_snapshot(&source, &snapshot, None, &cancel);
        assert!(result.is_err());
        assert!(!snapshot.exists(), "отменённый снимок не публикуется");
        assert!(!snapshot_part_path(&snapshot).exists(), "временный файл убран");
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn failed_snapshot_does_not_publish_and_keeps_source() {
        let dir = temp_dir("snapshot-missing-parent");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let missing = dir.join("missing-subdir");
        let snapshot = missing.join(".presentator-preview-ns-3-a-deck.pptx");
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "недоступный каталог не считается успехом");
        assert!(!snapshot.exists());
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn publish_snapshot_never_overwrites_existing_destination() {
        let dir = temp_dir("snapshot-publish-race");
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("snapshot.part");
        let dest = dir.join("snapshot.pptx");
        write_bytes(&part, b"ours");
        write_bytes(&dest, b"foreign");
        let error = publish_snapshot(&part, &dest).expect_err("перезапись запрещена");
        assert!(
            error.contains("не перезаписывается") || error.contains("невозможна"),
            "{error}"
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"foreign");
        assert!(!part.exists(), "свой временный файл убран");
    }

    #[test]
    fn foreign_snapshot_and_part_are_never_removed_automatically() {
        let dir = temp_dir("snapshot-foreign-leftovers");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let foreign_snapshot = dir.join(
            ".presentator-preview-0123abcd-999999-deadbeef-1-a-other.pptx",
        );
        let foreign_part = dir.join(
            ".presentator-preview-0123abcd-999999-deadbeef-2-b-other.pptx.part",
        );
        write_bytes(&foreign_snapshot, b"other snapshot");
        write_bytes(&foreign_part, b"other part");
        let old = std::fs::File::options()
            .write(true)
            .open(&foreign_part)
            .unwrap();
        old.set_modified(SystemTime::now() - Duration::from_secs(7200))
            .unwrap();
        drop(old);
        let own = dir.join(".presentator-preview-ns-7-c-deck.pptx");
        prepare_snapshot(&source, &own, None, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            std::fs::read(&foreign_snapshot).unwrap(),
            b"other snapshot",
            "чужой снимок не удаляется автоматически"
        );
        assert_eq!(
            std::fs::read(&foreign_part).unwrap(),
            b"other part",
            "чужой .part не удаляется автоматически, даже старый"
        );
        assert!(own.exists());
    }

    #[cfg(windows)]
    #[test]
    fn snapshot_does_not_follow_or_delete_symlink() {
        use std::os::windows::fs::symlink_file;
        let dir = temp_dir("snapshot-symlink");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let target = dir.join("user-file.pptx");
        write_bytes(&target, b"user bytes");
        let snapshot = dir.join(".presentator-preview-ns-5-a-deck.pptx");
        if symlink_file(&target, &snapshot).is_err() {
            return; // Windows без прав на symlink — сценарий не применим.
        }
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "symlink не считается готовым снимком");
        assert!(snapshot.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"user bytes");
    }

    #[test]
    fn snapshot_worker_rejects_source_changed_during_copy() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let source = temp_dir("snapshot-changed").join("deck.pptx");
        write_bytes(&source, b"old bytes");
        let old_sha = crate::fleet::transfer::sha256_file_cancellable(&source, &AtomicBool::new(false)).unwrap();
        write_bytes(&source, b"new bytes after hash");
        let snapshot = source.parent().unwrap().join(".copy.pptx");
        assert!(worker.snapshot(
            42,
            source,
            snapshot.clone(),
            Some(old_sha),
            Arc::new(AtomicBool::new(false)),
        ));
        let result = wait_worker_snapshot(&rx, 42, Duration::from_secs(5));
        assert!(result.is_err());
        assert!(!snapshot.exists(), "rejected snapshot must not be published");
        worker.stop();
    }

}

//! Движок предпросмотра Controller (этапы 5.2.1 и 6.2).
//!
//! PowerPoint экспортирует существующий COM-мост `ppt::Host` без запуска
//! слайд-шоу; PDF страницы поступают из отдельного renderer без COM.
//! Здесь живёт независимая от показа очередь, ограниченный кэш и состояния
//! изображений. Состояние группового показа не дублируется: целевую позицию
//! задаёт `ShowCoordinator`, движок лишь готовит картинки для него.

use presentator_core::{hex, sha256_file_cancellable};
use presentator_engine_api::ImageBuffer;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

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
pub const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_CACHE_FILES: usize = 5000;
/// Сколько файлов максимум удаляем за один тик GUI, чтобы не блокировать кадр.
pub const CACHE_EVICT_PER_TICK: usize = 4;
/// Ограничение декодирования: до 64 Мпикс и стороны 8192.
pub const MAX_DECODE_PIXELS: u64 = 64 * 1024 * 1024;
pub const MAX_DECODE_SIDE: u32 = 8192;
pub const CACHE_VERSION_DIR: &str = "v2";
const PART_SUFFIX: &str = ".part.jpg";
/// Собственный префикс снимков исходника. Полное имя обязательно содержит
/// уникальное пространство имён процесса/профиля и номер запроса, поэтому
/// два экземпляра Presentator и разные профили не пересекаются.
pub const SNAPSHOT_PREFIX: &str = ".presentator-preview-";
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

/// Детерминированный путь cache-файла без открытия/сканирования кэша.
/// Используется trusted resource adapter для выдачи уже подготовленного
/// preview/thumbnail по проверенной identity.
pub fn cache_path_for(root: &std::path::Path, key: &PreviewKey) -> PathBuf {
    let bucket = &key.sha256[..2.min(key.sha256.len())];
    root.join(CACHE_VERSION_DIR).join(bucket).join(format!(
        "{}.{}",
        key.cache_stem(),
        key.format.extension()
    ))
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
pub fn normalize_sha(value: &str) -> String {
    let lower = value.trim().to_ascii_lowercase();
    if lower.len() == 64 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        lower
    } else {
        let digest = Sha256::digest(value.as_bytes());
        hex(&digest)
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
    pub fn rank(self) -> u8 {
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
        cache_path_for(&self.root, key)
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
pub fn source_fingerprint(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.len(), meta.modified().ok()?))
}

pub fn prepare_snapshot(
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
    let sha = match sha256_file_cancellable(&part, cancel) {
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

pub fn snapshot_part_path(snapshot: &Path) -> PathBuf {
    let mut part = snapshot.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

/// Публикация без перезаписи. `hard_link` на Windows атомарно отказывает,
/// если имя уже занято; `rename` — запасной путь для файловых систем без
/// жёстких ссылок, но только после повторной проверки отсутствия цели.
pub fn publish_snapshot(part: &Path, snapshot: &Path) -> Result<(), String> {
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
pub fn snapshot_is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
}

pub fn decode_preview_image(path: &Path, bounds: PreviewSize) -> Result<ImageBuffer, String> {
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
        presentator_diagnostics::jlog!(
            "[Preview] IMAGE_DOWNSCALED {}x{} -> {}x{}",
            width,
            height,
            new_width,
            new_height
        );
    }
    let (width, height) = (rgba.width(), rgba.height());
    presentator_diagnostics::jlog!(
        "[Preview] IMAGE_DECODE_COMPLETED {}x{} bytes={}",
        width,
        height,
        rgba.as_raw().len()
    );
    ImageBuffer::rgba_straight(width, height, rgba.into_raw()).map_err(|error| error.to_string())
}

pub fn verify_raster_image(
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
    let image_sha256 = sha256_file_cancellable(path, cancel)?;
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

pub fn preview_dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_DECODE_SIDE
        && height <= MAX_DECODE_SIDE
        && u64::from(width) * u64::from(height) <= MAX_DECODE_PIXELS
}

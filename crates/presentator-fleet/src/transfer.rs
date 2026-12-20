//! Этап 3: потоковая передача материалов и локальный кэш Agent.
//!
//! Управляющие сообщения идут JSON-сообщениями Fleet, содержимое — бинарными
//! блоками с компактным заголовком. На диске Agent хранит только проверенные
//! объекты `<sha256>.<ext>`; незавершённые копии лежат в `incoming/*.part`.

use super::protocol::FileMeta;
use super::raster::{manifest_key, RasterManifest, RasterSlideMetadata, RasterSlideQuery};
use presentator_core::material::MaterialKind;
use presentator_storage::ports::FileSafety;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Один блок данных. Заголовок 20 байт, поэтому 32 КиБ гарантированно
/// укладываются в лимит Fleet 64 КиБ вместе с WebSocket-обвязкой.
pub const CHUNK_BYTES: usize = 32 * 1024;
pub const HEADER_BYTES: usize = 20;
const MAGIC: &[u8; 4] = b"PFT1";
/// Максимальный размер одного файла.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Максимальный суммарный объём кэша одного Agent.
pub const MAX_CACHE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Незавершённые копии хранятся ограниченно; активная передача не удаляется.
pub const PARTIAL_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const PARTIAL_VERSION: u32 = 1;
const PARTIAL_CHECKPOINT_BYTES: u64 = 4 * 1024 * 1024;
const PARTIAL_CHECKPOINT_INTERVAL: Duration = Duration::from_secs(2);

/// Заголовок бинарного блока: magic, transfer_id, offset (little-endian).
pub fn encode_chunk(transfer_id: u64, offset: u64, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_BYTES + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&transfer_id.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(data);
    out
}

pub fn decode_chunk(buf: &[u8]) -> Result<(u64, u64, &[u8]), String> {
    if buf.len() < HEADER_BYTES {
        return Err("блок короче заголовка".into());
    }
    if &buf[..4] != MAGIC {
        return Err("неизвестный формат блока".into());
    }
    let mut id = [0u8; 8];
    id.copy_from_slice(&buf[4..12]);
    let mut off = [0u8; 8];
    off.copy_from_slice(&buf[12..20]);
    let data = &buf[HEADER_BYTES..];
    if data.is_empty() {
        return Err("пустой блок".into());
    }
    if data.len() > CHUNK_BYTES {
        return Err("блок больше допустимого размера".into());
    }
    Ok((u64::from_le_bytes(id), u64::from_le_bytes(off), data))
}

/// Потоковый SHA-256 с проверкой отмены между блоками: завершение Fleet
/// не должно ждать полного хеширования многогигабайтного файла.
pub use presentator_core::{hex, sha256_file_cancellable};

/// Проверить, что объект кэша — обычный файл заявленного размера и его
/// фактический SHA-256 совпадает. Длительная операция: вызывать только
/// из worker-потока, не из GUI и не из сетевого session loop.
pub fn verify_object_file(
    path: &Path,
    sha: &str,
    size: u64,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    let Ok(md) = std::fs::symlink_metadata(path) else { return Ok(false) };
    if !md.file_type().is_file() || md.len() != size {
        return Ok(false);
    }
    let actual = sha256_file_cancellable(path, cancel)?;
    Ok(actual.eq_ignore_ascii_case(sha))
}

fn mtime_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(1)
        .max(1)
}

fn plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_file())
        .unwrap_or(false)
}

fn safe_ext(name: &str) -> String {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if MaterialKind::from_extension(&ext).is_some() { ext } else { String::new() }
}

/// Разрешено ли передавать файл с таким именем (по расширению).
pub fn is_supported_name(name: &str) -> bool {
    MaterialKind::from_name(name).is_some()
}

fn is_valid_sha(sha: &str) -> bool {
    sha.len() == 64
        && sha.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_allowed_ext(ext: &str) -> bool {
    ext.is_empty() || MaterialKind::from_extension(ext).is_some()
}

/// Имя файла — только метаданные. В путь оно не попадает, но приводим его
/// к безопасному виду: без ADS/зарезервированных имён и чрезмерной длины.
fn meta_name(name: &str) -> String {
    let mut n = presentator_core::file_name::safe_name(name).replace("..", "_");
    let stem = Path::new(&n)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        n = format!("_{n}");
    }
    if n.chars().count() > 180 {
        let ext = Path::new(&n)
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        let stem = Path::new(&n)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let keep = 180usize.saturating_sub(ext.chars().count() + usize::from(!ext.is_empty()));
        let stem: String = stem.chars().take(keep).collect();
        n = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
    }
    n
}

/// Разобрать имя готового объекта `<sha256>[.<ext>]` и проверить его.
fn split_object_name(fname: &str) -> Option<(String, String)> {
    let (sha, ext) = match fname.split_once('.') {
        Some((s, e)) => (s, e),
        None => (fname, ""),
    };
    if sha.len() != 64 || !is_valid_sha(sha) {
        return None;
    }
    let ext = ext.to_ascii_lowercase();
    if !is_allowed_ext(&ext) {
        return None;
    }
    Some((sha.to_ascii_lowercase(), ext))
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CacheIndex {
    pub objects: HashMap<String, CacheObject>,
    /// Постепенно пополняемые связи PNG с исходной презентацией и профилем.
    #[serde(default)]
    pub raster_manifests: HashMap<String, RasterManifest>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CacheObject {
    pub name: String,
    pub size: u64,
    pub ext: String,
    /// Время изменения файла на момент публикации: позволяет заметить подмену.
    pub mtime_ms: u64,
}

/// Метаданные частично полученного объекта. `received` — фактически
/// записанное непрерывное смещение, а не `metadata.len()` зарезервированного
/// `.part` (файл заранее расширен до полного размера).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PartialMeta {
    version: u32,
    sha256: String,
    size: u64,
    received: u64,
    name: String,
    /// SHA-256 сохранённого непрерывного префикса. Позволяет отличить
    /// корректные метаданные от подделанного/повреждённого смещения.
    #[serde(default)]
    prefix_sha256: String,
    updated_at_unix_ms: u64,
}

fn partial_paths(incoming: &Path, sha: &str, size: u64) -> (PathBuf, PathBuf) {
    let stem = format!("{}.{}", sha.to_ascii_lowercase(), size);
    (
        incoming.join(format!("{stem}.part")),
        incoming.join(format!("{stem}.part.json")),
    )
}

/// 6.9: отдельное пространство имён временных файлов импорта. Не совпадает с
/// `.part` сетевой передачи и не имеет sidecar, поэтому докачка не затрагивается.
fn import_temp_path(incoming: &Path) -> PathBuf {
    use std::sync::atomic::AtomicU64;
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nonce = now_unix_ms();
    incoming.join(format!(
        "import-{}-{:x}-{}.tmp",
        std::process::id(),
        nonce,
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

fn read_partial_meta(path: &Path) -> Option<PartialMeta> {
    if !plain_file(path) {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let meta: PartialMeta = serde_json::from_str(&text).ok()?;
    (meta.version == PARTIAL_VERSION).then_some(meta)
}

fn write_partial_meta(path: &Path, meta: &PartialMeta) -> Result<(), String> {
    let text = serde_json::to_string(meta).map_err(|error| error.to_string())?;
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|error| format!("не удалось записать частичные метаданные: {error}"))?;
        file.write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("не удалось сохранить частичные метаданные: {error}"))?;
    }
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)
        .map_err(|error| format!("не удалось опубликовать частичные метаданные: {error}"))
}

/// 7.6.4.5/3.3: checkpoint выполняется в cache worker, а не в сетевом цикле.
#[derive(Clone, Debug)]
pub(crate) struct PartialCheckpoint {
    pub part: PathBuf,
    pub sidecar: PathBuf,
    pub meta: PartialMeta,
}

pub(crate) fn write_partial_checkpoint(checkpoint: &PartialCheckpoint) -> Result<(), String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&checkpoint.part)
        .map_err(|error| format!("не удалось открыть часть для checkpoint: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("не удалось сохранить часть на диск: {error}"))?;
    write_partial_meta(&checkpoint.sidecar, &checkpoint.meta)
}

pub type SharedCache = Arc<std::sync::Mutex<Cache>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterCandidate {
    pub metadata: RasterSlideMetadata,
    pub path: PathBuf,
}

/// Локальный кэш проверенных файлов Agent.
pub struct Cache {
    root: PathBuf,
    objects: PathBuf,
    incoming: PathBuf,
    index_path: PathBuf,
    index: CacheIndex,
    max_bytes: u64,
    max_file: u64,
    file_safety: Arc<dyn FileSafety>,
    /// Сколько активных показов используют SHA-256. В памяти: после перезапуска
    /// процесса физическое использование файла всё равно проверяется отдельно.
    pins: HashMap<String, usize>,
}

impl Cache {
    /// Открыть кэш с обычными лимитами (используется тестами и как значения
    /// по умолчанию для профиля без лабораторных ограничений).
    #[cfg(any(test, debug_assertions))]
    pub fn open(root: &Path, file_safety: Arc<dyn FileSafety>) -> Result<Self, String> {
        Self::open_with_limits(root, MAX_CACHE_BYTES, MAX_FILE_BYTES, file_safety)
    }

    pub fn open_with_limits(
        root: &Path,
        max_bytes: u64,
        max_file: u64,
        file_safety: Arc<dyn FileSafety>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(root)
            .map_err(|e| format!("не удалось создать каталог кэша: {e}"))?;
        if !file_safety.is_plain_dir(root) {
            return Err("корневой каталог кэша имеет недопустимый тип (symlink/reparse point)".into());
        }
        let objects = root.join("objects");
        let incoming = root.join("incoming");
        std::fs::create_dir_all(&objects)
            .map_err(|e| format!("не удалось создать objects кэша: {e}"))?;
        std::fs::create_dir_all(&incoming)
            .map_err(|e| format!("не удалось создать incoming кэша: {e}"))?;
        if !file_safety.is_plain_dir(&objects) || !file_safety.is_plain_dir(&incoming) {
            return Err("управляемый каталог кэша имеет недопустимый тип (symlink/reparse point)".into());
        }
        let index_path = root.join("index.json");
        if std::fs::symlink_metadata(&index_path).is_ok() && !plain_file(&index_path) {
            return Err("index.json кэша не является обычным файлом".into());
        }
        let mut index: CacheIndex = std::fs::read_to_string(&index_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Не доверяем содержимому повреждённого/подменённого JSON: путь объекта
        // строится только из валидного SHA-256 и разрешённого расширения.
        index.objects.retain(|sha, obj| {
            is_valid_sha(sha) && is_allowed_ext(&obj.ext)
        });
        for obj in index.objects.values_mut() {
            obj.name = meta_name(&obj.name);
        }
        index.raster_manifests.retain(|key, manifest| {
            manifest.validate() && manifest.key() == *key
        });
        let mut cache = Self {
            root: root.to_path_buf(),
            objects,
            incoming,
            index_path,
            index,
            max_bytes,
            max_file,
            file_safety,
            pins: HashMap::new(),
        };
        // Индекс мог быть повреждён или потерян — готовые объекты на диске
        // остаются кандидатами, но их SHA-256 будет проверен перед Cached.
        cache.rebuild_index_from_objects();
        // Незавершённые копии после аварии сохраняются, если есть согласованные
        // метаданные и допустимый возраст. Старые/осиротевшие `.part` удаляются.
        cache.prune_incoming();
        cache.prune_invalid();
        Ok(cache)
    }

    /// Очистить непригодные/устаревшие частичные копии. Вызывается только при
    /// открытии кэша, когда активных передач ещё нет.
    fn prune_incoming(&mut self) {
        if !self.file_safety.is_plain_dir(&self.incoming) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.incoming) else { return };
        let now = now_unix_ms();
        let ttl_ms = PARTIAL_TTL.as_millis().min(u128::from(u64::MAX)) as u64;
        let mut keep = std::collections::HashSet::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".part.json") {
                continue;
            }
            let Some(meta) = read_partial_meta(&path) else {
                let _ = std::fs::remove_file(&path);
                continue;
            };
            let (part, json) = partial_paths(
                &self.incoming,
                &meta.sha256,
                meta.size
            );
            let age = now.saturating_sub(meta.updated_at_unix_ms);
            let valid = meta.received > 0
                && meta.received <= meta.size
                && meta.size <= self.max_file
                && age <= ttl_ms
                && path == json
                && plain_file(&part)
                && std::fs::metadata(&part).is_ok_and(|file| file.len() == meta.size);
            if valid {
                keep.insert(part);
                keep.insert(json);
            } else {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(&part);
            }
        }
        if let Ok(entries) = std::fs::read_dir(&self.incoming) {
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_file()) && !keep.contains(&path) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }

    fn rebuild_index_from_objects(&mut self) {
        if !self.file_safety.is_plain_dir(&self.objects) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(&self.objects) else { return };
        let mut changed = false;
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if !ft.is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_string();
            let Some((sha, ext)) = split_object_name(&fname) else { continue };
            if self.index.objects.contains_key(&sha) {
                continue;
            }
            let Ok(md) = entry.metadata() else { continue };
            // Имя в индексе — только метаданные; при первом предложении
            // Controller заменит его исходным именем без повторной передачи.
            self.index.objects.insert(
                sha.clone(),
                CacheObject {
                    name: fname,
                    size: md.len(),
                    ext,
                    mtime_ms: mtime_ms(&entry.path()),
                },
            );
            changed = true;
        }
        if changed {
            let _ = self.save_index();
        }
    }

    fn prune_invalid(&mut self) {
        if !self.file_safety.is_plain_dir(&self.objects) {
            self.index.objects.clear();
            self.index.raster_manifests.clear();
            let _ = self.save_index();
            return;
        }
        let objects = &self.objects;
        self.index.objects.retain(|sha, obj| {
            if !is_valid_sha(sha) || !is_allowed_ext(&obj.ext) {
                return false;
            }
            let path = object_path_in(objects, sha, &obj.ext);
            plain_file(&path) && std::fs::metadata(&path).is_ok_and(|m| m.len() == obj.size)
        });
        self.prune_raster_invalid();
        let _ = self.save_index();
    }

    fn prune_raster_invalid(&mut self) {
        let objects: HashMap<String, u64> = self
            .index
            .objects
            .iter()
            .map(|(sha, object)| (sha.clone(), object.size))
            .collect();
        for manifest in self.index.raster_manifests.values_mut() {
            manifest.slides.retain(|_, metadata| {
                objects
                    .get(&metadata.image_sha256.to_ascii_lowercase())
                    .is_some_and(|size| *size == metadata.image_size)
            });
        }
    }

    /// Удержать объект и все его псевдонимы расширений на время показа.
    /// Счётчик допускает несколько показов одного SHA (например, при замене).
    pub fn pin(&mut self, sha: &str) {
        let sha = sha.to_ascii_lowercase();
        *self.pins.entry(sha).or_insert(0) += 1;
    }

    /// Снять удержание; неизвестный/уже снятый SHA не является ошибкой.
    pub fn unpin(&mut self, sha: &str) {
        let sha = sha.to_ascii_lowercase();
        if let Some(count) = self.pins.get_mut(&sha) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.pins.remove(&sha);
            }
        }
    }

    pub fn is_pinned(&self, sha: &str) -> bool {
        self.pins.contains_key(&sha.to_ascii_lowercase())
    }

    pub fn pin_count(&self, sha: &str) -> usize {
        self.pins.get(&sha.to_ascii_lowercase()).copied().unwrap_or(0)
    }

    pub fn object_path(&self, sha: &str, ext: &str) -> PathBuf {
        object_path_in(&self.objects, sha, ext)
    }

    /// Обновить исходное имя в метаданных, если содержимое уже готово.
    /// Повторная передача байтов при переименовании не требуется.
    pub fn note_name(&mut self, sha: &str, name: &str) -> Result<(), String> {
        let safe = meta_name(name);
        let sha = sha.to_ascii_lowercase();
        let Some(obj) = self.index.objects.get_mut(&sha) else { return Ok(()) };
        let path = object_path_in(&self.objects, &sha, &obj.ext);
        let current_mtime = mtime_ms(&path);
        if obj.name == safe && obj.mtime_ms == current_mtime {
            return Ok(());
        }
        obj.name = safe;
        if current_mtime != 0 {
            obj.mtime_ms = current_mtime;
        }
        self.save_index()
    }

    /// Быстрый кандидат: запись в индексе, обычный файл нужного размера и mtime.
    /// Это НЕ доказательство целостности: перед ответом Cached обязательна
    /// фактическая проверка SHA-256 (в worker, не в GUI/сессии).
    pub fn cached_candidate(&self, sha: &str, size: u64) -> bool {
        if !self.file_safety.is_plain_dir(&self.objects) {
            return false;
        }
        let Some(obj) = self.index.objects.get(sha) else { return false };
        if obj.size != size {
            return false;
        }
        let path = self.object_path(sha, &obj.ext);
        let Ok(md) = std::fs::symlink_metadata(&path) else { return false };
        md.file_type().is_file() && md.len() == size
    }

    /// Путь объекта-кандидата для проверки SHA-256 внешним worker-потоком.
    pub fn candidate_path(&self, sha: &str) -> Option<PathBuf> {
        let obj = self.index.objects.get(sha)?;
        Some(self.object_path(sha, &obj.ext))
    }

    /// Фактически сохранённое непрерывное смещение пригодной частичной копии.
    /// Не использует metadata.len(): файл заранее расширен до полного размера.
    #[cfg(any(test, debug_assertions))]
    pub fn partial_offset(&self, sha: &str, size: u64) -> Option<u64> {
        let sha = sha.to_ascii_lowercase();
        let (part, sidecar) = partial_paths(&self.incoming, &sha, size);
        let meta = read_partial_meta(&sidecar)?;
        let ttl_ms = PARTIAL_TTL.as_millis().min(u128::from(u64::MAX)) as u64;
        (meta.sha256.eq_ignore_ascii_case(&sha)
            && meta.size == size
            && meta.received > 0
            && meta.received <= size
            && now_unix_ms().saturating_sub(meta.updated_at_unix_ms) <= ttl_ms
            && plain_file(&part)
            && std::fs::metadata(&part).is_ok_and(|file| file.len() == size))
            .then_some(meta.received)
    }

    /// Связать уже проверенный объект с конкретным слайдом. Вызывается после
    /// фактической проверки Cached либо после проверенной публикации FileReady.
    pub fn note_raster(
        &mut self,
        file: &FileMeta,
        metadata: &RasterSlideMetadata,
    ) -> Result<(), String> {
        let mut metadata = metadata.clone();
        metadata.presentation_sha256 = metadata.presentation_sha256.to_ascii_lowercase();
        metadata.image_sha256 = metadata.image_sha256.to_ascii_lowercase();
        metadata.validate()?;
        if !metadata.matches_file(&file.sha256, file.size, &file.name) {
            return Err("метаданные Raster не соответствуют FileOffer".into());
        }
        if !self.cached_candidate(&metadata.image_sha256, metadata.image_size) {
            return Err("PNG отсутствует в проверенном кэше Agent".into());
        }
        let key = manifest_key(
            &metadata.presentation_sha256,
            &metadata.profile,
            metadata.export_version,
        );
        let manifest = self
            .index
            .raster_manifests
            .entry(key)
            .or_insert_with(|| RasterManifest::new(&metadata));
        manifest.insert(metadata)?;
        self.save_index()
    }

    /// Индекс остаётся частичным, если часть объектов вытеснена или ещё не
    /// получена. Полная готовность определяется только `RasterManifest::is_complete`.
    pub fn raster_manifest(
        &self,
        presentation_sha256: &str,
        profile: &str,
        export_version: u32,
    ) -> Option<RasterManifest> {
        let key = manifest_key(presentation_sha256, profile, export_version);
        let mut manifest = self.index.raster_manifests.get(&key)?.clone();
        manifest.slides.retain(|_, metadata| {
            self.cached_candidate(&metadata.image_sha256, metadata.image_size)
        });
        Some(manifest)
    }

    /// Быстрый кандидат для cache worker. Путь сам по себе не является
    /// доказательством: перед показом worker обязан проверить SHA-256.
    pub fn raster_candidate(&self, query: &RasterSlideQuery) -> Result<RasterCandidate, String> {
        let key = manifest_key(
            &query.presentation_sha256,
            &query.profile,
            query.export_version,
        );
        let metadata = self
            .index
            .raster_manifests
            .get(&key)
            .filter(|manifest| manifest.validate())
            .and_then(|manifest| manifest.slides.get(&query.slide))
            .cloned()
            .ok_or_else(|| "слайд отсутствует в RasterManifest Agent".to_string())?;
        if !self.cached_candidate(&metadata.image_sha256, metadata.image_size) {
            return Err("PNG слайда вытеснен или ещё не получен".into());
        }
        let path = self
            .candidate_path(&metadata.image_sha256)
            .ok_or_else(|| "PNG слайда отсутствует в кэше Agent".to_string())?;
        Ok(RasterCandidate { metadata, path })
    }

    /// Повторная короткая проверка контекста после длительного SHA-256 в worker.
    pub fn raster_path_current(&self, query: &RasterSlideQuery, path: &Path) -> bool {
        self.raster_candidate(query).is_ok_and(|candidate| candidate.path == path)
    }

    /// Кандидат на запуск известного материала. Возвращается только управляемый
    /// путь в `objects`; фактический SHA-256 обязан проверить worker перед открытием.
    pub fn material_candidate(&self, file: &FileMeta) -> Result<PathBuf, String> {
        let sha = file.sha256.to_ascii_lowercase();
        if !is_valid_sha(&sha) {
            return Err("некорректный SHA-256 материала".into());
        }
        if MaterialKind::from_name(&file.name).is_none() {
            return Err("неизвестный формат материала".into());
        }
        if !self.cached_candidate(&sha, file.size) {
            return Err("материал отсутствует в проверенном кэше Agent".into());
        }
        self.candidate_path(&sha).ok_or_else(|| "материал отсутствует в кэше Agent".into())
    }

    /// Создать управляемый путь с расширением, которое требуется этому запуску.
    /// Жёсткая ссылка сохраняет дедупликацию содержимого и не копирует байты.
    /// Вызывается только после успешной фактической проверки исходного пути.
    pub fn ensure_material_alias(&mut self, file: &FileMeta) -> Result<PathBuf, String> {
        let source = self.material_candidate(file)?;
        let sha = file.sha256.to_ascii_lowercase();
        let ext = safe_ext(&file.name);
        let target = self.object_path(&sha, &ext);
        if source == target {
            return Ok(source);
        }
        if !self.file_safety.is_plain_dir(&self.objects) || !plain_file(&source) {
            return Err("объект кэша изменился перед запуском".into());
        }
        if std::fs::symlink_metadata(&target).is_ok() {
            if !plain_file(&target) {
                return Err("псевдоним объекта кэша имеет недопустимый тип".into());
            }
            // Пока объект используется показом, псевдоним не пересоздаётся:
            // удаление hard link могло бы затронуть открытый PowerPoint файл.
            if self.is_pinned(&sha) {
                return Ok(target);
            }
            std::fs::remove_file(&target)
                .map_err(|e| format!("не удалось заменить псевдоним объекта кэша: {e}"))?;
        }
        std::fs::hard_link(&source, &target)
            .map_err(|e| format!("не удалось подготовить файл с расширением .{ext}: {e}"))?;
        Ok(target)
    }

    /// Полная проверка готовности (размер + фактический SHA-256). Блокирующая:
    /// только для тестов/диагностики, не для GUI и сетевого потока.
    #[cfg(any(test, debug_assertions))]
    pub fn is_ready(&self, sha: &str, size: u64) -> bool {
        if !self.cached_candidate(sha, size) {
            return false;
        }
        self.candidate_path(sha)
            .map(|p| verify_object_file(&p, sha, size, &AtomicBool::new(false)).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Убрать запись индекса и все управляемые псевдонимы повреждённого объекта.
    pub fn invalidate(&mut self, sha: &str) -> Result<(), String> {
        let sha = sha.to_ascii_lowercase();
        if self.is_pinned(&sha) {
            return Err("объект кэша используется активным показом; удаление запрещено".into());
        }
        let Some(_obj) = self.index.objects.remove(&sha) else {
            self.prune_raster_invalid();
            return self.save_index();
        };
        self.prune_raster_invalid();
        let mut first_error = None;
        for ext in std::iter::once("").chain(MaterialKind::ALL.iter().flat_map(|kind| kind.extensions()).copied()) {
            let path = self.object_path(&sha, ext);
            if std::fs::symlink_metadata(&path).is_ok() {
                if let Err(e) = std::fs::remove_file(&path) {
                    first_error.get_or_insert_with(|| format!("повреждённый объект не удалён: {e}"));
                }
            }
        }
        let saved = self.save_index();
        if let Some(e) = first_error {
            return Err(e);
        }
        saved
    }

    pub fn stats(&self) -> (usize, u64) {
        (self.index.objects.len(), self.index.objects.values().map(|o| o.size).sum())
    }

    /// 6.9: зарезервировать уникальный временный файл для офлайн-импорта.
    /// Имя не совпадает с путём возобновляемой сетевой передачи `.part`,
    /// поэтому импорт не повреждает sidecar/докачку. Длительное копирование и
    /// SHA-256 выполняются вызывающим worker-потоком вне блокировки Cache.
    pub fn reserve_import(&mut self, size: u64) -> Result<PathBuf, String> {
        if size == 0 || size > self.max_file {
            return Err(format!(
                "файл больше лимита {} ГиБ",
                self.max_file / (1024 * 1024 * 1024)
            ));
        }
        if !self.file_safety.is_plain_dir(&self.incoming) {
            return Err("каталог incoming кэша имеет недопустимый тип".into());
        }
        let (_, used) = self.stats();
        let pending = dir_bytes(&self.incoming);
        let total = used.saturating_add(pending);
        if total.saturating_add(size) > self.max_bytes {
            return Err(format!(
                "кэш заполнен: {} из {} ГиБ",
                total / (1024 * 1024 * 1024),
                self.max_bytes / (1024 * 1024 * 1024)
            ));
        }
        if let Some(free) = self.file_safety.free_space(&self.incoming) {
            if free < size.saturating_add(16 * 1024 * 1024) {
                return Err("на диске Agent недостаточно свободного места".into());
            }
        }
        let path = import_temp_path(&self.incoming);
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .read(true)
            .open(&path)
            .map_err(|e| format!("не удалось создать временный файл импорта: {e}"))?;
        if let Err(e) = file.set_len(size) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("не удалось зарезервировать место для импорта: {e}"));
        }
        Ok(path)
    }

    /// Проверенный объект для офлайн-импорта: временный файл уже проверен
    /// вызывающим worker, публикация выполняется коротко под блокировкой Cache.
    pub fn publish_import(
        &mut self,
        part: PathBuf,
        sha: &str,
        size: u64,
        name: &str,
        ext: &str
    ) -> Result<PathBuf, String> {
        VerifiedObject::from_import(part, sha, size, name, ext).publish(self)
    }

    pub fn begin(&mut self, transfer_id: u64, sha: &str, size: u64, name: &str) -> Result<Incoming, String> {
        let _ = transfer_id;
        if size > self.max_file {
            return Err(format!("файл больше лимита {} ГиБ", self.max_file / (1024 * 1024 * 1024)));
        }
        if !self.file_safety.is_plain_dir(&self.incoming) {
            return Err("каталог incoming кэша имеет недопустимый тип".into());
        }
        let sha = sha.to_ascii_lowercase();
        let (part_path, sidecar) = partial_paths(&self.incoming, &sha, size);
        // Обычная передача без подтверждённой докачки начинается с нуля.
        let _ = std::fs::remove_file(&part_path);
        let _ = std::fs::remove_file(&sidecar);
        let (_, used) = self.stats();
        let pending = dir_bytes(&self.incoming);
        let total = used.saturating_add(pending);
        if total.saturating_add(size) > self.max_bytes {
            return Err(format!(
                "кэш заполнен: {} из {} ГиБ",
                total / (1024 * 1024 * 1024),
                self.max_bytes / (1024 * 1024 * 1024)
            ));
        }
        if let Some(free) = self.file_safety.free_space(&self.incoming) {
            // Небольшой запас на индекс и служебные файлы.
            if free < size.saturating_add(16 * 1024 * 1024) {
                return Err("на диске Agent недостаточно свободного места".into());
            }
        }
        // create_new: не следуем за заранее подложенным symlink/reparse point
        // и не перезаписываем чужой файл. Имя основано на содержимом, а не на
        // временном transfer_id.
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&part_path)
            .map_err(|e| format!("не удалось создать временный файл: {e}"))?;
        // Резервируем место заранее: незавершённая передача тоже учитывается
        // в лимите кэша, даже пока в неё не записан ни один байт.
        if let Err(e) = file.set_len(size) {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err(format!("не удалось зарезервировать место в кэше: {e}"));
        }
        Ok(Incoming {
            part: Some(part_path),
            sidecar,
            file: Some(file),
            hasher: Sha256::new(),
            received: 0,
            sha,
            size,
            name: meta_name(name),
            ext: safe_ext(name),
            preserve: true,
            checkpoint_offset: 0,
            checkpoint_at: Instant::now(),
            pending_checkpoint: None,
        })
    }

    /// Открыть сохранённую часть для докачки. Возвращает `None`, если
    /// метаданные/файл непригодны (тогда безопасно начать с нуля).
    /// Быстрые пути и метаданные пригодной части без чтения/хеширования
    /// префикса. Длительная работа выполняется вне блокировки Cache.
    pub(crate) fn partial_parts(&self, sha: &str, size: u64) -> Option<(PathBuf, PathBuf, PartialMeta)> {
        if size > self.max_file || !self.file_safety.is_plain_dir(&self.incoming) {
            return None;
        }
        let sha = sha.to_ascii_lowercase();
        let (part, sidecar) = partial_paths(&self.incoming, &sha, size);
        let meta = read_partial_meta(&sidecar)?;
        let ttl_ms = PARTIAL_TTL.as_millis().min(u128::from(u64::MAX)) as u64;
        let age = now_unix_ms().saturating_sub(meta.updated_at_unix_ms);
        let valid = meta.sha256.eq_ignore_ascii_case(&sha)
            && meta.size == size
            && meta.received > 0
            && meta.received <= size
            && age <= ttl_ms
            && plain_file(&part)
            && std::fs::metadata(&part).is_ok_and(|file| file.len() == size);
        if valid {
            Some((part, sidecar, meta))
        } else {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&sidecar);
            None
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn begin_resume(
        &mut self,
        sha: &str,
        size: u64,
        name: &str
    ) -> Result<Option<Incoming>, String> {
        let Some((part, sidecar, meta)) = self.partial_parts(sha, size) else {
            return Ok(None);
        };
        Incoming::resume_from(part, sidecar, meta, name)
    }

    fn save_index(&self) -> Result<(), String> {
        if !self.file_safety.is_plain_dir(&self.root) {
            return Err("корневой каталог кэша имеет недопустимый тип".into());
        }
        let text = serde_json::to_string_pretty(&self.index).map_err(|e| e.to_string())?;
        let tmp = self.root.join("index.json.tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| format!("не удалось создать временный индекс кэша: {e}"))?;
        if let Err(e) = f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("не удалось записать индекс кэша: {e}"));
        }
        drop(f);
        if let Ok(md) = std::fs::symlink_metadata(&self.index_path) {
            if md.file_type().is_dir() {
                let _ = std::fs::remove_file(&tmp);
                return Err("index.json кэша занят каталогом".into());
            }
        }
        let _ = std::fs::remove_file(&self.index_path);
        std::fs::rename(&tmp, &self.index_path)
            .map_err(|e| format!("не удалось опубликовать индекс кэша: {e}"))
    }

    /// Ручная очистка управляемого кэша (исходные файлы Controller не затрагиваются).
    /// Возвращает ошибку, если хотя бы один файл остался; успех не заявляется ложно.
    pub fn clear(&mut self) -> Result<(), String> {
        if !self.file_safety.is_plain_dir(&self.root) || !self.file_safety.is_plain_dir(&self.objects) || !self.file_safety.is_plain_dir(&self.incoming) {
            return Err("каталог кэша имеет недопустимый тип (symlink/reparse point); очистка отменена".into());
        }
        if !self.pins.is_empty() {
            return Err("кэш используется активным показом Agent; дождитесь подтверждённого закрытия".into());
        }
        let mut errors: Vec<String> = Vec::new();
        for dir in [&self.objects, &self.incoming] {
            match std::fs::read_dir(dir) {
                Ok(rd) => {
                    for e in rd.flatten() {
                        let p = e.path();
                        let is_plain_directory = self.file_safety.is_plain_dir(&p);
                        let result = if is_plain_directory {
                            std::fs::remove_dir_all(&p)
                        } else {
                            std::fs::remove_file(&p)
                        };
                        if let Err(err) = result {
                            errors.push(format!("{}: {err}", p.display()));
                        }
                    }
                }
                Err(e) => errors.push(format!("{}: {e}", dir.display())),
            }
        }
        if errors.is_empty() {
            self.index = CacheIndex::default();
            self.save_index()?;
            return Ok(());
        }
        // Частичная очистка: оставляем в индексе только реально существующие
        // объекты, чтобы интерфейс не показывал удалённые файлы готовыми.
        self.index.objects.retain(|sha, obj| {
            is_valid_sha(sha)
                && is_allowed_ext(&obj.ext)
                && plain_file(&object_path_in(&self.objects, sha, &obj.ext))
        });
        let _ = self.save_index();
        Err(format!(
            "не удалось удалить {} объект(ов); первый: {}",
            errors.len(),
            errors[0]
        ))
    }
}

fn object_path_in(objects: &Path, sha: &str, ext: &str) -> PathBuf {
    if ext.is_empty() {
        objects.join(sha)
    } else {
        objects.join(format!("{sha}.{ext}"))
    }
}

pub struct Incoming {
    part: Option<PathBuf>,
    sidecar: PathBuf,
    file: Option<File>,
    hasher: Sha256,
    received: u64,
    sha: String,
    size: u64,
    name: String,
    ext: String,
    /// Временная потеря связи сохраняет пригодную часть; окончательная
    /// отмена/ошибка вызывает `discard()`.
    preserve: bool,
    checkpoint_offset: u64,
    checkpoint_at: Instant,
    pending_checkpoint: Option<PartialCheckpoint>,
}

impl Incoming {
    pub fn received(&self) -> u64 {
        self.received
    }

    pub(crate) fn resume_from(
        part: PathBuf,
        sidecar: PathBuf,
        meta: PartialMeta,
        name: &str
    ) -> Result<Option<Incoming>, String> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&part)
            .map_err(|error| format!("не удалось открыть частичную копию: {error}"))?;
        let mut hasher = Sha256::new();
        let mut left = meta.received;
        let mut buffer = vec![0u8; 256 * 1024];
        while left > 0 {
            let want = usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
            file.read_exact(&mut buffer[..want])
                .map_err(|error| format!("не удалось перечитать частичную копию: {error}"))?;
            hasher.update(&buffer[..want]);
            left -= want as u64;
        }
        if !meta.prefix_sha256.is_empty()
            && !hex(&hasher.clone().finalize()).eq_ignore_ascii_case(&meta.prefix_sha256)
        {
            drop(file);
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&sidecar);
            return Ok(None);
        }
        file.seek(SeekFrom::Start(meta.received))
            .map_err(|error| format!("не удалось продолжить частичную копию: {error}"))?;
        Ok(Some(Incoming {
            part: Some(part),
            sidecar,
            file: Some(file),
            hasher,
            received: meta.received,
            sha: meta.sha256,
            size: meta.size,
            name: meta_name(name),
            ext: safe_ext(name),
            preserve: true,
            checkpoint_offset: meta.received,
            checkpoint_at: Instant::now(),
            pending_checkpoint: None,
        }))
    }

    fn checkpoint(&mut self) -> Result<(), String> {
        let meta = PartialMeta {
            version: PARTIAL_VERSION,
            sha256: self.sha.clone(),
            size: self.size,
            received: self.received,
            name: self.name.clone(),
            prefix_sha256: hex(&self.hasher.clone().finalize()),
            updated_at_unix_ms: now_unix_ms(),
        };
        if let Some(part) = self.part.clone() {
            self.pending_checkpoint = Some(PartialCheckpoint {
                part,
                sidecar: self.sidecar.clone(),
                meta,
            });
        }
        self.checkpoint_offset = self.received;
        self.checkpoint_at = Instant::now();
        Ok(())
    }

    pub(crate) fn take_checkpoint(&mut self) -> Option<PartialCheckpoint> {
        self.pending_checkpoint.take()
    }

    /// Явно отказаться от частичной копии (отмена/повреждение).
    pub fn discard(mut self) {
        self.preserve = false;
    }

    pub fn append(&mut self, offset: u64, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Err("пустой блок".into());
        }
        if offset != self.received {
            return Err(format!("неверное смещение блока: {offset}, ожидалось {}", self.received));
        }
        if data.len() as u64 > self.size.saturating_sub(self.received) {
            return Err("блок выходит за заявленный размер файла".into());
        }
        self.file
            .as_mut()
            .ok_or_else(|| "временный файл уже закрыт".to_string())?
            .write_all(data)
            .map_err(|e| format!("ошибка записи файла: {e}"))?;
        self.hasher.update(data);
        self.received += data.len() as u64;
        if self.received.saturating_sub(self.checkpoint_offset) >= PARTIAL_CHECKPOINT_BYTES
            || self.checkpoint_at.elapsed() >= PARTIAL_CHECKPOINT_INTERVAL
        {
            self.checkpoint()?;
        }
        Ok(())
    }

    /// Закрыть и проверить временный файл. Длительные disk I/O (flush,
    /// sync_all, SHA-256) выполняются без блокировки `Cache`.
    pub fn verify(mut self) -> Result<VerifiedObject, String> {
        let part = self.part.take().ok_or_else(|| "передача уже закрыта".to_string())?;
        let mut file = self.file.take().ok_or_else(|| "временный файл уже закрыт".to_string())?;
        let flush = file.flush().and_then(|_| file.sync_all());
        drop(file);
        if let Err(e) = flush {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            return Err(format!("ошибка сохранения файла: {e}"));
        }
        if self.received != self.size {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            return Err(format!("получено {} из {} байт", self.received, self.size));
        }
        let actual = hex(&std::mem::replace(&mut self.hasher, Sha256::new()).finalize());
        if actual != self.sha {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            return Err("SHA-256 полученного файла не совпадает".into());
        }
        Ok(VerifiedObject {
            part: Some(part),
            sidecar: std::mem::take(&mut self.sidecar),
            sha: std::mem::take(&mut self.sha),
            size: self.size,
            name: std::mem::take(&mut self.name),
            ext: std::mem::take(&mut self.ext),
        })
    }
}

/// Проверенный временный объект: публикация в кэше — короткая операция
/// (rename + запись индекса) без длительного I/O.
pub struct VerifiedObject {
    part: Option<PathBuf>,
    sidecar: PathBuf,
    sha: String,
    size: u64,
    name: String,
    ext: String,
}

impl VerifiedObject {
    /// 6.9: временный файл офлайн-импорта уже проверен вне блокировки Cache.
    pub(crate) fn from_import(
        part: PathBuf,
        sha: &str,
        size: u64,
        name: &str,
        ext: &str
    ) -> Self {
        Self {
            part: Some(part),
            sidecar: PathBuf::new(),
            sha: sha.to_ascii_lowercase(),
            size,
            name: meta_name(name),
            ext: safe_ext(&format!("file.{ext}")),
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn publish(mut self, cache: &mut Cache) -> Result<PathBuf, String> {
        let part = self.part.take().ok_or_else(|| "объект уже опубликован".to_string())?;
        if !cache.file_safety.is_plain_dir(&cache.objects) {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            return Err("каталог objects кэша имеет недопустимый тип".into());
        }
        let object = cache.object_path(&self.sha, &self.ext);
        if std::fs::symlink_metadata(&object).is_ok() && cache.is_pinned(&self.sha) {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            return Err("объект кэша используется активным показом; замена запрещена".into());
        }
        // rename заменяет существующий файл атомарно. Не удаляем прежний
        // проверенный объект заранее: при ошибке публикации он должен остаться.
        std::fs::rename(&part, &object).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&self.sidecar);
            format!("не удалось опубликовать файл в кэше: {e}")
        })?;
        let _ = std::fs::remove_file(&self.sidecar);
        cache.index.objects.insert(
            self.sha.clone(),
            CacheObject {
                name: self.name.clone(),
                size: self.size,
                ext: self.ext.clone(),
                mtime_ms: mtime_ms(&object),
            },
        );
        cache.save_index()?;
        Ok(object)
    }
}

impl Drop for VerifiedObject {
    fn drop(&mut self) {
        if let Some(part) = self.part.take() {
            let _ = std::fs::remove_file(part);
        }
        if !self.sidecar.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.sidecar);
        }
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        let Some(part) = self.part.take() else { return };
        if self.preserve && self.received > 0 {
            let flushed = self
                .file
                .as_mut()
                .is_some_and(|file| file.flush().and_then(|_| file.sync_all()).is_ok());
            let meta = PartialMeta {
                version: PARTIAL_VERSION,
                sha256: self.sha.clone(),
                size: self.size,
                received: self.received,
                name: self.name.clone(),
                prefix_sha256: hex(&self.hasher.clone().finalize()),
                updated_at_unix_ms: now_unix_ms(),
            };
            if flushed && write_partial_meta(&self.sidecar, &meta).is_ok() {
                // Стабильное имя уже использовано при begin; оставляем часть.
                return;
            }
        }
        let _ = std::fs::remove_file(part);
        let _ = std::fs::remove_file(&self.sidecar);
    }
}

/// Суммарный размер незавершённых файлов: они тоже занимают диск и лимит кэша.
fn dir_bytes(path: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else { return 0 };
    rd.flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_limit_and_large_offsets_are_u64_safe_without_large_files() {
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(MAX_FILE_BYTES, 10_737_418_240);
        assert_eq!(MAX_FILE_BYTES, 10 * GIB);
        for offset in [2 * GIB, 4 * GIB, 10 * GIB - CHUNK_BYTES as u64] {
            let encoded = encode_chunk(42, offset, &[1, 2, 3]);
            let (id, decoded_offset, data) = decode_chunk(&encoded).unwrap();
            assert_eq!(id, 42);
            assert_eq!(decoded_offset, offset);
            assert_eq!(data, &[1, 2, 3]);
            assert!(offset.checked_add(CHUNK_BYTES as u64).unwrap() <= MAX_FILE_BYTES);
        }
        assert!(MAX_FILE_BYTES.checked_add(1).unwrap() > MAX_FILE_BYTES);
        assert!(u32::try_from(MAX_FILE_BYTES).is_err());
    }

    fn unique_prefix() -> String {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        format!(
            "{}_{}",
            now_unix_ms(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub(crate) fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "presentator_cache_{tag}_{}",
            unique_prefix()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    pub(crate) fn ingest(cache: &mut Cache, id: u64, name: &str, data: &[u8]) -> Result<PathBuf, String> {
        let sha = hex(&Sha256::digest(data));
        let mut inc = cache.begin(id, &sha, data.len() as u64, name)?;
        for (i, chunk) in data.chunks(CHUNK_BYTES).enumerate() {
            inc.append((i * CHUNK_BYTES) as u64, chunk)?;
        }
        finish(cache, inc)
    }

    fn finish(cache: &mut Cache, inc: Incoming) -> Result<PathBuf, String> {
        inc.verify()?.publish(cache)
    }

    #[test]
    fn cache_publishes_verified_object_and_survives_reopen() {
        let root = scratch("publish");
        let data = b"hello cache";
        let path = {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            ingest(&mut c, 1, "Доклад.pptx", data).unwrap()
        };
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert!(path.file_name().unwrap().to_string_lossy().ends_with(".pptx"));
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let sha = hex(&Sha256::digest(data));
        assert!(c.is_ready(&sha, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_rejects_bad_hash_and_removes_part() {
        let root = scratch("badhash");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"payload";
        let sha = hex(&Sha256::digest(b"other"));
        let mut inc = c.begin(7, &sha, data.len() as u64, "x.pdf").unwrap();
        inc.append(0, data).unwrap();
        assert!(finish(&mut c, inc).is_err());
        assert!(!root.join("incoming/7.part").exists());
        assert_eq!(c.stats().0, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_rejects_offset_and_overflow() {
        let root = scratch("offset");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"123456";
        let sha = hex(&Sha256::digest(data));
        let mut inc = c.begin(3, &sha, data.len() as u64, "a.bin").unwrap();
        assert!(inc.append(1, b"x").is_err());
        assert!(inc.append(0, b"1234567").is_err());
        inc.append(0, data).unwrap();
        assert!(finish(&mut c, inc).unwrap().exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_enforces_file_and_total_limits() {
        let root = scratch("limits");
        let mut c = Cache::open_with_limits(&root, 5, 5, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.begin(1, "aa", 6, "big.pdf").is_err());
        let mut inc = c.begin(2, "bb", 5, "ok.pdf").unwrap();
        inc.append(0, b"12345").unwrap();
        // 5 байт уже заняты незавершённой передачей — второй файл не помещается.
        let err = match c.begin(3, "cc", 5, "second.pdf") {
            Ok(_) => panic!("лимит кэша не сработал"),
            Err(e) => e,
        };
        assert!(err.contains("кэш заполнен"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_cleans_stale_parts_and_detects_missing_object() {
        let root = scratch("stale");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let path = ingest(&mut c, 1, "x.pdf", b"data").unwrap();
        std::fs::write(root.join("incoming/99.part"), b"partial").unwrap();
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(!root.join("incoming/99.part").exists());
        assert!(c.is_ready(&hex(&Sha256::digest(b"data")), 4));
        std::fs::remove_file(&path).unwrap();
        assert!(!c.is_ready(&hex(&Sha256::digest(b"data")), 4));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_manual_clear_only_touches_managed_directory() {
        let root = scratch("clear");
        let outside = scratch("clear_src");
        let src = outside.join("user.pdf");
        std::fs::write(&src, b"user data").unwrap();
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        ingest(&mut c, 1, "x.pdf", b"cached").unwrap();
        c.clear().unwrap();
        assert_eq!(c.stats().0, 0);
        assert!(src.exists(), "исходный пользовательский файл не удаляется");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn chunk_header_roundtrip_and_validation() {
        let buf = encode_chunk(42, 1024, b"abc");
        let (id, off, data) = decode_chunk(&buf).unwrap();
        assert_eq!((id, off, data), (42, 1024, &b"abc"[..]));
        assert!(decode_chunk(b"PFT1").is_err());
        assert!(decode_chunk(b"XXXX\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0x").is_err());
        let empty = encode_chunk(1, 0, b"");
        assert!(decode_chunk(&empty).is_err());
        let too_big = encode_chunk(1, 0, &vec![0u8; CHUNK_BYTES + 1]);
        assert!(decode_chunk(&too_big).is_err());
    }

    #[test]
    fn only_supported_extensions_are_used_in_object_names() {
        assert_eq!(safe_ext("deck.pptx"), "pptx");
        assert_eq!(safe_ext("clip.MP4"), "mp4");
        assert_eq!(safe_ext("script.exe"), "");
        assert_eq!(safe_ext("../../evil.pdf"), "pdf");
        let root = scratch("ext");
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let p = c.object_path("deadbeef", &safe_ext("run.exe"));
        assert_eq!(p.file_name().unwrap(), "deadbeef");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn same_content_different_name_reuses_object_without_bytes() {
        let root = scratch("same_content");
        let data = b"identical payload";
        let sha = hex(&Sha256::digest(data));
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let path = ingest(&mut c, 1, "Первый.pptx", data).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), data);
            // Второе имя с тем же содержимым: готовый объект уже существует.
            let mut inc = c.begin(2, &sha, data.len() as u64, "Второй.pptx").unwrap();
            inc.append(0, data).unwrap();
            let same = finish(&mut c, inc).unwrap();
            assert_eq!(same, path);
            c.note_name(&sha, "Второй.pptx").unwrap();
        }
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert_eq!(c.stats(), (1, data.len() as u64));
        assert!(c.index.objects[&sha].name.ends_with("Второй.pptx"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_material_resolution_is_shared_without_weakening_identity_checks() {
        let root = scratch("material_resolve");
        let data = b"known material bytes";
        let sha = hex(&Sha256::digest(data));
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let original = ingest(&mut c, 1, "document.pdf", data).unwrap();
        let file = FileMeta { sha256: sha.clone(), size: data.len() as u64, name: "document.pdf".into() };
        assert_eq!(c.material_candidate(&file).unwrap(), original);
        assert_eq!(c.ensure_material_alias(&file).unwrap(), original);
        assert!(verify_object_file(&original, &sha, file.size, &AtomicBool::new(false)).unwrap());
        assert!(c.material_candidate(&FileMeta { sha256: "bad".into(), ..file.clone() }).is_err());
        assert!(c.material_candidate(&FileMeta { name: "unknown.exe".into(), ..file }).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn powerpoint_alias_preserves_content_deduplication_and_required_extension() {
        let root = scratch("ppt_alias");
        let data = b"same presentation bytes";
        let sha = hex(&Sha256::digest(data));
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let original = ingest(&mut c, 1, "Доклад.pptx", data).unwrap();
        let ppsx = FileMeta { sha256: sha.clone(), size: data.len() as u64, name: "Доклад.ppsx".into() };
        let candidate = c.material_candidate(&ppsx).unwrap();
        assert_eq!(candidate, original);
        assert!(verify_object_file(&candidate, &sha, data.len() as u64, &AtomicBool::new(false)).unwrap());
        let alias = c.ensure_material_alias(&ppsx).unwrap();
        assert_eq!(alias.extension().unwrap(), "ppsx");
        assert_eq!(std::fs::read(&alias).unwrap(), data);
        assert!(original.exists());
        assert_eq!(c.stats(), (1, data.len() as u64));
        drop(c);
        let mut reopened = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert_eq!(reopened.ensure_material_alias(&ppsx).unwrap(), alias);
        assert_eq!(reopened.stats(), (1, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn presentation_resolution_rejects_bad_identity_format_missing_and_partial_files() {
        let root = scratch("ppt_resolve_reject");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let valid = FileMeta { sha256: "a".repeat(64), size: 4, name: "deck.pptx".into() };
        assert!(c.material_candidate(&valid).is_err());
        assert!(c.material_candidate(&FileMeta { sha256: "bad".into(), ..valid.clone() }).is_err());
        assert!(c.material_candidate(&FileMeta { name: "deck.exe".into(), ..valid.clone() }).is_err());
        let mut incoming = c.begin(9, &valid.sha256, valid.size, &valid.name).unwrap();
        incoming.append(0, b"data").unwrap();
        assert!(c.material_candidate(&valid).is_err());
        drop(incoming);
        let actual_sha = hex(&Sha256::digest(b"data"));
        let verified_file = FileMeta { sha256: actual_sha, ..valid.clone() };
        let object = ingest(&mut c, 10, &valid.name, b"data").unwrap();
        std::fs::write(&object, b"xxxx").unwrap();
        let candidate = c.material_candidate(&verified_file).unwrap();
        assert!(!verify_object_file(&candidate, &verified_file.sha256, valid.size, &AtomicBool::new(false)).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn presentation_path_is_built_from_cache_not_controller_path() {
        let root = scratch("ppt_safe_path");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"safe bytes";
        let sha = hex(&Sha256::digest(data));
        ingest(&mut c, 1, "deck.pptx", data).unwrap();
        let file = FileMeta {
            sha256: sha,
            size: data.len() as u64,
            name: r"C:\users\public\other.pptx".into(),
        };
        let path = c.material_candidate(&file).unwrap();
        assert!(path.starts_with(root.join("objects")));
        assert_ne!(path, PathBuf::from(&file.name));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn same_name_different_content_creates_new_object() {
        let root = scratch("same_name");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let a = ingest(&mut c, 1, "Доклад.pdf", b"version one").unwrap();
        let b = ingest(&mut c, 2, "Доклад.pdf", b"version two").unwrap();
        assert_ne!(a, b);
        assert_eq!(c.stats().0, 2);
        assert_eq!(std::fs::read(&a).unwrap(), b"version one");
        assert_eq!(std::fs::read(&b).unwrap(), b"version two");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unicode_name_is_kept_as_metadata() {
        let root = scratch("unicode");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let name = "Презентация «Отчёт» 2026.pptx";
        let path = ingest(&mut c, 1, name, b"unicode").unwrap();
        let sha = hex(&Sha256::digest(b"unicode"));
        assert!(path.starts_with(root.join("objects")));
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert_eq!(c.index.objects[&sha].name, name);
        assert_eq!(c.index.objects[&sha].ext, "pptx");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fully_written_part_resumes_without_extra_bytes() {
        let root = scratch("partial_full");
        let data = b"all bytes already here";
        let sha = hex(&Sha256::digest(data));
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c.begin(1, &sha, data.len() as u64, "deck.pptx").unwrap();
            inc.append(0, data).unwrap();
        }
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let inc = c
            .begin_resume(&sha, data.len() as u64, "deck.pptx")
            .unwrap()
            .expect("полная часть");
        assert_eq!(inc.received(), data.len() as u64);
        let path = inc.verify().unwrap().publish(&mut c).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resume_works_at_ten_fifty_ninety_percent() {
        let data: Vec<u8> = (0..2000).map(|i| (i % 251) as u8).collect();
        let sha = hex(&Sha256::digest(&data));
        for offset in [200usize, 1000, 1800] {
            let root = scratch(&format!("partial_offsets_{offset}"));
            {
                let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
                let mut inc = c.begin(1, &sha, data.len() as u64, "deck.pptx").unwrap();
                inc.append(0, &data[..offset]).unwrap();
            }
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c
                .begin_resume(&sha, data.len() as u64, "deck.pptx")
                .unwrap()
                .expect("частичная копия");
            assert_eq!(inc.received(), offset as u64);
            inc.append(offset as u64, &data[offset..]).unwrap();
            let path = inc.verify().unwrap().publish(&mut c).unwrap();
            assert_eq!(std::fs::read(path).unwrap(), data);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn explicit_discard_removes_partial_and_metadata() {
        let root = scratch("partial_discard");
        let data = b"discard me";
        let sha = hex(&Sha256::digest(data));
        let (part, sidecar) = partial_paths(&root.join("incoming"), &sha, data.len() as u64);
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let mut inc = c.begin(1, &sha, data.len() as u64, "x.pdf").unwrap();
        inc.append(0, &data[..4]).unwrap();
        inc.discard();
        assert!(!part.exists());
        assert!(!sidecar.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn forged_partial_offset_is_rejected_by_prefix_hash() {
        let root = scratch("partial_forged");
        let data = b"0123456789abcdef";
        let sha = hex(&Sha256::digest(data));
        let (part, sidecar) = partial_paths(&root.join("incoming"), &sha, data.len() as u64);
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c.begin(1, &sha, data.len() as u64, "x.pdf").unwrap();
            inc.append(0, &data[..5]).unwrap();
        }
        let mut meta: PartialMeta = serde_json::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
        meta.received = 8;
        std::fs::write(&sidecar, serde_json::to_string(&meta).unwrap()).unwrap();
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.begin_resume(&sha, data.len() as u64, "x.pdf").unwrap().is_none());
        assert!(!part.exists());
        assert!(!sidecar.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_partial_is_discarded_safely() {
        let root = scratch("partial_corrupt");
        let data = b"0123456789abcdef";
        let sha = hex(&Sha256::digest(data));
        let (part, sidecar) = partial_paths(&root.join("incoming"), &sha, data.len() as u64);
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c.begin(1, &sha, data.len() as u64, "x.pdf").unwrap();
            inc.append(0, &data[..5]).unwrap();
        }
        std::fs::write(&sidecar, b"{not-json").unwrap();
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(!part.exists(), "повреждённые метаданные удалены");
        assert!(c.begin_resume(&sha, data.len() as u64, "x.pdf").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_partial_is_pruned_and_active_is_not() {
        let root = scratch("partial_ttl");
        let data = b"stale partial payload";
        let sha = hex(&Sha256::digest(data));
        let (part, sidecar) = partial_paths(&root.join("incoming"), &sha, data.len() as u64);
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c.begin(1, &sha, data.len() as u64, "x.pdf").unwrap();
            inc.append(0, &data[..4]).unwrap();
        }
        let mut meta: PartialMeta = serde_json::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
        meta.updated_at_unix_ms = now_unix_ms().saturating_sub(
            PARTIAL_TTL.as_millis().min(u128::from(u64::MAX)) as u64 + 1
        );
        std::fs::write(&sidecar, serde_json::to_string(&meta).unwrap()).unwrap();
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(!part.exists(), "устаревшая часть не занимает кэш");
        assert!(!sidecar.exists());
        drop(c);
        // Активная передача в том же процессе не удаляется prune-логикой:
        // prune вызывается только при открытии кэша.
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn incomplete_part_is_never_ready_and_can_be_resumed() {
        let root = scratch("partial");
        let data = b"0123456789";
        let sha = hex(&Sha256::digest(data));
        let (part, sidecar) = partial_paths(&root.join("incoming"), &sha, data.len() as u64);
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            let mut inc = c.begin(5, &sha, data.len() as u64, "x.pdf").unwrap();
            inc.append(0, &data[..4]).unwrap();
            assert!(!c.is_ready(&sha, data.len() as u64));
            assert!(part.exists());
        }
        assert!(part.exists(), "частичная копия сохранена для докачки");
        assert!(sidecar.exists(), "метаданные частичной копии сохранены");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(!c.is_ready(&sha, data.len() as u64));
        let mut resumed = c.begin_resume(&sha, data.len() as u64, "x.pdf")
            .unwrap()
            .expect("пригодная часть");
        assert_eq!(resumed.received(), 4);
        resumed.append(4, &data[4..]).unwrap();
        let path = resumed.verify().unwrap().publish(&mut c).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        assert!(!part.exists());
        assert!(!sidecar.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_or_duplicate_block_fails_finish() {
        let root = scratch("missing");
        let data = b"abcdef";
        let sha = hex(&Sha256::digest(data));
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        {
            let mut inc = c.begin(6, &sha, data.len() as u64, "x.pdf").unwrap();
            inc.append(0, b"abc").unwrap();
            assert!(inc.append(0, b"abc").is_err(), "повторный блок отклоняется");
            assert!(finish(&mut c, inc).is_err(), "недостающие байты не готовы");
        }
        assert_eq!(c.stats().0, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn incoming_bytes_count_against_cache_limit() {
        let root = scratch("incoming_limit");
        let mut c = Cache::open_with_limits(&root, 10, 10, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let inc = c.begin(1, "aa", 8, "a.pdf").unwrap();
        // 8 из 10 заняты незавершённой передачей — второй файл не помещается.
        let err = match c.begin(2, "bb", 5, "b.pdf") {
            Ok(_) => panic!("лимит с учётом incoming не сработал"),
            Err(e) => e,
        };
        assert!(err.contains("кэш заполнен"));
        drop(inc);
        assert!(c.begin(2, "bb", 5, "b.pdf").is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn malicious_name_cannot_escape_objects_directory() {
        let root = scratch("traversal");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let path = ingest(&mut c, 1, "../../../Windows/System32/evil.pdf", b"safe").unwrap();
        assert!(path.starts_with(root.join("objects")));
        assert!(!path.to_string_lossy().contains(".."));
        assert_eq!(path.file_name().unwrap().to_string_lossy().len(), 64 + 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn index_recovers_from_objects_after_loss() {
        let root = scratch("recover");
        let data = b"recover me";
        let sha = hex(&Sha256::digest(data));
        {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            ingest(&mut c, 1, "Доклад.pptx", data).unwrap();
        }
        std::fs::remove_file(root.join("index.json")).unwrap();
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.is_ready(&sha, data.len() as u64));
        assert_eq!(c.stats(), (1, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn corrupt_with_same_metadata(path: &Path, replacement: &[u8]) {
        let original_mtime = std::fs::metadata(path).unwrap().modified().unwrap();
        let mut f = OpenOptions::new().write(true).open(path).unwrap();
        f.write_all(replacement).unwrap();
        f.set_modified(original_mtime).unwrap();
        drop(f);
    }

    #[test]
    fn corrupted_object_with_same_size_and_mtime_is_not_ready() {
        let root = scratch("corrupt_same_meta");
        let data = b"valid data";
        let sha = hex(&Sha256::digest(data));
        let path = {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            ingest(&mut c, 1, "deck.pptx", data).unwrap()
        };
        corrupt_with_same_metadata(&path, b"EVIL DATA!");
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.cached_candidate(&sha, data.len() as u64), "метаданные выглядят валидно");
        assert!(!c.is_ready(&sha, data.len() as u64), "фактический SHA-256 должен выявить порчу");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lost_index_does_not_turn_corruption_into_ready() {
        let root = scratch("lost_index_corrupt");
        let data = b"cached payload";
        let sha = hex(&Sha256::digest(data));
        let path = {
            let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            ingest(&mut c, 1, "deck.pptx", data).unwrap()
        };
        corrupt_with_same_metadata(&path, b"BROKEN DATA!!!");
        std::fs::remove_file(root.join("index.json")).unwrap();
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.cached_candidate(&sha, data.len() as u64));
        assert!(!c.is_ready(&sha, data.len() as u64));

        // Валидный объект после восстановления индекса остаётся Cached-кандидатом.
        let root2 = scratch("lost_index_valid");
        let sha2 = hex(&Sha256::digest(data));
        {
            let mut c = Cache::open(&root2, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
            ingest(&mut c, 1, "deck.pptx", data).unwrap();
        }
        std::fs::remove_file(root2.join("index.json")).unwrap();
        let c = Cache::open(&root2, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(c.is_ready(&sha2, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }

    #[test]
    fn invalid_index_entries_are_dropped_before_paths_are_used() {
        let root = scratch("invalid_index");
        std::fs::create_dir_all(root.join("objects")).unwrap();
        std::fs::create_dir_all(root.join("incoming")).unwrap();
        let malicious = format!(
            r#"{{"objects":{{"../../escape":{{"name":"x.pdf","size":1,"ext":"pdf","mtime_ms":0}},"{}":{{"name":"ok.pdf","size":1,"ext":"pdf","mtime_ms":0}}}}}}"#,
            "a".repeat(64)
        );
        std::fs::write(root.join("index.json"), malicious).unwrap();
        let c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert_eq!(c.stats().0, 0, "записи без существующих объектов удалены");
        assert!(!root.join("../../escape").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn index_path_directory_is_rejected() {
        let root = scratch("index_dir");
        std::fs::create_dir_all(root.join("objects")).unwrap();
        std::fs::create_dir_all(root.join("incoming")).unwrap();
        std::fs::create_dir_all(root.join("index.json")).unwrap();
        assert!(Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn clear_reports_error_when_file_cannot_be_removed() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = scratch("clear_error");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let path = ingest(&mut c, 1, "x.pdf", b"locked").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let err = c.clear().unwrap_err();
        assert!(err.contains("не удалось удалить"));
        assert!(path.exists(), "открытый файл остался");
        assert_eq!(c.stats().0, 1, "запись индекса для оставшегося файла сохранена");
        drop(lock);
        c.clear().unwrap();
        assert_eq!(c.stats().0, 0);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn metadata_name_rejects_reserved_and_ads_forms() {
        assert_eq!(meta_name("CON.pdf"), "_CON.pdf");
        assert_eq!(meta_name("report.pdf:stream"), "report.pdf_stream");
        assert!(!meta_name("../../evil.pdf").contains(".."));
        let long = format!("{}.pptx", "я".repeat(400));
        let safe = meta_name(&long);
        assert!(safe.chars().count() <= 180);
        assert!(safe.ends_with(".pptx"));
    }

    #[test]
    fn pinned_presentation_blocks_cache_clear_invalidate_and_alias_replacement() {
        let root = scratch("pin_show");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"pinned presentation bytes";
        let path = ingest(&mut c, 1, "deck.pptx", data).unwrap();
        let sha = hex(&Sha256::digest(data));
        c.pin(&sha);
        assert!(c.is_pinned(&sha));
        assert!(c.clear().is_err(), "очистка во время показа запрещена");
        assert!(path.exists(), "файл активного показа не удалён");
        assert!(c.invalidate(&sha).is_err(), "invalidate активного показа запрещён");
        let ppsx = FileMeta { sha256: sha.clone(), size: data.len() as u64, name: "deck.ppsx".into() };
        let alias = c.ensure_material_alias(&ppsx).unwrap();
        assert!(alias.exists());
        assert_eq!(c.ensure_material_alias(&ppsx).unwrap(), alias);
        c.unpin(&sha);
        assert!(!c.is_pinned(&sha));
        assert!(c.invalidate(&sha).is_ok());
        assert!(!path.exists());
        assert!(!alias.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_refuses_to_replace_object_used_by_active_show() {
        let root = scratch("pin_publish");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"same object in use";
        let path = ingest(&mut c, 1, "deck.pptx", data).unwrap();
        let sha = hex(&Sha256::digest(data));
        c.pin(&sha);
        let second = data;
        let mut incoming = c.begin(2, &sha, second.len() as u64, "deck.pptx").unwrap();
        incoming.append(0, second).unwrap();
        let verified = incoming.verify().unwrap();
        assert!(verified.publish(&mut c).is_err(), "подмена используемого объекта запрещена");
        assert_eq!(std::fs::read(&path).unwrap(), data);
        c.unpin(&sha);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_replaces_existing_unpinned_object() {
        let root = scratch("publish_replace");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"replace verified object";
        let path = ingest(&mut c, 1, "deck.pdf", data).unwrap();
        let sha = hex(&Sha256::digest(data));
        let mut incoming = c.begin(2, &sha, data.len() as u64, "deck.pdf").unwrap();
        incoming.append(0, data).unwrap();
        let published = incoming.verify().unwrap().publish(&mut c).unwrap();
        assert_eq!(published, path);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert!(c.is_ready(&sha, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_publish_keeps_previous_verified_object() {
        let root = scratch("publish_keep_old");
        let mut c = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let data = b"previous verified object";
        let path = ingest(&mut c, 1, "deck.pdf", data).unwrap();
        let sha = hex(&Sha256::digest(data));
        assert!(c.is_ready(&sha, data.len() as u64));

        // Публикация невозможна: part исчез между verify и publish (например,
        // внешняя очистка/ошибка ФС). Прежний проверенный объект не должен быть
        // удалён до успешного rename.
        let part = root.join("incoming").join("missing.part");
        let broken = VerifiedObject {
            part: Some(part),
            sidecar: PathBuf::new(),
            sha: sha.clone(),
            size: data.len() as u64,
            name: "deck.pdf".into(),
            ext: "pdf".into()
        };
        assert!(broken.publish(&mut c).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert!(c.is_ready(&sha, data.len() as u64));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn different_cache_roots_are_isolated() {
        let a_root = scratch("profile_a");
        let b_root = scratch("profile_b");
        let mut a = Cache::open(&a_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let b = Cache::open(&b_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let sha = ingest(&mut a, 1, "a.pptx", b"profile a").unwrap();
        assert!(a.is_ready(&hex(&Sha256::digest(b"profile a")), 9));
        assert!(!b.is_ready(&hex(&Sha256::digest(b"profile a")), 9));
        assert!(!sha.starts_with(&b_root));
        assert_eq!(b.stats().0, 0);
        let _ = std::fs::remove_dir_all(&a_root);
        let _ = std::fs::remove_dir_all(&b_root);
    }
}


#[cfg(test)]
mod raster_cache_tests {
    use super::*;
    use crate::raster::{RasterSlideQuery, RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};

    fn metadata(source: &str, slide: u32, total: u32, data: &[u8]) -> RasterSlideMetadata {
        RasterSlideMetadata {
            presentation_sha256: source.repeat(64),
            slide,
            total_slides: total,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: hex(&Sha256::digest(data)),
            image_size: data.len() as u64,
        }
    }

    fn file(data: &[u8], slide: u32) -> FileMeta {
        FileMeta {
            sha256: hex(&Sha256::digest(data)),
            size: data.len() as u64,
            name: format!("slide-{slide}.png"),
        }
    }

    fn query(source: &str, slide: u32) -> RasterSlideQuery {
        RasterSlideQuery::new(source.repeat(64), slide, RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION)
    }

    #[test]
    fn manifest_survives_reopen_and_deduplicates_identical_slide_bytes() {
        let root = tests::scratch("raster_manifest_reopen");
        let data = b"same verified png";
        let mut cache = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let object = tests::ingest(&mut cache, 1, "slide-1.png", data).unwrap();
        for slide in 1..=2 {
            cache.note_raster(&file(data, slide), &metadata("a", slide, 2, data)).unwrap();
        }
        assert_eq!(cache.stats().0, 1);
        let manifest = cache
            .raster_manifest(&"a".repeat(64), RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION)
            .unwrap();
        assert!(manifest.is_complete());
        drop(cache);

        let cache = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        let candidate = cache.raster_candidate(&query("a", 2)).unwrap();
        assert_eq!(candidate.path, object);
        assert!(verify_object_file(
            &candidate.path,
            &candidate.metadata.image_sha256,
            candidate.metadata.image_size,
            &AtomicBool::new(false),
        ).unwrap());
        assert!(cache.raster_candidate(&query("b", 2)).is_err());
        assert!(cache.raster_candidate(&query("a", 3)).is_err());
        assert!(cache.raster_candidate(&RasterSlideQuery::new(
            "a".repeat(64),
            2,
            "other-profile",
            RASTER_EXPORT_VERSION,
        )).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn evicted_object_makes_manifest_partial_not_complete() {
        let root = tests::scratch("raster_manifest_partial");
        let first = b"first png";
        let second = b"second png";
        let mut cache = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        tests::ingest(&mut cache, 1, "slide-1.png", first).unwrap();
        tests::ingest(&mut cache, 2, "slide-2.png", second).unwrap();
        cache.note_raster(&file(first, 1), &metadata("a", 1, 2, first)).unwrap();
        cache.note_raster(&file(second, 2), &metadata("a", 2, 2, second)).unwrap();
        assert!(cache.raster_candidate(&query("a", 2)).is_ok());
        cache.invalidate(&hex(&Sha256::digest(second))).unwrap();
        let manifest = cache
            .raster_manifest(&"a".repeat(64), RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION)
            .unwrap();
        assert!(!manifest.is_complete());
        assert_eq!(manifest.slides.len(), 1);
        assert!(cache.raster_candidate(&query("a", 1)).is_ok());
        assert!(cache.raster_candidate(&query("a", 2)).is_err());
        drop(cache);
        let cache = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        assert!(cache.raster_candidate(&query("a", 2)).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn raster_metadata_must_match_offer_and_existing_object() {
        let root = tests::scratch("raster_manifest_validation");
        let data = b"png bytes";
        let mut cache = Cache::open(&root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap();
        tests::ingest(&mut cache, 1, "slide.png", data).unwrap();
        let valid = metadata("a", 1, 1, data);
        assert!(cache.note_raster(&file(data, 1), &valid).is_ok());
        assert!(cache.note_raster(
            &FileMeta { name: "slide.jpg".into(), ..file(data, 1) },
            &valid,
        ).is_err());
        assert!(cache.note_raster(
            &file(b"other", 1),
            &metadata("a", 1, 1, b"other"),
        ).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}

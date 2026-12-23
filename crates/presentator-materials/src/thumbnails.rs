//! FIX №6.5.7: постоянные подготовленные миниатюры и единая идентичность
//! содержимого материалов Controller.
//!
//! Миниатюры хранятся в существующем `preview-cache`, а manifest — в отдельной
//! служебной папке профиля. Manifest не является источником изображений: он
//! лишь описывает полноту комплекта. Сами JPEG/PNG проверяются по наличию и
//! размеру через `PreviewCache`.

use crate::preview::{PreviewCache, PreviewKey, PREVIEW_CACHE_VERSION, THUMB_SIZE};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const THUMBNAIL_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThumbnailManifest {
    pub version: u32,
    pub sha256: String,
    pub size: u64,
    pub kind: String,
    pub expected: u32,
    pub completed: u32,
    #[serde(default)]
    pub failed: u32,
    pub complete: bool,
    pub source_path: String,
    pub updated_ms: u128,
}

impl ThumbnailManifest {
    pub fn new(sha256: &str, size: u64, kind: &str, source: &Path, expected: u32) -> Self {
        Self {
            version: THUMBNAIL_SCHEMA_VERSION,
            sha256: sha256.to_ascii_lowercase(),
            size,
            kind: kind.to_ascii_lowercase(),
            expected,
            completed: 0,
            failed: 0,
            complete: false,
            source_path: source.display().to_string(),
            updated_ms: now_ms(),
        }
    }

    pub fn touch(&mut self) {
        self.updated_ms = now_ms();
    }
}

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn safe_plain_dir(path: &Path) -> bool {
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

pub struct ThumbnailStore {
    root: PathBuf,
}

impl ThumbnailStore {
    pub fn open_at(root: impl Into<PathBuf>) -> Result<Self, String> {
        let root = root.into();
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("не удалось создать каталог manifest миниатюр: {e}"))?;
        if !safe_plain_dir(&root) {
            return Err("каталог manifest миниатюр является ссылкой/reparse point".into());
        }
        Ok(Self { root })
    }

    fn dir_for(&self, sha256: &str) -> PathBuf {        self.root.join(sha256.to_ascii_lowercase())
    }

    fn path_for(&self, sha256: &str) -> PathBuf {
        self.dir_for(sha256).join("manifest.json")
    }

    pub fn load(&self, sha256: &str) -> Option<ThumbnailManifest> {
        let bytes = std::fs::read(self.path_for(sha256)).ok()?;
        let manifest: ThumbnailManifest = serde_json::from_slice(&bytes).ok()?;
        (manifest.version == THUMBNAIL_SCHEMA_VERSION
            && manifest.sha256.eq_ignore_ascii_case(sha256))
        .then_some(manifest)
    }

    pub fn save(&self, manifest: &ThumbnailManifest) -> Result<(), String> {
        let dir = self.dir_for(&manifest.sha256);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("не удалось создать manifest миниатюр: {e}"))?;
        if !safe_plain_dir(&dir) {
            return Err("каталог manifest миниатюр не является обычным каталогом".into());
        }
        let bytes = serde_json::to_vec(manifest)
            .map_err(|e| format!("не удалось сериализовать manifest миниатюр: {e}"))?;
        let path = self.path_for(&manifest.sha256);
        let part = dir.join("manifest.part");
        {
            use std::io::Write as _;
            let mut file = std::fs::File::create(&part)
                .map_err(|e| format!("не удалось записать manifest миниатюр: {e}"))?;
            file.write_all(&bytes)
                .and_then(|_| file.flush())
                .map_err(|e| format!("не удалось записать manifest миниатюр: {e}"))?;
        }
        std::fs::rename(&part, &path)
            .map_err(|e| format!("не удалось опубликовать manifest миниатюр: {e}"))
    }

    pub fn remove(&self, sha256: &str) -> Result<(), String> {
        let dir = self.dir_for(sha256);
        if !dir.exists() {
            return Ok(());
        }
        if !safe_plain_dir(&dir) {
            return Err("отказ удалять manifest через ссылку/reparse point".into());
        }
        // В каталоге manifest хранятся только наши небольшие файлы. Не
        // используем remove_dir_all, чтобы не затронуть неожиданные вложения.
        for name in ["manifest.json", "manifest.part"] {
            let file = dir.join(name);
            match std::fs::symlink_metadata(&file) {
                Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                    let _ = std::fs::remove_file(&file);
                }
                _ => {}
            }
        }
        std::fs::remove_dir(&dir)
            .map_err(|e| format!("не удалось удалить manifest миниатюр: {e}"))
    }

    pub fn list(&self) -> Vec<ThumbnailManifest> {
        let Ok(entries) = std::fs::read_dir(&self.root) else { return Vec::new() };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !safe_plain_dir(&path) {
                continue;
            }
            let Ok(bytes) = std::fs::read(path.join("manifest.json")) else { continue };
            if let Ok(manifest) = serde_json::from_slice::<ThumbnailManifest>(&bytes) {
                if manifest.version == THUMBNAIL_SCHEMA_VERSION {
                    out.push(manifest);
                }
            }
        }
        out
    }
}
/// Один элемент подготовленного комплекта: сколько миниатюр реально готово.
pub fn prepared_count(cache: &mut PreviewCache, sha256: &str, expected: u32) -> u32 {
    (1..=expected.max(0))
        .filter(|slide| {
            let key = PreviewKey::new(sha256, *slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            cache.lookup(&key).is_some()
        })
        .count() as u32
}

/// Удалить из preview-cache все миниатюры указанного SHA-256. Полноразмерные
/// Посторонние PNG не затрагиваются: у них другой профиль ключа/расширение.
pub fn remove_preview_thumbnails(
    cache: &mut PreviewCache,
    sha256: &str,
) -> Result<(usize, usize), String> {
    let prefix = format!("{}-s", sha256.to_ascii_lowercase());
    let mut removed = 0;
    let mut remaining = 0;
    let mut stack = vec![cache.root().to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!("не удалось прочитать каталог кэша: {error}"));
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if safe_plain_dir(&path) {
                    stack.push(path);
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let matches = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&prefix))
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg"));
            if !matches {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => remaining += 1,
            }
        }
    }
    Ok((removed, remaining))
}

/// Узнать SHA-256 из строгого имени миниатюры Presentator:
/// `<64 hex>-s00001-320x180-v2.jpg`. Посторонние PNG не совпадают с этим ключом.
pub fn thumbnail_sha_from_name(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".jpg")?;
    let (sha, rest) = stem.split_once("-s")?;
    if sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut parts = rest.split('-');
    let slide = parts.next()?;
    let size = parts.next()?;
    let version = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if slide.len() != 5 || !slide.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (width, height) = size.split_once('x')?;
    if width.is_empty()
        || height.is_empty()
        || !width.bytes().all(|byte| byte.is_ascii_digit())
        || !height.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    if version != format!("v{}", PREVIEW_CACHE_VERSION) {
        return None;
    }
    Some(sha.to_ascii_lowercase())
}

/// Удалить собственные JPEG-миниатюры, чей SHA не входит в `keep` и для
/// которых нет manifest. Возвращает `(удалено, осталось_из_ошибочных)`.
pub fn cleanup_orphan_thumbnails(
    root: &Path,
    keep: &HashSet<String>,
) -> Result<(usize, usize), String> {
    let mut removed = 0;
    let mut remaining = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!("не удалось прочитать кэш миниатюр: {error}"));
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if safe_plain_dir(&path) {
                    stack.push(path);
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(sha) = thumbnail_sha_from_name(name) else { continue };
            if keep.contains(&sha) {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => remaining += 1,
            }
        }
    }
    Ok((removed, remaining))
}

/// Проверка, что готовый комплект относится к ожидаемому формату и количеству.
pub fn manifest_complete_for(
    manifest: &ThumbnailManifest,
    kind: &str,
    sha256: &str,
    expected: u32,
) -> bool {
    manifest.complete
        && manifest.expected == expected
        && manifest.completed >= expected
        && manifest.kind.eq_ignore_ascii_case(kind)
        && manifest.sha256.eq_ignore_ascii_case(sha256)
}

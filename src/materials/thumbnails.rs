//! FIX №6.5.7: постоянные подготовленные миниатюры и единая идентичность
//! содержимого материалов Controller.
//!
//! Миниатюры хранятся в существующем `preview-cache`, а manifest — в отдельной
//! служебной папке профиля. Manifest не является источником изображений: он
//! лишь описывает полноту комплекта. Сами JPEG/PNG проверяются по наличию и
//! размеру через `PreviewCache`.

use crate::storage::profile;
use crate::materials::preview::{PreviewCache, PreviewKey, PREVIEW_CACHE_VERSION, THUMB_SIZE};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const THUMBNAIL_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ThumbnailManifest {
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

fn now_ms() -> u128 {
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

pub(crate) struct ThumbnailStore {
    root: PathBuf,
}

impl ThumbnailStore {
    pub fn open() -> Result<Self, String> {
        let root = profile::data_dir()
            .join("cache")
            .join("thumbnails")
            .join(format!("v{THUMBNAIL_SCHEMA_VERSION}"));
        Self::open_at(root)
    }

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MaterialIdentity {
    pub sha256: String,
    pub size: u64,
    pub fingerprint: Option<(u64, SystemTime)>,
}

#[derive(Clone)]
struct IdentityJob {
    item_id: u64,
    path: PathBuf,
    request_id: u64,
    cancel: Arc<AtomicBool>,
    before: Option<(u64, SystemTime)>,
}

/// Подтверждённый SHA-256 содержимого по item_id. Хеш пути/размера/mtime здесь
/// не используется как SHA: он только проверяет, что файл не изменился между
/// запросом и результатом worker.
#[derive(Default)]
pub(crate) struct MaterialIdentityBook {
    entries: HashMap<u64, (PathBuf, MaterialIdentity)>,
    pending: Option<IdentityJob>,
    seq: u64,
}

impl MaterialIdentityBook {
    pub fn get(&mut self, item_id: u64, path: &Path) -> Option<MaterialIdentity> {
        let current = crate::materials::preview_app::preview_material_fingerprint(path);
        let stale = self.entries.get(&item_id).is_some_and(|(known_path, identity)| {
            known_path != path || identity.fingerprint != current
        });
        if stale {
            self.entries.remove(&item_id);
        }
        self.entries
            .get(&item_id)
            .filter(|(known_path, _)| known_path == path)
            .map(|(_, identity)| identity.clone())
    }

    pub fn seed(&mut self, item_id: u64, path: &Path, sha256: &str, size: u64) -> bool {
        if sha256.len() != 64 {
            return false;
        }
        let fingerprint = crate::materials::preview_app::preview_material_fingerprint(path);
        if fingerprint.is_none() {
            return false;
        }
        self.entries.insert(
            item_id,
            (
                path.to_path_buf(),
                MaterialIdentity {
                    sha256: sha256.to_ascii_lowercase(),
                    size,
                    fingerprint,
                },
            ),
        );
        crate::jlog!(
            "[Thumbnails] MATERIAL_CONTENT_IDENTITY_CONFIRMED item={item_id} sha={}",
            &sha256[..sha256.len().min(12)]
        );
        true
    }

    pub fn request(
        &mut self,
        worker: &mut crate::materials::preview::PreviewWorker,
        item_id: u64,
        path: &Path,
    ) -> bool {
        self.request_tracked(worker, item_id, path).is_some()
    }

    /// Как `request`, но возвращает request_id, чтобы прикладной adapter мог
    /// связать поздний hash result с MaterialId+generation.
    pub fn request_tracked(
        &mut self,
        worker: &mut crate::materials::preview::PreviewWorker,
        item_id: u64,
        path: &Path,
    ) -> Option<u64> {
        if self.get(item_id, path).is_some() {
            return None;
        }
        if let Some(pending) = &self.pending {
            if pending.item_id == item_id && pending.path == path {
                return None;
            }
            // Один hash worker: не отменяем уже начатую проверку, иначе список
            // из нескольких материалов бесконечно перезапускал бы хеширование.
            return None;
        }
        let fingerprint = crate::materials::preview_app::preview_material_fingerprint(path);
        if fingerprint.is_none() {
            return None;
        }
        self.seq = self.seq.wrapping_add(1).max(1);
        let request_id = self.seq | (1u64 << 62);
        let cancel = Arc::new(AtomicBool::new(false));
        if !worker.hash(request_id, path.to_path_buf(), cancel.clone()) {
            return None;
        }
        self.pending = Some(IdentityJob {
            item_id,
            path: path.to_path_buf(),
            request_id,
            cancel,
            before: fingerprint,
        });
        crate::jlog!(
            "[Thumbnails] MATERIAL_CONTENT_IDENTITY_REQUESTED item={item_id} request={request_id}"
        );
        Some(request_id)
    }

    pub fn on_hash(
        &mut self,
        request_id: u64,
        path: &Path,
        result: Result<String, String>,
    ) -> Option<u64> {
        let pending = self.pending.as_ref()?;
        if pending.request_id != request_id || pending.path != path {
            return None;
        }
        let pending = self.pending.take()?;
        match result {
            Ok(sha) if sha.len() == 64 => {
                let after = crate::materials::preview_app::preview_material_fingerprint(path);
                if pending.before != after {
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_CONTENT_CHANGED item={} request={request_id}",
                        pending.item_id
                    );
                    return None;
                }
                let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
                self.entries.insert(
                    pending.item_id,
                    (
                        path.to_path_buf(),
                        MaterialIdentity {
                            sha256: sha.to_ascii_lowercase(),
                            size,
                            fingerprint: after,
                        },
                    ),
                );
                crate::jlog!(
                    "[Thumbnails] MATERIAL_CONTENT_IDENTITY_CONFIRMED item={} sha={}",
                    pending.item_id,
                    &sha[..sha.len().min(12)]
                );
                Some(pending.item_id)
            }
            Ok(_) => {
                crate::jlog!(
                    "[Thumbnails] MATERIAL_CONTENT_IDENTITY_REJECTED item={} reason=bad_sha",
                    pending.item_id
                );
                None
            }
            Err(error) => {
                crate::jlog!(
                    "[Thumbnails] MATERIAL_CONTENT_IDENTITY_REJECTED item={} error={error}",
                    pending.item_id
                );
                None
            }
        }
    }

    pub fn remove(&mut self, item_id: u64) {
        self.entries.remove(&item_id);
        if self.pending.as_ref().is_some_and(|job| job.item_id == item_id) {
            if let Some(job) = self.pending.take() {
                job.cancel.store(true, Ordering::SeqCst);
            }
        }
    }
}

/// Один элемент подготовленного комплекта: сколько миниатюр реально готово.
pub(crate) fn prepared_count(cache: &mut PreviewCache, sha256: &str, expected: u32) -> u32 {
    (1..=expected.max(0))
        .filter(|slide| {
            let key = PreviewKey::new(sha256, *slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            cache.lookup(&key).is_some()
        })
        .count() as u32
}

pub(crate) fn thumbnail_cache_path() -> PathBuf {
    #[cfg(test)]
    {
        // Тесты не должны сканировать и очищать рабочий кэш пользователя.
        std::env::temp_dir()
            .join("presentator-tests")
            .join("preview-cache")
    }
    #[cfg(not(test))]
    {
        crate::materials::preview::cache_dir_for_profile()
    }
}

/// Удалить из preview-cache все миниатюры указанного SHA-256. Полноразмерные
/// Raster PNG не затрагиваются: у них другой профиль ключа/расширение.
pub(crate) fn remove_preview_thumbnails(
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
/// `<64 hex>-s00001-320x180-v2.jpg`. Raster PNG и прочие файлы не совпадают.
pub(crate) fn thumbnail_sha_from_name(name: &str) -> Option<String> {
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
    if version != format!("v{}", crate::materials::preview::PREVIEW_CACHE_VERSION) {
        return None;
    }
    Some(sha.to_ascii_lowercase())
}

/// Удалить собственные JPEG-миниатюры, чей SHA не входит в `keep` и для
/// которых нет manifest. Возвращает `(удалено, осталось_из_ошибочных)`.
pub(crate) fn cleanup_orphan_thumbnails(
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
pub(crate) fn manifest_complete_for(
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("presentator-tests").join(format!(
            "thumbnails-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn manifest_roundtrip_requires_complete_expected_files() {
        let root = temp_root("manifest");
        let store = ThumbnailStore::open_at(&root).unwrap();
        let sha = "a".repeat(64);
        let mut manifest = ThumbnailManifest::new(
            &sha,
            4096,
            "pptx",
            Path::new("C:\\deck.pptx"),
            12,
        );
        manifest.completed = 12;
        manifest.complete = true;
        store.save(&manifest).unwrap();
        let loaded = store.load(&sha).expect("manifest");
        assert_eq!(loaded, manifest);
        assert!(manifest_complete_for(&loaded, "pptx", &sha, 12));
        assert!(!manifest_complete_for(&loaded, "pdf", &sha, 12));
        assert!(!manifest_complete_for(&loaded, "pptx", &sha, 13));
        assert_eq!(store.list().len(), 1);
        store.remove(&sha).unwrap();
        assert!(store.load(&sha).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn metadata_hash_is_not_published_as_material_sha() {
        let dir = temp_root("identity");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deck.pptx");
        std::fs::write(&path, b"real presentation bytes").unwrap();
        let expected = crate::fleet::transfer::sha256_file_cancellable(
            &path,
            &AtomicBool::new(false),
        )
        .unwrap();
        let (tx, rx) = mpsc::channel();
        let mut worker = crate::materials::preview::PreviewWorker::new(tx, || {});
        let mut book = MaterialIdentityBook::default();
        assert!(book.request(&mut worker, 7, &path));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::engines::pdf::render::Out::PreviewHash {
                    request_id,
                    path: worker_path,
                    result,
                }) => {
                    assert_eq!(worker_path, path);
                    let item = book.on_hash(request_id, &worker_path, result);
                    assert_eq!(item, Some(7));
                    break;
                }
                Ok(_) => continue,
                Err(error) => panic!("hash result timeout: {error}"),
            }
        }
        let identity = book.get(7, &path).expect("confirmed identity");
        assert_eq!(identity.sha256, expected);
        assert_eq!(identity.size, 23);
        // Хеш метаданных не совпадает с настоящим SHA и не мог быть источником
        // подтверждённой идентичности.
        assert_ne!(identity.sha256, "0".repeat(64));
        worker.stop();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_thumbnail_cache_is_isolated_from_working_profile() {
        let path = thumbnail_cache_path();
        let expected = std::env::temp_dir().join("presentator-tests").join("preview-cache");
        assert_eq!(path, expected, "unit-тесты не используют рабочий кэш профиля");
    }

    #[test]
    fn removal_scan_removes_only_matching_sha_thumbnails() {
        let root = temp_root("remove-sha");
        let mut cache =
            crate::materials::preview::PreviewCache::open_with_limits(&root, u64::MAX, usize::MAX).unwrap();
        let keep = crate::materials::preview::PreviewKey::new(
            &"b".repeat(64),
            1,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        let remove = crate::materials::preview::PreviewKey::new(
            &"a".repeat(64),
            1,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        for key in [&keep, &remove] {
            let path = cache.prepare_path(key).unwrap();
            std::fs::write(path, b"jpeg").unwrap();
        }
        assert_eq!(
            remove_preview_thumbnails(&mut cache, &"a".repeat(64)).unwrap(),
            (1, 0)
        );
        assert!(cache.path(&keep).exists());
        assert!(!cache.path(&remove).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn partial_removal_reports_remaining_and_can_be_retried() {
        let root = temp_root("remove-partial");
        let mut cache =
            crate::materials::preview::PreviewCache::open_with_limits(&root, u64::MAX, usize::MAX).unwrap();
        let sha = "c".repeat(64);
        let first = crate::materials::preview::PreviewKey::new(
            &sha,
            1,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        let second = crate::materials::preview::PreviewKey::new(
            &sha,
            2,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        for key in [&first, &second] {
            let path = cache.prepare_path(key).unwrap();
            std::fs::write(path, b"jpeg").unwrap();
        }
        let locked = cache.path(&second);
        // Держим файл без FILE_SHARE_DELETE, чтобы удаление временно не удалось.
        let hold = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&locked)
                .unwrap()
        };
        let (removed, remaining) = remove_preview_thumbnails(&mut cache, &sha).unwrap();
        assert_eq!((removed, remaining), (1, 1));
        assert!(locked.exists(), "занятый файл сохраняется для повтора");
        drop(hold);
        assert_eq!(
            remove_preview_thumbnails(&mut cache, &sha).unwrap(),
            (1, 0)
        );
        assert!(!locked.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn orphan_jpeg_scan_removes_only_known_own_names() {
        let root = temp_root("orphan-jpeg");
        let cache =
            crate::materials::preview::PreviewCache::open_with_limits(&root, u64::MAX, usize::MAX).unwrap();
        let keep_sha = "b".repeat(64);
        let orphan_sha = "a".repeat(64);
        for sha in [&keep_sha, &orphan_sha] {
            let key = crate::materials::preview::PreviewKey::new(
                sha,
                1,
                crate::materials::preview::THUMB_SIZE,
                crate::materials::preview::PREVIEW_CACHE_VERSION,
            );
            let path = cache.prepare_path(&key).unwrap();
            std::fs::write(&path, b"jpeg").unwrap();
        }
        // Чужой JPEG с нестрогим именем остаётся.
        let foreign = cache.root().join("foreign.jpg");
        std::fs::write(&foreign, b"user file").unwrap();
        let mut keep = HashSet::new();
        keep.insert(keep_sha);
        let (removed, remaining) = cleanup_orphan_thumbnails(cache.root(), &keep).unwrap();
        assert_eq!((removed, remaining), (1, 0));
        assert!(foreign.exists(), "чужой файл не удаляется");
        let keep_key = crate::materials::preview::PreviewKey::new(
            &"b".repeat(64),
            1,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        assert!(cache.path(&keep_key).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn thumbnail_name_parser_accepts_only_strict_schema() {
        let sha = "a".repeat(64);
        assert_eq!(
            thumbnail_sha_from_name(&format!("{sha}-s00001-320x180-v2.jpg")),
            Some(sha.clone())
        );
        assert!(thumbnail_sha_from_name(&format!("{sha}-s00001-320x180-v2.png")).is_none());
        assert!(thumbnail_sha_from_name(&format!("{sha}-s1-320x180-v2.jpg")).is_none());
        assert!(thumbnail_sha_from_name(&format!("{sha}-raster-1920x1080-png-v1.png")).is_none());
        assert!(thumbnail_sha_from_name("foreign.jpg").is_none());
    }

    #[test]
    fn identity_is_rejected_when_source_changes_between_request_and_result() {
        let dir = temp_root("identity-change");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deck.pptx");
        std::fs::write(&path, b"first").unwrap();
        let (tx, rx) = mpsc::channel();
        let mut worker = crate::materials::preview::PreviewWorker::new(tx, || {});
        let mut book = MaterialIdentityBook::default();
        assert!(book.request(&mut worker, 9, &path));
        // Изменяем файл до получения результата worker'а (в тесте гонка
        // управляемая, поэтому проверяем обе допустимые ветки).
        std::fs::write(&path, b"second version").unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::engines::pdf::render::Out::PreviewHash {
                    request_id,
                    path: worker_path,
                    result,
                }) => {
                    book.on_hash(request_id, &worker_path, result);
                    break;
                }
                Ok(_) => continue,
                Err(error) => panic!("hash result timeout: {error}"),
            }
        }
        assert!(book.get(9, &path).is_none(), "изменённый файл не подтверждается");
        worker.stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}



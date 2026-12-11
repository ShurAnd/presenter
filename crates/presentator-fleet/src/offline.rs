//! 6.9: офлайн-пакет материалов `.presentatorpack`.
//!
//! Пакет — обычный ZIP с версионированным `manifest.json` и объектами
//! `objects/<sha256>.<ext>`. В нём нет токенов, сертификатов, настроек
//! Controller/Agent и пользовательских данных: только материалы и Raster-
//! метаданные. Agent импортирует объекты в существующий Fleet Cache, после
//! чего штатные FileOffer/Cached находят их без специального протокола.

use super::protocol::FileMeta;
use super::raster::RasterSlideMetadata;
use super::transfer::{
    self, sha256_file_cancellable, SharedCache, MAX_CACHE_BYTES, MAX_FILE_BYTES,
};
use presentator_core::material::MaterialKind;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Окончательное расширение пакета.
pub const PACK_EXTENSION: &str = "presentatorpack";
pub const PACK_MANIFEST_NAME: &str = "manifest.json";
pub const PACK_FORMAT: &str = "presentator.material-pack";
pub const PACK_FORMAT_VERSION: u32 = 1;
pub const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_PACK_ENTRIES: usize = 20_000;
pub const MAX_PACK_TOTAL_BYTES: u64 = MAX_CACHE_BYTES;

const COPY_BUFFER: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackMaterial {
    pub name: String,
    pub kind: MaterialKind,
    pub size: u64,
    pub sha256: String,
    /// Относительный путь объекта внутри ZIP: `objects/<sha256>.<ext>`.
    pub object: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackRasterSlide {
    pub metadata: RasterSlideMetadata,
    pub object: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackRasterSet {
    pub presentation_sha256: String,
    pub profile: String,
    pub export_version: u32,
    pub total_slides: u32,
    pub slides: Vec<PackRasterSlide>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackManifest {
    pub format: String,
    pub version: u32,
    pub package_id: String,
    pub created_at: String,
    #[serde(default)]
    pub materials: Vec<PackMaterial>,
    #[serde(default)]
    pub raster: Vec<PackRasterSet>,
}

impl PackManifest {
    fn object_map(&self) -> Result<BTreeMap<String, PackObject>, String> {        let mut objects = BTreeMap::new();
        for material in &self.materials {
            validate_material(material)?;
            insert_object(
                &mut objects,
                &material.object,
                &material.sha256,
                material.size,
                &material.name,
            )?;
        }
        for set in &self.raster {
            validate_raster_set(set)?;
            let source = self
                .materials
                .iter()
                .find(|material| material.sha256.eq_ignore_ascii_case(&set.presentation_sha256))
                .ok_or_else(|| {
                    format!(
                        "растровые слайды относятся к отсутствующей презентации {}",
                        &set.presentation_sha256[..12.min(set.presentation_sha256.len())]
                    )
                })?;
            if source.kind != MaterialKind::PowerPoint {
                return Err("растровые слайды относятся не к PowerPoint".into());
            }
            for slide in &set.slides {
                insert_object(
                    &mut objects,
                    &slide.object,
                    &slide.metadata.image_sha256,
                    slide.metadata.image_size,
                    "слайд.png",
                )?;
            }
        }
        if objects.is_empty() {
            return Err("пакет не содержит материалов".into());
        }
        Ok(objects)
    }

    /// Строгая проверка манифеста без обращения к ZIP. Используется и при
    /// импорте до выделения дискового пространства.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != PACK_FORMAT {
            return Err("неизвестный формат пакета".into());
        }
        if self.version != PACK_FORMAT_VERSION {
            return Err(format!(
                "неподдерживаемая версия пакета {} (ожидается {})",
                self.version, PACK_FORMAT_VERSION
            ));
        }
        if self.package_id.is_empty()
            || self.package_id.len() > 128
            || !self
                .package_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("некорректный идентификатор пакета".into());
        }
        if self.created_at.is_empty() || self.created_at.len() > 64 {
            return Err("некорректная дата создания пакета".into());
        }
        let objects = self.object_map()?;
        let total: u64 = objects
            .values()
            .map(|object| object.size)
            .fold(0u64, u64::saturating_add);
        if total > MAX_PACK_TOTAL_BYTES {
            return Err("пакет превышает допустимый суммарный размер".into());
        }
        Ok(())
    }
}

fn validate_material(material: &PackMaterial) -> Result<(), String> {
    if !safe_name(&material.name) {
        return Err("некорректное имя материала в пакете".into());
    }
    let Some(kind) = MaterialKind::from_name(&material.name) else {
        return Err(format!("неподдерживаемый материал: {}", material.name));
    };
    if kind != material.kind {
        return Err(format!("тип материала не совпадает с именем: {}", material.name));
    }
    if !kind.has_remote_runtime() {
        return Err(format!("материал не поддерживается удалённым показом: {}", material.name));
    }
    if material.size == 0 || material.size > MAX_FILE_BYTES {
        return Err(format!("недопустимый размер материала: {}", material.name));
    }
    if !valid_sha(&material.sha256) {
        return Err(format!("некорректный SHA-256 материала: {}", material.name));
    }
    let object = safe_object_path(&material.object, &material.sha256)?;
    if !is_allowed_object_ext(&object.1) {
        return Err(format!("недопустимое расширение объекта: {}", material.object));
    }
    Ok(())
}

fn validate_raster_set(set: &PackRasterSet) -> Result<(), String> {
    if !valid_sha(&set.presentation_sha256) {
        return Err("некорректный SHA-256 исходной презентации Raster".into());
    }
    if set.total_slides == 0 || set.slides.len() > set.total_slides as usize {
        return Err("некорректное количество растровых слайдов".into());
    }
    let mut seen = HashSet::new();
    for slide in &set.slides {
        slide.metadata.validate()?;
        if !slide.metadata.presentation_sha256.eq_ignore_ascii_case(&set.presentation_sha256)
            || slide.metadata.profile != set.profile
            || slide.metadata.export_version != set.export_version
            || slide.metadata.total_slides != set.total_slides
            || slide.metadata.slide == 0
            || slide.metadata.slide > set.total_slides
        {
            return Err("Raster-метаданные не согласованы с набором пакета".into());
        }
        if !seen.insert(slide.metadata.slide) {
            return Err("повторяющийся растровый слайд в пакете".into());
        }
        let object = safe_object_path(&slide.object, &slide.metadata.image_sha256)?;
        if object.1 != "png" {
            return Err("растровый объект должен быть PNG".into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct PackObject {
    sha: String,
    size: u64,
    ext: String,
    name: String,
}

fn insert_object(
    objects: &mut BTreeMap<String, PackObject>,
    object: &str,
    sha: &str,
    size: u64,
    name: &str,
) -> Result<(), String> {
    let (sha, ext) = safe_object_path(object, sha)?;
    if size == 0 || size > MAX_FILE_BYTES {
        return Err("недопустимый размер объекта пакета".into());
    }
    let canonical = format!("objects/{sha}.{ext}");
    if let Some(existing) = objects.get(&canonical) {
        if existing.sha != sha || existing.size != size || existing.ext != ext {
            return Err(format!("конфликт объекта {}", &sha[..12]));
        }
        return Ok(());
    }
    if objects
        .values()
        .any(|existing| existing.sha == sha)
    {
        return Err(format!("один SHA-256 указан разными объектами: {}", &sha[..12]));
    }
    objects.insert(
        canonical,
        PackObject { sha, size, ext, name: name.to_string() },
    );
    Ok(())
}

fn safe_object_path<'a>(object: &'a str, sha: &str) -> Result<(String, String), String> {
    if !valid_sha(sha) {
        return Err("некорректный SHA-256 объекта пакета".into());
    }
    let sha = sha.to_ascii_lowercase();
    let prefix = format!("objects/{sha}.");
    let Some(ext) = object.strip_prefix(&prefix) else {
        return Err(format!("недопустимый путь объекта: {object}"));
    };
    if !is_simple_ext(ext) {
        return Err(format!("недопустимое расширение объекта: {object}"));
    }
    Ok((sha, ext.to_ascii_lowercase()))
}

fn is_allowed_object_ext(ext: &str) -> bool {
    MaterialKind::ALL
        .iter()
        .flat_map(|kind| kind.extensions())
        .any(|allowed| allowed.eq_ignore_ascii_case(ext))
        || ext.eq_ignore_ascii_case("png")
}

fn is_simple_ext(ext: &str) -> bool {
    !ext.is_empty()
        && ext.len() <= 16
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_sha(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0', '\r', '\n'])
        && !name.chars().any(|c| c.is_control())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportPhase {
    Preparing,
    Hashing,
    Raster,
    Packaging,
    Verifying,
    Done,
}

impl ExportPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "подготовка материалов",
            Self::Hashing => "вычисление контрольных сумм",
            Self::Raster => "подготовка растровых слайдов",
            Self::Packaging => "упаковка",
            Self::Verifying => "проверка",
            Self::Done => "завершено",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub phase: ExportPhase,
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ExportMaterial {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ExportRasterSet {
    pub profile: String,
    pub export_version: u32,
    pub total_slides: u32,
    pub slides: Vec<(RasterSlideMetadata, PathBuf)>,
}

#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub materials: Vec<ExportMaterial>,
    pub raster: Vec<ExportRasterSet>,
    /// Предупреждения анализа PPTX (внешние зависимости и т.п.).
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub path: PathBuf,
    pub bytes: u64,
    pub materials: usize,
    pub objects: usize,
    pub raster_slides: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ExportEvent {
    Progress(ExportProgress),
    Finished(Result<ExportSummary, String>),
}

pub struct ExportJob {
    pub rx: std::sync::mpsc::Receiver<ExportEvent>,
    pub cancel: Arc<AtomicBool>,
    pub done: Arc<AtomicBool>,
}

/// Состояние диалога и фонового экспорта Controller.
pub struct ExportUi {
    pub dialog: bool,
    pub selected: HashSet<u64>,
    pub include_original: bool,
    pub include_raster: bool,
    pub pending: Option<PendingExport>,
    pub job: Option<ExportJob>,
    pub progress: Option<ExportProgress>,
    pub status: String,
    pub error: Option<String>,
    pub summary: Option<ExportSummary>,
    /// Прикладные предупреждения о внешних зависимостях.
    pub warnings: Vec<String>,
    /// Terminal result, который не удалось доставить в runtime с первого раза
    /// (bounded retry; не теряется после удаления job handle).
    pub pending_terminal: Option<(u64, Result<ExportSummary, String>)>,
}

pub struct PendingExport {
    pub destination: PathBuf,
    pub materials: Vec<ExportMaterial>,
    pub warnings: Vec<String>,
    pub raster_ids: Vec<u64>,
    pub current_raster: Option<u64>,
    pub raster_sets: Vec<ExportRasterSet>,
}

impl Default for ExportUi {
    fn default() -> Self {
        Self {
            dialog: false,
            selected: HashSet::new(),
            include_original: true,
            include_raster: false,
            pending: None,
            job: None,
            progress: None,
            status: String::new(),
            error: None,
            summary: None,
            warnings: Vec::new(),
            pending_terminal: None,
        }
    }
}

impl ExportUi {
    pub fn open(&mut self, items: impl Iterator<Item = u64>) {
        self.dialog = true;
        self.selected = items.collect();
        self.include_original = true;
        self.include_raster = false;
        self.error = None;
        self.summary = None;
        self.warnings.clear();
        self.status.clear();
    }

    pub fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::SeqCst);
            self.status = "отмена экспорта…".into();
        } else {
            self.pending = None;
            self.status = "экспорт отменён".into();
        }
    }
}

/// Фоновый экспорт. GUI получает компактный прогресс и итог, отмена
/// проверяется между блоками; финальный файл появляется только после проверки.
pub fn start_export(destination: PathBuf, request: ExportRequest) -> ExportJob {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let cancel_worker = cancel.clone();
    let done_worker = done.clone();
    let done_fallback = done.clone();
    let progress_tx = tx.clone();
    let spawn = std::thread::Builder::new()
        .name("offline-export".into())
        .spawn(move || {
            let mut progress = |progress: ExportProgress| {
                let _ = progress_tx.send(ExportEvent::Progress(progress));
            };
            let result = export_pack(&destination, &request, &cancel_worker, &mut progress);
            done_worker.store(true, Ordering::SeqCst);
            let _ = tx.send(ExportEvent::Finished(result));
        });
    if spawn.is_err() {
        done_fallback.store(true, Ordering::SeqCst);
    }
    ExportJob { rx, cancel, done }
}

struct HashedMaterial {
    name: String,
    kind: MaterialKind,
    sha: String,
    size: u64,
    path: PathBuf,
}

struct RasterObject {
    size: u64,
    ext: String,
    path: PathBuf,
}

/// Экспорт потоковый: исходные файлы не загружаются целиком в память.
/// Сначала вычисляется SHA-256, затем объект ещё раз читается в ZIP с
/// повторной проверкой хэша. Изменение исходника отменяет публикацию.
pub fn export_pack(
    destination: &Path,
    request: &ExportRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(ExportProgress),
) -> Result<ExportSummary, String> {
    let total = request.materials.len().saturating_add(
        request.raster.iter().map(|set| set.slides.len()).sum::<usize>(),
    );
    progress(ExportProgress {
        phase: ExportPhase::Preparing,
        done: 0,
        total,
        bytes: 0,
        message: "проверка исходных материалов".into(),
    });
    if request.materials.is_empty() && request.raster.is_empty() {
        return Err("не выбраны материалы для экспорта".into());
    }
    let Some(parent) = destination.parent() else {
        return Err("некорректный путь пакета".into());
    };
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("не удалось создать каталог пакета: {e}"))?;
    let temp = temp_pack_path(destination);
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .open(&temp)
        .map_err(|e| format!("не удалось создать временный пакет: {e}"))?;
    let result = export_to_writer(file, &temp, request, cancel, total, progress);
    match result {
        Ok(summary) => {
            if destination.exists() {
                std::fs::remove_file(destination)
                    .map_err(|e| format!("не удалось заменить прежний пакет: {e}"))?;
            }
            std::fs::rename(&temp, destination)
                .map_err(|e| format!("не удалось опубликовать пакет: {e}"))?;
            progress(ExportProgress {
                phase: ExportPhase::Done,
                done: total,
                total,
                bytes: summary.bytes,
                message: "пакет готов".into(),
            });
            Ok(ExportSummary {
                path: destination.to_path_buf(),
                bytes: summary.bytes,
                materials: summary.materials,
                objects: summary.objects,
                raster_slides: summary.raster_slides,
                warnings: request.warnings.clone(),
            })
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
    }
}

struct WrittenSummary {
    bytes: u64,
    materials: usize,
    objects: usize,
    raster_slides: usize,
}

fn export_to_writer(
    file: File,
    temp: &Path,
    request: &ExportRequest,
    cancel: &AtomicBool,
    total_items: usize,
    progress: &mut dyn FnMut(ExportProgress),
) -> Result<WrittenSummary, String> {
    let mut zip = ZipWriter::new(file);
    let mut hashed = Vec::new();
    let mut bytes = 0u64;
    for material in &request.materials {
        check_cancel(cancel)?;
        let kind = MaterialKind::from_name(&material.name)
            .ok_or_else(|| format!("неподдерживаемый материал: {}", material.name))?;
        if !kind.has_remote_runtime() {
            return Err(format!("материал не поддерживается удалённым показом: {}", material.name));
        }
        let meta = std::fs::symlink_metadata(&material.path)
            .map_err(|e| format!("материал недоступен: {}: {e}", material.name))?;
        if !meta.file_type().is_file() {
            return Err(format!("материал не является обычным файлом: {}", material.name));
        }
        if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
            return Err(format!("недопустимый размер материала: {}", material.name));
        }
        let sha = sha256_file_cancellable(&material.path, cancel)
            .map_err(|e| format!("{}: {e}", material.name))?;
        let after = std::fs::metadata(&material.path)
            .map_err(|e| format!("материал исчез во время экспорта: {}: {e}", material.name))?;
        if after.len() != meta.len() || after.modified().ok() != meta.modified().ok() {
            return Err(format!("материал изменился во время экспорта: {}", material.name));
        }
        bytes = bytes.saturating_add(meta.len());
        progress(ExportProgress {
            phase: ExportPhase::Hashing,
            done: hashed.len() + 1,
            total: total_items,
            bytes,
            message: format!("SHA-256: {}", material.name),
        });
        hashed.push(HashedMaterial {
            name: material.name.clone(),
            kind,
            sha,
            size: meta.len(),
            path: material.path.clone(),
        });
    }

    let material_by_sha: HashMap<String, &HashedMaterial> = hashed
        .iter()
        .map(|material| (material.sha.clone(), material))
        .collect();
    let mut objects: BTreeMap<String, RasterObject> = BTreeMap::new();
    for material in &hashed {
        let ext = safe_ext(&material.name);
        insert_source_object(
            &mut objects,
            &material.sha,
            material.size,
            ext,
            &material.path,
        )?;
    }
    let mut manifest_sets = Vec::new();
    let mut raster_done = 0usize;
    for set in &request.raster {
        check_cancel(cancel)?;
        let mut slides = Vec::new();
        let mut seen = HashSet::new();
        for (metadata, path) in &set.slides {
            check_cancel(cancel)?;
            metadata.validate()?;
            if metadata.profile != set.profile
                || metadata.export_version != set.export_version
                || metadata.total_slides != set.total_slides
            {
                return Err("Raster-метаданные не согласованы с запросом экспорта".into());
            }
            if !seen.insert(metadata.slide) {
                return Err("повторяющийся растровый слайд".into());
            }
            let Some(material) = material_by_sha.get(&metadata.presentation_sha256.to_ascii_lowercase())
            else {
                return Err("растровые слайды относятся к презентации вне выбранных материалов".into());
            };
            if material.kind != MaterialKind::PowerPoint {
                return Err("растровые слайды относятся не к PowerPoint".into());
            }
            let meta = std::fs::symlink_metadata(path)
                .map_err(|e| format!("растровый слайд недоступен: {e}"))?;
            if !meta.file_type().is_file() || meta.len() != metadata.image_size {
                return Err("размер растрового слайда не совпадает с метаданными".into());
            }
            let sha = sha256_file_cancellable(path, cancel)
                .map_err(|e| format!("растровый слайд: {e}"))?;
            if !sha.eq_ignore_ascii_case(&metadata.image_sha256) {
                return Err("SHA-256 растрового слайда не совпадает с метаданными".into());
            }
            bytes = bytes.saturating_add(meta.len());
            raster_done += 1;
            progress(ExportProgress {
                phase: ExportPhase::Raster,
                done: hashed.len().saturating_add(raster_done),
                total: total_items,
                bytes,
                message: format!("слайд {}", metadata.slide),
            });
            insert_source_object(&mut objects, &sha, meta.len(), "png".into(), path)?;
            let ext = objects
                .get(&sha.to_ascii_lowercase())
                .map(|object| object.ext.as_str())
                .unwrap_or("png");
            let object = format!("objects/{}.{}", sha.to_ascii_lowercase(), ext);
            slides.push(PackRasterSlide { metadata: metadata.clone(), object });
        }
        slides.sort_by_key(|slide| slide.metadata.slide);
        manifest_sets.push(PackRasterSet {
            presentation_sha256: set
                .slides
                .first()
                .map(|(metadata, _)| metadata.presentation_sha256.to_ascii_lowercase())
                .ok_or_else(|| "пустой набор растровых слайдов".to_string())?,
            profile: set.profile.clone(),
            export_version: set.export_version,
            total_slides: set.total_slides,
            slides,
        });
    }

    let mut materials = Vec::with_capacity(hashed.len());
    for material in &hashed {
        let ext = objects
            .get(&material.sha)
            .map(|object| object.ext.as_str())
            .unwrap_or("bin");
        let object = format!("objects/{}.{}", material.sha, ext);
        materials.push(PackMaterial {
            name: material.name.clone(),
            kind: material.kind,
            size: material.size,
            sha256: material.sha.clone(),
            object,
        });
    }
    let manifest = PackManifest {
        format: PACK_FORMAT.into(),
        version: PACK_FORMAT_VERSION,
        package_id: package_id(),
        created_at: utc_now(),
        materials,
        raster: manifest_sets,
    };
    manifest.validate()?;

    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(true);
    let mut written = 0usize;
    for (sha, object) in &objects {
        check_cancel(cancel)?;
        let entry = format!("objects/{sha}.{}", object.ext);
        zip.start_file(entry.clone(), stored)
            .map_err(|e| format!("не удалось начать объект пакета: {e}"))?;
        let actual = copy_hash(file_path(&object.path)?, &mut zip, cancel, object.size)?;
        if actual != *sha {
            return Err(format!("объект изменился во время упаковки: {}", &sha[..12]));
        }
        written += 1;
        progress(ExportProgress {
            phase: ExportPhase::Packaging,
            done: written,
            total: objects.len(),
            bytes,
            message: format!("объект {} из {}", written, objects.len()),
        });
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("не удалось сериализовать манифест: {e}"))?;
    if manifest_bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("манифест пакета слишком велик".into());
    }
    zip.start_file(
        PACK_MANIFEST_NAME,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| format!("не удалось записать манифест: {e}"))?;
    zip.write_all(&manifest_bytes)
        .map_err(|e| format!("не удалось записать манифест: {e}"))?;
    let file = zip.finish().map_err(|e| format!("не удалось завершить ZIP: {e}"))?;
    drop(file);

    progress(ExportProgress {
        phase: ExportPhase::Verifying,
        done: 0,
        total: 1,
        bytes,
        message: "проверка структуры пакета".into(),
    });
    let file = File::open(temp).map_err(|e| format!("не удалось открыть пакет для проверки: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("пакет повреждён: {e}"))?;
    if archive.has_duplicate_names() {
        return Err("пакет содержит конфликтующие записи".into());
    }
    if archive.len() != objects.len() + 1 {
        return Err("пакет содержит неожиданные записи".into());
    }
    let read_manifest = read_manifest(&mut archive)?;
    if read_manifest != manifest {
        return Err("манифест пакета не совпадает после записи".into());
    }
    for (sha, object) in &objects {
        let name = format!("objects/{sha}.{}", object.ext);
        let entry = archive
            .by_name(&name)
            .map_err(|_| format!("объект отсутствует в пакете: {}", &sha[..12]))?;
        if entry.size() != object.size || entry.encrypted() || entry.is_symlink() {
            return Err("некорректная запись объекта в пакете".into());
        }
    }
    let archive_bytes = std::fs::metadata(temp).map(|meta| meta.len()).unwrap_or(0);
    Ok(WrittenSummary {
        bytes: archive_bytes,
        materials: hashed.len(),
        objects: objects.len(),
        raster_slides: manifest.raster.iter().map(|set| set.slides.len()).sum(),
    })
}

fn file_path(path: &Path) -> Result<File, String> {
    File::open(path).map_err(|e| format!("не удалось открыть объект: {e}"))
}

fn insert_source_object(
    objects: &mut BTreeMap<String, RasterObject>,
    sha: &str,
    size: u64,
    ext: String,
    path: &Path,
) -> Result<(), String> {
    let sha = sha.to_ascii_lowercase();
    if let Some(existing) = objects.get(&sha) {
        if existing.size != size {
            return Err("конфликт размера одинакового SHA-256".into());
        }
        return Ok(());
    }
    objects.insert(
        sha,
        RasterObject { size, ext, path: path.to_path_buf() },
    );
    Ok(())
}

fn copy_hash(
    mut source: File,
    zip: &mut ZipWriter<File>,
    cancel: &AtomicBool,
    expected_size: u64,
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; COPY_BUFFER];
    let mut copied = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("экспорт отменён".into());
        }
        let read = source
            .read(&mut buffer)
            .map_err(|e| format!("ошибка чтения объекта: {e}"))?;
        if read == 0 {
            break;
        }
        copied = copied.saturating_add(read as u64);
        if copied > expected_size {
            return Err("объект вырос во время упаковки".into());
        }
        zip.write_all(&buffer[..read])
            .map_err(|e| format!("ошибка записи пакета: {e}"))?;
        hasher.update(&buffer[..read]);
    }
    if copied != expected_size {
        return Err("объект уменьшился во время упаковки".into());
    }
    Ok(transfer::hex(&hasher.finalize()))
}

fn read_manifest(archive: &mut ZipArchive<File>) -> Result<PackManifest, String> {
    let entry = archive
        .by_name(PACK_MANIFEST_NAME)
        .map_err(|_| "манифест пакета отсутствует".to_string())?;
    if entry.size() > MAX_MANIFEST_BYTES || entry.encrypted() || entry.is_symlink() {
        return Err("недопустимый манифест пакета".into());
    }
    let mut text = String::new();
    if entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_MANIFEST_BYTES
    {
        return Err("манифест пакета слишком велик или повреждён".into());
    }
    let manifest: PackManifest =
        serde_json::from_str(&text).map_err(|e| format!("некорректный манифест пакета: {e}"))?;
    manifest.validate()?;
    Ok(manifest)
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) {
        Err("экспорт отменён".into())
    } else {
        Ok(())
    }
}

fn safe_ext(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .filter(|ext| is_simple_ext(ext))
        .unwrap_or_else(|| "bin".into())
}

fn temp_pack_path(destination: &Path) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("materials.presentatorpack");
    destination.with_file_name(format!(
        ".{name}.{}-{}-{}.part",
        std::process::id(),
        utc_nanos(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

fn package_id() -> String {
    format!(
        "{:016x}{:08x}{:04x}",
        utc_nanos(),
        std::process::id(),
        (utc_nanos() & 0xffff) as u16
    )
}

fn utc_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

// --- 6.9.2: импорт в существующий Fleet Cache -----------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportPhase {
    Reading,
    Copying,
    Verifying,
    Raster,
    Done,
}

impl ImportPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Reading => "чтение",
            Self::Copying => "копирование",
            Self::Verifying => "проверка",
            Self::Raster => "Raster-метаданные",
            Self::Done => "завершено",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImportProgress {
    pub phase: ImportPhase,
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct ImportSummary {
    pub added: usize,
    pub already: usize,
    pub failed: usize,
    pub raster_added: usize,
    pub raster_failed: usize,
    pub bytes: u64,
    pub cancelled: bool,
    pub errors: Vec<String>,
}

impl ImportSummary {
    fn error(&mut self, text: String) {
        if self.errors.len() < 30 {
            self.errors.push(compact_error(&text));
        }
    }
}

/// Импорт одного или нескольких путей: `.presentatorpack` либо отдельные
/// материалы Fleet. Копирование, распаковка и SHA-256 выполняются вне
/// блокировки Cache; публикация — коротко, через существующий индекс.
pub fn import_paths(
    cache: &SharedCache,
    paths: &[PathBuf],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(ImportProgress),
) -> ImportSummary {
    let mut summary = ImportSummary::default();
    for path in paths {
        if cancel.load(Ordering::SeqCst) {
            summary.cancelled = true;
            break;
        }
        let is_pack = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(PACK_EXTENSION));
        let result = if is_pack {
            import_pack(cache, path, cancel, progress, &mut summary)
        } else {
            import_standalone(cache, path, cancel, progress, &mut summary)
        };
        if let Err(error) = result {
            summary.failed += 1;
            summary.error(error);
        }
        if summary.cancelled {
            break;
        }
    }
    progress(ImportProgress {
        phase: ImportPhase::Done,
        done: summary.added + summary.already,
        total: summary.added + summary.already + summary.failed,
        bytes: summary.bytes,
        message: "импорт завершён".into(),
    });
    summary
}

fn import_pack(
    cache: &SharedCache,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(ImportProgress),
    summary: &mut ImportSummary,
) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("пакет недоступен: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("пакет не является обычным файлом".into());
    }
    if meta.len() == 0 || meta.len() > MAX_PACK_TOTAL_BYTES {
        return Err("недопустимый размер пакета".into());
    }
    let file = File::open(path).map_err(|e| format!("не удалось открыть пакет: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("пакет повреждён: {e}"))?;
    if archive.is_empty() {
        return Err("пакет пуст".into());
    }
    if archive.len() > MAX_PACK_ENTRIES {
        return Err("пакет содержит слишком много записей".into());
    }
    if archive.has_duplicate_names() {
        return Err("пакет содержит дублирующиеся записи".into());
    }
    if archive
        .has_overlapping_files()
        .map_err(|e| format!("не удалось проверить структуру пакета: {e}"))?
    {
        return Err("пакет содержит перекрывающиеся записи".into());
    }
    let manifest = read_manifest(&mut archive)?;
    let objects = manifest.object_map()?;
    if archive.len() != objects.len() + 1 {
        return Err("пакет содержит неожиданные записи".into());
    }
    // Проверяем все имена до копирования байтов: абсолютные пути, ../,
    // symlink/reparse, шифрование и несовпадение размеров запрещены.
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| format!("не удалось прочитать запись пакета: {e}"))?;
        if entry.encrypted() || entry.is_symlink() || entry.is_dir() {
            return Err("недопустимый тип записи в пакете".into());
        }
        let Some(name) = entry.enclosed_name() else {
            return Err("недопустимый путь записи в пакете".into());
        };
        let name = name.to_string_lossy().replace('\\', "/");
        if name == PACK_MANIFEST_NAME {
            if entry.size() > MAX_MANIFEST_BYTES {
                return Err("манифест пакета слишком велик".into());
            }
            continue;
        }
        let Some(object) = objects.get(&name) else {
            return Err(format!("неожиданная запись в пакете: {name}"));
        };
        if entry.size() != object.size {
            return Err(format!("размер объекта не совпадает с манифестом: {name}"));
        }
    }

    let total = objects.len();
    let mut done = 0usize;
    let mut stop_for_space = false;
    for (entry_name, object) in &objects {
        let sha = &object.sha;
        if cancel.load(Ordering::SeqCst) {
            summary.cancelled = true;
            return Ok(());
        }
        if stop_for_space {
            summary.failed += 1;
            summary.error("импорт остановлен: недостаточно места в кэше".into());
            continue;
        }
        done += 1;
        progress(ImportProgress {
            phase: ImportPhase::Reading,
            done,
            total,
            bytes: summary.bytes,
            message: format!("{} / {total}", done),
        });
        let existing = {
            let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.cached_candidate(sha, object.size) {
                cache.candidate_path(sha)
            } else {
                None
            }
        };
        if let Some(existing) = existing {
            match transfer::verify_object_file(&existing, sha, object.size, cancel) {
                Ok(true) => {
                    summary.already += 1;
                    continue;
                }
                Ok(false) => {
                    let pinned = {
                        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                        cache.is_pinned(sha)
                    };
                    if pinned {
                        summary.failed += 1;
                        summary.error(format!(
                            "объект {} используется показом; повреждённая копия не заменена",
                            &sha[..12]
                        ));
                        continue;
                    }
                }
                Err(error) => {
                    summary.cancelled = cancel.load(Ordering::SeqCst);
                    if summary.cancelled {
                        return Ok(());
                    }
                    summary.failed += 1;
                    summary.error(format!("{}: {error}", &sha[..12]));
                    continue;
                }
            }
        }
        let entry = archive
            .by_name(entry_name)
            .map_err(|_| format!("объект отсутствует в пакете: {}", &sha[..12]))?;
        if entry.size() != object.size {
            summary.failed += 1;
            summary.error(format!("размер объекта не совпадает: {}", &sha[..12]));
            continue;
        }
        let temp = {
            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.reserve_import(object.size)
        };
        let temp = match temp {
            Ok(temp) => temp,
            Err(error) => {
                summary.failed += 1;
                summary.error(format!("{}: {error}", &sha[..12]));
                if error.contains("кэш заполнен") || error.contains("недостаточно свободного места") {
                    stop_for_space = true;
                }
                continue;
            }
        };
        progress(ImportProgress {
            phase: ImportPhase::Copying,
            done,
            total,
            bytes: summary.bytes,
            message: format!("{} / {total}", done),
        });
        let actual = match copy_reader_verified(entry, &temp, object.size, cancel) {
            Ok(actual) => actual,
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                if cancel.load(Ordering::SeqCst) {
                    summary.cancelled = true;
                    return Ok(());
                }
                summary.failed += 1;
                summary.error(format!("{}: {error}", &sha[..12]));
                continue;
            }
        };
        if !actual.eq_ignore_ascii_case(sha) {
            let _ = std::fs::remove_file(&temp);
            summary.failed += 1;
            summary.error(format!("SHA-256 не совпадает: {}", &sha[..12]));
            continue;
        }
        progress(ImportProgress {
            phase: ImportPhase::Verifying,
            done,
            total,
            bytes: summary.bytes,
            message: format!("{} / {total}", done),
        });
        let published = {
            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.publish_import(
                temp.clone(),
                sha,
                object.size,
                &object.name,
                &object.ext,
            )
        };
        match published {
            Ok(_) => {
                summary.added += 1;
                summary.bytes = summary.bytes.saturating_add(object.size);
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                summary.failed += 1;
                summary.error(format!("{}: {error}", &sha[..12]));
            }
        }
    }

    // Raster-связи регистрируются только после объектов. note_raster сам
    // проверяет наличие PNG и сохраняет существующий RasterManifest.
    for set in &manifest.raster {
        for slide in &set.slides {
            if cancel.load(Ordering::SeqCst) {
                summary.cancelled = true;
                return Ok(());
            }
            let file = FileMeta {
                sha256: slide.metadata.image_sha256.clone(),
                size: slide.metadata.image_size,
                name: format!("slide-{:05}.png", slide.metadata.slide),
            };
            let result = {
                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.note_raster(&file, &slide.metadata)
            };
            match result {
                Ok(()) => summary.raster_added += 1,
                Err(error) => {
                    summary.raster_failed += 1;
                    summary.error(format!(
                        "Raster слайд {}: {error}",
                        slide.metadata.slide
                    ));
                }
            }
        }
    }
    progress(ImportProgress {
        phase: ImportPhase::Raster,
        done: total,
        total,
        bytes: summary.bytes,
        message: "Raster-связи обновлены".into(),
    });
    Ok(())
}

fn import_standalone(
    cache: &SharedCache,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(ImportProgress),
    summary: &mut ImportSummary,
) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "некорректное имя файла".to_string())?
        .to_string();
    if !safe_name(&name) {
        return Err("некорректное имя файла".into());
    }
    let kind = MaterialKind::from_name(&name)
        .filter(|kind| kind.has_remote_runtime())
        .ok_or_else(|| format!("неподдерживаемый материал: {name}"))?;
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("файл недоступен: {e}"))?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
        return Err("недопустимый тип или размер файла".into());
    }
    let size = meta.len();
    progress(ImportProgress {
        phase: ImportPhase::Reading,
        done: 0,
        total: 1,
        bytes: 0,
        message: name.clone(),
    });
    let sha = sha256_file_cancellable(path, cancel).map_err(|e| format!("{name}: {e}"))?;
    let existing = {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.cached_candidate(&sha, size) {
            cache.candidate_path(&sha)
        } else {
            None
        }
    };
    if let Some(existing) = existing {
        match transfer::verify_object_file(&existing, &sha, size, cancel) {
            Ok(true) => {
                summary.already += 1;
                return Ok(());
            }
            Ok(false) => {
                let pinned = {
                    let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.is_pinned(&sha)
                };
                if pinned {
                    return Err(format!(
                        "{name}: объект используется показом; повреждённая копия не заменена"
                    ));
                }
            }
            Err(error) => {
                if cancel.load(Ordering::SeqCst) {
                    summary.cancelled = true;
                    return Ok(());
                }
                return Err(format!("{name}: {error}"));
            }
        }
    }
    let temp = {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.reserve_import(size)
    }
    .map_err(|e| format!("{name}: {e}"))?;
    let source = File::open(path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("файл исчез: {name}: {e}")
    })?;
    progress(ImportProgress {
        phase: ImportPhase::Copying,
        done: 0,
        total: 1,
        bytes: 0,
        message: name.clone(),
    });
    let actual = match copy_reader_verified(source, &temp, size, cancel) {
        Ok(actual) => actual,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            if cancel.load(Ordering::SeqCst) {
                summary.cancelled = true;
                return Ok(());
            }
            return Err(format!("{name}: {error}"));
        }
    };
    if !actual.eq_ignore_ascii_case(&sha) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{name}: SHA-256 изменился во время импорта"));
    }
    let ext = safe_ext(&name);
    let published = {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.publish_import(temp.clone(), &sha, size, &name, &ext)
    };
    match published {
        Ok(_) => {
            summary.added += 1;
            summary.bytes = summary.bytes.saturating_add(size);
            let _ = kind;
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(format!("{name}: {error}"))
        }
    }
}

fn copy_reader_verified(
    mut reader: impl Read,
    temp: &Path,
    expected_size: u64,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let mut file = OpenOptions::new()
        .write(true)
        .truncate(false)
        .open(temp)
        .map_err(|e| format!("не удалось открыть временный файл импорта: {e}"))?;
    file.seek(std::io::SeekFrom::Start(0))
        .map_err(|e| format!("не удалось начать импорт: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; COPY_BUFFER];
    let mut copied = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("импорт отменён".into());
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("ошибка чтения импортируемых данных: {e}"))?;
        if read == 0 {
            break;
        }
        copied = copied.saturating_add(read as u64);
        if copied > expected_size {
            return Err("распакованные данные превышают заявленный размер".into());
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("ошибка записи в кэш: {e}"))?;
        hasher.update(&buffer[..read]);
    }
    if copied != expected_size {
        return Err(format!("получено {copied} из {expected_size} байт"));
    }
    file.flush()
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("не удалось сохранить импортированный файл: {e}"))?;
    Ok(transfer::hex(&hasher.finalize()))
}

pub struct ImportJob {
    pub rx: std::sync::mpsc::Receiver<ImportEvent>,
    pub cancel: Arc<AtomicBool>,
    pub done: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
pub enum ImportEvent {
    Progress(ImportProgress),
    Finished(ImportSummary),
}

/// Фоновый импорт для GUI Agent. Не держит блокировку Cache на время
/// копирования/распаковки и не останавливает сетевой worker или показ.
pub fn start_import(cache: SharedCache, paths: Vec<PathBuf>) -> ImportJob {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let cancel_worker = cancel.clone();
    let done_worker = done.clone();
    let done_fallback = done.clone();
    let progress_tx = tx.clone();
    let spawn = std::thread::Builder::new()
        .name("offline-import".into())
        .spawn(move || {
            let mut progress = |progress: ImportProgress| {
                let _ = progress_tx.send(ImportEvent::Progress(progress));
            };
            let summary = import_paths(&cache, &paths, &cancel_worker, &mut progress);
            done_worker.store(true, Ordering::SeqCst);
            let _ = tx.send(ImportEvent::Finished(summary));
        });
    if spawn.is_err() {
        done_fallback.store(true, Ordering::SeqCst);
    }
    ImportJob { rx, cancel, done }
}

fn compact_error(text: &str) -> String {
    let text = text.replace(['\r', '\n'], " ");
    if text.chars().count() > 180 {
        let mut result: String = text.chars().take(177).collect();
        result.push_str("...");
        result
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn unique_prefix() -> String {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        format!("{ms}_{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    fn scratch(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "presentator_offline_{tag}_{}",
            unique_prefix()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn material(root: &Path, name: &str, data: &[u8]) -> ExportMaterial {
        let path = root.join(name);
        std::fs::write(&path, data).unwrap();
        ExportMaterial { name: name.into(), path }
    }

    #[test]
    fn export_deduplicates_identical_objects_and_keeps_names() {
        let root = scratch("dedup");
        let a = material(&root, "one.pptx", b"same");
        let b = material(&root, "two.pptx", b"same");
        let dest = root.join("materials.presentatorpack");
        let cancel = AtomicBool::new(false);
        let summary = export_pack(
            &dest,
            &ExportRequest { materials: vec![a, b], raster: Vec::new(), warnings: Vec::new() },
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(summary.materials, 2);
        assert_eq!(summary.objects, 1);
        let file = File::open(&dest).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let manifest = read_manifest(&mut archive).unwrap();
        assert_eq!(manifest.materials.len(), 2);
        assert_eq!(manifest.materials[0].object, manifest.materials[1].object);
    }

    #[test]
    fn export_refuses_changed_source_and_leaves_no_published_pack() {
        let root = scratch("changed");
        let path = root.join("deck.pptx");
        std::fs::write(&path, b"first").unwrap();
        let dest = root.join("materials.presentatorpack");
        let cancel = AtomicBool::new(false);
        // Подменяем источник между хешированием и упаковкой через callback.
        let result = export_pack(
            &dest,
            &ExportRequest {
                materials: vec![ExportMaterial { name: "deck.pptx".into(), path: path.clone() }],
                raster: Vec::new(),
                warnings: Vec::new(),
            },
            &cancel,
            &mut |progress| {
                if progress.phase == ExportPhase::Hashing {
                    std::fs::write(&path, b"second").unwrap();
                }
            },
        );
        assert!(result.is_err());
        assert!(!dest.exists());
        let leftovers = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".part"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manifest_rejects_traversal_duplicate_and_unknown_version() {
        let sha = "a".repeat(64);
        let base = PackManifest {
            format: PACK_FORMAT.into(),
            version: PACK_FORMAT_VERSION,
            package_id: "pack-1".into(),
            created_at: utc_now(),
            materials: vec![PackMaterial {
                name: "deck.pptx".into(),
                kind: MaterialKind::PowerPoint,
                size: 4,
                sha256: sha.clone(),
                object: format!("objects/{sha}.pptx"),
            }],
            raster: Vec::new(),
        };
        assert!(base.validate().is_ok());
        let mut bad = base.clone();
        bad.materials[0].object = format!("../{sha}.pptx");
        assert!(bad.validate().is_err());
        let mut bad = base.clone();
        bad.version = PACK_FORMAT_VERSION + 1;
        assert!(bad.validate().is_err());
        let mut bad = base.clone();
        bad.materials.push(PackMaterial {
            name: "copy.pptx".into(),
            kind: MaterialKind::PowerPoint,
            size: 4,
            sha256: sha.clone(),
            object: format!("objects/{sha}.pptx"),
        });
        assert!(bad.validate().is_ok(), "одинаковый SHA допустим, объект один");
    }

    fn sha_bytes(data: &[u8]) -> String {
        transfer::hex(&Sha256::digest(data))
    }

    fn raw_pack(path: &Path, manifest: &PackManifest, objects: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        for (name, data) in objects {
            zip.start_file(
                *name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.start_file(
            PACK_MANIFEST_NAME,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(&serde_json::to_vec_pretty(manifest).unwrap()).unwrap();
        zip.finish().unwrap();
    }

    fn manifest_for(name: &str, data: &[u8]) -> PackManifest {
        let sha = sha_bytes(data);
        PackManifest {
            format: PACK_FORMAT.into(),
            version: PACK_FORMAT_VERSION,
            package_id: "test-pack".into(),
            created_at: utc_now(),
            materials: vec![PackMaterial {
                name: name.into(),
                kind: MaterialKind::from_name(name).unwrap(),
                size: data.len() as u64,
                sha256: sha.clone(),
                object: format!("objects/{sha}.{}", safe_ext(name)),
            }],
            raster: Vec::new(),
        }
    }

    #[test]
    fn export_import_roundtrip_reuses_objects_without_content_copy() {
        let root = scratch("roundtrip");
        let deck = b"presentation payload";
        let a = material(&root, "one.pptx", deck);
        let b = material(&root, "copy.pptx", deck);
        let dest = root.join("all.presentatorpack");
        let cancel = AtomicBool::new(false);
        let export = export_pack(
            &dest,
            &ExportRequest { materials: vec![a, b], raster: Vec::new(), warnings: Vec::new() },
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(export.objects, 1);
        let cache_root = scratch("roundtrip-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let first = import_paths(&cache, &[dest.clone()], &cancel, &mut |_| {});
        assert_eq!(first.added, 1, "errors: {:?}", first.errors);
        assert_eq!(first.failed, 0);
        assert_eq!(first.already, 0);
        let sha = sha_bytes(deck);
        assert!(cache.lock().unwrap().is_ready(&sha, deck.len() as u64));
        assert_eq!(cache.lock().unwrap().stats(), (1, deck.len() as u64));
        let object = cache.lock().unwrap().object_path(&sha, "pptx");
        let before = std::fs::metadata(&object).unwrap().modified().unwrap();
        let second = import_paths(&cache, &[dest], &cancel, &mut |_| {});
        assert_eq!(second.added, 0);
        assert_eq!(second.already, 1);
        assert_eq!(second.bytes, 0);
        let after = std::fs::metadata(&object).unwrap().modified().unwrap();
        assert_eq!(before, after, "повторный импорт не перезаписывает объект");
        let incoming = std::fs::read_dir(cache_root.join("incoming"))
            .unwrap()
            .flatten()
            .count();
        assert_eq!(incoming, 0, "временные файлы импорта удалены");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn raster_pack_import_registers_complete_manifest() {
        let root = scratch("raster");
        let deck = b"pptx for raster";
        let png = b"fake png bytes";
        let material = material(&root, "deck.pptx", deck);
        let png_path = root.join("slide-1.png");
        std::fs::write(&png_path, png).unwrap();
        let metadata = RasterSlideMetadata {
            presentation_sha256: sha_bytes(deck),
            slide: 1,
            total_slides: 1,
            profile: crate::raster::RASTER_PROFILE_1920X1080.into(),
            export_version: crate::raster::RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: sha_bytes(png),
            image_size: png.len() as u64,
        };
        let dest = root.join("raster.presentatorpack");
        let cancel = AtomicBool::new(false);
        export_pack(
            &dest,
            &ExportRequest {
                materials: vec![material],
                raster: vec![ExportRasterSet {
                    profile: metadata.profile.clone(),
                    export_version: metadata.export_version,
                    total_slides: 1,
                    slides: vec![(metadata.clone(), png_path)],
                }],
                warnings: Vec::new(),
            },
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        let cache_root = scratch("raster-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let summary = import_paths(&cache, &[dest], &cancel, &mut |_| {});
        assert_eq!(summary.added, 2, "errors: {:?}", summary.errors);
        assert_eq!(summary.raster_added, 1);
        let cache = cache.lock().unwrap();
        let manifest = cache
            .raster_manifest(
                &metadata.presentation_sha256,
                &metadata.profile,
                metadata.export_version,
            )
            .expect("RasterManifest");
        assert!(manifest.is_complete());
        assert_eq!(manifest.slides.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn import_rejects_bad_sha_and_unsupported_version() {
        let root = scratch("bad");
        let dest = root.join("bad.presentatorpack");
        let data = b"data";
        let mut manifest = manifest_for("deck.pptx", data);
        manifest.materials[0].sha256 = "a".repeat(64);
        manifest.materials[0].object = format!("objects/{}.pptx", "a".repeat(64));
        raw_pack(
            &dest,
            &manifest,
            &[(&manifest.materials[0].object, data)],
        );
        let cache_root = scratch("bad-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let cancel = AtomicBool::new(false);
        let summary = import_paths(&cache, &[dest], &cancel, &mut |_| {});
        assert_eq!(summary.added, 0);
        assert_eq!(summary.failed, 1);
        assert_eq!(cache.lock().unwrap().stats().0, 0);
        assert!(!summary.errors.is_empty());

        let dest2 = root.join("version.presentatorpack");
        let mut manifest = manifest_for("deck.pptx", data);
        manifest.version = PACK_FORMAT_VERSION + 1;
        raw_pack(&dest2, &manifest, &[(&manifest.materials[0].object, data)]);
        let summary = import_paths(&cache, &[dest2], &cancel, &mut |_| {});
        assert_eq!(summary.failed, 1);
        assert!(summary.errors.iter().any(|error| error.contains("версия")));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn import_does_not_replace_pinned_corrupted_object() {
        let root = scratch("pinned");
        let data = b"pinned deck";
        let sha = sha_bytes(data);
        let manifest = manifest_for("deck.pptx", data);
        let pack = root.join("pinned.presentatorpack");
        raw_pack(
            &pack,
            &manifest,
            &[(&manifest.materials[0].object, data)],
        );
        let cache_root = scratch("pinned-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let object = {
            let mut c = cache.lock().unwrap();
            let mut incoming = c.begin(1, &sha, data.len() as u64, "deck.pptx").unwrap();
            incoming.append(0, data).unwrap();
            let verified = incoming.verify().unwrap();
            let path = verified.publish(&mut c).unwrap();
            c.pin(&sha);
            path
        };
        std::fs::write(&object, b"corrupt!").unwrap();
        let cancel = AtomicBool::new(false);
        let summary = import_paths(&cache, &[pack], &cancel, &mut |_| {});
        assert_eq!(summary.added, 0);
        assert_eq!(summary.failed, 1);
        assert!(summary.errors.iter().any(|error| error.contains("показом") || error.contains("используется")), "{:?}", summary.errors);
        assert_eq!(std::fs::read(&object).unwrap(), b"corrupt!");
        let mut c = cache.lock().unwrap();
        c.unpin(&sha);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn standalone_files_import_without_network_and_reuse_cache() {
        let root = scratch("standalone");
        let deck = root.join("standalone.pptx");
        let data = b"standalone deck";
        std::fs::write(&deck, data).unwrap();
        let cache_root = scratch("standalone-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let cancel = AtomicBool::new(false);
        let first = import_paths(&cache, &[deck.clone()], &cancel, &mut |_| {});
        assert_eq!(first.added, 1, "errors: {:?}", first.errors);
        let second = import_paths(&cache, &[deck], &cancel, &mut |_| {});
        assert_eq!(second.added, 0);
        assert_eq!(second.already, 1);
        let unsupported = root.join("notes.txt");
        std::fs::write(&unsupported, b"text").unwrap();
        let failed = import_paths(&cache, &[unsupported], &cancel, &mut |_| {});
        assert_eq!(failed.added, 0);
        assert_eq!(failed.failed, 1);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn partial_import_keeps_good_object_and_reports_bad() {
        let root = scratch("partial");
        let good = b"good material";
        let bad = b"bad!";
        let good_sha = sha_bytes(good);
        let bad_sha = "a".repeat(64);
        let manifest = PackManifest {
            format: PACK_FORMAT.into(),
            version: PACK_FORMAT_VERSION,
            package_id: "partial".into(),
            created_at: utc_now(),
            materials: vec![
                PackMaterial {
                    name: "good.pptx".into(),
                    kind: MaterialKind::PowerPoint,
                    size: good.len() as u64,
                    sha256: good_sha.clone(),
                    object: format!("objects/{good_sha}.pptx"),
                },
                PackMaterial {
                    name: "bad.pdf".into(),
                    kind: MaterialKind::Pdf,
                    size: bad.len() as u64,
                    sha256: bad_sha.clone(),
                    object: format!("objects/{bad_sha}.pdf"),
                },
            ],
            raster: Vec::new(),
        };
        let pack = root.join("partial.presentatorpack");
        raw_pack(
            &pack,
            &manifest,
            &[
                (&format!("objects/{good_sha}.pptx"), good),
                (&format!("objects/{bad_sha}.pdf"), bad),
            ],
        );
        let cache_root = scratch("partial-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let cancel = AtomicBool::new(false);
        let summary = import_paths(&cache, &[pack], &cancel, &mut |_| {});
        assert_eq!(summary.added, 1, "errors: {:?}", summary.errors);
        assert_eq!(summary.failed, 1);
        assert_eq!(cache.lock().unwrap().stats().0, 1);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn import_does_not_damage_partial_network_transfer() {
        let root = scratch("partial-network");
        let data = b"partial network bytes";
        let sha = sha_bytes(data);
        let manifest = manifest_for("deck.pptx", data);
        let pack = root.join("network.presentatorpack");
        raw_pack(&pack, &manifest, &[(&manifest.materials[0].object, data)]);
        let cache_root = scratch("partial-network-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let mut incoming = {
            let mut c = cache.lock().unwrap();
            c.begin(7, &sha, data.len() as u64, "deck.pptx").unwrap()
        };
        incoming.append(0, &data[..8]).unwrap();
        let part = cache_root.join("incoming").join(format!("{sha}.{}.part", data.len()));
        assert!(part.exists());
        let cancel = AtomicBool::new(false);
        let summary = import_paths(&cache, &[pack], &cancel, &mut |_| {});
        assert_eq!(summary.added, 1, "errors: {:?}", summary.errors);
        assert!(part.exists(), "импорт не удалил активную .part");
        assert_eq!(std::fs::metadata(&part).unwrap().len(), data.len() as u64);
        drop(incoming);
        assert!(part.exists(), "сетевая часть сохранена после импорта");
        assert_eq!(
            cache.lock().unwrap().partial_offset(&sha, data.len() as u64),
            Some(8)
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    #[test]
    fn cancelled_import_publishes_nothing_and_removes_temp_file() {
        let root = scratch("cancel");
        let data = b"never copied";
        let manifest = manifest_for("deck.pptx", data);
        let pack = root.join("cancel.presentatorpack");
        raw_pack(&pack, &manifest, &[(&manifest.materials[0].object, data)]);
        let cache_root = scratch("cancel-cache");
        let cache = Arc::new(Mutex::new(transfer::Cache::open(&cache_root, Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
        let cancel = AtomicBool::new(true);
        let summary = import_paths(&cache, &[pack], &cancel, &mut |_| {});
        assert!(summary.cancelled);
        assert_eq!(summary.added, 0);
        assert_eq!(cache.lock().unwrap().stats().0, 0);
        assert_eq!(
            std::fs::read_dir(cache_root.join("incoming")).unwrap().flatten().count(),
            0
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache_root);
    }
}

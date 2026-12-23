use crate::fleet::raster::{
    manifest_key, RasterManifest, RasterSlideMetadata, RASTER_EXPORT_VERSION,
    RASTER_PROFILE_1920X1080,
};
use crate::fleet::sync::{RasterPriority, RasterSlideTransferState, RasterSource};
use crate::materials::preview::{
    PreviewEngine, PreviewKey, PreviewPriority, PreviewState, RasterImageMetadata,
    RASTER_1920X1080_PNG,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::application::raster::RasterSyncPort;

const MAX_PENDING_RASTER: usize = 12;

/// Окно текущих/соседних Raster-слайдов нужно только при фактическом
/// Raster-участнике, явной полной подготовке или recovery-цели.
fn raster_window_required(
    active_need: bool,
    capable_agents: usize,
    prepare_all: bool,
    recovery_active: bool,
) -> bool {
    prepare_all || recovery_active || (active_need && capable_agents > 0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RasterReadiness {
    pub original_ready: bool,
    pub controller_ready: usize,
    pub total: usize,
    pub preparing: bool,
    pub agents: HashMap<String, crate::fleet::sync::RasterAgentStatus>,
    pub last_error: Option<String>,
}

pub struct RasterPreparation {
    root: PathBuf,
    staging: PathBuf,
    manifests: HashMap<String, RasterManifest>,
    requested: HashSet<PreviewKey>,
    staged: HashMap<PreviewKey, RasterSource>,
    retired: HashSet<PathBuf>,
    prepare_all: Option<u64>,
    /// Полная подготовка запрошена оператором/для офлайн-пакета. Она не
    /// отменяется автоматически при Native-only группе.
    prepare_all_explicit: bool,
    /// В активной группе есть участник, которому действительно нужен Raster.
    /// Наличие capability `raster_slides` у Native-устройств само по себе не
    /// является потребностью.
    active_need: bool,
    /// Текущая цель восстановления Raster: её PNG готовится и передаётся с
    /// приоритетом Current, даже если диагностический предпросмотр смотрит
    /// другой слайд.
    recovery_target: Option<(u64, u32)>,
    current_item: Option<u64>,
    current_sha: Option<String>,
    retry_failed: bool,
    published: Vec<RasterSource>,
    /// Application-owned адресный набор Agent для Raster-слайдов. `None` — все
    /// совместимые получатели (существующая семантика Selective Sync).
    target_agents: Option<HashSet<String>>,
    last_error: Option<String>,
}

impl RasterPreparation {
    pub fn new(preview_root: &Path) -> Self {
        let name = preview_root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("preview-cache");
        let root = preview_root.with_file_name(format!("{name}-raster-v1"));
        static RUN_SEQ: AtomicU64 = AtomicU64::new(1);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let staging = root.join("staging").join(format!(
            "run-{}-{:x}-{}",
            std::process::id(),
            nonce,
            RUN_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        Self {
            root,
            staging,
            manifests: HashMap::new(),
            requested: HashSet::new(),
            staged: HashMap::new(),
            retired: HashSet::new(),
            prepare_all: None,
            prepare_all_explicit: false,
            active_need: false,
            recovery_target: None,
            current_item: None,
            current_sha: None,
            retry_failed: false,
            published: Vec::new(),
            target_agents: None,
            last_error: None,
        }
    }

    /// Полная подготовка, связанная с активной группой/восстановлением.
    /// Может быть снята, когда Raster-участников не осталось.
    #[cfg(test)]
    pub fn prepare_all(&mut self, item_id: u64) {
        self.prepare_all = Some(item_id);
        self.prepare_all_explicit = false;
        self.retry_failed = true;
    }

    /// Явная подготовка оператором или для офлайн-пакета. Не отменяется
    /// автоматическим переходом группы в Native.
    pub fn prepare_all_explicit(&mut self, item_id: u64) {
        self.prepare_all_explicit = true;
        self.prepare_all = Some(item_id);
        self.retry_failed = true;
    }

    /// Отметить, что текущей группе действительно нужен Raster. Native-only
    /// группа сбрасывает автоматическую подготовку и не создаёт PNG «на
    /// будущее»; явная подготовка сохраняется.
    /// Прикладной Selective Sync: адресный набор Agent. Пустой список
    /// возвращает существующую семантику «все совместимые».
    pub fn set_target_agents(&mut self, agents: Vec<String>, all_agents: bool) {
        let next = if all_agents {
            None
        } else {
            Some(agents.into_iter().collect::<HashSet<_>>())
        };
        if self.target_agents == next {
            return;
        }
        self.target_agents = next;
        self.published.clear();
    }

    pub fn set_active_need(&mut self, need: bool) {        self.active_need = need;
        if !need && !self.prepare_all_explicit {
            self.prepare_all = None;
            self.retry_failed = false;
        }
    }

    #[cfg(test)]
    pub fn is_preparing_all(&self, item_id: u64) -> bool {
        self.prepare_all == Some(item_id)
    }

    /// 6.9: текущий материал, для которого готовятся Raster-слайды.
    pub fn current_item(&self) -> Option<u64> {
        self.current_item
    }

    pub fn reset_transport(&mut self) {
        self.published.clear();
    }

    /// Целевой слайд восстановления Raster. `None` возвращает обычный
    /// приоритет активного предпросмотра.
    pub fn set_recovery_target(&mut self, item_id: u64, slide: u32) {
        self.recovery_target = Some((item_id, slide.max(1)));
    }

    pub fn clear_recovery_target(&mut self) {
        self.recovery_target = None;
    }

    pub fn remove_item(&mut self, item_id: u64, preview: &mut PreviewEngine, sync: Option<&dyn RasterSyncPort>) {
        if self.prepare_all == Some(item_id) {
            self.prepare_all = None;
            self.prepare_all_explicit = false;
        }
        if self.recovery_target.is_some_and(|(id, _)| id == item_id) {
            self.recovery_target = None;
        }
        if self.current_item == Some(item_id) {
            for key in std::mem::take(&mut self.requested) {
                preview.cancel_raster_request(&key);
            }
            for (_, source) in std::mem::take(&mut self.staged) {
                self.retired.insert(source.path);
            }
            self.current_item = None;
            self.current_sha = None;
            self.publish(Vec::new(), sync);
        }
    }

    pub fn tick(
        &mut self,
        item_id: Option<u64>,
        preview: &mut PreviewEngine,
        sync: Option<&dyn RasterSyncPort>,
    ) {
        let material = preview.material().cloned();
        let sha = material.as_ref().map(|material| material.sha256.clone());
        if self.current_item != item_id || self.current_sha != sha {
            for key in std::mem::take(&mut self.requested) {
                preview.cancel_raster_request(&key);
            }
            for (_, source) in std::mem::take(&mut self.staged) {
                self.retired.insert(source.path);
            }
            self.current_item = item_id;
            self.current_sha = sha;
        }

        let Some(material) = material else {
            self.publish(Vec::new(), sync);
            self.cleanup_retired(sync);
            return;
        };
        if crate::core::material::MaterialKind::from_name(&material.name)
            != Some(crate::core::material::MaterialKind::PowerPoint)
        {
            self.publish(Vec::new(), sync);
            self.cleanup_retired(sync);
            return;
        }

        let capable_agents = sync
            .map(|sync| sync.raster_snapshot().raster_capable_agents)
            .unwrap_or(0);
        let prepare_all = self.prepare_all.is_some() && self.prepare_all == item_id;
        let Some(total) = preview.total_slides() else {
            self.publish(Vec::new(), sync);
            self.cleanup_retired(sync);
            return;
        };
        if prepare_all && self.retry_failed {
            preview.retry_failed();
            self.retry_failed = false;
        }

        let recovery = self
            .recovery_target
            .filter(|(id, _)| Some(*id) == item_id)
            .map(|(_, slide)| slide);
        let recovery_active = recovery.is_some();
        let target = recovery
            .or_else(|| preview.target_slide())
            .unwrap_or(1)
            .clamp(1, total.max(1));
        let mut wanted = BTreeSet::new();
        if raster_window_required(
            self.active_need,
            capable_agents,
            prepare_all,
            recovery_active,
        ) {
            for slide in [Some(target), target.checked_add(1).filter(|slide| *slide <= total), target.checked_sub(1)]
                .into_iter()
                .flatten()
            {
                if let Some(key) = preview.raster_key(slide, RASTER_1920X1080_PNG) {
                    wanted.insert(key);
                }
            }
        }
        if prepare_all {
            for slide in 1..=total {
                if let Some(key) = preview.raster_key(slide, RASTER_1920X1080_PNG) {
                    wanted.insert(key);
                }
            }
        }

        let obsolete: Vec<PreviewKey> = self
            .requested
            .iter()
            .filter(|key| !wanted.contains(*key))
            .cloned()
            .collect();
        for key in obsolete {
            preview.cancel_raster_request(&key);
            self.requested.remove(&key);
            if let Some(source) = self.staged.remove(&key) {
                self.retired.insert(source.path);
            }
        }
        let invalid_staging: Vec<PreviewKey> = self
            .staged
            .iter()
            .filter(|(_, source)| {
                std::fs::metadata(&source.path)
                    .ok()
                    .and_then(|metadata| {
                        let mtime = metadata
                            .modified()
                            .ok()?
                            .duration_since(UNIX_EPOCH)
                            .ok()?
                            .as_millis() as u64;
                        Some(metadata.is_file() && metadata.len() == source.metadata.image_size && mtime == source.mtime_ms)
                    })
                    != Some(true)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in invalid_staging {
            if let Some(source) = self.staged.remove(&key) {
                let _ = std::fs::remove_file(source.path);
            }
        }

        let ready: Vec<(PreviewKey, RasterImageMetadata)> = wanted
            .iter()
            .filter_map(|key| {
                preview
                    .raster_image(key)
                    .cloned()
                    .map(|metadata| (key.clone(), metadata))
            })
            .collect();
        for (key, metadata) in ready {
            if self.staged.contains_key(&key) {
                continue;
            }
            match self.stage(&key, &metadata) {
                Ok(source) => {
                    self.staged.insert(key, source);
                }
                Err(error) => {
                    self.last_error = Some(error.clone());
                    crate::jlog!("[Raster] STAGING_FAIL slide={} reason={error}", key.slide);
                }
            }
        }

        let mut ordered: Vec<PreviewKey> = wanted.into_iter().collect();
        ordered.sort_by_key(|key| (priority_rank(key.slide, target, total), key.slide));
        let mut pending = self
            .requested
            .iter()
            .filter(|key| {
                matches!(
                    preview.state(key),
                    PreviewState::NotRequested | PreviewState::Queued | PreviewState::Generating
                )
            })
            .count();
        for key in ordered {
            let priority = preview_priority(key.slide, target, total);
            if self.requested.contains(&key) {
                preview.set_raster_priority(&key, priority);
                if preview.state(&key) == PreviewState::NotRequested {
                    preview.request_raster_slide(key.slide);
                    preview.set_raster_priority(&key, priority);
                }
                continue;
            }
            if pending >= MAX_PENDING_RASTER {
                continue;
            }
            if preview.request_raster_slide(key.slide).is_some() {
                preview.set_raster_priority(&key, priority);
                self.requested.insert(key);
                pending += 1;
            }
        }

        let sources = self
            .staged
            .iter()
            .map(|(key, source)| {
                let mut source = source.clone();
                source.priority = sync_priority(key.slide, target, total);
                source
            })
            .collect();
        self.publish(sources, sync);
        self.cleanup_retired(sync);
    }

    pub fn readiness(
        &self,
        item_id: u64,
        preview: &PreviewEngine,
        sync: Option<&dyn RasterSyncPort>,
    ) -> RasterReadiness {
        let snapshot = sync.map(|sync| sync.raster_snapshot());
        let material_key = format!("i:{item_id}");
        let original_ready = snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .materials
                .get(&material_key)
                .is_some_and(|material| material.agents.values().any(|agent| agent.ready))
        });
        let current = self.current_item == Some(item_id)
            && preview.material().is_some_and(|material| {
                crate::core::material::MaterialKind::from_name(&material.name)
                    == Some(crate::core::material::MaterialKind::PowerPoint)
            });
        let total = if current {
            preview.total_slides().unwrap_or(0) as usize
        } else {
            0
        };
        let controller_ready = if current {
            self.staged.len().min(total)
        } else {
            0
        };
        let preparing = current
            && (self.prepare_all == Some(item_id)
                || (self.active_need
                    && snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.raster_capable_agents > 0)))
            && controller_ready < total;
        let agents = snapshot
            .as_ref()
            .and_then(|snapshot| {
                snapshot
                    .raster
                    .get(&raster_status_key(&material_key, RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION))
                    .map(|status| status.agents.clone())
            })
            .unwrap_or_default();
        RasterReadiness {
            original_ready,
            controller_ready,
            total,
            preparing,
            agents,
            last_error: self.last_error.clone(),
        }
    }

    /// 6.9: готовые проверенные PNG текущей презентации для офлайн-пакета.
    /// Возвращает только полный набор слайдов; пути принадлежат preview-cache
    /// и проверяются ещё раз worker-потоком экспорта.
    pub fn prepared_slides(
        &self,
        item_id: u64,
        preview: &PreviewEngine,
    ) -> Option<Vec<(RasterSlideMetadata, PathBuf)>> {
        if self.current_item != Some(item_id) {
            return None;
        }
        if crate::core::material::MaterialKind::from_name(&preview.material()?.name)
            != Some(crate::core::material::MaterialKind::PowerPoint)
        {
            return None;
        }
        let total = preview.total_slides()?;
        let mut slides = Vec::with_capacity(total as usize);
        for slide in 1..=total {
            let key = preview.raster_key(slide, RASTER_1920X1080_PNG)?;
            let image = preview.raster_image(&key)?;
            slides.push((
                RasterSlideMetadata {
                    presentation_sha256: image.sha256.clone(),
                    slide: image.slide,
                    total_slides: image.total_slides,
                    profile: key.profile.to_string(),
                    export_version: key.version,
                    width: image.width,
                    height: image.height,
                    image_sha256: image.image_sha256.clone(),
                    image_size: image.file_size,
                },
                image.path.clone(),
            ));
        }
        Some(slides)
    }

    #[allow(dead_code)] // внутренний API готовности для 7.IMG.3
    pub fn slide_status(
        &self,
        item_id: u64,
        agent_id: &str,
        slide: u32,
        preview: &PreviewEngine,
        sync: Option<&dyn RasterSyncPort>,
    ) -> RasterSlideTransferState {
        let Some(key) = preview.raster_key(slide, RASTER_1920X1080_PNG) else {
            return RasterSlideTransferState::NotRequested;
        };
        if self.current_item == Some(item_id) && !self.staged.contains_key(&key) {
            return match preview.state(&key) {
                PreviewState::Failed(error) | PreviewState::Unavailable(error) => {
                    RasterSlideTransferState::Failed(error)
                }
                PreviewState::NotRequested => RasterSlideTransferState::NotRequested,
                _ => RasterSlideTransferState::Preparing,
            };
        }
        sync.and_then(|sync| {
            let snapshot = sync.raster_snapshot();
            snapshot.raster_slide(&format!("i:{item_id}"), agent_id, slide).cloned()
        })
        .unwrap_or(RasterSlideTransferState::NotRequested)
    }

    fn stage(
        &mut self,
        key: &PreviewKey,
        metadata: &RasterImageMetadata,
    ) -> Result<RasterSource, String> {
        if metadata.sha256 != key.sha256 || metadata.slide != key.slide {
            return Err("Raster-метаданные не соответствуют ключу предпросмотра".into());
        }
        let before = std::fs::metadata(&metadata.path)
            .map_err(|e| format!("готовый PNG недоступен: {e}"))?;
        if !before.is_file()
            || before.len() != metadata.file_size
            || before.modified().ok() != Some(metadata.modified)
        {
            return Err("готовый PNG изменился до создания staging-ссылки".into());
        }
        std::fs::create_dir_all(&self.staging)
            .map_err(|e| format!("не удалось создать Raster staging: {e}"))?;
        let path = self.staging.join(format!(
            "{}-s{:05}-{}.png",
            metadata.image_sha256, key.slide, self.staged.len()
        ));
        std::fs::hard_link(&metadata.path, &path)
            .map_err(|e| format!("не удалось удержать PNG для передачи: {e}"))?;
        let staged_meta = std::fs::metadata(&path)
            .map_err(|e| format!("staging PNG недоступен: {e}"))?;
        if staged_meta.len() != metadata.file_size
            || staged_meta.modified().ok() != Some(metadata.modified)
        {
            let _ = std::fs::remove_file(&path);
            return Err("staging PNG не совпадает с проверенным источником".into());
        }
        let slide = RasterSlideMetadata {
            presentation_sha256: metadata.sha256.clone(),
            slide: metadata.slide,
            total_slides: metadata.total_slides,
            profile: key.profile.to_string(),
            export_version: key.version,
            width: metadata.width,
            height: metadata.height,
            image_sha256: metadata.image_sha256.clone(),
            image_size: metadata.file_size,
        };
        if let Err(error) = slide
            .validate()
            .and_then(|_| self.record_manifest(slide.clone()))
        {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        let mtime_ms = staged_meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        let material_key = self
            .current_item
            .map(|id| format!("i:{id}"))
            .ok_or_else(|| "Raster не связан с материалом Controller".to_string())?;
        let source = RasterSource {
            key: format!(
                "r:{material_key}:{}:{}:v{}:s{:05}",
                metadata.sha256, key.profile, key.version, key.slide
            ),
            material_key,
            name: format!(
                "{}-s{:05}-{}-v{}.png",
                &metadata.sha256[..12],
                key.slide,
                key.profile,
                key.version
            ),
            path,
            mtime_ms,
            metadata: slide,
            priority: RasterPriority::Other,
            targets: None,
        };
        crate::jlog!(
            "[Raster] PREPARED source={} slide={}/{} png={} size={}",
            &metadata.sha256[..12],
            metadata.slide,
            metadata.total_slides,
            &metadata.image_sha256[..12],
            metadata.file_size
        );
        Ok(source)
    }

    fn record_manifest(&mut self, metadata: RasterSlideMetadata) -> Result<(), String> {
        let key = manifest_key(
            &metadata.presentation_sha256,
            &metadata.profile,
            metadata.export_version,
        );
        if !self.manifests.contains_key(&key) {
            let path = self.manifest_path(&metadata);
            let stored = std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str::<RasterManifest>(&text).ok())
                .filter(|manifest| manifest.validate() && manifest.key() == key);
            self.manifests.insert(
                key.clone(),
                stored.unwrap_or_else(|| RasterManifest::new(&metadata)),
            );
        }
        let path = self.manifest_path(&metadata);
        let manifest = self.manifests.get_mut(&key).expect("manifest inserted");
        manifest.insert(metadata.clone())?;
        let parent = path.parent().expect("manifest parent");
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("не удалось создать каталог RasterManifest: {e}"))?;
        let tmp = parent.join(format!(
            ".{}-{}-{:?}.tmp",
            std::process::id(),
            self.staged.len(),
            std::thread::current().id()
        ));
        let text = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&tmp, text).map_err(|e| format!("не удалось записать RasterManifest: {e}"))?;
        let _ = std::fs::remove_file(&path);
        std::fs::rename(&tmp, &path).map_err(|e| format!("не удалось опубликовать RasterManifest: {e}"))?;
        Ok(())
    }

    fn manifest_path(&self, metadata: &RasterSlideMetadata) -> PathBuf {
        self.root.join("manifests").join(format!(
            "{}-{}-v{}.json",
            metadata.presentation_sha256, metadata.profile, metadata.export_version
        ))
    }

    fn publish(&mut self, mut sources: Vec<RasterSource>, sync: Option<&dyn RasterSyncPort>) {
        for source in &mut sources {
            source.targets = self.target_agents.clone();
        }
        sources.sort_by(|a, b| a.key.cmp(&b.key));
        if sources == self.published {
            return;
        }
        self.published = sources.clone();
        if let Some(sync) = sync {
            if let Err(error) = sync.set_raster_tasks(sources.clone()) {
                self.published.clear();
                presentator_diagnostics::jlog_critical!(
                    "[Raster] SYNC_TASKS_DEFERRED reason={error}"
                );
            }
        }
    }

    fn cleanup_retired(&mut self, sync: Option<&dyn RasterSyncPort>) {
        let active: HashSet<PathBuf> = sync
            .map(|sync| {
                sync.raster_snapshot()
                    .raster
                    .values()
                    .flat_map(|status| status.agents.values())
                    .filter(|agent| agent.active)
                    .flat_map(|agent| agent.active_paths.iter().cloned())
                    .collect()
            })
            .unwrap_or_default();
        self.retired.retain(|path| {
            if active.contains(path) {
                return true;
            }
            if std::fs::remove_file(path).is_ok() || !path.exists() {
                false
            } else {
                true
            }
        });
    }
}

impl Drop for RasterPreparation {
    fn drop(&mut self) {
        for source in self.staged.values() {
            let _ = std::fs::remove_file(&source.path);
        }
        for path in &self.retired {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_dir(&self.staging);
    }
}

fn priority_rank(slide: u32, target: u32, total: u32) -> u8 {
    preview_priority(slide, target, total) as u8
}

fn preview_priority(slide: u32, target: u32, total: u32) -> PreviewPriority {
    if slide == target {
        PreviewPriority::Current
    } else if target < total && slide == target + 1 {
        PreviewPriority::Next
    } else if slide.checked_add(1) == Some(target) {
        PreviewPriority::Previous
    } else {
        PreviewPriority::Other
    }
}

fn sync_priority(slide: u32, target: u32, total: u32) -> RasterPriority {
    match preview_priority(slide, target, total) {
        PreviewPriority::Current => RasterPriority::Current,
        PreviewPriority::Next => RasterPriority::Next,
        PreviewPriority::Previous => RasterPriority::Previous,
        _ => RasterPriority::Other,
    }
}

pub fn raster_status_key(material_key: &str, profile: &str, export_version: u32) -> String {
    format!("{material_key}:{profile}:v{export_version}")
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::preview::{PreviewCache, RASTER_1920X1080_PNG};
    use sha2::Digest;

    fn scratch(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "presentator_raster_preparation_{tag}_{}",
            crate::network::net::unique_prefix()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn metadata(key: &PreviewKey, path: &Path, total: u32) -> RasterImageMetadata {
        let data = std::fs::read(path).unwrap();
        let meta = std::fs::metadata(path).unwrap();
        RasterImageMetadata {
            sha256: key.sha256.clone(),
            slide: key.slide,
            total_slides: total,
            width: 1920,
            height: 1080,
            path: path.to_path_buf(),
            image_sha256: crate::fleet::transfer::hex(&sha2::Sha256::digest(data)),
            file_size: meta.len(),
            modified: meta.modified().unwrap(),
        }
    }

    #[test]
    fn native_only_group_cancels_auto_preparation_but_keeps_explicit() {
        let mut manager = RasterPreparation::new(Path::new("preview-cache"));
        manager.prepare_all(7);
        manager.set_active_need(false);
        assert!(!manager.is_preparing_all(7), "автоматическая подготовка снята");
        manager.prepare_all_explicit(7);
        manager.set_active_need(false);
        assert!(
            manager.is_preparing_all(7),
            "явная подготовка для офлайн-пакета сохраняется"
        );
    }

    #[test]
    fn native_capability_alone_does_not_require_raster_window() {
        assert!(!raster_window_required(false, 2, false, false));
        assert!(raster_window_required(true, 1, false, false));
        assert!(raster_window_required(false, 0, true, false));
        assert!(raster_window_required(false, 0, false, true));
        assert!(!raster_window_required(true, 0, false, false));
    }

    #[test]
    fn staging_survives_preview_eviction_and_binds_manifest_to_source() {
        let root = scratch("staging");
        let preview_root = root.join("preview");
        let engine = PreviewEngine::new(PreviewCache::open(&preview_root).unwrap());
        let mut manager = RasterPreparation::new(engine.cache().root());
        manager.current_item = Some(7);
        let sha = "a".repeat(64);
        let key = PreviewKey::for_raster(&sha, 2, RASTER_1920X1080_PNG);
        let original = root.join("cached.png");
        std::fs::write(&original, b"verified png bytes").unwrap();
        let source = manager.stage(&key, &metadata(&key, &original, 3)).unwrap();
        std::fs::remove_file(&original).unwrap();
        assert_eq!(std::fs::read(&source.path).unwrap(), b"verified png bytes");
        assert_eq!(source.metadata.presentation_sha256, sha);
        assert_eq!(source.metadata.slide, 2);
        assert_eq!(source.metadata.total_slides, 3);
        assert!(source.key.contains(&sha));
        let stored = std::fs::read_to_string(manager.manifest_path(&source.metadata)).unwrap();
        let manifest: RasterManifest = serde_json::from_str(&stored).unwrap();
        assert_eq!(manifest.slides.get(&2), Some(&source.metadata));
        drop(manager);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn prepare_all_uses_small_batches_and_material_change_drops_old_jobs() {
        let root = scratch("batch");
        let mut engine = PreviewEngine::new(PreviewCache::open(root.join("preview")).unwrap());
        let mut manager = RasterPreparation::new(engine.cache().root());
        let sha_a = "a".repeat(64);
        engine.select_material(&sha_a, "a.pptx", root.join("a.pptx"));
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            crate::materials::preview::PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("ожидалось открытие: {other:?}"),
        };
        engine.on_open(generation, request_id, Ok((200, 16.0 / 9.0, 0.0)));
        manager.prepare_all(7);
        manager.tick(Some(7), &mut engine, None);
        assert_eq!(manager.requested.len(), MAX_PENDING_RASTER);
        assert!(manager.is_preparing_all(7));
        assert_eq!(manager.staged.len(), 0);

        let sha_b = "b".repeat(64);
        engine.select_material(&sha_b, "b.pptx", root.join("b.pptx"));
        manager.tick(Some(8), &mut engine, None);
        assert!(manager.requested.is_empty());
        assert!(manager.staged.is_empty());
        assert!(manager.published.is_empty());
        assert_eq!(manager.current_sha.as_deref(), Some(sha_b.as_str()));
        drop(manager);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_target_gets_current_priority_even_without_prepare_all() {
        let root = scratch("recovery-priority");
        let mut engine = PreviewEngine::new(PreviewCache::open(root.join("preview")).unwrap());
        let mut manager = RasterPreparation::new(engine.cache().root());
        let sha = "a".repeat(64);
        engine.select_material(&sha, "a.pptx", root.join("a.pptx"));
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            crate::materials::preview::PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("ожидалось открытие: {other:?}"),
        };
        engine.on_open(generation, request_id, Ok((200, 16.0 / 9.0, 0.0)));
        engine.set_target(1);
        manager.set_recovery_target(7, 5);
        manager.tick(Some(7), &mut engine, None);
        let key = engine.raster_key(5, RASTER_1920X1080_PNG).unwrap();
        assert!(manager.requested.contains(&key), "целевой PNG восстановления запрошен");
        assert_eq!(
            engine.raster_request_priority(&key),
            Some(PreviewPriority::Current),
            "цель восстановления приоритетнее фоновой подготовки"
        );
        manager.clear_recovery_target();
        manager.remove_item(7, &mut engine, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn active_show_target_survives_preview_target_changes() {
        let root = scratch("active-target");
        let mut engine = PreviewEngine::new(PreviewCache::open(root.join("preview")).unwrap());
        let mut manager = RasterPreparation::new(engine.cache().root());
        let sha = "a".repeat(64);
        engine.select_material(&sha, "a.pptx", root.join("a.pptx"));
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            crate::materials::preview::PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("ожидалось открытие: {other:?}"),
        };
        engine.on_open(generation, request_id, Ok((5, 16.0 / 9.0, 0.0)));
        engine.set_target(2);
        manager.set_active_need(true);
        manager.set_recovery_target(7, 1);
        manager.tick(Some(7), &mut engine, None);
        assert!(manager.requested.contains(&engine.raster_key(1, RASTER_1920X1080_PNG).unwrap()));
        manager.set_recovery_target(7, 4);
        manager.tick(Some(7), &mut engine, None);
        for slide in [3, 4, 5] {
            let key = engine.raster_key(slide, RASTER_1920X1080_PNG).unwrap();
            assert!(manager.requested.contains(&key), "активное окно потеряло слайд {slide}");
        }
        assert!(!manager.requested.contains(&engine.raster_key(1, RASTER_1920X1080_PNG).unwrap()));
        manager.remove_item(7, &mut engine, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn remove_item_cancels_only_preparation_and_releases_staging() {
        let root = scratch("remove");
        let preview_root = root.join("preview");
        let engine = PreviewEngine::new(PreviewCache::open(&preview_root).unwrap());
        let mut manager = RasterPreparation::new(engine.cache().root());
        manager.current_item = Some(7);
        let sha = "a".repeat(64);
        let key = PreviewKey::for_raster(&sha, 1, RASTER_1920X1080_PNG);
        let original = root.join("cached.png");
        std::fs::write(&original, b"png").unwrap();
        let source = manager.stage(&key, &metadata(&key, &original, 1)).unwrap();
        manager.staged.insert(key.clone(), source.clone());
        manager.requested.insert(key.clone());
        manager.prepare_all(7);
        let mut engine = engine;
        manager.remove_item(7, &mut engine, None);
        assert!(manager.requested.is_empty());
        assert!(manager.staged.is_empty());
        assert!(!manager.is_preparing_all(7));
        assert!(source.path.exists());
        manager.cleanup_retired(None);
        assert!(!source.path.exists());
        drop(manager);
        let _ = std::fs::remove_dir_all(root);
    }
}

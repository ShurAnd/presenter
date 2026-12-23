use crate::geometry::{LabLayout, LabViewport, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANIFEST_SCHEMA: u32 = 1;
const LAYOUT_FILE: &str = "layout.json";

#[derive(Clone, Debug)]
struct SessionConfig {
    run_dir: PathBuf,
    participant_id: String,
}

struct Session {
    config: SessionConfig,
    layout: RwLock<LabLayout>,
    subscribers: Mutex<Vec<Arc<dyn Fn(LabLayout) + Send + Sync>>>,
}

static SESSION: OnceLock<Session> = OnceLock::new();
static REPORT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePlayerManifest {
    pub show_id: u64,
    pub generation: u64,
    pub closing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowManifest {
    pub kind: String,
    pub hwnd: i64,
    pub owner_pid: u32,
    pub rect: Rect,
    pub visible: bool,
    #[serde(default)]
    pub minimized: bool,
    pub topmost: bool,
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<NativePlayerManifest>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderManifest {
    pub engine: String,
    pub backend: Option<String>,
    pub material_sha256: String,
    pub show_id: u64,
    pub generation: u64,
    pub requested: Option<(u32, u32)>,
    pub decoded: Option<(u32, u32)>,
    pub rendered: Option<(u32, u32)>,
    pub stage_rect: Option<Rect>,
    pub content_rect: Option<Rect>,
    pub page: Option<u32>,
    pub frame_id: u64,
    pub ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerStateManifest {
    pub show_id: u64,
    pub group_id: u64,
    pub session_id: u64,
    pub session_epoch: u64,
    pub operation_id: u64,
    pub generation: u64,
    pub player: u64,
    pub engine: String,
    pub material_sha256: String,
    pub phase: String,
    pub resource: String,
    pub operation_state: String,
    pub closed: bool,
    pub resource_released: bool,
    pub background_painted: bool,
    pub background_visible: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleManifest {
    pub desired_state: Option<String>,
    pub observed_state: Option<String>,
    pub last_successful_phase: Option<String>,
    pub last_progress_at_ms: Option<u64>,
    pub session_id: Option<u64>,
    pub session_epoch: Option<u64>,
    pub operation_id: Option<u64>,
    pub generation: Option<u64>,
    pub engine: Option<String>,
    pub material_sha256: Option<String>,
    pub current: Option<PlayerStateManifest>,
    pub retired: Vec<PlayerStateManifest>,
    pub queued: Option<PlayerStateManifest>,
    pub pse_lease: Option<bool>,
    pub pse_pending_operations: Option<usize>,
    pub stage_created: Option<bool>,
    pub stage_positioned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_frame_painted: Option<bool>,
    pub background_painted: Option<bool>,
    pub background_visible: Option<bool>,
    pub background_ready: Option<bool>,
    pub cache_pin_counts: BTreeMap<String, usize>,
}

pub fn lifecycle_release_confirmed(
    lifecycle: Option<&LifecycleManifest>,
    render_present: bool,
) -> bool {
    let Some(lifecycle) = lifecycle else {
        return false;
    };
    lifecycle.current.is_none()
        && lifecycle.retired.is_empty()
        && lifecycle.queued.is_none()
        && lifecycle.pse_lease == Some(false)
        && lifecycle.cache_pin_counts.values().all(|pins| *pins == 0)
        && lifecycle.background_painted == Some(true)
        && lifecycle.background_visible == Some(true)
        && !render_present
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticipantManifest {
    pub schema: u32,
    pub session_id: String,
    pub participant_id: String,
    pub pid: u32,
    pub profile: String,
    pub agent_id: Option<String>,
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_player: Option<NativePlayerManifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render: Option<RenderManifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<LifecycleManifest>,
    pub process_state: String,
    pub connected: bool,
    pub frontend_ready: bool,
    pub stage_ready: bool,
    pub viewport: LabViewport,
    pub windows: Vec<WindowManifest>,
    pub updated_at_ms: u64,
    pub last_error: Option<String>,
}

impl ParticipantManifest {
    fn new(layout: &LabLayout, participant_id: &str, profile: String) -> Result<Self, String> {
        let participant = layout
            .participant(participant_id)
            .ok_or_else(|| format!("участник {participant_id} отсутствует в layout"))?;
        Ok(Self {
            schema: MANIFEST_SCHEMA,
            session_id: layout.session_id.clone(),
            participant_id: participant_id.into(),
            pid: std::process::id(),
            profile,
            agent_id: None,
            engine: participant.engine,
            native_player: None,
            render: None,
            lifecycle: None,
            process_state: "starting".into(),
            connected: false,
            frontend_ready: false,
            stage_ready: false,
            viewport: participant.viewport,
            windows: Vec::new(),
            updated_at_ms: now_ms(),
            last_error: None,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabReadiness {
    pub processes: bool,
    pub connections: bool,
    pub layout: bool,
    pub visibility: bool,
    pub layout_generation: u64,
    pub expected_participants: usize,
    pub expected_visible: usize,
    pub visible: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabManifest {
    pub schema: u32,
    pub session_id: String,
    pub run_dir: PathBuf,
    pub layout_path: PathBuf,
    pub lab_pid: u32,
    pub controller_pid: Option<u32>,
    pub state: String,
    pub ready: bool,
    pub started_at_ms: u64,
    pub ready_at_ms: Option<u64>,
    pub agents_connected_at_ms: Option<u64>,
    pub participants: Vec<ParticipantManifest>,
    pub visibility: Vec<crate::window::VisibilityReport>,
    pub readiness: LabReadiness,
    pub violations: Vec<crate::window::VisibilityReport>,
    pub last_error: Option<String>,
}

pub fn initialize(run_dir: impl AsRef<Path>, participant_id: &str, profile: String) -> Result<(), String> {
    let run_dir = run_dir.as_ref().to_path_buf();
    let layout = read_layout(&run_dir.join(LAYOUT_FILE))?;
    if layout.participant(participant_id).is_none() {
        return Err(format!("участник {participant_id} не назначен этой Visual Lab session"));
    }
    let stop = Arc::new(AtomicBool::new(false));
    let session = Session {
        config: SessionConfig { run_dir, participant_id: participant_id.into() },
        layout: RwLock::new(layout.clone()),
        subscribers: Mutex::new(Vec::new()),
    };
    SESSION.set(session).map_err(|_| "Visual Lab session уже инициализирована в процессе".to_string())?;
    update_manifest(|manifest| {
        *manifest = ParticipantManifest::new(&layout, participant_id, profile)?;
        Ok(())
    })?;
    spawn_layout_watcher(stop);
    Ok(())
}

pub fn is_active() -> bool {
    SESSION.get().is_some()
}

pub fn participant_id() -> Option<&'static str> {
    SESSION.get().map(|session| session.config.participant_id.as_str())
}

pub fn run_dir() -> Option<PathBuf> {
    SESSION.get().map(|session| session.config.run_dir.clone())
}

pub fn layout() -> Option<LabLayout> {
    SESSION.get().map(|session| session.layout.read().unwrap_or_else(|error| error.into_inner()).clone())
}

pub fn viewport() -> Option<LabViewport> {
    let session = SESSION.get()?;
    let participant_id = session.config.participant_id.clone();
    session
        .layout
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .participant(&participant_id)
        .map(|participant| participant.viewport)
}

pub fn viewport_rect() -> Option<(i32, i32, i32, i32)> {
    viewport().map(|viewport| viewport.rect.as_xywh())
}

pub fn subscribe(callback: Arc<dyn Fn(LabLayout) + Send + Sync>) -> Result<(), String> {
    let session = SESSION.get().ok_or_else(|| "Visual Lab session не инициализирована".to_string())?;
    callback(layout().ok_or_else(|| "layout Visual Lab недоступен".to_string())?);
    session
        .subscribers
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(callback);
    Ok(())
}

pub fn read_layout(path: &Path) -> Result<LabLayout, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("не удалось прочитать {}: {error}", path.display()))?;
    let layout: LabLayout = serde_json::from_str(&text)
        .map_err(|error| format!("некорректный {}: {error}", path.display()))?;
    layout.validate()?;
    Ok(layout)
}

pub fn write_layout(run_dir: &Path, layout: &LabLayout) -> Result<PathBuf, String> {
    layout.validate()?;
    std::fs::create_dir_all(run_dir.join("participants")).map_err(|error| error.to_string())?;
    let path = run_dir.join(LAYOUT_FILE);
    let text = serde_json::to_string_pretty(layout).map_err(|error| error.to_string())?;
    write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

pub fn update_manifest(update: impl FnOnce(&mut ParticipantManifest) -> Result<(), String>) -> Result<(), String> {
    let Some(participant_id) = participant_id().map(str::to_string) else { return Ok(()) };
    update_participant(&participant_id, update)
}

fn update_participant(
    participant_id: &str,
    update: impl FnOnce(&mut ParticipantManifest) -> Result<(), String>,
) -> Result<(), String> {
    let Some(session) = SESSION.get() else { return Ok(()) };
    let _guard = REPORT_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let layout = session.layout.read().unwrap_or_else(|error| error.into_inner()).clone();
    let path = participant_path(&session.config.run_dir, participant_id);
    let mut manifest = if path.exists() {
        let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
        serde_json::from_str::<ParticipantManifest>(&text).map_err(|error| error.to_string())?
    } else {
        ParticipantManifest::new(&layout, participant_id, String::new())?
    };
    if manifest.session_id != layout.session_id || manifest.participant_id != participant_id {
        return Err("manifest Visual Lab принадлежит другой session или участнику".into());
    }
    let previous = manifest.clone();
    update(&mut manifest)?;
    manifest.viewport = layout
        .participant(participant_id)
        .ok_or_else(|| "участник исчез из layout".to_string())?
        .viewport;
    if manifest == previous {
        return Ok(());
    }
    manifest.updated_at_ms = now_ms();
    let text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
    write_atomic(&path, text.as_bytes())
}

pub fn participant_path(run_dir: &Path, participant_id: &str) -> PathBuf {
    run_dir.join("participants").join(format!("{participant_id}.json"))
}

pub fn expected_participant_profiles(controller_profile: &str, layout: &LabLayout) -> HashMap<String, String> {
    layout
        .participants
        .iter()
        .enumerate()
        .map(|(index, participant)| {
            let profile = if index == 0 {
                controller_profile.to_string()
            } else {
                presentator_storage::profile::lab_agent_profile_name(Some(controller_profile), index)
            };
            (participant.participant_id.clone(), profile)
        })
        .collect()
}

pub fn validate_participant_manifest(
    manifest: &ParticipantManifest,
    layout: &LabLayout,
    expected_profiles: &HashMap<String, String>,
) -> Result<(), String> {
    if manifest.schema != MANIFEST_SCHEMA {
        return Err(format!("participant schema {} не поддерживается", manifest.schema));
    }
    if manifest.session_id != layout.session_id {
        return Err("participant manifest принадлежит другой session".into());
    }
    let assigned = layout
        .participant(&manifest.participant_id)
        .ok_or_else(|| "participant отсутствует в текущей layout".to_string())?;
    if manifest.viewport != assigned.viewport {
        return Err("participant viewport/layout generation устарели или изменены".into());
    }
    if manifest.pid == 0 {
        return Err("participant PID не задан".into());
    }
    if expected_profiles.get(&manifest.participant_id) != Some(&manifest.profile) {
        return Err("participant profile не соответствует ожидаемому".into());
    }
    if manifest.engine != assigned.engine {
        return Err("participant engine не соответствует layout".into());
    }
    if !matches!(manifest.process_state.as_str(), "starting" | "running" | "stopping" | "exited" | "failed") {
        return Err(format!("неизвестное process_state: {}", manifest.process_state));
    }
    if manifest.native_player.as_ref().is_some_and(|player| {
        manifest.engine.as_deref() != Some("native") || player.show_id == 0 || player.generation == 0
    }) {
        return Err("некорректный Native player identity".into());
    }
    Ok(())
}

pub fn read_participants(
    run_dir: &Path,
    layout: &LabLayout,
    expected_profiles: &HashMap<String, String>,
) -> Vec<ParticipantManifest> {
    layout
        .participants
        .iter()
        .map(|participant| {
            let path = participant_path(run_dir, &participant.participant_id);
            let (manifest, invalid) = match std::fs::read_to_string(&path) {
                Ok(text) => match serde_json::from_str::<ParticipantManifest>(&text) {
                    Ok(manifest) => {
                        let error = validate_participant_manifest(&manifest, layout, expected_profiles).err();
                        (Some(manifest), error)
                    }
                    Err(error) => (None, Some(format!("participant manifest JSON: {error}"))),
                },
                Err(error) => (None, Some(format!("{}: {error}", path.display()))),
            };
            let Some(mut manifest) = manifest else {
                let mut manifest = ParticipantManifest::new(
                    layout,
                    &participant.participant_id,
                    expected_profiles[&participant.participant_id].clone(),
                ).expect("participant принадлежит layout");
                manifest.process_state = "failed".into();
                manifest.last_error = Some(format!("Unavailable: {}", invalid.unwrap_or_else(|| "Unknown".into())));
                return manifest;
            };
            if let Some(error) = invalid {
                manifest.process_state = "failed".into();
                manifest.connected = false;
                manifest.frontend_ready = false;
                manifest.stage_ready = false;
                manifest.last_error = Some(format!("manifest rejected: {error}"));
            }
            manifest
        })
        .collect()
}

pub fn write_lab_manifest(run_dir: &Path, manifest: &LabManifest) -> Result<PathBuf, String> {
    std::fs::create_dir_all(run_dir).map_err(|error| error.to_string())?;
    let path = run_dir.join("manifest.json");
    let text = serde_json::to_string_pretty(manifest).map_err(|error| error.to_string())?;
    write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "результат Visual Lab не имеет каталога".to_string())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, bytes).map_err(|error| format!("{}: {error}", temporary.display()))?;
    replace_file(&temporary, path)
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let source_wide = wide(&source.to_string_lossy());
    let destination_wide = wide(&destination.to_string_lossy());
    let mut last_error = None;
    for attempt in 0..50 {
        let result = unsafe {
            MoveFileExW(
                PCWSTR(source_wide.as_ptr()),
                PCWSTR(destination_wide.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = Some(error);
                if attempt + 1 < 50 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }
    Err(format!(
        "{} -> {}: {}",
        source.display(),
        destination.display(),
        last_error.map_or_else(|| "unknown replace error".into(), |error| error.to_string())
    ))
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        std::fs::remove_file(destination).map_err(|error| error.to_string())?;
    }
    std::fs::rename(source, destination).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn spawn_layout_watcher(stop: Arc<AtomicBool>) {
    let Some(run_dir) = run_dir() else { return };
    let _ = std::thread::Builder::new()
        .name("presentator-visual-layout".into())
        .spawn(move || {
            #[cfg(windows)]
            watch_windows(run_dir, stop);
            #[cfg(not(windows))]
            watch_fallback(run_dir, stop);
        });
}

#[cfg(windows)]
fn watch_windows(run_dir: PathBuf, stop: Arc<AtomicBool>) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    };
    use windows::Win32::System::Threading::WaitForSingleObject;
    let path = wide(&run_dir.to_string_lossy());
    unsafe {
        let Ok(change) = FindFirstChangeNotificationW(
            PCWSTR(path.as_ptr()),
            false,
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
        ) else {
            return;
        };
        while !stop.load(Ordering::SeqCst) {
            if WaitForSingleObject(change, 200) == WAIT_OBJECT_0 {
                reload_layout();
                let _ = FindNextChangeNotification(change);
            }
        }
        let _ = FindCloseChangeNotification(change);
    }
}

#[cfg(not(windows))]
fn watch_fallback(run_dir: PathBuf, stop: Arc<AtomicBool>) {
    let mut previous = std::fs::metadata(run_dir.join(LAYOUT_FILE)).and_then(|meta| meta.modified()).ok();
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let current = std::fs::metadata(run_dir.join(LAYOUT_FILE)).and_then(|meta| meta.modified()).ok();
        if current != previous {
            previous = current;
            reload_layout();
        }
    }
}

fn reload_layout() {
    let Some(session) = SESSION.get() else { return };
    let path = session.config.run_dir.join(LAYOUT_FILE);
    let Ok(next) = read_layout(&path) else { return };
    let changed = {
        let mut current = session.layout.write().unwrap_or_else(|error| error.into_inner());
        if next.session_id != current.session_id || next.generation <= current.generation {
            return;
        }
        if next.participant(&session.config.participant_id).is_none() {
            return;
        }
        *current = next.clone();
        true
    };
    if changed {
        let subscribers = session.subscribers.lock().unwrap_or_else(|error| error.into_inner()).clone();
        for subscriber in subscribers {
            subscriber(next.clone());
        }
        let _ = update_manifest(|_| Ok(()));
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
mod reliability_tests {
    use super::*;
    use crate::geometry::compute_layout;

    fn layout() -> LabLayout {
        compute_layout(
            "reliability",
            7,
            Rect::new(0, 0, 1920, 1080).unwrap(),
            96,
            1,
            &["native".to_string()],
            None,
        )
        .unwrap()
    }

    #[test]
    fn r01_stale_session_manifest_is_rejected() {
        let layout = layout();
        let profile = "lab-visual-reliability";
        let profiles = expected_participant_profiles(profile, &layout);
        let mut manifest = ParticipantManifest::new(&layout, "controller", profile.into()).unwrap();
        manifest.session_id = "previous-session".into();
        assert!(validate_participant_manifest(&manifest, &layout, &profiles).is_err());
    }

    #[test]
    fn r02_wrong_participant_identity_is_rejected() {
        let layout = layout();
        let profile = "lab-visual-reliability";
        let profiles = expected_participant_profiles(profile, &layout);
        let mut manifest = ParticipantManifest::new(&layout, "controller", profile.into()).unwrap();
        manifest.participant_id = "agent-99".into();
        assert!(validate_participant_manifest(&manifest, &layout, &profiles).is_err());
    }

    #[test]
    fn current_manifest_with_expected_profile_and_generation_is_accepted() {
        let layout = layout();
        let profile = "lab-visual-reliability";
        let profiles = expected_participant_profiles(profile, &layout);
        let manifest = ParticipantManifest::new(&layout, "controller", profile.into()).unwrap();
        assert!(validate_participant_manifest(&manifest, &layout, &profiles).is_ok());
    }

    #[test]
    fn invalid_participant_is_retained_with_explicit_failure() {
        let layout = compute_layout(
            "reliability",
            7,
            Rect::new(0, 0, 1920, 1080).unwrap(),
            96,
            1,
            &["pse".to_string()],
            None,
        ).unwrap();
        let profile = "lab-visual-reliability";
        let profiles = expected_participant_profiles(profile, &layout);
        let root = std::env::temp_dir().join(format!(
            "presentator-invalid-manifest-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let mut manifest = ParticipantManifest::new(
            &layout,
            "agent-01",
            profiles["agent-01"].clone(),
        ).unwrap();
        manifest.native_player = Some(NativePlayerManifest { show_id: 10, generation: 1, closing: false });
        let text = serde_json::to_string(&manifest).unwrap();
        write_atomic(&participant_path(&root, "agent-01"), text.as_bytes()).unwrap();
        let records = read_participants(&root, &layout, &profiles);
        assert_eq!(records.len(), 2, "ожидаемый Agent не должен исчезать из manifest");
        let actual = records.iter().find(|entry| entry.participant_id == "agent-01").unwrap();
        assert_eq!(actual.process_state, "failed");
        assert!(actual.last_error.as_deref().is_some_and(|error| error.contains("Native player identity")));
        let _ = std::fs::remove_dir_all(root);
    }
}

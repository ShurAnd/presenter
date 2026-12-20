use crate::geometry::{LabLayout, LabViewport, Rect};
use serde::{Deserialize, Serialize};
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
pub struct WindowManifest {
    pub kind: String,
    pub hwnd: i64,
    pub owner_pid: u32,
    pub rect: Rect,
    pub visible: bool,
    pub topmost: bool,
    pub class: String,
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

pub fn read_participants(run_dir: &Path, layout: &LabLayout) -> Vec<ParticipantManifest> {
    layout
        .participants
        .iter()
        .filter_map(|participant| {
            let path = participant_path(run_dir, &participant.participant_id);
            let text = std::fs::read_to_string(path).ok()?;
            serde_json::from_str(&text).ok()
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

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

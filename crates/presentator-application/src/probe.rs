//! Диагностический headless-прогон прикладного runtime.
//!
//! Запускается только явным аргументом `--application-probe`; не создаёт
//! egui-окно и не использует пользовательский профиль восстановления. Нужен,
//! чтобы проверить команды, snapshot, сроки и подтверждённую остановку без
//! вызова `eframe::App::update`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
use presentator_recovery::SavedActiveShow;
use presentator_core::AppMode;
use presentator_core::material::{DisplayMode, MaterialKind};

use super::commands::{
    AppCommand, CommandReply, FleetCommand, RecoveryCommand, ShowCommand,
};
use super::runtime::ApplicationHandle;
use super::show_dispatch::DispatchView;

#[derive(serde::Deserialize)]
struct ProbeSavedItem {
    name: String,
    src: std::path::PathBuf,
    #[serde(default)]
    repeat: bool,
}

static PROBE_AUDIO_APPLY_DELAY_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub fn set_probe_audio_apply_delay(ms: u64) {
    PROBE_AUDIO_APPLY_DELAY_MS.store(ms, std::sync::atomic::Ordering::SeqCst);
}

#[derive(Clone, Default)]
struct ProbeAudioPortFactory {
    created_on: Arc<std::sync::Mutex<Option<String>>>,
}

#[derive(Default)]
struct ProbeAudioPort {
    tracks: Vec<super::audio::AudioTrackView>,
    info: presentator_engine_api::AudioInfo,
    message: Option<String>,
}

impl super::audio::AudioPortFactory for ProbeAudioPortFactory {
    fn create(&self, list: bool, repeat: bool, volume: u8) -> super::audio::AudioPortConnection {
        *self.created_on.lock().unwrap_or_else(|error| error.into_inner()) =
            std::thread::current().name().map(str::to_string);
        let (_tx, events) = std::sync::mpsc::channel();
        let mut port = ProbeAudioPort::default();
        super::audio::AudioPort::configure(&mut port, list, repeat, volume);
        super::audio::AudioPortConnection {
            port: Box::new(port),
            events,
        }
    }
}

impl super::audio::AudioPort for ProbeAudioPort {
    fn add(&mut self, src: std::path::PathBuf, name: String) {
        let id = self.tracks.iter().map(|track| track.id).max().unwrap_or(0) + 1;
        self.tracks.push(super::audio::AudioTrackView {
            id,
            name: name.clone(),
            src,
        });
        self.info.tracks.push(presentator_engine_api::TrackInfo { id, name });
    }

    fn apply(&mut self, command: presentator_engine_api::AudioCommand) -> Vec<std::path::PathBuf> {
        use presentator_engine_api::{AudioCommand, AudioState};
        let delay = PROBE_AUDIO_APPLY_DELAY_MS.swap(0, std::sync::atomic::Ordering::SeqCst);
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        match command {
            AudioCommand::Remove { id } => {
                let mut removed = Vec::new();
                self.tracks.retain(|track| {
                    if track.id == id {
                        removed.push(track.src.clone());
                        false
                    } else {
                        true
                    }
                });
                self.info.tracks.retain(|track| track.id != id);
                if self.info.current == Some(id) {
                    self.info.current = None;
                    self.info.state = AudioState::Stopped;
                }
                if self.info.insert == Some(id) {
                    self.info.insert = None;
                    self.info.insert_state = AudioState::Stopped;
                }
                removed
            }
            AudioCommand::Move { id, up } => {
                if let Some(index) = self.tracks.iter().position(|track| track.id == id) {
                    let other = if up { index.checked_sub(1) } else { (index + 1 < self.tracks.len()).then_some(index + 1) };
                    if let Some(other) = other {
                        self.tracks.swap(index, other);
                        self.info.tracks.swap(index, other);
                    }
                }
                Vec::new()
            }
            AudioCommand::Clear => {
                self.info.tracks.clear();
                self.info.current = None;
                self.info.insert = None;
                self.info.state = AudioState::Stopped;
                self.info.insert_state = AudioState::Stopped;
                std::mem::take(&mut self.tracks).into_iter().map(|track| track.src).collect()
            }
            AudioCommand::Play { id } => {
                if self.tracks.iter().any(|track| track.id == id) {
                    self.info.current = Some(id);
                    self.info.state = AudioState::Playing;
                }
                Vec::new()
            }
            AudioCommand::Insert { id } => {
                if self.tracks.iter().any(|track| track.id == id) {
                    self.info.insert = Some(id);
                    self.info.insert_state = AudioState::Playing;
                }
                Vec::new()
            }
            AudioCommand::EndInsert => {
                self.info.insert = None;
                self.info.insert_state = AudioState::Stopped;
                Vec::new()
            }
            AudioCommand::Toggle => {
                let (state, insert) = if self.info.insert.is_some() {
                    (&mut self.info.insert_state, true)
                } else {
                    (&mut self.info.state, false)
                };
                *state = match *state {
                    AudioState::Playing => AudioState::Paused,
                    AudioState::Paused | AudioState::Stopped | AudioState::Stopping => AudioState::Playing,
                };
                let _ = insert;
                Vec::new()
            }
            AudioCommand::Stop => {
                self.info.state = AudioState::Stopped;
                self.info.insert_state = AudioState::Stopped;
                self.info.pos = 0;
                self.info.insert_pos = 0;
                Vec::new()
            }
            AudioCommand::Next | AudioCommand::Previous => {
                if !self.tracks.is_empty() {
                    let current = self.info.current.and_then(|id| self.tracks.iter().position(|track| track.id == id)).unwrap_or(0);
                    let next = if matches!(command, AudioCommand::Next) {
                        (current + 1) % self.tracks.len()
                    } else {
                        (current + self.tracks.len() - 1) % self.tracks.len()
                    };
                    self.info.current = Some(self.tracks[next].id);
                    self.info.state = AudioState::Playing;
                }
                Vec::new()
            }
            AudioCommand::Seek { secs } => {
                if self.info.insert.is_some() {
                    self.info.insert_pos = secs;
                } else {
                    self.info.pos = secs;
                }
                Vec::new()
            }
            AudioCommand::Mode { list, repeat } => {
                self.info.list = list;
                self.info.repeat = repeat;
                Vec::new()
            }
            AudioCommand::Volume { volume } => {
                self.info.volume = volume.min(100);
                Vec::new()
            }
            AudioCommand::Ignored => Vec::new(),
        }
    }

    fn on_event(&mut self, _event: presentator_engine_api::AudioEvent) -> bool {
        false
    }

    fn configure(&mut self, list: bool, repeat: bool, volume: u8) {
        self.info.list = list;
        self.info.repeat = repeat;
        self.info.volume = volume.min(100);
    }

    fn info(&self) -> presentator_engine_api::AudioInfo {
        self.info.clone()
    }

    fn message(&self) -> Option<String> {
        self.message.clone()
    }

    fn tracks(&self) -> Vec<super::audio::AudioTrackView> {
        self.tracks.clone()
    }
}

struct ProbeClock;

impl presentator_core::Clock for ProbeClock {
    fn now(&self) -> presentator_core::LocalTime {
        presentator_core::LocalTime {
            h: 7,
            m: 8,
            s: 9,
            day: 10,
            month: 11,
            year: 2026,
            dow: 2,
            ms: 12,
        }
    }
}

struct ProbeSecretProtector;

impl presentator_core::SecretProtector for ProbeSecretProtector {
    fn protect(&self, secret: &str) -> Result<String, String> {
        Ok(presentator_core::hex(secret.as_bytes()))
    }

    fn unprotect(&self, blob: &str) -> Result<String, String> {
        if blob.len() % 2 != 0 {
            return Err("probe credential blob is invalid".into());
        }
        let mut bytes = Vec::with_capacity(blob.len() / 2);
        for chunk in blob.as_bytes().chunks_exact(2) {
            let text = std::str::from_utf8(chunk).map_err(|_| "probe credential blob is invalid")?;
            bytes.push(u8::from_str_radix(text, 16).map_err(|_| "probe credential blob is invalid")?);
        }
        String::from_utf8(bytes).map_err(|_| "probe credential blob is invalid".into())
    }
}

struct ProbeFileLock;
impl presentator_storage::ports::FileLockGuard for ProbeFileLock {}
struct ProbeConfigLock;
impl presentator_storage::ports::ConfigFileLockGuard for ProbeConfigLock {}

#[derive(Clone, Copy, Default)]
struct ProbeFileLockProvider;

impl presentator_storage::ports::FileLockProvider for ProbeFileLockProvider {
    fn acquire(&self, _path: &std::path::Path) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        Ok(Box::new(ProbeFileLock))
    }

    fn acquire_with(
        &self,
        _path: &std::path::Path,
        _wait: Duration,
    ) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        Ok(Box::new(ProbeFileLock))
    }
}

#[derive(Clone, Copy, Default)]
struct ProbeConfigFileLockProvider;

impl presentator_storage::ports::ConfigFileLockProvider for ProbeConfigFileLockProvider {
    fn acquire(&self, _path: &std::path::Path) -> Result<Box<dyn presentator_storage::ports::ConfigFileLockGuard>, String> {
        Ok(Box::new(ProbeConfigLock))
    }
}

#[derive(Clone, Copy, Default)]
struct ProbeFileSafety;

impl presentator_storage::ports::FileSafety for ProbeFileSafety {
    fn is_plain_dir(&self, path: &std::path::Path) -> bool {
        std::fs::symlink_metadata(path)
            .map(|metadata| metadata.file_type().is_dir())
            .unwrap_or(false)
    }

    fn free_space(&self, _path: &std::path::Path) -> Option<u64> {
        None
    }
}

pub fn probe_dependencies(dir: &std::path::Path) -> super::runtime::ApplicationDependencies {
    super::runtime::ApplicationDependencies::new(
        Arc::new(ProbeClock),
        Arc::new(ProbeAudioPortFactory::default()),
        Arc::new(ProbeSecretProtector),
        Arc::new(ProbeFileLockProvider),
        Arc::new(ProbeConfigFileLockProvider),
        dir.join("vinteo_settings.json"),
    )
}

#[cfg(debug_assertions)]
pub fn hold_runtime_for_probe(handle: &ApplicationHandle, duration: Duration) -> Result<(), String> {
    let (started, started_rx) = std::sync::mpsc::sync_channel(1);
    handle
        .try_submit(AppCommand::DiagnosticHold(duration, Some(started)))
        .map_err(|error| format!("diagnostic hold submit: {error:?}"))?;
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|error| format!("diagnostic hold не начался: {error}"))
}

pub fn run() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!(
        "presentator-application-probe-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("probe dir: {error}"))?;
    let result = run_in(&dir, dir.join("recovery.json"));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn probe_image_buffer_contract() -> Result<(), String> {
    use presentator_engine_api::{AlphaRepresentation, ImageBuffer, PixelFormat};

    let padded = ImageBuffer::new(
        2,
        1,
        PixelFormat::Rgba8,
        AlphaRepresentation::Straight,
        12,
        vec![10, 20, 30, 40, 50, 60, 70, 80, 99, 99, 99, 99],
    )
    .map_err(|error| error.to_string())?
    .with_identity(17, 23);
    if padded.request_id() != Some(17)
        || padded.generation() != Some(23)
        || padded.row_stride() != 12
        || padded.packed_len().map_err(|error| error.to_string())? != 8
        || padded.data() != [10, 20, 30, 40, 50, 60, 70, 80, 99, 99, 99, 99]
    {
        return Err("image buffer identity/stride/data нарушены".into());
    }
    padded.validate().map_err(|error| error.to_string())?;

    let premultiplied = ImageBuffer::rgba_premultiplied(1, 1, vec![128, 64, 32, 128])
        .map_err(|error| error.to_string())?;
    if premultiplied.alpha() != AlphaRepresentation::Premultiplied
        || premultiplied.data() != [128, 64, 32, 128]
        || !premultiplied.is_packed()
    {
        return Err("premultiplied image buffer нарушен".into());
    }
    if ImageBuffer::rgba_straight(2, 2, vec![0; 15]).is_ok()
        || ImageBuffer::rgba_straight(u32::MAX, 2, Vec::new()).is_ok()
    {
        return Err("image buffer принял неверную длину или переполнение".into());
    }
    Ok(())
}

fn run_in(dir: &std::path::Path, state_path: std::path::PathBuf) -> Result<String, String> {
    probe_image_buffer_contract()?;

    let audio_probe = ProbeAudioPortFactory::default();
    let dependencies = super::runtime::ApplicationDependencies::new(
        Arc::new(ProbeClock),
        Arc::new(audio_probe.clone()),
        Arc::new(ProbeSecretProtector),
        Arc::new(ProbeFileLockProvider),
        Arc::new(ProbeConfigFileLockProvider),
        dir.join("vinteo_settings.json"),
    );
    let handle = ApplicationHandle::start(
        AppMode::Controller,
        Some(state_path.clone()),
        Arc::new(|| {}),
        dependencies.clone(),
    );
    #[cfg(debug_assertions)]
    let vinteo_probe;
    #[cfg(debug_assertions)]
    let scene_probe;
    let mut playback_adapter = ProbePlaybackAdapter::default();
    let mut probe_fleet_event_tx = Vec::new();
    if !wait_until(Duration::from_secs(2), || {
        audio_probe
            .created_on
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some()
    }) {
        return Err("AudioPort factory не была вызвана".into());
    }
    let audio_thread = audio_probe
        .created_on
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    if audio_thread.as_deref() != Some("application-runtime") {
        return Err(format!("AudioPort создан не в runtime-потоке: {audio_thread:?}"));
    }
    let initial = handle.snapshot();
    if initial.recovery.prompt.is_some()
        || initial.recovery.enabled
        || !initial.recovery.write_disabled
    {
        return Err("runtime неожиданно включил удалённое восстановление прежнего Operator show".into());
    }

    match handle.submit(AppCommand::Recovery(RecoveryCommand::Discard)) {
        CommandReply::Discarded(Err(error)) if initial.recovery.write_disabled => {
            if error.is_empty() {
                return Err("disabled recovery Discard не сообщил причину".into());
            }
        }
        other => return Err(format!("Discard при отключённом recovery: неожиданный ответ {other:?}")),
    }
    match handle.submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(
        !initial.recovery.write_disabled,
    ))) {
        CommandReply::Accepted { .. } => {}
        other => return Err(format!("SetEnabled: неожиданный ответ {other:?}")),
    }
    match handle.submit(AppCommand::Recovery(RecoveryCommand::Flush {
        saved: None,
        active: false,
    })) {
        CommandReply::Saved(Ok(())) => {}
        CommandReply::Saved(Err(error)) if initial.recovery.write_disabled => {
            if error.is_empty() {
                return Err("disabled recovery Flush не сообщил причину".into());
            }
        }
        other => return Err(format!("Flush при отключённом recovery: неожиданный ответ {other:?}")),
    }

    // Асинхронная постановка команды и подтверждение через CommandJournal.
    let async_id = handle
        .try_submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(false)))
        .map_err(|error| format!("try_submit: {error:?}"))?;
    if !wait_until(Duration::from_secs(1), || {
        matches!(
            handle.command_result(async_id),
            Some(CommandReply::Accepted { .. })
        )
    }) {
        return Err("try_submit не подтвердил результат команды".into());
    }

    #[cfg(debug_assertions)]
    match handle.submit(AppCommand::Recovery(RecoveryCommand::TestReplaceStore(state_path.clone()))) {
        CommandReply::Accepted { .. } => {}
        other => return Err(format!("TestReplaceStore: неожиданный ответ {other:?}")),
    }

    // Сроки исполняет поток runtime. Небольшое ожидание здесь — часть
    // диагностического прогона, а не рабочая задержка показа.
    std::thread::sleep(Duration::from_millis(300));
    // Команда, меняющая состояние, публикует snapshot вместе с текущими
    // метриками; иначе они обновляются только раз в секунду.
    let _ = handle.submit(AppCommand::Recovery(RecoveryCommand::CancelPending));
    let snapshot = handle.snapshot();
    if snapshot.metrics.iterations == 0 || snapshot.metrics.deadline_fires == 0 {
        return Err("планировщик runtime не выполнил ни одного срока".into());
    }
    if snapshot.revision == 0 {
        return Err("snapshot не публиковался".into());
    }

    #[cfg(debug_assertions)]
    if !presentator_fleet::controller::diagnostic_abnormal_stop_preserves_error() {
        return Err("причина аварийной остановки Controller потеряна".into());
    }

    // Fleet transport ingress: production runtime принимает настоящий
    // sync_channel событий, владеет registry и публикует read-only snapshot.
    {
        let (event_tx, event_rx) = std::sync::mpsc::sync_channel(16);
        match handle.submit(AppCommand::Fleet(FleetCommand::Attach {
            receiver: event_rx,
            handle: None,
            reset: true,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Attach: неожиданный ответ {other:?}")),
        }
        let wake = handle.fleet_wake();
        let attach_generation = handle.snapshot().fleet.generation;
        event_tx
            .send(presentator_fleet::FleetEvent::ServerStarted {
                address: "127.0.0.1:1".into(),
            })
            .map_err(|error| format!("probe fleet server send: {error}"))?;
        wake.wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            snapshot.fleet.server_running && snapshot.fleet.server_address == "127.0.0.1:1"
        }) {
            return Err("Fleet ServerStarted не отразился в snapshot".into());
        }
        let mut record = presentator_fleet::registry::AgentRecord::new("probe-agent", "Probe Agent");
        record.state = presentator_fleet::registry::AgentConnectionState::Online;
        record.session_id = 42;
        record.capabilities.slide_sync = true;
        record.capabilities.remote_show = true;
        event_tx
            .send(presentator_fleet::FleetEvent::AgentUpsert(record.clone()))
            .map_err(|error| format!("probe fleet upsert send: {error}"))?;
        wake.wake();
        if !wait_until(Duration::from_secs(2), || {
            handle.snapshot().fleet.registry.get("probe-agent").is_some_and(|agent| {
                agent.state == presentator_fleet::registry::AgentConnectionState::Online
                    && agent.session_id == 42
                    && agent.capabilities.slide_sync
            })
        }) {
            return Err("Fleet AgentUpsert не попал в application registry".into());
        }

        // Новая сессия 43; запоздалый offline старой сессии 42 не должен
        // перевести агент в Offline.
        let mut newer = record.clone();
        newer.session_id = 43;
        event_tx
            .send(presentator_fleet::FleetEvent::AgentUpsert(newer))
            .map_err(|error| format!("probe fleet reconnect send: {error}"))?;
        event_tx
            .send(presentator_fleet::FleetEvent::AgentOffline {
                agent_id: "probe-agent".into(),
                session_id: 42,
                error: "stale".into(),
            })
            .map_err(|error| format!("probe fleet stale offline send: {error}"))?;
        wake.wake();
        if !wait_until(Duration::from_secs(2), || {
            handle.snapshot().fleet.registry.get("probe-agent").is_some_and(|agent| {
                agent.state == presentator_fleet::registry::AgentConnectionState::Online
                    && agent.session_id == 43
            })
        }) {
            return Err("устаревший AgentOffline изменил новую сессию registry".into());
        }

        event_tx
            .send(presentator_fleet::FleetEvent::AgentOffline {
                agent_id: "probe-agent".into(),
                session_id: 43,
                error: "probe".into(),
            })
            .map_err(|error| format!("probe fleet offline send: {error}"))?;
        wake.wake();
        if !wait_until(Duration::from_secs(2), || {
            handle.snapshot().fleet.registry.get("probe-agent").is_some_and(|agent| {
                agent.state == presentator_fleet::registry::AgentConnectionState::Offline
                    && agent.session_id == 0
            })
        }) {
            return Err("актуальный AgentOffline не применился к registry".into());
        }

        let forwarded = handle.drain_fleet_events(16);
        if !forwarded.iter().any(|event| {
            matches!(
                event,
                crate::fleet::FleetForward::AgentUpsert {
                    generation,
                    ..
                } if *generation == attach_generation
            )
        }) {
            return Err("GUI не получил FleetForward::AgentUpsert своего поколения".into());
        }

        event_tx
            .send(presentator_fleet::FleetEvent::AgentRemoved { agent_id: "probe-agent".into() })
            .map_err(|error| format!("probe fleet remove send: {error}"))?;
        wake.wake();
        if !wait_until(Duration::from_secs(2), || {
            handle.snapshot().fleet.registry.get("probe-agent").is_none()
        }) {
            return Err("AgentRemoved не удалил запись из registry".into());
        }
        match handle.submit(AppCommand::Fleet(FleetCommand::Detach { clear: true })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Detach: неожиданный ответ {other:?}")),
        }
        if handle.snapshot().fleet.attached {
            return Err("Fleet receiver остался привязан после Detach".into());
        }
        let detached_generation = handle.snapshot().fleet.generation;
        if detached_generation != attach_generation {
            return Err("Detach не должен инвалидировать финальные результаты поколения".into());
        }
        let (second_tx, second_rx) = std::sync::mpsc::sync_channel(4);
        match handle.submit(AppCommand::Fleet(FleetCommand::Attach {
            receiver: second_rx,
            handle: None,
            reset: true,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("повторный Fleet Attach: {other:?}")),
        }
        if handle.snapshot().fleet.generation == detached_generation {
            return Err("повторный Attach не сменил generation Controller".into());
        }
        let _ = second_tx.send(presentator_fleet::FleetEvent::ServerStopped);
        let _ = handle.submit(AppCommand::Fleet(FleetCommand::Detach { clear: true }));
    }

    // ShowService: production ShowCoordinator без egui; проверяем реальные
    // Start/Next/Previous/GoTo и read-only snapshot.
    {
        use presentator_fleet::protocol::FileMeta;
        use presentator_core::material::DisplayMode;
        use crate::show_coordinator::ParticipantSeed;
        use std::collections::BTreeMap;

        let mut show = crate::show::ShowService::default();
        let seeds = vec![
            ParticipantSeed {
                agent_id: "show-a".into(),
                session_id: 1,
                show_id: 11,
                slide_sync: true,
                chairman_control: true,
                raster_show: false,
                chairman_ack: true,
            },
            ParticipantSeed {
                agent_id: "show-b".into(),
                session_id: 2,
                show_id: 12,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            },
        ];
        let modes = BTreeMap::from([
            ("show-a".into(), DisplayMode::Native),
            ("show-b".into(), DisplayMode::Native),
        ]);
        let material = FileMeta {
            sha256: "b".repeat(64),
            size: 1_024,
            name: "show-probe.pptx".into(),
        };
        let _start = show.start_with_modes(900, material.clone(), seeds, &modes);
        let initial = show.snapshot();
        if initial.group_id != 900 || initial.participants.len() != 2 {
            return Err("ShowService start не создал группу из двух Agent".into());
        }
        if initial.revision == 0 {
            return Err("ShowSnapshot не содержит revision".into());
        }
        let first = initial
            .participants
            .values()
            .next()
            .ok_or_else(|| "ShowSnapshot без участников".to_string())?;
        if first.session_id == 0
            || !first.online
            || first.agent_id.is_empty()
            || first.display_mode != DisplayMode::Native
        {
            return Err("ShowSnapshot participant identity/mode повреждён".into());
        }
        let _participant_details = (
            first.show_id,
            first.actual_display_mode,
            first.phase,
            first.current_position.and_then(|position| position.index()),
            first.current_click,
            first.locally_closed,
            first.error.as_deref(),
        );
        let _initial_details = (
            initial.kind,
            initial.target_slide,
            initial.target_click,
            initial.total_slides,
            initial.closing,
            initial.restoring,
            initial.selected_targets.len(),
            &initial.control_source,
            initial.chairman_appointment.as_deref(),
            initial.navigation.prev,
            initial.navigation.next,
        );
        let mut next = || 1u64;
        let _plan = show
            .next(Instant::now(), &mut next)
            .map_err(|error| format!("ShowService Next: {error}"))?;
        let after_next = show.snapshot();
        if after_next.target_slide.index() != Some(2) {
            return Err("ShowService Next не изменил target slide на 2".into());
        }
        if after_next.revision <= initial.revision {
            return Err("ShowService Next не увеличил revision снимка".into());
        }
        let mut prev_next = || 2u64;
        let _ = show
            .prev(Instant::now(), &mut prev_next)
            .map_err(|error| format!("ShowService Previous: {error}"))?;
        let after_prev = show.snapshot();
        if after_prev.target_slide.index() != Some(1) {
            return Err("ShowService Previous не вернул target slide на 1".into());
        }
        if after_prev.revision <= after_next.revision {
            return Err("ShowService Previous не увеличил revision снимка".into());
        }
        let mut goto_next = || 3u64;
        let _ = show
            .go_to(3, Instant::now(), &mut goto_next)
            .map_err(|error| format!("ShowService GoTo: {error}"))?;
        let after_goto = show.snapshot();
        if after_goto.target_slide.index() != Some(3) {
            return Err("ShowService GoTo не установил target slide 3".into());
        }
        if after_goto.revision <= after_prev.revision {
            return Err("ShowService GoTo не увеличил revision снимка".into());
        }
        // Read-only snapshot не должен раскрывать mutable coordinator.
        if after_goto.material.name.as_str() != "show-probe.pptx" {
            return Err("ShowService snapshot потерял material identity".into());
        }
        // Локальное действие оператора меняет target один раз. Подтверждение
        // Agent не должно трактоваться как новое пользовательское намерение.
        let mut local_next = || 41u64;
        let _ = show
            .local_operator_click(2, 0, None, Instant::now(), &mut local_next)
            .map_err(|error| format!("ShowService LocalOperatorClick: {error}"))?;
        let after_local = show.snapshot();
        if after_local.target_slide.index() != Some(2) {
            return Err("LocalOperatorClick не установил target slide 2".into());
        }
        let status = presentator_fleet::protocol::PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: 11,
            phase: presentator_fleet::protocol::PresentationPhase::Shown,
            file: Some(material.clone()),
            error: None,
            focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
            confirmed: true,
            current_slide: Some(2),
            total_slides: Some(3),
            click_index: None,
            click_count: None,
            media: None,
            state_seq: 2,
            display_mode: DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        let _ = show.on_status_reconciled(
            "show-a",
            &status,
            Instant::now(),
            &mut || 0,
        );
        if show.snapshot().target_slide.index() != Some(2) {
            return Err("Agent status изменил пользовательский target slide".into());
        }

        // Реальный сетевой исполнитель с recording sink: проверяем не только
        // target_slide, но и фактически сформированные команды/идентификаторы.
        let sink = RecordingSink::default();
        let view = DispatchView {
            ppt_closing: false,
            powerpoint: true,
            participants: after_goto
                .participants
                .values()
                .map(|participant| crate::show_dispatch::DispatchParticipant {
                    agent_id: participant.agent_id.clone(),
                    display_mode: participant.display_mode,
                    animation_sync: participant.animation_sync,
                })
                .collect(),
            sessions: after_goto
                .participants
                .values()
                .map(|participant| (participant.agent_id.clone(), participant.session_id))
                .collect(),
        };
        let commands = vec![
            crate::show_coordinator::ShowCommand {
                agent_id: "show-a".into(),
                session_id: 1,
                show_id: 11,
                operation_id: 101,
                position: presentator_core::material::ShowPosition::Indexed(3),
                click_index: None,
                absolute_click: false,
            },
            crate::show_coordinator::ShowCommand {
                agent_id: "show-b".into(),
                session_id: 2,
                show_id: 12,
                operation_id: 102,
                position: presentator_core::material::ShowPosition::Indexed(3),
                click_index: None,
                absolute_click: false,
            },
            crate::show_coordinator::ShowCommand {
                agent_id: "show-a".into(),
                session_id: 99,
                show_id: 11,
                operation_id: 103,
                position: presentator_core::material::ShowPosition::Indexed(4),
                click_index: None,
                absolute_click: false,
            },
        ];
        let media = vec![crate::show_coordinator::MediaGroupCommand {
            agent_id: "show-a".into(),
            session_id: 1,
            show_id: 11,
            operation_id: 201,
            presentation_sha256: "b".repeat(64),
            slide_number: 3,
            shape_id: 7,
            control: presentator_fleet::protocol::MediaControl::Play,
            media: None,
        }];
        let native = vec![crate::show_coordinator::NativeActionCommand {
            agent_id: "show-a".into(),
            session_id: 1,
            show_id: 11,
            operation_id: 202,
            action: presentator_fleet::protocol::NativeAction::Next,
        }];
        let video = vec![crate::show_coordinator::VideoGroupCommand {
            agent_id: "show-b".into(),
            session_id: 2,
            show_id: 12,
            operation_id: 203,
            control: presentator_fleet::protocol::VideoControl::Pause,
        }];
        let mut raster = NoRaster;
        let dispatch = crate::show_dispatch::execute_actions(
            &[],
            &[],
            &[],
            &media,
            &native,
            &video,
            &commands,
            &view,
            Some(&sink),
            &mut raster,
        );
        if dispatch.sent != 5
            || dispatch.stale_session != 1
            || dispatch.no_connection != 0
            || dispatch.invalid != 0
            || dispatch.failures.len() != 1
            || dispatch.failed() != 1
        {
            return Err(format!(
                "dispatch classification: sent={} stale={} offline={} invalid={} errors={}",
                dispatch.sent,
                dispatch.stale_session,
                dispatch.no_connection,
                dispatch.invalid,
                dispatch.failures.len()
            ));
        }
        let calls = sink.calls.borrow();
        if calls.len() != 5 {
            return Err(format!("dispatch sink получил {} команд вместо 5", calls.len()));
        }
        // Порядок исполнителя: media → native → video → navigation. Устаревшая
        // команда 103 не должна попасть в транспорт.
        let expected = [
            ("show-a", 1, 201, 11),
            ("show-a", 1, 202, 11),
            ("show-b", 2, 203, 12),
            ("show-a", 1, 101, 11),
            ("show-b", 2, 102, 12),
        ];
        for (index, (call, expected)) in calls.iter().zip(expected).enumerate() {
            if call.agent_id != expected.0
                || call.session_id != expected.1
                || call.operation_id != expected.2
                || call.show_id != expected.3
            {
                return Err(format!(
                    "dispatch call[{index}] не совпал: agent={} session={} operation={} show={}",
                    call.agent_id, call.session_id, call.operation_id, call.show_id
                ));
            }
        }
        let mut operation_ids = std::collections::HashSet::new();
        for call in calls.iter() {
            if !operation_ids.insert(call.operation_id) {
                return Err("dispatch повторил OperationId".into());
            }
        }
        if calls.iter().any(|call| call.operation_id == 103) {
            return Err("dispatch отправил устаревшую команду 103".into());
        }
        drop(calls);
        if dispatch.failures[0].kind != "navigation"
            || dispatch.failures[0].operation_id != 103
        {
            return Err("dispatch классифицировал устаревшую команду неверно".into());
        }
        // Исполнитель не должен зависеть от App/egui; проверка source делает
        // отдельный packaging-check, здесь фиксируем фактический маршрут.

        // Прикладной жизненный цикл проверяется на production ShowService.
        // Сначала подтверждаем Open статусами Shown, чтобы Close/ForceFinish
        // формировали команды по тем же правилам, что и в рабочем GUI.
        use presentator_fleet::protocol::{
            PresentationFocus, PresentationPhase, PresentationStatus,
        };
        show.authorize_session("show-a", 1);
        show.authorize_session("show-b", 2);
        let lifecycle_now = Instant::now();
        for (agent_id, session_id, show_id) in [("show-a", 1u64, 11u64), ("show-b", 2u64, 12u64)] {
            let status = PresentationStatus {
                session_id,
                operation_id: 0,
                show_id,
                phase: PresentationPhase::Shown,
                file: Some(material.clone()),
                error: None,
                focus: PresentationFocus::Confirmed,
                confirmed: true,
                current_slide: Some(1),
                total_slides: Some(3),
                click_index: None,
                click_count: None,
                media: None,
                state_seq: 1,
                display_mode: DisplayMode::Native,
                video: None,
                trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
            };
            let _ = show.on_status_reconciled(
                agent_id,
                &status,
                lifecycle_now,
                &mut || 0,
            );
        }
        if !show.active().is_some_and(|active| {
            active
                .participants
                .values()
                .all(|participant| participant.phase == PresentationPhase::Shown)
        }) {
            return Err("ShowService не подтвердил Open статусами Shown".into());
        }

        match show.begin_chairman_transfer("show-a", lifecycle_now) {
            Ok(true) => {}
            other => return Err(format!("Chairman Lock: неожиданный результат {other:?}")),
        }
        show.cancel_chairman_transfer()
            .map_err(|error| format!("Chairman cancel: {error}"))?;

        let mut restore_next = || 401u64;
        let restore = show
            .restore(None, lifecycle_now, &mut restore_next)
            .map_err(|error| format!("ShowService Restore: {error}"))?;
        if !restore.commands.is_empty() || !restore.open.is_empty() || !restore.close.is_empty() {
            return Err("ShowService Restore повторно открывает уже Shown участников".into());
        }

        let close = show.close_active();
        if close.close.len() != 2 || !show.snapshot().closing {
            return Err(format!(
                "ShowService Close: команд={} closing={}",
                close.close.len(),
                show.snapshot().closing
            ));
        }
        let finish = show.force_finish_active();
        if finish.close.len() != 2 || show.active().is_some() || show.retired().count() != 2 {
            return Err(format!(
                "ShowService ForceFinish: команд={} active={} retired={}",
                finish.close.len(),
                show.active().is_some(),
                show.retired().count()
            ));
        }
        let transaction = show.begin_transaction();
        let before_rollback = show.snapshot().revision;
        show.set_target_selected("rollback-probe", true);
        show.rollback(transaction);
        if show.snapshot().revision <= before_rollback {
            return Err("ShowTransaction rollback уменьшил/не изменил revision".into());
        }
    }

    // Материалы и мероприятие: production MaterialService/EventService без egui.
    {
        use crate::material_runtime::{
            EventCommand, MaterialCommand, MaterialEffect,
        };
        use crate::materials::{NewMaterial, SavedMaterial};
        use crate::material_snapshot::PreparationStatus;

        let slides_root = dir.join("probe-material-slides");
        let pdf_path = dir.join("probe-a.pdf");
        let image_path = dir.join("probe-b.png");
        let pptx_path = dir.join("probe-c.pptx");
        for path in [&pdf_path, &image_path, &pptx_path] {
            std::fs::write(path, b"probe-material")
                .map_err(|error| format!("probe material write: {error}"))?;
        }
        match handle.submit(AppCommand::Event(EventCommand::New {
            slides_root: slides_root.clone(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Event New: неожиданный ответ {other:?}")),
        }
        match handle.submit(AppCommand::Material(MaterialCommand::AddMaterials {
            materials: vec![
                NewMaterial { path: pdf_path.clone(), name: Some("probe-a.pdf".into()) },
                NewMaterial { path: image_path.clone(), name: Some("probe-b.png".into()) },
                NewMaterial { path: pptx_path.clone(), name: Some("probe-c.pptx".into()) },
            ],
            slides_root: slides_root.clone(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("AddMaterials: неожиданный ответ {other:?}")),
        }
        let added = handle.snapshot();
        let ids: Vec<u64> = added.materials.materials.iter().map(|m| m.id).collect();
        if ids.len() != 3 || ids[0] == ids[1] || ids[1] == ids[2] {
            return Err(format!("MaterialId не стабильны/уникальны: {ids:?}"));
        }
        match handle.submit(AppCommand::Material(MaterialCommand::MoveMaterial {
            id: ids[1],
            up: true,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("MoveMaterial: неожиданный ответ {other:?}")),
        }
        let reordered = handle.snapshot().materials.clone();
        if reordered.materials.first().map(|m| m.id) != Some(ids[1]) {
            return Err("MoveMaterial не изменил порядок authoritative списка".into());
        }
        match handle.submit(AppCommand::Material(MaterialCommand::RenameMaterial {
            id: ids[1],
            name: "probe-b-renamed.png".into(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("RenameMaterial: {other:?}")),
        }
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .is_none_or(|material| material.name != "probe-b-renamed.png")
        {
            return Err("RenameMaterial не обновил authoritative metadata".into());
        }
        let effects = handle.drain_material_effects(32);
        let mut preparations = Vec::new();
        let mut hashes = Vec::new();
        for effect in effects {
            match effect {
                MaterialEffect::PrepareMaterial { id, generation, .. } => {
                    preparations.push((id, generation));
                }
                MaterialEffect::HashMaterial { id, generation, .. } => {
                    hashes.push((id, generation));
                }
            }
        }
        let expected_order: Vec<String> = reordered
            .materials
            .iter()
            .map(|material| format!("i:{}", material.id))
            .collect();
        let sync_order: Vec<String> = handle
            .snapshot()
            .sync
            .desired
            .iter()
            .map(|material| material.key.clone())
            .collect();
        if sync_order != expected_order {
            return Err(format!(
                "application-owned desired set не отразил порядок материалов: {:?}",
                sync_order
            ));
        }
        if preparations.len() != 3 || hashes.len() != 3 {
            return Err(format!(
                "material effects: prepare={} hash={}",
                preparations.len(),
                hashes.len()
            ));
        }
        for (id, generation) in &hashes {
            match handle.submit(AppCommand::Material(MaterialCommand::IdentityReady {
                id: *id,
                generation: *generation,
                sha256: format!("{:064x}", id),
                size: 14,
            })) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("IdentityReady: {other:?}")),
            }
        }
        match handle.submit(AppCommand::Material(MaterialCommand::CancelPreparation {
            id: ids[2],
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("CancelPreparation: {other:?}")),
        }
        let retry_generation = preparations
            .iter()
            .find(|(id, _)| *id == ids[1])
            .map(|(_, generation)| *generation)
            .unwrap_or(1);
        for (id, generation) in preparations {
            let result = if id == ids[0] {
                Ok((Some(pdf_path.clone()), 3))
            } else if id == ids[1] {
                Err("probe preparation failure".into())
            } else {
                // Поздний результат после отмены не должен применяться.
                Ok((None, 99))
            };
            match handle.submit(AppCommand::Material(
                MaterialCommand::PreparationFinished {
                    id,
                    generation,
                    result,
                    linked: Vec::new(),
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("PreparationFinished: {other:?}")),
            }
        }
        let prepared = handle.snapshot().materials.clone();
        if prepared.get(ids[0]).is_none_or(|m| {
            m.status != PreparationStatus::Ready
                || m.pages != 3
                || m.revision == 0
                || !m.native_ready
                || (m.raster_ready && m.raster_slides == 0)
        }) {
            return Err("MaterialService не применил успешную подготовку".into());
        }
        if !matches!(
            prepared.get(ids[1]).map(|m| &m.status),
            Some(PreparationStatus::Error(_))
        ) {
            return Err("MaterialService не сохранил ошибку подготовки".into());
        }
        if prepared.get(ids[2]).map(|m| &m.status)
            != Some(&PreparationStatus::Cancelled)
        {
            return Err("поздний результат отменённой подготовки изменил состояние".into());
        }
        // Retry того же MaterialId: старый результат не должен перезаписать
        // новый Preparing, а новый generation обязан примениться.
        match handle.submit(AppCommand::Material(MaterialCommand::RetryPreparation {
            id: ids[1],
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("RetryPreparation: {other:?}")),
        }
        let _ = handle.submit(AppCommand::Material(MaterialCommand::PreparationFinished {
            id: ids[1],
            generation: retry_generation,
            result: Ok((None, 77)),
            linked: Vec::new(),
        }));
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .is_none_or(|material| material.status != PreparationStatus::Preparing)
        {
            return Err("старый результат перезаписал RetryPreparation".into());
        }
        match handle.submit(AppCommand::Material(MaterialCommand::PreparationFinished {
            id: ids[1],
            generation: retry_generation.saturating_add(1),
            result: Ok((Some(image_path.clone()), 1)),
            linked: Vec::new(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Retry result: {other:?}")),
        }
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .is_none_or(|material| material.status != PreparationStatus::Ready)
        {
            return Err("новый generation подготовки не применился".into());
        }
        let ready_revision = handle
            .snapshot()
            .materials
            .get(ids[1])
            .map(|material| material.revision)
            .unwrap_or(0);
        let _ = handle.submit(AppCommand::Material(MaterialCommand::PreparationFinished {
            id: ids[1],
            generation: retry_generation.saturating_add(1),
            result: Ok((Some(image_path.clone()), 1)),
            linked: Vec::new(),
        }));
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .is_none_or(|material| {
                material.status != PreparationStatus::Ready || material.revision != ready_revision
            })
        {
            return Err("повторный terminal result подготовки применился второй раз".into());
        }
        // IdentityObserved старого поколения не восстанавливает SHA-256
        // предыдущей подготовки после Retry.
        let current_hash_generation = handle
            .snapshot()
            .materials
            .get(ids[1])
            .map(|material| material.hash_generation)
            .ok_or_else(|| "нет hash_generation после Retry".to_string())?;
        let _ = handle.submit(AppCommand::Material(MaterialCommand::IdentityObserved {
            id: ids[1],
            generation: current_hash_generation.saturating_sub(1),
            sha256: "d".repeat(64),
            size: 1,
        }));
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .is_some_and(|material| material.sha256.is_some())
        {
            return Err("старый IdentityObserved восстановил SHA-256".into());
        }
        match handle.submit(AppCommand::Material(MaterialCommand::IdentityObserved {
            id: ids[1],
            generation: current_hash_generation,
            sha256: "f".repeat(64),
            size: 2,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("current IdentityObserved: {other:?}")),
        }
        if handle
            .snapshot()
            .materials
            .get(ids[1])
            .and_then(|material| material.sha256.clone())
            != Some("f".repeat(64))
        {
            return Err("актуальный IdentityObserved не применился".into());
        }
        let transfer_sha = handle
            .snapshot()
            .materials
            .get(ids[1])
            .and_then(|material| material.sha256.clone())
            .unwrap_or_else(|| format!("{:064x}", ids[1]));
        match handle.submit(AppCommand::Material(MaterialCommand::UpdateTransferState {
            id: ids[1],
            sha256: transfer_sha,
            status: crate::material_snapshot::TransferStatus::Ready,
            progress: 100,
            error: None,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("UpdateTransferState: {other:?}")),
        }
        if handle.snapshot().materials.get(ids[1]).is_none_or(|material| {
            material.transfer != crate::material_snapshot::TransferStatus::Ready
                || material.transfer_progress != 100
        }) {
            return Err("MaterialSnapshot не отразил transfer state".into());
        }
        let raster_sha = handle
            .snapshot()
            .materials
            .get(ids[1])
            .and_then(|material| material.sha256.clone())
            .unwrap_or_default();
        match handle.submit(AppCommand::Material(MaterialCommand::UpdateRasterReadiness {
            id: ids[1],
            sha256: raster_sha,
            ready: true,
            slides: 1,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("UpdateRasterReadiness: {other:?}")),
        }
        if handle.snapshot().materials.get(ids[1]).is_none_or(|material| {
            !material.raster_ready || material.raster_slides != 1
        }) {
            return Err("MaterialSnapshot не отразил Raster readiness".into());
        }
        let removed_id = ids[0];
        match handle.submit(AppCommand::Material(MaterialCommand::RemoveMaterial {
            id: removed_id,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("RemoveMaterial: {other:?}")),
        }
        let stale_generation = prepared
            .get(removed_id)
            .map(|_| 1u64)
            .unwrap_or(1);
        let _ = handle.submit(AppCommand::Material(MaterialCommand::PreparationFinished {
            id: removed_id,
            generation: stale_generation,
            result: Ok((None, 7)),
            linked: Vec::new(),
        }));
        if handle.snapshot().materials.get(removed_id).is_some() {
            return Err("поздняя подготовка resurrected удалённый материал".into());
        }
        let event_path = dir.join("probe-event.json");
        match handle.submit(AppCommand::Event(EventCommand::Save {
            path: Some(event_path.clone()),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Event Save: {other:?}")),
        }
        let saved_text = std::fs::read_to_string(&event_path)
            .map_err(|error| format!("probe event read: {error}"))?;
        let saved: Vec<SavedMaterial> = serde_json::from_str(&saved_text)
            .map_err(|error| format!("probe event JSON: {error}"))?;
        if saved.len() != 2 {
            return Err(format!("event сохранил {} материалов вместо 2", saved.len()));
        }
        let legacy_format: Vec<ProbeSavedItem> = serde_json::from_str(&saved_text)
            .map_err(|error| format!("event legacy format: {error}"))?;
        if legacy_format.len() != saved.len()
            || legacy_format.iter().zip(&saved).any(|(legacy, material)| {
                legacy.name != material.name
                    || legacy.src != material.src
                    || legacy.repeat
            })
        {
            return Err("формат list.json несовместим с существующим SavedItem".into());
        }
        let corrupt_path = dir.join("probe-event-corrupt.json");
        std::fs::write(&corrupt_path, b"{ not a material list")
            .map_err(|error| format!("probe corrupt write: {error}"))?;
        match handle.submit(AppCommand::Event(EventCommand::Load {
            path: corrupt_path,
            fallback: None,
            slides_root: slides_root.clone(),
        })) {
            CommandReply::Rejected(_) => {}
            other => {
                return Err(format!(
                    "повреждённый Event Load не отклонён: {other:?}"
                ))
            }
        }
        if handle.snapshot().materials.len() != 2 {
            return Err("ошибка Event Load уничтожила текущий список".into());
        }
        match handle.submit(AppCommand::Material(MaterialCommand::ClearMaterials)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("ClearMaterials: {other:?}")),
        }
        match handle.submit(AppCommand::Event(EventCommand::Load {
            path: event_path,
            fallback: None,
            slides_root,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Event Load: {other:?}")),
        }
        let reloaded = handle.snapshot();
        if reloaded.materials.len() != 2
            || reloaded.event.dirty
            || reloaded.event.revision == 0
            || reloaded.event.event_id == 0
            || reloaded.event.name.is_empty()
            || reloaded.event.path.is_none()
            || reloaded.event.saved_revision == 0
            || reloaded.event.state != crate::material_snapshot::EventState::Ready
            || reloaded.event.active_material.is_some()
            || reloaded.materials.active_material.is_some()
        {
            return Err(format!(
                "Event Load: materials={} dirty={} event={:?}",
                reloaded.materials.len(),
                reloaded.event.dirty,
                reloaded.event
            ));
        }
        if let Some(material) = reloaded.materials.materials.first() {
            match handle.submit(AppCommand::Material(MaterialCommand::PrepareMaterial {
                id: material.id,
            })) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("PrepareMaterial: {other:?}")),
            }
        }
    }

    // Audio: прикладной владелец списка и playback policy находится в Runtime;
    // audio worker (mpv) не запускается без Play.
    {
        use crate::audio::AudioCommand;
        let path = std::env::temp_dir().join(format!(
            "presenter_probe_audio_{}.mp3",
            std::process::id()
        ));
        match handle.submit(AppCommand::Audio(AudioCommand::Add {
            src: path.clone(),
            name: "probe-track.mp3".into(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("audio Add: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || {
            let audio = handle.snapshot().audio.clone();
            audio.tracks.len() == 1 && audio.revision > 0
        }) {
            return Err("audio track не появился в ApplicationSnapshot".into());
        }
        let audio_id = handle.snapshot().audio.tracks[0].id;
        match handle.submit(AppCommand::Audio(AudioCommand::SetVolume {
            volume: 33,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("audio SetVolume: {other:?}")),
        }
        if handle.snapshot().audio.info.volume != 33 {
            return Err("audio volume не принадлежит ApplicationSnapshot".into());
        }
        let combined = handle
            .snapshot()
            .sync
            .desired
            .iter()
            .any(|source| source.key == format!("a:{audio_id}"));
        if !combined {
            return Err("единый desired set не содержит audio source".into());
        }
        // Несколько удалений между GUI pump должны попасть в адресные пакеты.
        let second_path = dir.join("probe-audio-second.mp3");
        let _ = std::fs::write(&second_path, b"mp3");
        match handle.submit(AppCommand::Audio(AudioCommand::Add {
            src: second_path,
            name: "probe-track-2.mp3".into(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("audio second Add: {other:?}")),
        }
        let second_id = wait_for(Duration::from_secs(2), || {
            handle
                .snapshot()
                .audio
                .tracks
                .iter()
                .find(|track| track.id != audio_id)
                .map(|track| track.id)
        })
        .ok_or_else(|| "второй audio track не появился".to_string())?;
        for id in [audio_id, second_id] {
            match handle.submit(AppCommand::Audio(AudioCommand::Remove { id })) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("audio Remove: {other:?}")),
            }
        }
        if !wait_until(Duration::from_secs(2), || {
            let audio = handle.snapshot().audio.clone();
            audio.tracks.is_empty()
                && audio.removal_batches.len() >= 2
                && audio.removal_batches.iter().any(|(revision, _)| *revision >= 2)
        }) {
            return Err("несколько audio removals потерялись между pump".into());
        }
    }

    // Внутренний контракт sync worker: повторная публикация того же пути с
    // новой generation обязана пересчитать SHA, а Retry — инвалидировать
    // прежний запрос. Worker диагностический и останавливается до старта
    // application-owned sync.
    {
        use presentator_fleet::sync;
        let sync_dir = dir.join("sync-generation");
        std::fs::create_dir_all(&sync_dir)
            .map_err(|error| format!("sync dir: {error}"))?;
        let deck = sync_dir.join("deck.bin");
        std::fs::write(&deck, b"generation-one").map_err(|error| format!("sync deck A: {error}"))?;
        let source = || sync::MaterialSource {
            key: "i:1".into(),
            name: "deck.bin".into(),
            path: deck.clone(),
        };
        let handle = sync::Handle::start_with_limits(Arc::new(|| {}), 1, 0);
        let _ = handle.set_materials_with_generations(
            vec![source()],
            [("i:1".to_string(), 1u64)].into_iter().collect(),
        );
        if !wait_until(Duration::from_secs(5), || {
            handle
                .snapshot()
                .materials
                .get("i:1")
                .is_some_and(|status| status.generation == 1 && status.file.is_some())
        }) {
            return Err("sync worker не опубликовал SHA первого поколения".into());
        }
        let first_sha = handle
            .snapshot()
            .materials
            .get("i:1")
            .and_then(|status| status.file.as_ref())
            .map(|file| file.sha256.clone())
            .ok_or_else(|| "первый sync SHA отсутствует".to_string())?;
        std::fs::write(&deck, b"generation-two-different-content")
            .map_err(|error| format!("sync deck B: {error}"))?;
        let _ = handle.set_materials_with_generations(
            vec![source()],
            [("i:1".to_string(), 2u64)].into_iter().collect(),
        );
        if !wait_until(Duration::from_secs(5), || {
            handle.snapshot().materials.get("i:1").is_some_and(|status| {
                status.generation == 2
                    && status
                        .file
                        .as_ref()
                        .is_some_and(|file| !file.sha256.eq_ignore_ascii_case(&first_sha))
            })
        }) {
            return Err(
                "повторная публикация того же пути сохранила старый SHA/поколение".into(),
            );
        }
        // Retry после локальной ошибки источника: файл появляется, worker
        // обязан выполнить новый hash, а не ждать старый результат.
        let late = sync_dir.join("late.bin");
        let _ = handle.set_materials_with_generations(
            vec![sync::MaterialSource {
                key: "i:2".into(),
                name: "late.bin".into(),
                path: late.clone(),
            }],
            [("i:2".to_string(), 7u64)].into_iter().collect(),
        );
        if !wait_until(Duration::from_secs(5), || {
            let snapshot = handle.snapshot();
            snapshot
                .materials
                .get("i:2")
                .is_some_and(|status| status.generation == 7)
                && snapshot
                    .files
                    .get("i:2")
                    .is_some_and(|status| status.local_error)
        }) {
            let snapshot = handle.snapshot();
            let status = snapshot.materials.get("i:2").cloned();
            let file = snapshot.files.get("i:2").cloned();
            return Err(format!(
                "sync worker не зафиксировал отсутствие источника: {:?} {:?}",
                status, file
            ));
        }
        std::fs::write(&late, b"late-but-present")
            .map_err(|error| format!("sync late: {error}"))?;
        let _ = handle.retry();
        if !wait_until(Duration::from_secs(5), || {
            handle.snapshot().materials.get("i:2").is_some_and(|status| {
                status.generation == 7 && status.file.is_some()
            })
        }) {
            let status = handle.snapshot().materials.get("i:2").cloned();
            return Err(format!(
                "Retry не инвалидировал прежний hash-запрос: {:?}",
                status
            ));
        }
        if let Some(done) = handle.stop_async() {
            let _ = done.recv_timeout(Duration::from_secs(3));
        }
    }

    // Production PlaybackRuntime: Full при Open/Close и собственные deadline
    // недоставленных эффектов проверяются на реальном bounded канале.
    {
        use crate::effects::{new_cancelled_effect_set, PlatformEffect};
        use crate::material_snapshot::{
            MaterialSnapshot, MaterialView, PreparationStatus, TransferStatus,
        };
        use crate::playback::{PlaybackCommand, PlaybackPhase};
        use crate::playback_runtime::PlaybackRuntime;
        use crate::show::ShowSnapshot;
        use std::sync::Arc;
        use std::time::Duration as StdDuration;

        let runtime_file = dir.join("playback-backpressure.bin");
        std::fs::write(&runtime_file, b"playback")
            .map_err(|error| format!("playback file: {error}"))?;
        let material = MaterialView {
            id: 1,
            revision: 1,
            name: "playback-backpressure.bin".into(),
            kind: MaterialKind::Image,
            src: runtime_file,
            pdf: None,
            pages: 1,
            status: PreparationStatus::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
            sha256: Some("f".repeat(64)),
            size: Some(8),
            hash_generation: 1,
            native_ready: true,
            raster_ready: false,
            raster_slides: 0,
            transfer: TransferStatus::Missing,
            transfer_progress: 0,
            transfer_error: None,
            agents: Default::default(),
            readiness_generation: 0,
        };
        let materials = MaterialSnapshot {
            revision: 1,
            materials: Arc::new(vec![material]),
            active_material: None,
        };
        let show = ShowSnapshot::default();
        let dummy = |id: u64| PlatformEffect::SceneMaterialStarted {
            id,
            generation: 0,
            group_id: 0,
            material_sha256: String::new(),
            expires_at: Instant::now() + StdDuration::from_secs(600),
        };

        // Full при Open: намерение не теряется, но ожидание не продлевается.
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        tx.send(dummy(1)).map_err(|error| format!("fill open channel: {error}"))?;
        let mut runtime = PlaybackRuntime::new(tx.clone(), new_cancelled_effect_set());
        runtime
            .command(PlaybackCommand::OpenStandalone { item_id: 1 }, &show, &materials)
            .map_err(|error| format!("backpressure open: {error}"))?;
        if !runtime.snapshot().pending_open {
            return Err("Full при Open потерял pending намерение".into());
        }
        let _ = rx.recv();
        runtime.tick(
            Instant::now() + StdDuration::from_secs(121),
            &show,
            &materials,
            true,
        );
        if runtime.snapshot().pending_open
            || runtime
                .snapshot()
                .error
                .as_deref()
                .is_none_or(|error| !error.contains("не доставлено"))
        {
            return Err("deadline недоставленного Open не ограничен".into());
        }

        // Full при Close: lease не выдаётся за освобождённый ресурс.
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = PlaybackRuntime::new(tx.clone(), new_cancelled_effect_set());
        runtime
            .command(PlaybackCommand::OpenStandalone { item_id: 1 }, &show, &materials)
            .map_err(|error| format!("close backpressure open: {error}"))?;
        let _ = rx.recv();
        tx.send(dummy(2)).map_err(|error| format!("fill close channel: {error}"))?;
        runtime
            .command(
                PlaybackCommand::CloseCurrent {
                    reason: "probe_full_close".into(),
                },
                &show,
                &materials,
            )
            .map_err(|error| format!("backpressure close: {error}"))?;
        if runtime.snapshot().closing {
            return Err("Full при Close выдал недоставленный Close за closing".into());
        }
        runtime.tick(
            Instant::now() + StdDuration::from_secs(46),
            &show,
            &materials,
            true,
        );
        let lifecycle = runtime.snapshot();
        if lifecycle.phase != PlaybackPhase::Unconfirmed || lifecycle.pending_open {
            return Err(format!(
                "deadline недоставленного Close не разделён: phase={} pending={}",
                lifecycle.phase.label(),
                lifecycle.pending_open
            ));
        }
    }

    // Application-owned Preview: активный показ имеет приоритет над выбором
    // строки, standalone учитывается, поздний result старой generation
    // отвергается, видео не получает слайдовую семантику.
    {
        use crate::material_snapshot::{
            MaterialSnapshot, MaterialView, PreparationStatus, TransferStatus,
        };
        use crate::playback::{
            EngineGeneration, PlaybackLifecycleSnapshot, PlaybackPhase,
        };
        use crate::preview::{PreviewCommand, PreviewMode, PreviewService};
        use crate::show::ShowSnapshot;
        use presentator_core::material::ShowPosition;
        use std::sync::Arc;

        let view = |id: u64, kind: MaterialKind, sha: &str, pages: usize| MaterialView {
            id,
            revision: 1,
            name: format!("preview-{id}"),
            kind,
            src: dir.join(format!("preview-{id}.bin")),
            pdf: None,
            pages,
            status: PreparationStatus::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
            sha256: Some(sha.repeat(64)),
            size: Some(8),
            hash_generation: 1,
            native_ready: true,
            raster_ready: false,
            raster_slides: 0,
            transfer: TransferStatus::Missing,
            transfer_progress: 0,
            transfer_error: None,
            agents: Default::default(),
            readiness_generation: 0,
        };
        let a = view(1, MaterialKind::PowerPoint, "a", 3);
        let b = view(2, MaterialKind::Pdf, "b", 2);
        let v = view(3, MaterialKind::Video, "c", 0);
        let materials = MaterialSnapshot {
            revision: 1,
            materials: Arc::new(vec![a.clone(), b.clone(), v.clone()]),
            active_material: None,
        };
        let mut preview = PreviewService::default();
        preview.handle(PreviewCommand::SelectMaterial(Some(2)));
        preview.update(&materials, &ShowSnapshot::default(), &PlaybackLifecycleSnapshot::default());
        if preview.snapshot().mode != PreviewMode::Selected
            || preview.snapshot().material_id != Some(2)
            || preview.snapshot().target_slide.is_some()
        {
            return Err(format!(
                "selected preview не принадлежит Runtime: mode={} id={:?}",
                preview.snapshot().mode.label(),
                preview.snapshot().material_id
            ));
        }
        let mut active_show = ShowSnapshot::default();
        active_show.group_id = 77;
        active_show.material = presentator_fleet::protocol::FileMeta {
            sha256: a.sha256.clone().unwrap(),
            size: 8,
            name: a.name.clone(),
        };
        active_show.kind = Some(MaterialKind::PowerPoint);
        active_show.target_slide = ShowPosition::Indexed(2);
        active_show.playback.operator_observed = Some(crate::playback::PlaybackPosition {
            slide: Some(2),
            click: None,
            click_count: None,
        });
        preview.update(&materials, &active_show, &PlaybackLifecycleSnapshot::default());
        let active_preview = preview.snapshot();
        if active_preview.mode != PreviewMode::ActiveGroup
            || active_preview.material_id != Some(1)
            || active_preview.selected_material != Some(2)
            || active_preview.target_slide != Some(2)
            || active_preview.thumbnails.first().map(|need| need.item_id) != Some(1)
            || active_preview.thumbnails.get(1).map(|need| need.item_id) != Some(2)
        {
            return Err(format!(
                "активный показ не имеет приоритет над выбором: mode={} active={:?} selected={:?} target={:?} plan={:?}",
                active_preview.mode.label(),
                active_preview.material_id,
                active_preview.selected_material,
                active_preview.target_slide,
                active_preview
                    .thumbnails
                    .iter()
                    .map(|need| need.item_id)
                    .collect::<Vec<_>>()
            ));
        }
        let mut raster = crate::raster::RasterService::default();
        raster.update(&materials, &active_show, &active_preview);
        if raster.snapshot().recovery_target.is_some() {
            return Err("Raster Native-only группа не должна требовать активную цель".into());
        }
        let mut raster_show = crate::show::ShowService::default();
        raster_show.start_with_modes(
            78,
            active_show.material.clone(),
            vec![crate::show_coordinator::ParticipantSeed {
                agent_id: "raster-target".into(),
                session_id: 78,
                show_id: 780,
                slide_sync: true,
                chairman_control: false,
                raster_show: true,
                chairman_ack: false,
            }],
            &std::collections::BTreeMap::from([(
                "raster-target".into(),
                presentator_core::material::DisplayMode::Raster,
            )]),
        );
        let mut raster_show = raster_show.snapshot();
        for participant in raster_show.participants.values_mut() {
            participant.recovery = None;
            participant.display_transition = None;
        }
        raster_show.playback.operator_observed = Some(crate::playback::PlaybackPosition {
            slide: Some(2),
            click: None,
            click_count: None,
        });
        preview.update(&materials, &raster_show, &PlaybackLifecycleSnapshot::default());
        raster.update(&materials, &raster_show, &preview.snapshot());
        if raster.snapshot().recovery_target != Some((1, 1)) {
            return Err(format!(
                "Raster активная цель заменена preview: desired=1 recovery_target={:?}",
                raster.snapshot().recovery_target
            ));
        }
        // Завершение показа возвращает выбранный preview B.
        preview.update(&materials, &ShowSnapshot::default(), &PlaybackLifecycleSnapshot::default());
        if preview.snapshot().mode != PreviewMode::Selected
            || preview.snapshot().material_id != Some(2)
        {
            return Err("после показа не восстановлен выбранный preview B".into());
        }
        // Standalone playback учитывается при отсутствии Fleet-группы.
        preview.handle(PreviewCommand::ObserveLocalSlide {
            item_id: 1,
            sha256: a.sha256.clone().unwrap(),
            engine_generation: 5,
            slide: 3,
        });
        let playback = PlaybackLifecycleSnapshot {
            generation: EngineGeneration(5),
            phase: PlaybackPhase::Active,
            group_id: 0,
            material_sha256: a.sha256.clone().unwrap(),
            kind: Some(MaterialKind::PowerPoint),
            standalone: true,
            ..PlaybackLifecycleSnapshot::default()
        };
        preview.update(&materials, &ShowSnapshot::default(), &playback);
        if preview.snapshot().mode != PreviewMode::Standalone
            || preview.snapshot().target_slide != Some(3)
        {
            return Err(format!(
                "standalone preview не учитывает позицию: mode={} target={:?}",
                preview.snapshot().mode.label(),
                preview.snapshot().target_slide
            ));
        }
        preview.handle(PreviewCommand::ObserveLocalSlide {
            item_id: 1,
            sha256: a.sha256.clone().unwrap(),
            engine_generation: 4,
            slide: 2,
        });
        preview.update(&materials, &ShowSnapshot::default(), &playback);
        if preview.snapshot().target_slide != Some(3) {
            return Err("позднее наблюдение старой engine generation изменило preview".into());
        }
        let old_generation = preview.snapshot().generation;
        preview.handle(PreviewCommand::SelectMaterial(Some(2)));
        preview.update(&materials, &ShowSnapshot::default(), &PlaybackLifecycleSnapshot::default());
        preview.handle(PreviewCommand::ReportError {
            generation: old_generation,
            message: "late preview A".into(),
        });
        preview.update(&materials, &ShowSnapshot::default(), &PlaybackLifecycleSnapshot::default());
        if preview.snapshot().error.is_some() {
            return Err("поздняя preview-ошибка старой generation применена".into());
        }
        let mut video_show = ShowSnapshot::default();
        video_show.group_id = 88;
        video_show.material = presentator_fleet::protocol::FileMeta {
            sha256: v.sha256.clone().unwrap(),
            size: 8,
            name: v.name.clone(),
        };
        video_show.kind = Some(MaterialKind::Video);
        video_show.target_slide = ShowPosition::NotApplicable;
        preview.update(&materials, &video_show, &PlaybackLifecycleSnapshot::default());
        let video_preview = preview.snapshot();
        if video_preview.target_slide.is_some()
            || video_preview.thumbnails.len() != 3
            || video_preview
                .thumbnails
                .iter()
                .find(|need| need.item_id == 3)
                .is_none_or(|need| need.expected != 1)
        {
            return Err(format!(
                "видео получило слайдовую семантику: target={:?} plan={:?}",
                video_preview.target_slide,
                video_preview
                    .thumbnails
                    .iter()
                    .map(|need| (need.item_id, need.expected))
                    .collect::<Vec<_>>()
            ));
        }
        // Raster plan: explicit preparation/cancel принадлежат Runtime.
        {
            use crate::raster::{RasterCommand, RasterPriority, RasterService};
            let mut raster = RasterService::default();
            raster.handle(RasterCommand::PrepareItem(1));
            raster.update(&materials, &ShowSnapshot::default(), &preview.snapshot());
            let planned = raster.snapshot();
            if planned.prepare_item != Some(1)
                || planned.prepare_generation == 0
                || planned.priority != RasterPriority::Explicit
            {
                return Err(format!(
                    "Raster explicit plan потерян: item={:?} generation={} priority={:?}",
                    planned.prepare_item, planned.prepare_generation, planned.priority
                ));
            }
            raster.handle(RasterCommand::Cancel);
            raster.update(&materials, &ShowSnapshot::default(), &preview.snapshot());
            if raster.snapshot().prepare_item.is_some() {
                return Err("Raster Cancel не очистил plan".into());
            }
        }

    }

    // Сквозной application-маршрут: ApplicationCommand → runtime →
    // production ShowService → snapshot. Сетевые команды без ControllerHandle
    // классифицируются как no_connection и не объявляются исполненными.
    {
        let seeds = vec![
            crate::show_coordinator::ParticipantSeed {
                agent_id: "runtime-a".into(),
                session_id: 11,
                show_id: 1011,
                slide_sync: true,
                chairman_control: true,
                raster_show: false,
                chairman_ack: true,
            },
            crate::show_coordinator::ParticipantSeed {
                agent_id: "runtime-b".into(),
                session_id: 12,
                show_id: 1012,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            },
        ];
        let modes = std::collections::BTreeMap::from([
            ("runtime-a".into(), DisplayMode::Native),
            ("runtime-b".into(), DisplayMode::Native),
        ]);
        let material_path = dir.join("runtime-probe.pptx");
        std::fs::write(&material_path, b"probe-material")
            .map_err(|error| format!("probe material write: {error}"))?;
        match handle.submit(AppCommand::Material(
            crate::material_runtime::MaterialCommand::AddMaterials {
                materials: vec![crate::materials::NewMaterial {
                    path: material_path.clone(),
                    name: Some("runtime-probe.pptx".into()),
                }],
                slides_root: dir.join("slides"),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Material AddMaterials: неожиданный ответ {other:?}")),
        }
        let added = handle.snapshot();
        let material_id = added
            .materials
            .materials
            .iter()
            .find(|material| material.src == material_path)
            .map(|material| material.id)
            .ok_or_else(|| "MaterialSnapshot не содержит добавленный материал".to_string())?;
        let mut prepared = false;
        let mut hashed = false;
        for effect in handle.drain_material_effects(16) {
            match effect {
                crate::material_runtime::MaterialEffect::PrepareMaterial {
                    id,
                    generation,
                    ..
                } if id == material_id => {
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::PreparationFinished {
                            id,
                            generation,
                            result: Ok((None, 2)),
                            linked: Vec::new(),
                        },
                    )) {
                        CommandReply::Accepted { .. } => prepared = true,
                        other => {
                            return Err(format!(
                                "PreparationFinished: неожиданный ответ {other:?}"
                            ))
                        }
                    }
                }
                crate::material_runtime::MaterialEffect::HashMaterial {
                    id,
                    generation,
                    ..
                } if id == material_id => {
                    let size = std::fs::metadata(&material_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0);
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::IdentityReady {
                            id,
                            generation,
                            sha256: "c".repeat(64),
                            size,
                        },
                    )) {
                        CommandReply::Accepted { .. } => hashed = true,
                        other => {
                            return Err(format!(
                                "IdentityReady: неожиданный ответ {other:?}"
                            ))
                        }
                    }
                }
                _ => {}
            }
        }
        if !prepared || !hashed {
            return Err(format!(
                "material effects не полны: prepared={prepared} hashed={hashed}"
            ));
        }
        if handle
            .snapshot()
            .materials
            .get(material_id)
            .is_none_or(|material| !material.ready() || material.sha256.is_none())
        {
            return Err("MaterialService не применил preparation/identity".into());
        }
        // Autosave выполняет MaterialTick runtime, а не GUI repaint.
        let event_path = dir.join("probe-event.json");
        if !wait_until(Duration::from_secs(2), || {
            std::fs::read_to_string(&event_path)
                .ok()
                .and_then(|text| {
                    serde_json::from_str::<Vec<crate::materials::SavedMaterial>>(&text)
                        .ok()
                })
                .is_some_and(|saved| {
                    saved.iter().any(|material| material.name == "runtime-probe.pptx")
                })
        }) {
            return Err("autosave материалов не сработал без GUI repaint".into());
        }
        // Production capability initialization: Agent есть в authoritative
        // registry до Start; ShowRuntime должен применить capabilities к новым
        // участникам до durable save и dispatch.
        let (cap_event_tx, cap_event_rx) = std::sync::mpsc::sync_channel(16);
        match handle.submit(AppCommand::Fleet(FleetCommand::Attach {
            receiver: cap_event_rx,
            handle: None,
            reset: true,
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("capability Fleet Attach: {other:?}")),
        }
        for (agent_id, session_id, _show_id) in [
            ("runtime-a", 11u64, 1011u64),
            ("runtime-b", 12u64, 1012u64),
        ] {
            cap_event_tx
                .send(presentator_fleet::FleetEvent::AgentUpsert(probe_agent_record(
                    agent_id, session_id, true,
                )))
                .map_err(|error| format!("capability upsert send: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            ["runtime-a", "runtime-b"].iter().all(|agent_id| {
                snapshot.fleet.registry.get(agent_id).is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                })
            })
        }) {
            return Err("capability agents не попали в registry".into());
        }

        // Pending Start: команда ещё не применена, GUI отменяет намерение, а
        // затем отправляет авторитетный Close. Поздний Start не открывает показ.
        #[cfg(debug_assertions)]
        {
            hold_runtime_for_probe(&handle, Duration::from_millis(300))?;
            let pending = handle
                .try_submit(AppCommand::Show(ShowCommand::Start {
                    group_id: 7777,
                    material_id,
                    seeds: seeds.clone(),
                    modes: modes.clone(),
                    recovery_hint: None,
                }))
                .map_err(|error| format!("pending start submit: {error:?}"))?;
            if !handle.cancel_command(pending) {
                return Err("cancel_command не принял queued Start".into());
            }
            if !wait_until(Duration::from_secs(2), || {
                matches!(
                    handle.command_result(pending),
                    Some(CommandReply::Cancelled { .. })
                )
            }) {
                return Err("queued Start не был отменён до применения".into());
            }
            if handle.snapshot().show.active().is_some() {
                return Err("отменённый Pending Start создал показ".into());
            }
            match handle.submit(AppCommand::Show(ShowCommand::Close { saved: None })) {
                CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
                other => {
                    return Err(format!("Close во время Pending Start: {other:?}"))
                }
            }
            if handle.snapshot().show.active().is_some() {
                return Err("Close во время Pending Start не освободил показ".into());
            }
        }
        #[cfg(debug_assertions)]
        {
            hold_runtime_for_probe(&handle, Duration::from_millis(300))?;
            let queued_start = handle
                .try_submit(AppCommand::Show(ShowCommand::Start {
                    group_id: 7778,
                    material_id,
                    seeds: seeds.clone(),
                    modes: modes.clone(),
                    recovery_hint: None,
                }))
                .map_err(|error| format!("F10 queued Start: {error:?}"))?;
            match handle.submit(AppCommand::Show(ShowCommand::ForceResetShow)) {
                CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
                other => return Err(format!("F10 Reset после queued Start: {other:?}")),
            }
            if !wait_until(Duration::from_secs(2), || {
                matches!(handle.command_result(queued_start), Some(CommandReply::Cancelled { .. }))
            }) {
                return Err(format!(
                    "F10 старый queued Start не отменён Reset: result={:?} active={:?}",
                    handle.command_result(queued_start),
                    handle.snapshot().show.active().map(|show| show.group_id),
                ));
            }
            if handle.snapshot().show.active().is_some() {
                return Err("F10 старый Start самопроизвольно восстановил показ".into());
            }
            match handle.submit(AppCommand::Show(ShowCommand::Close { saved: None })) {
                CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
                other => return Err(format!("F10 новый explicit lifecycle недоступен: {other:?}")),
            }
        }
        // Видео в том же production runtime: durable recovery не должно
        // содержать slide position/single/total.
        let video_seeds = vec![
            crate::show_coordinator::ParticipantSeed {
                agent_id: "video-a".into(),
                session_id: 21,
                show_id: 2021,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            },
            crate::show_coordinator::ParticipantSeed {
                agent_id: "video-b".into(),
                session_id: 22,
                show_id: 2022,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            },
        ];
        let video_modes = std::collections::BTreeMap::from([
            ("video-a".into(), DisplayMode::Native),
            ("video-b".into(), DisplayMode::Native),
        ]);
        let video_path = dir.join("runtime-video.mp4");
        std::fs::write(&video_path, b"probe-video")
            .map_err(|error| format!("probe video write: {error}"))?;
        match handle.submit(AppCommand::Material(
            crate::material_runtime::MaterialCommand::AddMaterials {
                materials: vec![crate::materials::NewMaterial {
                    path: video_path.clone(),
                    name: Some("runtime-video.mp4".into()),
                }],
                slides_root: dir.join("slides"),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Video AddMaterials: {other:?}")),
        }
        let video_snapshot = handle.snapshot();
        let video_id = video_snapshot
            .materials
            .materials
            .iter()
            .find(|material| material.src == video_path)
            .map(|material| material.id)
            .ok_or_else(|| "video material не попал в snapshot".to_string())?;
        let mut video_prepared = false;
        let mut video_hashed = false;
        for effect in handle.drain_material_effects(16) {
            match effect {
                crate::material_runtime::MaterialEffect::PrepareMaterial {
                    id,
                    generation,
                    ..
                } if id == video_id => {
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::PreparationFinished {
                            id,
                            generation,
                            result: Ok((None, 0)),
                            linked: Vec::new(),
                        },
                    )) {
                        CommandReply::Accepted { .. } => video_prepared = true,
                        other => return Err(format!("Video PreparationFinished: {other:?}")),
                    }
                }
                crate::material_runtime::MaterialEffect::HashMaterial {
                    id,
                    generation,
                    ..
                } if id == video_id => {
                    let size = std::fs::metadata(&video_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0);
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::IdentityReady {
                            id,
                            generation,
                            sha256: "e".repeat(64),
                            size,
                        },
                    )) {
                        CommandReply::Accepted { .. } => video_hashed = true,
                        other => return Err(format!("Video IdentityReady: {other:?}")),
                    }
                }
                _ => {}
            }
        }
        if !video_prepared || !video_hashed {
            return Err(format!(
                "video effects не полны: prepared={video_prepared} hashed={video_hashed}"
            ));
        }
        for (agent_id, session_id) in [("video-a", 21u64), ("video-b", 22u64)] {
            cap_event_tx
                .send(presentator_fleet::FleetEvent::AgentUpsert(probe_agent_record(
                    agent_id, session_id, true,
                )))
                .map_err(|error| format!("video capability upsert {agent_id}: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            ["video-a", "video-b"].iter().all(|agent_id| {
                snapshot.fleet.registry.get(*agent_id).is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                })
            })
        }) {
            return Err("video capability agents не попали в registry".into());
        }
        match handle.submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(
            cfg!(debug_assertions),
        ))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("video recovery enable: {other:?}")),
        }
        #[cfg(debug_assertions)]
        let video_recovery_enabled = handle.snapshot().recovery.enabled;
        match handle.submit(AppCommand::Show(ShowCommand::Start {
            group_id: 5555,
            material_id: video_id,
            seeds: video_seeds,
            modes: video_modes,
            recovery_hint: None,
        })) {
            CommandReply::ShowAccepted { .. } => {}
            other => return Err(format!("video StartShow: {other:?}")),
        }
        let video_active = handle
            .snapshot()
            .show
            .active()
            .cloned()
            .ok_or_else(|| "video StartShow не оставил активную группу".to_string())?;
        if video_active.kind != Some(MaterialKind::Video)
            || video_active.target_slide != presentator_core::material::ShowPosition::NotApplicable
            || video_active.total_slides.is_some()
        {
            return Err(format!(
                "video ShowSnapshot имеет slide semantics: kind={:?} target={:?} total={:?}",
                video_active.kind, video_active.target_slide, video_active.total_slides
            ));
        }
        if video_active.participants.get("video-a").is_none_or(|participant| {
            !participant.video_seek || !participant.chairman_video
        }) {
            return Err("video Start не применил video capabilities из registry".into());
        }
        if video_active.playback.engine != crate::playback::EngineKind::Video
            || !video_active.playback.capabilities.video_playback
            || !video_active.playback.capabilities.seek
            || !video_active.playback.capabilities.mute
            || video_active.playback.capabilities.navigation
            || video_active.playback.desired.slide.is_some()
        {
            return Err(format!(
                "video playback contract имеет slide semantics: engine={} desired={:?} nav={} seek={}",
                video_active.playback.engine.label(),
                video_active.playback.desired,
                video_active.playback.capabilities.navigation,
                video_active.playback.capabilities.seek
            ));
        }
        // Seek разрешён только после фактического Ready и совпадения материала.
        for (agent_id, session_id, show_id) in [
            ("video-a", 21u64, 2021u64),
            ("video-b", 22u64, 2022u64),
        ] {
            let status = presentator_fleet::protocol::PresentationStatus {
                session_id,
                operation_id: 0,
                show_id,
                phase: presentator_fleet::protocol::PresentationPhase::Shown,
                file: Some(presentator_fleet::protocol::FileMeta {
                    sha256: "e".repeat(64),
                    size: std::fs::metadata(&video_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0),
                    name: "runtime-video.mp4".into(),
                }),
                error: None,
                focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
                confirmed: true,
                current_slide: None,
                total_slides: None,
                click_index: None,
                click_count: None,
                media: None,
                state_seq: 20,
                display_mode: DisplayMode::Native,
                video: Some(presentator_fleet::protocol::VideoStatus {
                    generation: 1,
                    operation_id: 0,
                    seek_operation_id: 0,
                    show_id,
                    material_sha256: "e".repeat(64),
                    state: presentator_fleet::protocol::VideoPhase::Ready,
                    duration: Some(136.583),
                    position: Some(1.005),
                    muted_desired: false,
                    muted_confirmed: Some(false),
                    mute_error: None,
                    playback_error: None,
                }),
                trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
            };
            cap_event_tx
                .send(presentator_fleet::FleetEvent::PresentationState {
                    agent_id: agent_id.into(),
                    status,
                })
                .map_err(|error| format!("video status send: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            ["video-a", "video-b"].iter().all(|agent_id| {
                snapshot.show.participants.get(*agent_id).is_some_and(|participant| {
                    participant.phase
                        == presentator_fleet::protocol::PresentationPhase::Shown
                        && participant
                            .video
                            .status
                            .as_ref()
                            .is_some_and(|status| status.state.is_ready())
                })
            })
        }) {
            return Err("video participants не подтвердили Ready".into());
        }
        match handle.submit(AppCommand::Show(ShowCommand::VideoControl {
            agent_id: None,
            control: presentator_fleet::protocol::VideoControl::Seek(11.005),
        })) {
            CommandReply::Accepted { .. } => {}
            other => {
                return Err(format!(
                    "групповой Seek поддержанного Agent отклонён: {other:?}"
                ))
            }
        }
        let seek_view = handle.snapshot().show.video_seek_view.clone();
        if seek_view.is_none_or(|view| (view.target - 11.005).abs() > 1e-6) {
            return Err("групповой Seek не опубликовал целевую позицию".into());
        }
        // Debug подменяет disabled store и проверяет durable-контракт. Release
        // проверяет, что удалённое восстановление не создаёт state file.
        #[cfg(debug_assertions)]
        {
            if !wait_until(Duration::from_secs(2), || {
                std::fs::read_to_string(&state_path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<SavedActiveShow>(&text).ok())
                    .is_some_and(|saved| {
                        saved.material.kind == MaterialKind::Video
                            && saved.material.sha256.eq_ignore_ascii_case(&"e".repeat(64))
                    })
            }) {
                let recovery = handle.snapshot().recovery.clone();
                return Err(format!(
                    "video recovery не записал выбранный материал: initial_write_disabled={} enabled_after_command={} enabled={} write_disabled={} store_error={:?} last_saved_at={:?} file_exists={}",
                    initial.recovery.write_disabled,
                    video_recovery_enabled,
                    recovery.enabled,
                    recovery.write_disabled,
                    recovery.store_error,
                    recovery.last_saved_at,
                    state_path.exists(),
                ));
            }
            let recovery_text = std::fs::read_to_string(&state_path)
                .map_err(|error| format!("video recovery read: {error}"))?;
            let recovery: SavedActiveShow = serde_json::from_str(&recovery_text)
                .map_err(|error| format!("video recovery JSON: {error}"))?;
            if recovery.material.kind != MaterialKind::Video
                || recovery.show_position() != presentator_core::material::ShowPosition::NotApplicable
                || recovery.single
                || recovery.total.is_some()
                || recovery.position.is_some()
                || recovery.click_index.is_some()
                || recovery.click_count.is_some()
            {
                return Err(format!(
                    "video recovery сохранил slide semantics: position={:?} single={} total={:?} click={:?}/{:?}",
                    recovery.position,
                    recovery.single,
                    recovery.total,
                    recovery.click_index,
                    recovery.click_count
                ));
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let recovery = handle.snapshot().recovery.clone();
            if !recovery.write_disabled
                || recovery.enabled
                || recovery.store_error.as_deref().is_none_or(str::is_empty)
                || state_path.exists()
            {
                return Err(format!(
                    "Release создал/включил recovery: write_disabled={} enabled={} error={:?} file={}",
                    recovery.write_disabled,
                    recovery.enabled,
                    recovery.store_error,
                    state_path.exists()
                ));
            }
        }
        match handle.submit(AppCommand::Show(ShowCommand::ForceFinish { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("video ForceFinish: {other:?}")),
        }
        if handle.snapshot().show.active().is_some() {
            return Err("video ForceFinish не освободил группу".into());
        }
        let preview_generation = handle.snapshot().preview.generation;
        match handle.submit(AppCommand::Preview(crate::preview::PreviewCommand::ReportError {
            generation: preview_generation,
            message: "injected preview backend failure".into(),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("F7 preview error injection: {other:?}")),
        }
        if handle.snapshot().preview.error.is_none() {
            return Err("F7 preview error не опубликован".into());
        }
        let (start_dispatch, start_revision) =
            match handle.submit(AppCommand::Show(ShowCommand::Start {
                group_id: 4242,
                material_id,
                seeds: seeds.clone(),
                modes: modes.clone(),
                recovery_hint: None,
            })) {
                CommandReply::ShowAccepted { dispatch, revision, .. } => (dispatch, revision),
                CommandReply::Accepted { .. } => (
                    crate::commands::ShowDispatch::default(),
                    0,
                ),
                other => {
                    return Err(format!("runtime StartShow: неожиданный ответ {other:?}"))
                }
            };
        if start_dispatch.open_sent != 0
            || start_dispatch.open_failed != 2
            || start_dispatch.close_sent != 0
            || start_dispatch.close_failed != 0
        {
            return Err(format!(
                "StartShow dispatch без Controller: open={}/{}, close={}/{}",
                start_dispatch.open_sent,
                start_dispatch.open_failed,
                start_dispatch.close_sent,
                start_dispatch.close_failed
            ));
        }
        let started = handle.snapshot();
        if started.revision < start_revision {
            return Err(format!(
                "ShowAccepted revision={start_revision} опережает snapshot={}",
                started.revision
            ));
        }
        if started.show.group_id != 4242 || started.show.participants.len() != 2 {
            return Err("ApplicationSnapshot не содержит ShowSnapshot после StartShow".into());
        }
        if started.materials.active_material != Some(material_id)
            || started.event.active_material != Some(material_id)
        {
            return Err("StartShow не связал активный материал с MaterialSnapshot".into());
        }
        let caps = started
            .show
            .participants
            .get("runtime-a")
            .ok_or_else(|| "ShowSnapshot потерял runtime-a".to_string())?;
        if !caps.slide_sync
            || !caps.chairman_control
            || !caps.chairman_ack
            || !caps.chairman_video
            || !caps.video_seek
            || !caps.animation_sync
            || !caps.native_action
            || !caps.absolute_click
            || !caps.embedded_media
        {
            return Err(format!(
                "capabilities не применились к новому участнику: slide_sync={} chairman={} ack={} video={} seek={} animation={} native={} absolute={} embedded={}",
                caps.slide_sync,
                caps.chairman_control,
                caps.chairman_ack,
                caps.chairman_video,
                caps.video_seek,
                caps.animation_sync,
                caps.native_action,
                caps.absolute_click,
                caps.embedded_media
            ));
        }
        // Современный Agent с animation_sync/native_action не должен получать
        // Next до подтверждённого Shown-состояния. Даём production Runtime
        // реальные PresentationStatus, как в обычном WSS-сеансе.
        for (agent_id, session_id, show_id) in [
            ("runtime-a", 11u64, 1011u64),
            ("runtime-b", 12u64, 1012u64),
        ] {
            let status = presentator_fleet::protocol::PresentationStatus {
                session_id,
                operation_id: 0,
                show_id,
                phase: presentator_fleet::protocol::PresentationPhase::Shown,
                file: Some(presentator_fleet::protocol::FileMeta {
                    sha256: "c".repeat(64),
                    size: std::fs::metadata(&material_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0),
                    name: "runtime-probe.pptx".into(),
                }),
                error: None,
                focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
                confirmed: true,
                current_slide: Some(1),
                total_slides: Some(3),
                click_index: Some(0),
                click_count: Some(1),
                media: None,
                state_seq: 10,
                display_mode: DisplayMode::Native,
                video: None,
                trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
            };
            cap_event_tx
                .send(presentator_fleet::FleetEvent::PresentationState {
                    agent_id: agent_id.into(),
                    status,
                })
                .map_err(|error| format!("capability status send: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            ["runtime-a", "runtime-b"].iter().all(|agent_id| {
                snapshot.show.participants.get(*agent_id).is_some_and(|participant| {
                    participant.phase
                        == presentator_fleet::protocol::PresentationPhase::Shown
                        && participant.current_position
                            == Some(presentator_core::material::ShowPosition::Indexed(1))
                })
            })
        }) {
            return Err("runtime participants не подтвердили Shown slide 1".into());
        }
        // Operator authority: локальный движок сообщает фактическую позицию,
        // а запоздалое подтверждение Agent не имеет права вернуть target назад.
        let operator_epoch = handle.snapshot().show.playback.authority_epoch;
        match handle.submit(AppCommand::Show(ShowCommand::LocalEngine(
            crate::playback::LocalEngineObservation {
                group_id: 4242,
                material_sha256: "c".repeat(64),
                generation: crate::playback::EngineGeneration(7),
                kind: crate::playback::EngineKind::NativePowerPoint,
                phase: crate::playback::PlaybackPhase::Active,
                position: Some(crate::playback::PlaybackPosition {
                    slide: Some(1),
                    click: Some(0),
                    click_count: Some(1),
                }),
                video: None,
                authority_epoch: operator_epoch,
            },
        ))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("LocalEngine observation: {other:?}")),
        }
        match handle.submit(AppCommand::Show(ShowCommand::LocalNativeObservation {
            group_id: 4242,
            material_sha256: "c".repeat(64),
            engine_generation: 7,
            authority_epoch: operator_epoch,
            slide: 2,
            click: Some(0),
            click_count: Some(1),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("operator LocalNativeObservation: {other:?}")),
        }
        let authority = handle.snapshot().show.playback.clone();
        if authority.target_origin != crate::playback::TargetOrigin::LocalObservation
            || authority.desired.slide != Some(2)
            || authority.desired.click != Some(0)
            || authority.desired.click_count != Some(1)
            || authority.correction.apply
            || authority.correction.reason
                != crate::playback::CorrectionReason::LocalObservation
            || authority.correction.target.slide != Some(2)
            || authority.correction.intent_seq != authority.intent_seq
            || authority.operator_observed.and_then(|position| position.slide) != Some(2)
            || authority.operator_observed.and_then(|position| position.click) != Some(0)
            || authority.operator_observed.and_then(|position| position.click_count) != Some(1)
            || authority.authority != crate::playback::PlaybackAuthority::Operator
            || authority.engine_generation
                != crate::playback::EngineGeneration(7)
            || authority.group_id != 4242
            || !authority.material_sha256.eq_ignore_ascii_case(&"c".repeat(64))
            || authority.kind != Some(MaterialKind::PowerPoint)
            || authority.engine != crate::playback::EngineKind::NativePowerPoint
            || authority.phase != crate::playback::PlaybackPhase::Active
            || authority.engine_error.is_some()
            || authority.target_changed_at.is_none()
            || authority.operator_observed_at.is_none()
            || authority.animation_step != (Some(0), Some(1))
            || authority.intent_seq == 0
            || authority.revision == 0
            || !authority.capabilities.navigation
            || !authority.capabilities.animation_step
            || !authority.capabilities.embedded_media
            || authority.capabilities.video_playback
            || authority.capabilities.seek
            || authority.capabilities.mute
            || authority.capabilities.raster
        {
            return Err(format!(
                "operator authority не совпала: origin={} desired={:?} observed={:?} authority={} engine={} phase={} generation={:?} revision={}",
                authority.target_origin.label(),
                authority.desired,
                authority.operator_observed,
                authority.authority.label(),
                authority.engine.label(),
                authority.phase.label(),
                authority.engine_generation,
                authority.revision
            ));
        }
        match handle.submit(AppCommand::Show(ShowCommand::NativeAction(
            presentator_fleet::protocol::NativeAction::Next,
        ))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("authority NativeAction: {other:?}")),
        }
        let action_snapshot = handle.snapshot();
        let action_operation = action_snapshot
            .show
            .playback
            .pending
            .iter()
            .find(|operation| {
                operation.kind == crate::playback::PlaybackOperationKind::NativeNext
            })
            .map(|operation| operation.operation_id)
            .or_else(|| {
                action_snapshot
                    .show
                    .playback
                    .agent_navigation
                    .iter()
                    .find(|agent| agent.agent_id == "runtime-a")
                    .and_then(|agent| agent.operation_id)
            })
            .ok_or_else(|| "NativeAction не оставил pending или terminal operation".to_string())?;
        match handle.submit(AppCommand::Show(ShowCommand::LocalNativeObservation {
            group_id: 4242,
            material_sha256: "c".repeat(64),
            engine_generation: 7,
            authority_epoch: operator_epoch,
            slide: 3,
            click: Some(0),
            click_count: Some(1),
        })) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("operator local advance: {other:?}")),
        }
        let stale = presentator_fleet::protocol::PresentationStatus {
            session_id: 11,
            operation_id: action_operation,
            show_id: 1011,
            phase: presentator_fleet::protocol::PresentationPhase::Shown,
            file: Some(presentator_fleet::protocol::FileMeta {
                sha256: "c".repeat(64),
                size: std::fs::metadata(&material_path)
                    .map(|meta| meta.len())
                    .unwrap_or(0),
                name: "runtime-probe.pptx".into(),
            }),
            error: None,
            focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(3),
            click_index: Some(0),
            click_count: Some(1),
            media: None,
            state_seq: 11,
            display_mode: DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        cap_event_tx
            .send(presentator_fleet::FleetEvent::PresentationState {
                agent_id: "runtime-a".into(),
                status: stale.clone(),
            })
            .map_err(|error| format!("stale authority status: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            handle
                .snapshot()
                .show
                .participants
                .get("runtime-a")
                .is_some_and(|participant| participant.state_seq == 11)
        }) {
            return Err("stale Agent status не дошёл до ShowCoordinator".into());
        }
        let after_stale = handle.snapshot().show.playback.clone();
        if after_stale.desired.slide != Some(3) {
            return Err(format!(
                "устаревшее NativeAction-подтверждение вернуло desired {:?}",
                after_stale.desired
            ));
        }
        if after_stale
            .pending
            .iter()
            .any(|operation| operation.operation_id == action_operation)
        {
            return Err("terminal NativeAction не удалил pending operation".into());
        }
        // Повторное terminal completion не исполняет действие второй раз.
        cap_event_tx
            .send(presentator_fleet::FleetEvent::PresentationState {
                agent_id: "runtime-a".into(),
                status: stale,
            })
            .map_err(|error| format!("duplicate authority status: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            handle.snapshot().show.playback.desired.slide == Some(3)
        }) {
            return Err("duplicate stale status изменил desired".into());
        }
        let start_operation = started
            .operations
            .iter()
            .rev()
            .find(|operation| operation.kind == "show_start")
            .ok_or_else(|| "ShowStart не зарегистрирован в OperationRegistry".to_string())?;
        if start_operation.state
            != crate::operations::OperationState::Failed
        {
            return Err(format!(
                "OperationRegistry выдал неуспешный Start как {:?}",
                start_operation.state
            ));
        }
        let effects = handle.drain_platform_effects(8);
        let Some(effect) = effects.iter().find(|effect| {
            matches!(
                effect,
                crate::effects::PlatformEffect::SceneMaterialStarted {
                    group_id,
                    material_sha256,
                    ..
                } if *group_id == 4242
                    && material_sha256.eq_ignore_ascii_case(&"c".repeat(64))
            )
        }) else {
            return Err("StartShow не сформировал platform effect для группы 4242".into());
        };
        if let crate::effects::PlatformEffect::SceneMaterialStarted {
            group_id,
            material_sha256,
            ..
        } = effect
        {
            if *group_id != 4242 || !material_sha256.eq_ignore_ascii_case(&"c".repeat(64)) {
                return Err("SceneMaterialStarted потерял identity группы/материала".into());
            }
        } else {
            return Err("probe effect имеет неожиданный тип".into());
        }
        if effect.expires_at() <= Instant::now() {
            return Err("platform effect создан уже просроченным".into());
        }
        let effect_id = effect.id();
        let effect_generation = effect.generation();
        let completion = crate::effects::PlatformEffectResult {
            id: effect_id,
            generation: effect_generation,
            status: crate::effects::EffectStatus::Completed,
            error: None,
        };
        match handle.submit(AppCommand::Show(ShowCommand::EffectResult(completion.clone()))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("EffectResult: неожиданный ответ {other:?}")),
        }
        if !handle
            .snapshot()
            .show
            .last_effect_status
            .as_deref()
            .is_some_and(|status| status.contains("completed"))
        {
            return Err("EffectResult не отразил completed в ShowSnapshot".into());
        }
        // Повторный completion не должен повторно исполнять effect.
        let _ = handle.submit(AppCommand::Show(ShowCommand::EffectResult(completion)));
        service_playback_effects(&handle, &mut playback_adapter, &effects)?;
        wait_playback_group(&handle, &mut playback_adapter, 4242, Duration::from_secs(2))?;
        let old_lifecycle_generation = handle.snapshot().show.playback_lifecycle.generation.0;
        // Явный CloseCurrent при продолжающемся групповом показе не должен
        // самопроизвольно открывать тот же материал снова.
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::CloseCurrent {
                reason: "probe_group_close_current".into(),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("group CloseCurrent: {other:?}")),
        }
        wait_playback_idle(&handle, &mut playback_adapter, Duration::from_secs(3))?;
        std::thread::sleep(Duration::from_millis(250));
        let suppressed = handle.snapshot().show.playback_lifecycle.clone();
        if suppressed.phase != crate::playback::PlaybackPhase::Idle
            || !suppressed.suppressed
        {
            return Err(format!(
                "CloseCurrent при активной группе открыл материал повторно: phase={} suppressed={}",
                suppressed.phase.label(),
                suppressed.suppressed
            ));
        }
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::ReopenCurrent,
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("group ReopenCurrent: {other:?}")),
        }
        wait_playback_group(&handle, &mut playback_adapter, 4242, Duration::from_secs(3))?;
        // Disable OperatorShow должен освободить движок и не терять Idle.
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::SetEnabled(false),
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("group SetEnabled(false): {other:?}")),
        }
        wait_playback_idle(&handle, &mut playback_adapter, Duration::from_secs(3))?;
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::SetEnabled(true),
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("group SetEnabled(true): {other:?}")),
        }
        wait_playback_group(&handle, &mut playback_adapter, 4242, Duration::from_secs(3))?;
        // Возвращаемся на первый слайд после проверки operator authority,
        // чтобы проверить animation-step на известной позиции.
        match handle.submit(AppCommand::Show(ShowCommand::GoToSlide(1))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("authority reset GoToSlide: {other:?}")),
        }
        match handle.submit(AppCommand::Show(ShowCommand::Next)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime Next: неожиданный ответ {other:?}")),
        }
        let next_snapshot = handle.snapshot();
        if next_snapshot
            .show
            .participants
            .get("runtime-a")
            .is_none_or(|participant| {
                !participant.interactive_intent
                    || !participant.chairman_explicit_input
                    || !participant.interactive_next
                    || !participant.interactive_previous
                    || !participant.interactive_go_to_slide
            })
        {
            return Err("Start participant не получил negotiated interactive capabilities".into());
        }
        // animation_sync направляет Next как шаг текущего слайда; окончательная
        // позиция подтверждается Agent telemetry, а не выдумывается GUI.
        if next_snapshot.show.target_slide.index() != Some(1)
            || next_snapshot.show.target_click != Some(1)
        {
            return Err(format!(
                "runtime Next не сформировал шаг анимации: slide={:?} click={:?}",
                next_snapshot.show.target_slide, next_snapshot.show.target_click
            ));
        }
        match handle.submit(AppCommand::Show(ShowCommand::GoToSlide(3))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime GoToSlide: неожиданный ответ {other:?}")),
        }
        let pending_goto = handle.snapshot();
        for (agent_id, session_id, show_id) in [
            ("runtime-a", 11u64, 1011u64),
            ("runtime-b", 12u64, 1012u64),
        ] {
            let participant = pending_goto
                .show
                .participants
                .get(agent_id)
                .ok_or_else(|| format!("GoTo потерял participant {agent_id}"))?;
            let operation_id = participant
                .inflight
                .map(|(operation, _)| operation)
                .or_else(|| participant.pending.as_ref().map(|pending| pending.operation_id))
                .ok_or_else(|| format!("GoTo {agent_id} не оставил pending operation"))?;
            cap_event_tx
                .send(presentator_fleet::FleetEvent::PresentationState {
                    agent_id: agent_id.into(),
                    status: presentator_fleet::protocol::PresentationStatus {
                        session_id,
                        operation_id,
                        show_id,
                        phase: presentator_fleet::protocol::PresentationPhase::Shown,
                        file: Some(presentator_fleet::protocol::FileMeta {
                            sha256: "c".repeat(64),
                            size: std::fs::metadata(&material_path).map(|meta| meta.len()).unwrap_or(0),
                            name: "runtime-probe.pptx".into(),
                        }),
                        error: None,
                        focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
                        confirmed: true,
                        current_slide: Some(3),
                        total_slides: Some(3),
                        click_index: Some(0),
                        click_count: Some(1),
                        media: None,
                        state_seq: 20,
                        display_mode: DisplayMode::Native,
                        video: None,
                        trigger: None,
                        semantic_step: None,
                        semantic_step_count: None,
                        semantic_animation_running: None,
                    },
                })
                .map_err(|error| format!("GoTo Shown send: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            ["runtime-a", "runtime-b"].iter().all(|agent_id| {
                handle.snapshot().show.participants.get(*agent_id).is_some_and(|participant| {
                    participant.pending.is_none()
                        && participant.inflight.is_none()
                        && participant.current_position == Some(presentator_core::material::ShowPosition::Indexed(3))
                })
            })
        }) {
            return Err("GoToSlide(3) не получил matching Shown confirmations".into());
        }
        match handle.submit(AppCommand::Show(ShowCommand::SetChairman("runtime-a".into()))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime SetChairman: неожиданный ответ {other:?}")),
        }
        match handle.submit(AppCommand::Show(ShowCommand::CancelChairman)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime CancelChairman: неожиданный ответ {other:?}")),
        }
        // Современный Native Agent: прямое действие принимается без ожидания
        // 600-мс стабилизации позиции и без превращения в GoTo.
        match handle.submit(AppCommand::Show(ShowCommand::NativeAction(
            presentator_fleet::protocol::NativeAction::Next,
        ))) {
            CommandReply::Accepted { .. } => {}
            other => {
                return Err(format!(
                    "runtime NativeAction при известных capabilities: {other:?}"
                ))
            }
        }
        // Десять быстрых Next имеют operation identity и terminal/pending outcome;
        // per-Agent backpressure не создаёт прежний общий backlog 32.
        let before_fast = handle.snapshot().show.playback.pending.len();
        let mut previous_operation = 0u64;
        for _ in 0..10 {
            match handle.submit(AppCommand::Show(ShowCommand::NativeAction(
                presentator_fleet::protocol::NativeAction::Next,
            ))) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("fast Next: {other:?}")),
            }
            let operation = handle
                .snapshot()
                .show
                .playback
                .agent_navigation
                .iter()
                .find(|agent| agent.agent_id == "runtime-a")
                .and_then(|agent| agent.operation_id)
                .ok_or_else(|| "fast Next не оставил per-Agent operation identity".to_string())?;
            if operation <= previous_operation {
                let participant = handle.snapshot().show.participants.get("runtime-a").cloned();
                return Err(format!(
                    "fast Next operation id не монотонен: previous={previous_operation} actual={operation} participant={participant:?}"
                ));
            }
            previous_operation = operation;
        }
        let after_fast = handle.snapshot().show.playback.clone();
        if after_fast.pending.len() > before_fast + 10
            || after_fast.agent_navigation.iter().any(|agent| {
                agent.queue_depth > crate::show_coordinator::MAX_NATIVE_ACTIONS_PER_AGENT
            })
        {
            return Err(format!(
                "быстрые Next превысили bounded per-Agent queue: was={before_fast} now={}",
                after_fast.pending.len()
            ));
        }
        let mut operation_ids = std::collections::HashSet::new();
        for operation in &after_fast.pending {
            if !operation_ids.insert(operation.operation_id) {
                return Err("NativeAction operation_id повторился".into());
            }
            if operation.kind.label().is_empty()
                || operation.requested_at.elapsed() > Duration::from_secs(60)
                || operation.deadline <= operation.requested_at
            {
                return Err("NativeAction pending metadata повреждена".into());
            }
        }
        let tail = &after_fast.pending[before_fast..];
        if tail.iter().any(|operation| {
            operation.kind != crate::playback::PlaybackOperationKind::NativeNext
        }) {
            return Err("быстрые Next переставлены или заменены Previous".into());
        }
        let mut alternating = 0usize;
        while handle.snapshot().show.playback.pending.len()
            < crate::show_coordinator::MAX_NATIVE_ACTIONS
            && alternating < crate::show_coordinator::MAX_NATIVE_ACTIONS
        {
            let action = if alternating % 2 == 0 {
                presentator_fleet::protocol::NativeAction::Previous
            } else {
                presentator_fleet::protocol::NativeAction::Next
            };
            match handle.submit(AppCommand::Show(ShowCommand::NativeAction(action))) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("alternating NativeAction: {other:?}")),
            }
            alternating += 1;
            if alternating > crate::show_coordinator::MAX_NATIVE_ACTIONS {
                return Err("не удалось заполнить ограниченную NativeAction-очередь".into());
            }
        }
        let full = handle.snapshot().show.playback.clone();
        if full.pending.len() > crate::show_coordinator::MAX_NATIVE_ACTIONS
            || full.pending_capacity != crate::show_coordinator::MAX_NATIVE_ACTIONS
            || full.agent_navigation.iter().any(|agent| {
                agent.queue_depth > crate::show_coordinator::MAX_NATIVE_ACTIONS_PER_AGENT
            })
        {
            return Err(format!(
                "NativeAction capacity не совпала: pending={} capacity={}",
                full.pending.len(),
                full.pending_capacity
            ));
        }
        match handle.submit(AppCommand::Show(ShowCommand::NativeAction(
            presentator_fleet::protocol::NativeAction::Next,
        ))) {
            CommandReply::Rejected(error) if error.message.contains("очередь") => {}
            CommandReply::Accepted { .. } => {
                let snapshot = handle.snapshot();
                if snapshot.show.playback.agent_navigation.iter().any(|agent| {
                    agent.queue_depth > crate::show_coordinator::MAX_NATIVE_ACTIONS_PER_AGENT
                }) {
                    return Err("per-Agent NativeAction queue превышена".into());
                }
            }
            other => return Err(format!("переполнение NativeAction-очереди: {other:?}")),
        }
        // Подтверждение из середины очереди удаляет только свою операцию и не
        // откатывает актуальный desired. Повторное completion игнорируется.
        let out_of_order = full
            .pending
            .get(1)
            .map(|operation| operation.operation_id)
            .or_else(|| {
                full.agent_navigation
                    .iter()
                    .find(|agent| agent.agent_id == "runtime-a")
                    .and_then(|agent| agent.operation_id)
            })
            .ok_or_else(|| "в per-Agent projection нет operation identity".to_string())?;
        let out_of_order_status = presentator_fleet::protocol::PresentationStatus {
            session_id: 11,
            operation_id: out_of_order,
            show_id: 1011,
            phase: presentator_fleet::protocol::PresentationPhase::Shown,
            file: Some(presentator_fleet::protocol::FileMeta {
                sha256: "c".repeat(64),
                size: std::fs::metadata(&material_path)
                    .map(|meta| meta.len())
                    .unwrap_or(0),
                name: "runtime-probe.pptx".into(),
            }),
            error: None,
            focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(3),
            click_index: Some(0),
            click_count: Some(1),
            media: None,
            state_seq: 12,
            display_mode: DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        cap_event_tx
            .send(presentator_fleet::FleetEvent::PresentationState {
                agent_id: "runtime-a".into(),
                status: out_of_order_status.clone(),
            })
            .map_err(|error| format!("out-of-order status: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            snapshot.show.playback.pending.len()
                == full.pending.len()
                && snapshot.show.playback.desired.slide == Some(3)
        }) {
            return Err("out-of-order completion изменил очередь или desired".into());
        }
        cap_event_tx
            .send(presentator_fleet::FleetEvent::PresentationState {
                agent_id: "runtime-a".into(),
                status: out_of_order_status,
            })
            .map_err(|error| format!("duplicate out-of-order status: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            snapshot.show.playback.pending.len()
                == full.pending.len()
                && snapshot.show.playback.desired.slide == Some(3)
        }) {
            return Err("duplicate completion повторно изменил состояние".into());
        }
        // Завершаем оставшиеся прямые действия перед передачей полномочий:
        // кандидат с незавершённой навигацией не может стать председателем.
        if let Some((operation_id, slide, click)) = handle
            .snapshot()
            .show
            .participants
            .get("runtime-a")
            .and_then(|participant| {
                participant
                    .pending
                    .as_ref()
                    .map(|pending| {
                        (
                            pending.operation_id,
                            pending.target_slide,
                            pending.target_click,
                        )
                    })
                    .or_else(|| {
                        participant
                            .inflight
                            .map(|(operation_id, slide)| (operation_id, slide, None))
                    })
            })
        {
            let status = presentator_fleet::protocol::PresentationStatus {
                session_id: 11,
                operation_id,
                show_id: 1011,
                phase: presentator_fleet::protocol::PresentationPhase::Shown,
                file: Some(presentator_fleet::protocol::FileMeta {
                    sha256: "c".repeat(64),
                    size: std::fs::metadata(&material_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0),
                    name: "runtime-probe.pptx".into(),
                }),
                error: None,
                focus: presentator_fleet::protocol::PresentationFocus::Confirmed,
                confirmed: true,
                current_slide: Some(slide),
                total_slides: Some(3),
                click_index: click.or(Some(0)),
                click_count: Some(1),
                media: None,
                state_seq: 31,
                display_mode: DisplayMode::Native,
                video: None,
                trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
            };
            cap_event_tx
                .send(presentator_fleet::FleetEvent::PresentationState {
                    agent_id: "runtime-a".into(),
                    status,
                })
                .map_err(|error| format!("complete pending navigation: {error}"))?;
            handle.fleet_wake().wake();
            if !wait_until(Duration::from_secs(2), || {
                handle
                    .snapshot()
                    .show
                    .participants
                    .get("runtime-a")
                    .is_some_and(|participant| {
                        participant.pending.is_none() && participant.inflight.is_none()
                    })
            }) {
                return Err("pending navigation кандидата не завершилась".into());
            }
        }
        // Ни одно подтверждение не приходит: Application Scheduler обязан
        // освободить очередь по deadline, не повторяя действие.
        if !wait_until(Duration::from_secs(7), || {
            handle.snapshot().show.playback.pending.is_empty()
        }) {
            return Err("NativeAction deadline не освободил очередь".into());
        }
        let expired = handle.snapshot().show.playback.clone();
        if expired.desired.slide != Some(3) {
            return Err("истечение NativeAction изменило desired position".into());
        }
        if expired
            .last_operation_outcome
            .as_deref()
            .is_none_or(|outcome| {
                !outcome.contains("не подтверждено") && !outcome.contains("не отправлено")
            })
        {
            return Err("у истёкшей NativeAction нет terminal outcome".into());
        }
        // Chairman authority: явная передача, законная команда, возврат
        // оператору и запоздалое действие старого authority.
        match handle.submit(AppCommand::Show(ShowCommand::SetChairman("runtime-a".into()))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("chairman handshake SetChairman: {other:?}")),
        }
        let transfer = wait_for(Duration::from_secs(3), || {
            handle
                .snapshot()
                .show
                .chairman_transfer
                .clone()
                .filter(|transfer| transfer.authority_epoch != 0)
        })
        .ok_or_else(|| {
            format!(
                "chairman transfer не получил authority epoch: {:?}",
                handle.snapshot().show.chairman_transfer
            )
        })?;
        let chairman_state = presentator_fleet::protocol::ChairmanAuthorityState {
            show_id: transfer.show_id,
            presentation_sha256: transfer.material_sha256.clone(),
            authority_epoch: transfer.authority_epoch,
        };
        cap_event_tx
            .send(presentator_fleet::FleetEvent::ChairmanAuthorityDelivery {
                agent_id: "runtime-a".into(),
                session_id: 11,
                state: Some(chairman_state.clone()),
                result: Ok(()),
            })
            .map_err(|error| format!("chairman delivery event: {error}"))?;
        cap_event_tx
            .send(presentator_fleet::FleetEvent::ChairmanAuthorityAck {
                agent_id: "runtime-a".into(),
                session_id: 11,
                ack: presentator_fleet::protocol::ChairmanAuthorityAck {
                    state: Some(chairman_state.clone()),
                    applied: true,
                    slide: Some(3),
                    sequence: 1,
                    error: None,
                },
                input_mode: presentator_fleet::protocol::ChairmanInputMode::Observation,
            })
            .map_err(|error| format!("chairman ack event: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(3), || {
            handle.snapshot().show.control_source
                == crate::show_coordinator::ControlSource::Chairman("runtime-a".into())
        }) {
            return Err(format!(
                "chairman authority не активировалась: transfer={:?}",
                handle.snapshot().show.chairman_transfer
            ));
        }
        let chairman_playback = handle.snapshot().show.playback.clone();
        if chairman_playback.authority
            != crate::playback::PlaybackAuthority::Chairman("runtime-a".into())
            || chairman_playback.desired.slide != Some(3)
        {
            return Err(format!(
                "playback authority Chairman не совпала: {:?} desired={:?}",
                chairman_playback.authority, chairman_playback.desired
            ));
        }
        match handle.submit(AppCommand::Show(ShowCommand::Next)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("shared Chairman Operator Next: {other:?}")),
        }
        if handle.snapshot().show.control_source
            != crate::show_coordinator::ControlSource::Chairman("runtime-a".into())
        {
            return Err("Operator Next отозвал действующее назначение Chairman".into());
        }
        let shared_target = handle.snapshot().show.playback.desired.slide;
        let old_epoch = transfer.authority_epoch;
        match handle.submit(AppCommand::Show(ShowCommand::CaptureControl)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("chairman CaptureControl: {other:?}")),
        }
        if !wait_until(Duration::from_secs(1), || {
            handle.snapshot().show.control_source
                == crate::show_coordinator::ControlSource::Operator
        }) {
            return Err(format!(
                "возврат управления оператору не произошёл: {:?}",
                handle.snapshot().show.control_source
            ));
        }
        // Запоздалое действие предыдущего authority не меняет новую цель.
        cap_event_tx
            .send(presentator_fleet::FleetEvent::ChairmanNavigation {
                agent_id: "runtime-a".into(),
                session_id: 11,
                event: presentator_fleet::protocol::ChairmanNavigationEvent {
                    show_id: 1011,
                    presentation_sha256: "c".repeat(64),
                    slide: 1,
                    click_index: Some(0),
                    click_count: Some(1),
                    authority_epoch: old_epoch,
                    sequence: 2,
                    goto_operation_id: 0,
                },
            })
            .map_err(|error| format!("late chairman navigation: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(1), || {
            let snapshot = handle.snapshot();
            snapshot.show.control_source == crate::show_coordinator::ControlSource::Operator
                && snapshot.show.playback.desired.slide == shared_target
        }) {
            return Err("запоздалое действие старого chairman изменило цель".into());
        }
        // Старое локальное наблюдение не применяется после смены authority
        // или engine generation.
        let current_epoch = handle.snapshot().show.playback.authority_epoch;
        for (generation, epoch) in [(7u64, old_epoch), (6u64, current_epoch)] {
            match handle.submit(AppCommand::Show(ShowCommand::LocalNativeObservation {
                group_id: 4242,
                material_sha256: "c".repeat(64),
                engine_generation: generation,
                authority_epoch: epoch,
                slide: 1,
                click: Some(0),
                click_count: Some(1),
            })) {
                CommandReply::Rejected(_) => {}
                other => {
                    return Err(format!(
                        "устаревшее local observation не отклонено gen={generation} epoch={epoch}: {other:?}"
                    ))
                }
            }
        }
        // Disconnect при ожидающем NativeAction: операция не остаётся
        // бесконечно pending и получает terminal outcome.
        match handle.submit(AppCommand::Show(ShowCommand::NativeAction(
            presentator_fleet::protocol::NativeAction::Next,
        ))) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("disconnect NativeAction: {other:?}")),
        }
        let offline_operation = handle
            .snapshot()
            .show
            .playback
            .agent_navigation
            .iter()
            .find(|agent| agent.agent_id == "runtime-a")
            .and_then(|agent| agent.operation_id)
            .ok_or_else(|| "offline probe не получил operation runtime-a".to_string())?;
        cap_event_tx
            .send(presentator_fleet::FleetEvent::AgentOffline {
                agent_id: "runtime-a".into(),
                session_id: 11,
                error: "probe disconnect".into(),
            })
            .map_err(|error| format!("probe AgentOffline: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            !snapshot
                .show
                .playback
                .pending
                .iter()
                .any(|operation| operation.operation_id == offline_operation)
                && snapshot
                    .show
                    .playback
                    .agent_navigation
                    .iter()
                    .find(|agent| agent.agent_id == "runtime-a")
                    .is_some_and(|agent| {
                        agent.phase == presentator_engine_api::AgentNavigationPhase::Offline
                            && agent.queue_depth == 0
                            && agent.last_outcome.as_deref() == Some("cancelled")
                    })
        }) {
            let snapshot = handle.snapshot();
            return Err(format!(
                "AgentOffline не завершил ожидающую NativeAction: pending={:?} outcome={:?} navigation={:?}",
                snapshot.show.playback.pending,
                snapshot.show.playback.last_operation_outcome,
                snapshot.show.playback.agent_navigation
            ));
        }
        // Повторное подключение возвращает Online-запись registry, но не
        // resurrects отменённую операцию.
        cap_event_tx
            .send(presentator_fleet::FleetEvent::AgentUpsert(probe_agent_record(
                "runtime-a", 11, true,
            )))
            .map_err(|error| format!("probe reconnect upsert: {error}"))?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            handle
                .snapshot()
                .fleet
                .registry
                .get("runtime-a")
                .is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                        && record.session_id == 11
                })
        }) {
            return Err("reconnect registry не восстановил runtime-a".into());
        }
        // Повторный Start того же материала — no-op на самом Runtime, даже с
        // другим заявленным GroupId: текущие ShowId/позиция не меняются.
        let before_duplicate = handle.snapshot();
        let duplicate_target = before_duplicate.show.playback.desired.clone();
        let duplicate_shows: BTreeMap<_, _> = before_duplicate
            .show
            .participants
            .iter()
            .map(|(id, participant)| (id.clone(), participant.show_id))
            .collect();
        for command in [
            ShowCommand::Start {
                group_id: 9999,
                material_id,
                seeds: seeds.clone(),
                modes: modes.clone(),
                recovery_hint: None,
            },
            ShowCommand::StartAuto { material_id },
        ] {
            match handle.submit(AppCommand::Show(command)) {
                CommandReply::Accepted { operation: None } => {}
                other => return Err(format!("duplicate Start должен быть no-op: {other:?}")),
            }
        }
        let after_duplicate = handle.snapshot();
        if after_duplicate.show.group_id != before_duplicate.show.group_id
            || after_duplicate.show.playback.desired != duplicate_target
            || after_duplicate
                .show
                .participants
                .iter()
                .map(|(id, participant)| (id.clone(), participant.show_id))
                .collect::<BTreeMap<_, _>>()
                != duplicate_shows
        {
            return Err("duplicate Start изменил GroupId/ShowId/позицию".into());
        }
        // Замена группы использует другой материал: одинаковый материал и состав
        // выше намеренно проверены как idempotent no-op.
        let replacement_path = dir.join("runtime-replacement.pptx");
        std::fs::write(&replacement_path, b"replacement-material")
            .map_err(|error| format!("replacement material write: {error}"))?;
        match handle.submit(AppCommand::Material(
            crate::material_runtime::MaterialCommand::AddMaterials {
                materials: vec![crate::materials::NewMaterial {
                    path: replacement_path.clone(),
                    name: Some("runtime-replacement.pptx".into()),
                }],
                slides_root: dir.join("slides"),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("replacement AddMaterials: {other:?}")),
        }
        let replacement_material_id = handle
            .snapshot()
            .materials
            .materials
            .iter()
            .find(|material| material.src == replacement_path)
            .map(|material| material.id)
            .ok_or_else(|| "replacement material отсутствует в snapshot".to_string())?;
        let mut replacement_prepared = false;
        let mut replacement_hashed = false;
        for effect in handle.drain_material_effects(16) {
            match effect {
                crate::material_runtime::MaterialEffect::PrepareMaterial { id, generation, .. }
                    if id == replacement_material_id =>
                {
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::PreparationFinished {
                            id,
                            generation,
                            result: Ok((None, 2)),
                            linked: Vec::new(),
                        },
                    )) {
                        CommandReply::Accepted { .. } => replacement_prepared = true,
                        other => return Err(format!("replacement PreparationFinished: {other:?}")),
                    }
                }
                crate::material_runtime::MaterialEffect::HashMaterial { id, generation, .. }
                    if id == replacement_material_id =>
                {
                    let size = std::fs::metadata(&replacement_path).map(|meta| meta.len()).unwrap_or(0);
                    match handle.submit(AppCommand::Material(
                        crate::material_runtime::MaterialCommand::IdentityReady {
                            id,
                            generation,
                            sha256: "d".repeat(64),
                            size,
                        },
                    )) {
                        CommandReply::Accepted { .. } => replacement_hashed = true,
                        other => return Err(format!("replacement IdentityReady: {other:?}")),
                    }
                }
                _ => {}
            }
        }
        if !replacement_prepared || !replacement_hashed {
            return Err(format!(
                "replacement effects: prepared={replacement_prepared} hashed={replacement_hashed}"
            ));
        }
        // Замена группы: Close предыдущих участников не должен маскировать
        // неуспешные Open новой группы.
        let replace_seeds: Vec<_> = seeds
            .iter()
            .cloned()
            .map(|mut seed| {
                seed.show_id = seed.show_id.saturating_add(100);
                seed
            })
            .collect();
        let replace_dispatch = match handle.submit(AppCommand::Show(ShowCommand::Start {
            group_id: 4243,
            material_id: replacement_material_id,
            seeds: replace_seeds,
            modes: modes.clone(),
            recovery_hint: None,
        })) {
            CommandReply::ShowAccepted { dispatch, .. } => dispatch,
            CommandReply::Accepted { .. } => {
                crate::commands::ShowDispatch::default()
            }
            other => return Err(format!("runtime replacement Start: {other:?}")),
        };
        if replace_dispatch.open_sent != 0 || replace_dispatch.open_failed != 2 {
            return Err(format!(
                "replacement Start смешал Close и Open: open={}/{}, close={}/{}",
                replace_dispatch.open_sent,
                replace_dispatch.open_failed,
                replace_dispatch.close_sent,
                replace_dispatch.close_failed
            ));
        }
        let replaced = handle.snapshot();
        let replace_operation = replaced
            .operations
            .iter()
            .rev()
            .find(|operation| operation.kind == "show_start")
            .ok_or_else(|| "replacement Start не зарегистрирован".to_string())?;
        if replace_operation.state
            != crate::operations::OperationState::Failed
        {
            return Err(format!(
                "Close прежней группы скрыл неудачные Open: {:?}",
                replace_operation.state
            ));
        }
        if replaced.show.group_id != 4243 || replaced.show.participants.len() != 2 {
            return Err("replacement Start не заменил ShowSnapshot".into());
        }
        if replaced.show.participants.get("runtime-a").is_none_or(|caps| {
            !caps.video_seek || !caps.animation_sync || !caps.native_action
        }) {
            return Err("повторный Start без reconnect сбросил capabilities".into());
        }
        // Пока A закрывается, B уже имеет application-assigned generation.
        if !wait_until(Duration::from_secs(2), || {
            let lifecycle = handle.snapshot().show.playback_lifecycle.clone();
            lifecycle.pending_open
                && lifecycle
                    .pending_generation
                    .is_some_and(|pending| pending.0 != old_lifecycle_generation)
        }) {
            let lifecycle = handle.snapshot().show.playback_lifecycle.clone();
            return Err(format!(
                "pending open B без application generation: pending={} pending_gen={:?} phase={}",
                lifecycle.pending_open,
                lifecycle.pending_generation.map(|generation| generation.0),
                lifecycle.phase.label()
            ));
        }
        // Close A → Open B проходит через application lifecycle и handoff.
        wait_playback_group(&handle, &mut playback_adapter, 4243, Duration::from_secs(3))?;
        // Позднее completion закрытого движка A не активирует его снова.
        let late_open = crate::playback::LocalEngineObservation {
            group_id: 4242,
            material_sha256: "c".repeat(64),
            generation: crate::playback::EngineGeneration(old_lifecycle_generation),
            kind: crate::playback::EngineKind::NativePowerPoint,
            phase: crate::playback::PlaybackPhase::Active,
            position: Some(crate::playback::PlaybackPosition {
                slide: Some(1),
                click: Some(0),
                click_count: Some(1),
            }),
            video: None,
            authority_epoch: handle.snapshot().show.playback.authority_epoch,
        };
        let _ = handle.submit(AppCommand::Show(ShowCommand::LocalEngine(late_open)));
        let after_late = handle.snapshot().show.playback_lifecycle.clone();
        if after_late.group_id != 4243
            || after_late.phase != crate::playback::PlaybackPhase::Active
        {
            return Err("поздний completion A снова активировал старый движок".into());
        }
        match handle.submit(AppCommand::Show(ShowCommand::LocalNativeObservation {
            group_id: 4242,
            material_sha256: "c".repeat(64),
            engine_generation: 9,
            authority_epoch: replaced.show.playback.authority_epoch,
            slide: 2,
            click: Some(0),
            click_count: Some(1),
        })) {
            CommandReply::Rejected(_) => {}
            other => {
                return Err(format!(
                    "наблюдение прежней группы не отклонено после Start B: {other:?}"
                ))
            }
        }
        match handle.submit(AppCommand::Show(ShowCommand::Close { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime Close: неожиданный ответ {other:?}")),
        }
        if !handle.snapshot().show.closing {
            return Err("runtime Close не выставил closing в ShowSnapshot".into());
        }
        match handle.submit(AppCommand::Show(ShowCommand::ForceFinish { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("runtime ForceFinish: неожиданный ответ {other:?}")),
        }
        if handle.snapshot().show.active().is_some() {
            return Err("runtime ForceFinish не освободил активный показ".into());
        }
        // Устаревшая сессия и действительно несовместимый Agent сохраняют
        // fallback-значения; Native/Raster выбирается по фактическим данным
        // registry, а не по seed.
        let upsert_agent = |agent_id: &str, session_id: u64, full: bool| {
            cap_event_tx
                .send(presentator_fleet::FleetEvent::AgentUpsert(probe_agent_record(
                    agent_id, session_id, full,
                )))
                .map_err(|error| format!("fallback agent upsert {agent_id}: {error}"))
        };
        upsert_agent("runtime-stale", 99, true)?;
        upsert_agent("runtime-legacy", 14, false)?;
        upsert_agent("runtime-raster", 15, true)?;
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            ["runtime-stale", "runtime-legacy", "runtime-raster"]
                .iter()
                .all(|agent_id| snapshot.fleet.registry.get(*agent_id).is_some())
        }) {
            return Err("fallback agents не попали в registry".into());
        }
        let fallback_seeds = vec![
            crate::show_coordinator::ParticipantSeed {
                agent_id: "runtime-stale".into(),
                session_id: 13,
                show_id: 3013,
                slide_sync: true,
                chairman_control: true,
                raster_show: false,
                chairman_ack: true,
            },
            crate::show_coordinator::ParticipantSeed {
                agent_id: "runtime-legacy".into(),
                session_id: 14,
                show_id: 3014,
                slide_sync: true,
                chairman_control: true,
                raster_show: false,
                chairman_ack: true,
            },
            crate::show_coordinator::ParticipantSeed {
                agent_id: "runtime-raster".into(),
                session_id: 15,
                show_id: 3015,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            },
        ];
        let fallback_modes = std::collections::BTreeMap::from([
            ("runtime-stale".into(), DisplayMode::Native),
            ("runtime-legacy".into(), DisplayMode::Native),
            ("runtime-raster".into(), DisplayMode::Raster),
        ]);
        match handle.submit(AppCommand::Show(ShowCommand::Start {
            group_id: 4244,
            material_id,
            seeds: fallback_seeds,
            modes: fallback_modes,
            recovery_hint: None,
        })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("fallback Start: неожиданный ответ {other:?}")),
        }
        wait_playback_group(&handle, &mut playback_adapter, 4244, Duration::from_secs(3))?;
        let fallback = handle.snapshot();
        let stale = fallback
            .show
            .participants
            .get("runtime-stale")
            .ok_or_else(|| "fallback snapshot потерял runtime-stale".to_string())?;
        if stale.video_seek || stale.animation_sync || stale.native_action {
            return Err("capabilities устаревшей сессии применились к новому участнику".into());
        }
        let legacy = fallback
            .show
            .participants
            .get("runtime-legacy")
            .ok_or_else(|| "fallback snapshot потерял runtime-legacy".to_string())?;
        if legacy.video_seek
            || legacy.animation_sync
            || legacy.native_action
            || legacy.absolute_click
            || legacy.embedded_media
            || legacy.chairman_video
            || legacy.raster_show
        {
            return Err(format!(
                "несовместимый Agent получил capabilities: seek={} animation={} native={} absolute={} embedded={} chairman_video={} raster={}",
                legacy.video_seek,
                legacy.animation_sync,
                legacy.native_action,
                legacy.absolute_click,
                legacy.embedded_media,
                legacy.chairman_video,
                legacy.raster_show
            ));
        }
        let raster = fallback
            .show
            .participants
            .get("runtime-raster")
            .ok_or_else(|| "fallback snapshot потерял runtime-raster".to_string())?;
        if raster.animation_sync
            || raster.native_action
            || !raster.raster_show
            || raster.display_mode != DisplayMode::Raster
        {
            return Err(format!(
                "Native/Raster capabilities не совпали: mode={:?} seek={} animation={} native={} raster={}",
                raster.display_mode,
                raster.video_seek,
                raster.animation_sync,
                raster.native_action,
                raster.raster_show
            ));
        }
        match handle.submit(AppCommand::Show(ShowCommand::ForceFinish { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("fallback ForceFinish: {other:?}")),
        }
        // Start A → Close → Start B: поздний Start не должен вернуть A или
        // закрыть B. Команды применяются в порядке поступления.
        let sequence_modes = std::collections::BTreeMap::from([
            ("sequence-a".into(), DisplayMode::Native),
            ("sequence-b".into(), DisplayMode::Native),
        ]);
        let sequence_seeds = |base: u64| {
            vec![
                crate::show_coordinator::ParticipantSeed {
                    agent_id: "sequence-a".into(),
                    session_id: base,
                    show_id: base + 1000,
                    slide_sync: true,
                    chairman_control: false,
                    raster_show: false,
                    chairman_ack: false,
                },
                crate::show_coordinator::ParticipantSeed {
                    agent_id: "sequence-b".into(),
                    session_id: base + 1,
                    show_id: base + 1001,
                    slide_sync: true,
                    chairman_control: false,
                    raster_show: false,
                    chairman_ack: false,
                },
            ]
        };
        for (agent_id, session_id) in [("sequence-a", 51), ("sequence-b", 52)] {
            cap_event_tx
                .send(presentator_fleet::FleetEvent::AgentUpsert(probe_agent_record(
                    agent_id, session_id, true,
                )))
                .map_err(|error| format!("sequence AgentUpsert: {error}"))?;
        }
        handle.fleet_wake().wake();
        if !wait_until(Duration::from_secs(2), || {
            ["sequence-a", "sequence-b"].iter().all(|agent_id| {
                handle.snapshot().fleet.registry.get(*agent_id).is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                })
            })
        }) {
            return Err("sequence Agents не вошли в registry".into());
        }
        match handle.submit(AppCommand::Show(ShowCommand::Start {
            group_id: 4301,
            material_id,
            seeds: sequence_seeds(51),
            modes: sequence_modes.clone(),
            recovery_hint: None,
        })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("Start A: {other:?}")),
        }
        match handle.submit(AppCommand::Show(ShowCommand::Close { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("Close A: {other:?}")),
        }
        match handle.submit(AppCommand::Show(ShowCommand::Start {
            group_id: 4302,
            material_id,
            seeds: sequence_seeds(61),
            modes: sequence_modes,
            recovery_hint: None,
        })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("Start B во время Close A: {other:?}")),
        }
        let sequenced = handle.snapshot();
        if sequenced.show.group_id != 4302 || sequenced.show.closing {
            return Err(format!(
                "Start A → Close → Start B дал group={} closing={}",
                sequenced.show.group_id, sequenced.show.closing
            ));
        }
        wait_playback_group(&handle, &mut playback_adapter, 4302, Duration::from_secs(3))?;
        match handle.submit(AppCommand::Show(ShowCommand::ForceFinish { saved: None })) {
            CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. } => {}
            other => return Err(format!("sequenced ForceFinish: {other:?}")),
        }
        if handle.snapshot().show.active().is_some() {
            return Err("ForceFinish после Close B сохранил active lifecycle".into());
        }
        // Самостоятельный показ без Fleet-группы идёт через тот же
        // PlaybackRuntime.
        wait_playback_idle(&handle, &mut playback_adapter, Duration::from_secs(3))?;
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::OpenStandalone {
                item_id: material_id,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("standalone Open: {other:?}")),
        }
        // LocalOpen ещё в очереди, но пользователь уже закрыл показ.
        if !wait_until(Duration::from_secs(2), || {
            let lifecycle = handle.snapshot().show.playback_lifecycle.clone();
            lifecycle.phase == crate::playback::PlaybackPhase::Opening
                && !lifecycle.pending_open
        }) {
            return Err("standalone LocalOpen не был поставлен в очередь".into());
        }
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::CloseCurrent {
                reason: "probe_cancel_queued_open".into(),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("cancel queued standalone Open: {other:?}")),
        }
        wait_playback_idle(&handle, &mut playback_adapter, Duration::from_secs(3))?;
        let cancelled_open = handle.snapshot().show.playback_lifecycle.clone();
        if cancelled_open.phase == crate::playback::PlaybackPhase::Active {
            return Err("отменённый LocalOpen активировал материал".into());
        }
        if !matches!(
            playback_adapter.last_close,
            Some((_, presentator_engine_api::ReleaseOutcome::NeverCreated))
        ) {
            return Err(format!(
                "Close отменённого Open не распознан как NeverCreated: {:?}",
                playback_adapter.last_close
            ));
        }
        // Terminal observations: промежуточные коалесцируются, terminal не
        // вытесняется и при переполнении становится адресным Unconfirmed.
        {
            use crate::playback::{
                EngineGeneration, EngineKind, LocalEngineObservation, PlaybackPhase,
                PlaybackPosition,
            };
            let observation = |generation: u64, phase: PlaybackPhase, slide: u32| {
                LocalEngineObservation {
                    group_id: 9000,
                    material_sha256: "d".repeat(64),
                    generation: EngineGeneration(generation),
                    kind: EngineKind::NativePowerPoint,
                    phase,
                    position: Some(PlaybackPosition {
                        slide: Some(slide),
                        click: Some(0),
                        click_count: Some(2),
                    }),
                    video: None,
                    authority_epoch: 1,
                }
            };
            let mut queue = presentator_engine_api::EngineObservationQueue::default();
            for slide in 1..=8 {
                queue.push(observation(1, PlaybackPhase::Active, slide));
            }
            if queue.intermediate_len() != 1 {
                return Err(format!(
                    "промежуточные observations не коалесцированы: {}",
                    queue.intermediate_len()
                ));
            }
            for slide in 1..=8 {
                queue.push(observation(slide as u64 + 1, PlaybackPhase::Active, 1 + slide));
            }
            queue.push(observation(50, PlaybackPhase::Idle, 1));
            for slide in 1..=8 {
                queue.push(observation(slide as u64 + 60, PlaybackPhase::Active, slide));
            }
            let Some(first) = queue.pop_front() else {
                return Err("terminal observation потерян в очереди".into());
            };
            if first.phase != PlaybackPhase::Idle || first.generation != EngineGeneration(50) {
                return Err(format!(
                    "terminal observation вытеснен промежуточным: phase={} gen={}",
                    first.phase.label(),
                    first.generation.0
                ));
            }
            let mut queue = presentator_engine_api::EngineObservationQueue::default();
            for generation in 1..=24u64 {
                queue.push(observation(generation, PlaybackPhase::Failed, 1));
            }
            // Несколько последовательных переполнений без drain: каждый
            // вытесненный terminal должен сохранить адрес.
            for generation in 25..=56u64 {
                queue.push(observation(generation, PlaybackPhase::Failed, 1));
            }
            if queue.terminal_len() > 16 {
                return Err(format!(
                    "terminal queue не ограничена: {}",
                    queue.terminal_len()
                ));
            }
            if queue.overflowed().2 == 0 {
                return Err("переполнение terminal queue не отражено".into());
            }
            let mut overflow_generations = std::collections::BTreeSet::new();
            for _ in 0..8 {
                let overflow = queue.pop_front().ok_or_else(|| {
                    "адресный Unconfirmed потерян при повторном переполнении".to_string()
                })?;
                if overflow.phase != PlaybackPhase::Unconfirmed {
                    return Err(format!(
                        "вытесненный terminal не стал Unconfirmed: {}",
                        overflow.phase.label()
                    ));
                }
                overflow_generations.insert(overflow.generation.0);
            }
            if overflow_generations.len() != 8 {
                return Err(format!(
                    "адресные Unconfirmed повторяются/перезаписаны: {:?}",
                    overflow_generations
                ));
            }
        }
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::OpenStandalone {
                item_id: material_id,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("standalone Open after cancel: {other:?}")),
        }
        wait_playback_group(&handle, &mut playback_adapter, 0, Duration::from_secs(3))?;
        let standalone = handle.snapshot().show.playback_lifecycle.clone();
        if !standalone.standalone || standalone.phase != crate::playback::PlaybackPhase::Active {
            return Err(format!(
                "standalone lifecycle не активен: phase={} standalone={}",
                standalone.phase.label(),
                standalone.standalone
            ));
        }
        let standalone_identity = (
            standalone.generation.0,
            standalone.group_id,
            standalone.material_sha256.clone(),
            standalone.kind.ok_or_else(|| "standalone kind отсутствует".to_string())?,
        );
        if matches!(
            standalone.kind,
            Some(
                presentator_core::material::MaterialKind::PowerPoint
                    | presentator_core::material::MaterialKind::Pdf
                    | presentator_core::material::MaterialKind::Image
            )
        ) {
            match handle.submit(AppCommand::Playback(
                crate::playback::PlaybackCommand::Step {
                    action: crate::playback::PlaybackNavAction::Next,
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("standalone Step: {other:?}")),
            }
            if !wait_until(Duration::from_secs(2), || {
                let effects = handle.drain_platform_effects(16);
                let _ = service_playback_effects(&handle, &mut playback_adapter, &effects);
                let lifecycle = handle.snapshot().show.playback_lifecycle.clone();
                lifecycle.last_effect_status.as_deref() == Some("local_step: completed")
                    && !lifecycle.error.as_deref().is_some_and(|error| {
                        error.contains("локальный шаг не подтверждён")
                    })
            }) {
                return Err("standalone Step не получил terminal completion".into());
            }
        }
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::CloseCurrent {
                reason: "probe_standalone_close".into(),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("standalone Close: {other:?}")),
        }
        if !wait_until(Duration::from_secs(3), || {
            let effects = handle.drain_platform_effects(32);
            let _ = service_playback_effects(&handle, &mut playback_adapter, &effects);
            let snapshot = handle.snapshot();
            let lifecycle = snapshot.show.playback_lifecycle.clone();
            lifecycle.phase == crate::playback::PlaybackPhase::Idle
                && !lifecycle.closing
                && !lifecycle.pending_open
                && !lifecycle.standalone
        }) {
            return Err("standalone lifecycle не освободил движок".into());
        }
        // Close уже освобождённого ресурса и неизвестное состояние: обе
        // классификации выполняет production ledger adapter'а.
        {
            use presentator_engine_api::ReleaseOutcome;
            let (generation, group_id, sha, kind) = standalone_identity;
            let repeated = playback_adapter.close(generation, group_id, &sha, kind, 0);
            if repeated != ReleaseOutcome::AlreadyReleased {
                return Err(format!(
                    "Close уже освобождённого ресурса классифицирован как {repeated:?}"
                ));
            }
            let mut unknown = ProbePlaybackAdapter::default();
            let outcome = unknown.close(5, group_id, &sha, kind, 7);
            if outcome != ReleaseOutcome::Unknown {
                return Err(format!(
                    "неизвестное состояние ресурса объявлено как {outcome:?}"
                ));
            }
        }
        // Fleet Sync lifecycle принадлежит Application Runtime: GUI получает
        // только sender существующего worker'а.
        match handle.submit(AppCommand::Audio(
            crate::audio::AudioCommand::Add {
                src: dir.join("probe-sync-track.mp3"),
                name: "probe-sync-track.mp3".into(),
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("audio re-add: {other:?}")),
        }
        let _ = wait_until(Duration::from_secs(2), || {
            !handle.snapshot().audio.tracks.is_empty()
        });
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Start {
                max_parallel: 2,
                rate_mbit: 0,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Start: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || handle.snapshot().sync.active) {
            return Err("Application Runtime не запустил sync worker".into());
        }
        if handle.sync_sender().is_none() {
            return Err("runtime не опубликовал sender существующего sync worker".into());
        }
        let desired = handle.snapshot().sync.desired.clone();
        let material_key = desired
            .iter()
            .find(|source| source.key.starts_with("i:"))
            .map(|source| source.key.clone())
            .ok_or_else(|| "desired set не содержит материал".to_string())?;
        if !desired.iter().any(|source| source.key.starts_with("a:")) {
            return Err("единый desired set не сохранил audio при sync".into());
        }
        // Результат worker'а несёт поколение исходной публикации.
        if !wait_until(Duration::from_secs(5), || {
            let sync = handle.snapshot().sync.clone();
            sync.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.materials.get(&material_key))
                .is_some_and(|status| status.generation > 0)
        }) {
            return Err("sync result не несёт generation публикации".into());
        }
        // Readiness/raster проверяются на production-снимке: GUI получает
        // только готовый ответ, привязанный к поколению.
        {
            use presentator_fleet::sync::{
                MaterialAgentStatus, MaterialStatus, RasterAgentStatus, RasterMaterialStatus,
                RasterSlideTransferState, Snapshot as WorkerSnapshot,
            };
            let mut worker = WorkerSnapshot::default();
            let sha = "e".repeat(64);
            worker.materials.insert(
                "i:1".into(),
                MaterialStatus {
                    generation: 5,
                    file: Some(presentator_fleet::protocol::FileMeta {
                        sha256: sha.clone(),
                        size: 4,
                        name: "probe.pptx".into(),
                    }),
                    agents: [
                        (
                            "ready".to_string(),
                            MaterialAgentStatus {
                                ready: true,
                                online: true,
                                known: true,
                                recheck: false,
                                error: None,
                            },
                        ),
                        (
                            "pending".to_string(),
                            MaterialAgentStatus {
                                ready: false,
                                online: true,
                                known: true,
                                recheck: true,
                                error: None,
                            },
                        ),
                    ]
                    .into_iter()
                    .collect(),
                },
            );
            worker.raster.insert(
                "i:1:raster:v1".into(),
                RasterMaterialStatus {
                    material_key: "i:1".into(),
                    presentation_sha256: sha.clone(),
                    profile: presentator_fleet::raster::RASTER_PROFILE_1920X1080.into(),
                    export_version: presentator_fleet::raster::RASTER_EXPORT_VERSION,
                    total_slides: 3,
                    agents: [(
                        "ready".to_string(),
                        RasterAgentStatus {
                            ready: 1,
                            total: 3,
                            online: true,
                            slides: [(
                                1,
                                RasterSlideTransferState::Ready,
                            )]
                            .into_iter()
                            .collect(),
                            ..RasterAgentStatus::default()
                        },
                    )]
                    .into_iter()
                    .collect(),
                },
            );
            let mut snapshot = crate::sync::SyncSnapshot::default();
            snapshot.desired = vec![crate::material_runtime::MaterialSyncSource {
                key: "i:1".into(),
                name: "probe.pptx".into(),
                path: std::path::PathBuf::from("probe.pptx"),
                generation: 5,
            }];
            snapshot.snapshot = Some(worker);
            if !snapshot.agent_ready("i:1", "ready")
                || snapshot.agent_ready("i:1", "pending")
            {
                return Err("per-Agent readiness не привязана к поколению".into());
            }
            if snapshot.material_file("i:1").is_none() {
                return Err("готовый материал не получил корректный SHA".into());
            }
            if !matches!(
                snapshot.raster_slide(
                    "i:1",
                    &sha,
                    presentator_fleet::raster::RASTER_PROFILE_1920X1080,
                    presentator_fleet::raster::RASTER_EXPORT_VERSION,
                    "ready",
                    1,
                ),
                Some(RasterSlideTransferState::Ready)
            ) {
                return Err("Raster readiness потеряна в application snapshot".into());
            }
            // Старое поколение worker'а не считается актуальным результатом.
            snapshot.desired[0].generation = 6;
            if snapshot.agent_ready("i:1", "ready")
                || snapshot.material_file("i:1").is_some()
            {
                return Err("старое поколение sync выдано за актуальную готовность".into());
            }
        }
        // Retry идёт через владельца, а не через GUI-копию handle.
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Retry,
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Retry: {other:?}")),
        }
        // Первый Controller: Stop подтверждён, затем Detach.
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Stop,
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Stop: {other:?}")),
        }
        if !wait_until(Duration::from_secs(5), || {
            handle.snapshot().sync.lifecycle
                == crate::sync::SyncLifecycle::ConfirmedStopped
        }) {
            return Err("sync worker не подтвердил остановку".into());
        }
        match handle.submit(AppCommand::Fleet(
            crate::commands::FleetCommand::Detach { clear: false },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Detach 1: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || !handle.snapshot().fleet.attached) {
            return Err("Fleet Detach не освободил receiver".into());
        }
        // Start → Attach нового Controller: свежий worker не должен быть
        // остановлен Attach'ем.
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Start {
                max_parallel: 2,
                rate_mbit: 0,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Start 1 after detach: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || handle.snapshot().sync.active) {
            return Err("sync worker не запущен после Detach".into());
        }
        if handle.snapshot().sync.worker_generation.is_some() {
            return Err("новый worker уже привязан до Attach".into());
        }
        let (event_tx_1, event_rx_1) = std::sync::mpsc::sync_channel(16);
        probe_fleet_event_tx.push(event_tx_1);
        let generation_before = handle.snapshot().fleet.generation;
        match handle.submit(AppCommand::Fleet(
            crate::commands::FleetCommand::Attach {
                receiver: event_rx_1,
                handle: None,
                reset: false,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Attach 1: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            snapshot.fleet.attached
                && snapshot.sync.active
                && snapshot.sync.worker_generation == Some(snapshot.fleet.generation)
                && snapshot.fleet.generation > generation_before
        }) {
            let snapshot = handle.snapshot();
            return Err(format!(
                "Attach нового Controller остановил/не привязал sync: active={} worker={:?} fleet={} generation={}",
                snapshot.sync.active,
                snapshot.sync.worker_generation,
                snapshot.fleet.attached,
                snapshot.fleet.generation
            ));
        }
        // Stop → Detach → Pending Start → Attach: второй Controller получает
        // свой активный worker и полный desired set.
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Stop,
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Stop 2: {other:?}")),
        }
        if !wait_until(Duration::from_secs(5), || {
            handle.snapshot().sync.lifecycle
                == crate::sync::SyncLifecycle::ConfirmedStopped
        }) {
            return Err("второй sync worker не подтвердил остановку".into());
        }
        match handle.submit(AppCommand::Fleet(
            crate::commands::FleetCommand::Detach { clear: false },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Detach 2: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || !handle.snapshot().fleet.attached) {
            return Err("второй Fleet Detach не освободил receiver".into());
        }
        #[cfg(debug_assertions)]
        {
            // Runtime занят: submit Sync Start обязан вернуть Pending, а
            // фактический результат находится по CommandId.
            hold_runtime_for_probe(&handle, Duration::from_millis(6_500))?;
            let command = match handle.submit(AppCommand::Sync(
                crate::sync::SyncCommand::Start {
                    max_parallel: 2,
                    rate_mbit: 0,
                },
            )) {
                CommandReply::Pending { command } => command,
                other => {
                    return Err(format!("Sync Start при занятом runtime: {other:?}"))
                }
            };
            if !wait_until(Duration::from_secs(9), || {
                matches!(
                    handle.command_result(command),
                    Some(CommandReply::Accepted { .. })
                )
            }) {
                return Err("Pending SyncCommand::Start потерян в command journal".into());
            }
        }
        #[cfg(not(debug_assertions))]
        match handle.submit(AppCommand::Sync(
            crate::sync::SyncCommand::Start {
                max_parallel: 2,
                rate_mbit: 0,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Sync Start 2: {other:?}")),
        }
        if !wait_until(Duration::from_secs(3), || handle.snapshot().sync.active) {
            return Err("sync worker не запущен перед вторым Attach".into());
        }
        let (event_tx_2, event_rx_2) = std::sync::mpsc::sync_channel(16);
        probe_fleet_event_tx.push(event_tx_2);
        let generation_before = handle.snapshot().fleet.generation;
        match handle.submit(AppCommand::Fleet(
            crate::commands::FleetCommand::Attach {
                receiver: event_rx_2,
                handle: None,
                reset: false,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Fleet Attach 2: {other:?}")),
        }
        if !wait_until(Duration::from_secs(2), || {
            let snapshot = handle.snapshot();
            snapshot.fleet.attached
                && snapshot.sync.active
                && snapshot.sync.worker_generation == Some(snapshot.fleet.generation)
                && snapshot.fleet.generation > generation_before
                && !snapshot.sync.desired.is_empty()
        }) {
            let snapshot = handle.snapshot();
            return Err(format!(
                "второй Controller не получил активный sync: active={} worker={:?} lifecycle={} desired={}",
                snapshot.sync.active,
                snapshot.sync.worker_generation,
                snapshot.sync.lifecycle.label(),
                snapshot.sync.desired.len()
            ));
        }
        // Оставляем второй Controller и sync активными до shutdown.
        #[cfg(debug_assertions)]
        {
            // Потеря stop confirmation не должна превращаться в успешный
            // shutdown только из-за отсутствия handle/receiver.
            let port = std::sync::Arc::new(std::sync::Mutex::new(None));
            let mut service = crate::sync::SyncService::new(
                port,
                std::sync::Arc::new(|| {}),
                0,
            );
            let never = service.shutdown();
            if never.release_confirmed
                || never.lifecycle != crate::sync::SyncLifecycle::NeverStarted
            {
                return Err(format!(
                    "NeverStarted sync выдан за confirmed stop: lifecycle={} confirmed={}",
                    never.lifecycle.label(),
                    never.release_confirmed
                ));
            }
            service.diagnostic_stop_unconfirmed();
            let lost = service.shutdown();
            if lost.release_confirmed
                || lost.lifecycle != crate::sync::SyncLifecycle::Unconfirmed
            {
                return Err(format!(
                    "потеря stop confirmation выдана за остановку: lifecycle={} confirmed={}",
                    lost.lifecycle.label(),
                    lost.release_confirmed
                ));
            }
            // Start после StopPending/Unconfirmed не должен создавать второй
            // worker, пока предыдущий не подтвердил остановку.
            let port = std::sync::Arc::new(std::sync::Mutex::new(None));
            let mut pending = crate::sync::SyncService::new(
                port,
                std::sync::Arc::new(|| {}),
                0,
            );
            pending
                .start(1, 0)
                .map_err(|error| format!("pending sync start: {error}"))?;
            pending.stop();
            if pending.start(1, 0).is_ok() {
                return Err("Start после StopPending создал второй worker".into());
            }
            pending.diagnostic_stop_unconfirmed();
            if pending.start(1, 0).is_ok() {
                return Err("Start после Unconfirmed создал второй worker".into());
            }
            let _ = pending.shutdown();
        }
        // Offline export/import: production archive code с маленькими реальными
        // файлами; application service владеет планом/состоянием.
        {
            use presentator_fleet::offline as pack;
            let materials_snapshot = handle.snapshot().materials.clone();
            let ppt = materials_snapshot
                .materials
                .iter()
                .find(|material| material.kind == MaterialKind::PowerPoint)
                .ok_or_else(|| "offline probe: нет PowerPoint материала".to_string())?
                .clone();
            let selected = vec![ppt.id];
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::ObserveAnalysis {
                    item_id: ppt.id,
                    external: 2,
                    pending: false,
                },
            ));
            let destination = dir.join("probe-export.presentatorpack");
            match handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: destination.clone(),
                    selected: selected.clone(),
                    include_original: true,
                    include_raster: false,
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("Offline Export: {other:?}")),
            }
            let plan = handle
                .snapshot()
                .offline_export
                .plan
                .clone()
                .ok_or_else(|| "Offline Export не сформировал план".to_string())?;
            if plan.raster_ids.iter().any(|id| *id == ppt.id) {
                return Err("offline export без Raster включил raster_ids".into());
            }
            if !plan
                .warnings
                .iter()
                .any(|warning| warning.contains("внешних зависимостей — 2"))
            {
                return Err(format!(
                    "external dependency warning потерян: {:?}",
                    plan.warnings
                ));
            }
            let generation = plan.generation;
            let export_request = pack::ExportRequest {
                materials: plan
                    .materials
                    .iter()
                    .map(|material| pack::ExportMaterial {
                        name: material.name.clone(),
                        path: material.path.clone(),
                    })
                    .collect(),
                raster: Vec::new(),
                warnings: plan.warnings.clone(),
            };
            let job = pack::start_export(plan.destination.clone(), export_request);
            let mut finished = None;
            while finished.is_none() {
                match job.rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(pack::ExportEvent::Progress(progress)) => {
                        let _ = handle.submit(AppCommand::OfflineExport(
                            crate::offline::OfflineExportCommand::Progress {
                                generation,
                                phase: progress.phase.label().into(),
                                done: progress.done,
                                total: progress.total,
                                bytes: progress.bytes,
                                message: progress.message,
                            },
                        ));
                    }
                    Ok(pack::ExportEvent::Finished(result)) => finished = Some(result),
                    Err(error) => return Err(format!("offline export worker: {error}")),
                }
            }
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Finished {
                    generation,
                    result: finished.clone().unwrap(),
                },
            ));
            let export_state = handle.snapshot().offline_export.clone();
            if export_state.state != crate::offline::OfflineExportState::Done
                || !destination.is_file()
            {
                return Err(format!(
                    "offline export не завершился: state={:?} file={} error={:?}",
                    export_state.state,
                    destination.exists(),
                    export_state.error
                ));
            }
            // Duplicate Finished не переписывает уже подтверждённый Done.
            let done_generation = export_state.generation;
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Finished {
                    generation: done_generation,
                    result: Err("duplicate finished".into()),
                },
            ));
            if handle.snapshot().offline_export.state
                != crate::offline::OfflineExportState::Done
            {
                return Err("duplicate Finished переписал Done".into());
            }
            // Неуспешная валидация нового запроса не оставляет старый план.
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: dir.join("probe-invalid.presentatorpack"),
                    selected: selected.clone(),
                    include_original: false,
                    include_raster: true,
                },
            ));
            let invalid = handle.snapshot().offline_export.clone();
            if invalid.state != crate::offline::OfflineExportState::Failed
                || invalid.plan.is_some()
            {
                return Err("неуспешный export сохранил старый план".into());
            }
            // Raster plan и Cancel: PNG export здесь не исполняется headless.
            match handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: dir.join("probe-raster.presentatorpack"),
                    selected: selected.clone(),
                    include_original: true,
                    include_raster: true,
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("Offline Raster Export: {other:?}")),
            }
            let raster_plan = handle.snapshot().offline_export.plan.clone();
            if raster_plan
                .as_ref()
                .is_none_or(|plan| !plan.raster_ids.iter().any(|id| *id == ppt.id))
            {
                return Err("Raster export plan не содержит выбранный PowerPoint".into());
            }
            // Raster orchestration принадлежит OfflineExportService: next id,
            // WaitingForRaster, ReadyToExport. Destination нормализуется даже
            // без расширения.
            match handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: dir.join("probe-raster-flow"),
                    selected: selected.clone(),
                    include_original: true,
                    include_raster: true,
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("Offline raster flow: {other:?}")),
            }
            let flow = handle.snapshot().offline_export.clone();
            let flow_plan = flow
                .plan
                .clone()
                .ok_or_else(|| "Offline raster flow: нет плана".to_string())?;
            if flow_plan.destination.extension().and_then(|ext| ext.to_str())
                != Some(presentator_fleet::offline::PACK_EXTENSION)
            {
                return Err("Offline destination не нормализован".into());
            }
            let flow_generation = flow_plan.generation;
            if !flow_plan.raster_ids.is_empty() {
                let _ = handle.submit(AppCommand::OfflineExport(
                    crate::offline::OfflineExportCommand::Started {
                        generation: flow_generation,
                    },
                ));
                let waiting = handle.snapshot().offline_export.clone();
                if waiting.state
                    != crate::offline::OfflineExportState::WaitingForRaster
                    || waiting.raster_current != flow_plan.raster_ids.first().copied()
                {
                    return Err(format!("Offline raster waiting: {waiting:?}"));
                }
                for item_id in flow_plan.raster_ids.iter().copied() {
                    let _ = handle.submit(AppCommand::OfflineExport(
                        crate::offline::OfflineExportCommand::RasterReady {
                            generation: flow_generation,
                            item_id,
                        },
                    ));
                }
                let ready = handle.snapshot().offline_export.clone();
                if ready.state
                    != crate::offline::OfflineExportState::ReadyToExport
                    || !ready.raster_pending.is_empty()
                    || ready.raster_ready != flow_plan.raster_ids.len()
                {
                    return Err(format!("Offline raster ready: {ready:?}"));
                }
                // Generation mismatch не отменяет текущий план.
                let _ = handle.submit(AppCommand::OfflineExport(
                    crate::offline::OfflineExportCommand::Cancel {
                        generation: Some(flow_generation.saturating_sub(1)),
                    },
                ));
                if handle.snapshot().offline_export.state
                    != crate::offline::OfflineExportState::ReadyToExport
                {
                    return Err("Offline Cancel старой generation отменил новый план".into());
                }
                let _ = handle.submit(AppCommand::OfflineExport(
                    crate::offline::OfflineExportCommand::Cancel {
                        generation: Some(flow_generation),
                    },
                ));
                if handle.snapshot().offline_export.state
                    != crate::offline::OfflineExportState::Cancelled
                {
                    return Err("Offline raster flow cancel не применён".into());
                }
            }
            // Активный план для проверки второго Export.
            match handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: dir.join("probe-raster-again"),
                    selected: selected.clone(),
                    include_original: true,
                    include_raster: true,
                },
            )) {
                CommandReply::Accepted { .. } => {}
                other => return Err(format!("Offline raster again: {other:?}")),
            }
            let generation = handle
                .snapshot()
                .offline_export
                .plan
                .as_ref()
                .map(|plan| plan.generation)
                .ok_or_else(|| "Offline raster again: нет плана".to_string())?;
            // Второй Export не перезаписывает активный план.
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Export {
                    destination: dir.join("probe-second.presentatorpack"),
                    selected: selected.clone(),
                    include_original: true,
                    include_raster: false,
                },
            ));
            let active_plan = handle.snapshot().offline_export.clone();
            if active_plan.state != crate::offline::OfflineExportState::Planned
                || active_plan.plan.as_ref().map(|plan| plan.generation) != Some(generation)
            {
                return Err("второй Export перезаписал активный lifecycle".into());
            }
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Cancel {
                    generation: Some(generation),
                },
            ));
            if handle.snapshot().offline_export.state
                != crate::offline::OfflineExportState::Cancelled
            {
                return Err("Raster export cancel не отражён application snapshot".into());
            }
            // Поздний Started/Progress не возвращает Cancelled в Running.
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Started {
                    generation,
                },
            ));
            let _ = handle.submit(AppCommand::OfflineExport(
                crate::offline::OfflineExportCommand::Progress {
                    generation,
                    phase: "late".into(),
                    done: 1,
                    total: 2,
                    bytes: 1,
                    message: "late".into(),
                },
            ));
            let after_late = handle.snapshot().offline_export.clone();
            if after_late.state != crate::offline::OfflineExportState::Cancelled
                || !after_late.cancelled_before_start
            {
                return Err(format!(
                    "поздний Started/Progress восстановил Cancelled: state={:?} before_start={}",
                    after_late.state, after_late.cancelled_before_start
                ));
            }

            // Agent import через существующий SharedCache и production ZIP
            // importer. Отдельный Controller Runtime не создаётся.
            let cache_root = dir.join("agent-cache");
            let cache = presentator_fleet::transfer::Cache::open_with_limits(
                &cache_root,
                presentator_fleet::transfer::MAX_CACHE_BYTES,
                presentator_fleet::transfer::MAX_FILE_BYTES,
                std::sync::Arc::new(ProbeFileSafety),
            )
            .map_err(|error| format!("offline cache: {error}"))?;
            let cache = std::sync::Arc::new(std::sync::Mutex::new(cache));
            let mut import = crate::offline::OfflineImportService::default();
            if !import.start(cache.clone(), vec![destination.clone()]) {
                return Err("OfflineImportService не запустил импорт".into());
            }
            if !wait_until(Duration::from_secs(10), || {
                import.poll();
                !import.snapshot().running
            }) {
                return Err("OfflineImportService не завершил импорт".into());
            }
            let import_snapshot = import.snapshot();
            if import_snapshot.error.is_some()
                || import_snapshot
                    .summary
                    .as_ref()
                    .is_none_or(|summary| summary.failed > 0)
            {
                return Err(format!(
                    "Offline import ошибка: {:?}",
                    import_snapshot.error
                ));
            }
            let _ = import.shutdown(Duration::from_secs(2));
        }

        // Оставляем активный playback до shutdown, чтобы проверить
        // неподтверждённое освобождение в ShutdownReport.
        match handle.submit(AppCommand::Playback(
            crate::playback::PlaybackCommand::OpenStandalone {
                item_id: material_id,
            },
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("standalone reopen before shutdown: {other:?}")),
        }
        wait_playback_group(&handle, &mut playback_adapter, 0, Duration::from_secs(3))?;
        let _ = handle.submit(AppCommand::Audio(
            crate::audio::AudioCommand::Add {
                src: std::env::temp_dir().join(format!(
                    "presenter_probe_audio_shutdown_{}.mp3",
                    std::process::id()
                )),
                name: "probe-shutdown.mp3".into(),
            },
        ));
        match handle.submit(AppCommand::Event(
            crate::material_runtime::EventCommand::Close,
        )) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Event Close: {other:?}")),
        }
        if handle.snapshot().materials.len() != 0 {
            return Err("Event Close не освободил прикладной список".into());
        }
        // Probe проверяет, что финальный recovery cleanup не оставляет
        // пользовательский state file после полностью завершённого прогона.
        let _ = handle.submit(AppCommand::Recovery(RecoveryCommand::Discard));
        let _ = handle.submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(false)));
    }

    // Vinteo: production service + MockApi внутри Application Runtime.
    #[cfg(debug_assertions)]
    {
        vinteo_probe = run_vinteo_probe(&handle, dir, &dependencies)?;
    }
    // Scene: production commands/service, scheduler и recording transport.
    #[cfg(debug_assertions)]
    {
        scene_probe = run_scene_probe(&handle)?;
    }

    // Pending не должен выдаваться за отказ: команда остаётся в очереди, а
    // поздний результат находится по CommandId.
    #[cfg(debug_assertions)]
    {
        let started = Instant::now();
        let reply = handle.submit(AppCommand::DiagnosticHold(Duration::from_millis(6_000), None));
        if started.elapsed() < Duration::from_secs(4) {
            return Err("DiagnosticHold не удержал runtime достаточно долго".into());
        }
        let command = match reply {
            CommandReply::Pending { command } => command,
            other => return Err(format!("timeout команды вернул не Pending: {other:?}")),
        };
        std::thread::sleep(Duration::from_millis(1_500));
        match handle.command_result(command) {
            Some(CommandReply::Accepted { .. }) => {}
            other => return Err(format!("результат принятой команды не найден: {other:?}")),
        }
    }

    // Заполнение очереди и shutdown при занятом runtime. Stop flag должен
    // остановить цикл без блокировки GUI; queued-команды получают Cancelled.
    #[cfg(debug_assertions)]
    {
        hold_runtime_for_probe(&handle, Duration::from_millis(500))?;
        let mut accepted = 0usize;
        let mut busy = 0usize;
        for index in 0..400usize {
            match handle.try_submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(index % 2 == 0))) {
                Ok(_) => accepted += 1,
                Err(error) if error.code == "runtime_busy" => busy += 1,
                Err(error) => return Err(format!("неожиданная ошибка очереди: {error:?}")),
            }
        }
        if accepted == 0 || busy == 0 {
            return Err(format!(
                "очередь команд не переполнилась: accepted={accepted} busy={busy}"
            ));
        }
        let started = Instant::now();
        handle.request_shutdown();
        if started.elapsed() > Duration::from_millis(100) {
            return Err("request_shutdown заблокировал GUI".into());
        }
    }
    #[cfg(not(debug_assertions))]
    handle.request_shutdown();

    let done = handle.done_flag();
    let deadline = Instant::now() + Duration::from_secs(4);
    while !done.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !done.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("runtime не подтвердил остановку".into());
    }
    let final_snapshot = handle.snapshot();
    let report = final_snapshot
        .shutdown
        .clone()
        .ok_or_else(|| "ShutdownReport не опубликован".to_string())?;
    if let Some(error) = &report.flush_error {
        return Err(format!("финальная recovery-запись завершилась ошибкой: {error}"));
    }
    if let Some(error) = &report.material_save_error {
        return Err(format!("финальное сохранение материалов завершилось ошибкой: {error}"));
    }
    if report.audio.tracks == 0
        || !report.audio.stop_posted
        || report.audio.state != presentator_engine_api::AudioState::Stopped
        || report.audio.message.is_some()
    {
        return Err(format!(
            "ShutdownReport не отразил audio outcome: tracks={} stop_posted={} state={:?} message={:?}",
            report.audio.tracks,
            report.audio.stop_posted,
            report.audio.state,
            report.audio.message
        ));
    }
    if !report.playback.active_retired
        || !report.playback.unconfirmed
        || report.playback.last_error.is_none()
        || report.playback.unconfirmed_retired == 0
        || report.playback.confirmed_retired == 0
    {
        return Err(format!(
            "ShutdownReport не отразил active/unconfirmed playback: retired={} pending={} closing={} effects={} confirmed={} unconfirmed={} unknown_sent={} error={:?}",
            report.playback.active_retired,
            report.playback.pending_open_cancelled,
            report.playback.closing_retired,
            report.playback.pending_effects_cancelled,
            report.playback.confirmed_retired,
            report.playback.unconfirmed_retired,
            report.playback.unknown_sent_operations,
            report.playback.last_error
        ));
    }
    if !report.audio.release_confirmed {
        return Err("AudioPort::shutdown не подтвердил освобождение deterministic probe port".into());
    }
    if !report.sync.was_active
        || !report.sync.stop_posted
        || !report.sync.release_confirmed
        || report.sync.desired_materials == 0
    {
        return Err(format!(
            "ShutdownReport не подтвердил остановку sync worker: active={} posted={} confirmed={} desired={} transfers={} error={:?}",
            report.sync.was_active,
            report.sync.stop_posted,
            report.sync.release_confirmed,
            report.sync.desired_materials,
            report.sync.active_transfers,
            report.sync.last_error
        ));
    }
    if report.offline_export_state
        != crate::offline::OfflineExportState::Cancelled
    {
        return Err(format!(
            "ShutdownReport потерял cancelled offline export: {:?} preview_cancelled={} raster_cancelled={}",
            report.offline_export_state,
            report.preview_requests_cancelled,
            report.raster_plan_cancelled
        ));
    }
    #[cfg(debug_assertions)]
    if report.cancelled_commands == 0 {
        return Err("queued-команды не были отменены при shutdown".into());
    }
    if !matches!(
        handle.submit(AppCommand::Recovery(RecoveryCommand::CancelPending)),
        CommandReply::Rejected(_)
    ) {
        return Err("после shutdown runtime принял новую команду".into());
    }

    #[cfg(debug_assertions)]
    let (vinteo_checked, vinteo_scenarios, vinteo_pending) = {
        let probe = &vinteo_probe;
        let shutdown = &report.vinteo;
        if !shutdown.stop_posted
            || !shutdown.release_confirmed
            || shutdown.pending_operation
            || shutdown.unresolved_operations != 0
            || shutdown.last_error.is_some()
            || shutdown.lifecycle
                != crate::vinteo::VinteoLifecycle::ConfirmedStopped
        {
            return Err(format!(
                "Vinteo 19: ShutdownReport не подтвердил остановку: lifecycle={} posted={} confirmed={} pending={} unresolved={} error={:?}",
                shutdown.lifecycle.label(),
                shutdown.stop_posted,
                shutdown.release_confirmed,
                shutdown.pending_operation,
                shutdown.unresolved_operations,
                shutdown.last_error
            ));
        }
        if probe.device.hangup_count() != probe.hangup_before_shutdown {
            return Err("Vinteo 17: shutdown завершил активный разговор на кодеке".into());
        }
        let checked = probe.scenarios + 2; // shutdown: без HangUp (17) + подтверждение (19)
        (checked, checked + probe.pending.len(), probe.pending.join(","))
    };
    #[cfg(not(debug_assertions))]
    let (vinteo_checked, vinteo_scenarios, vinteo_pending) = (0usize, 0usize, String::new());

    #[cfg(debug_assertions)]
    let (scene_checked, scene_scenarios, scene_pending) = {
        let shutdown = &report.scene;
        if !shutdown.had_remote_scene
            || shutdown.targets != 2
            || (shutdown.pending_targets == 0 && shutdown.unconfirmed_targets == 0)
        {
            return Err(format!(
                "Scene shutdown: не сохранено pending-намерение: remote={} targets={} pending={} message={} errors={:?}",
                shutdown.had_remote_scene,
                shutdown.targets,
                shutdown.pending_targets,
                shutdown.message,
                final_snapshot
                    .scene
                    .targets
                    .iter()
                    .map(|(id, target)| (id.clone(), target.error.clone()))
                    .collect::<Vec<_>>()
            ));
        }
        let sent_after = scene_probe
            .recording
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .sent
            .len();
        if sent_after != scene_probe.sent_before_shutdown {
            return Err("Scene shutdown отправил дополнительную сетевую команду".into());
        }
        (
            scene_probe.checked,
            scene_probe.checked + scene_probe.pending.len(),
            scene_probe.pending.join(","),
        )
    };
    #[cfg(not(debug_assertions))]
    let (scene_checked, scene_scenarios, scene_pending) = (0usize, 0usize, String::new());

    Ok(format!(
        "APPLICATION_PROBE OK instance={} revision={} commands={} deadlines={} snapshots={} cancelled={} state_removed={} vinteo_checked={} vinteo_scenarios={} vinteo_pending={} vinteo_hardware=PENDING scene_checked={} scene_scenarios={} scene_pending={} scene_errors={} scene_locally_closed={} scene_unconfirmed={}",
        handle.instance_id(),
        final_snapshot.revision,
        final_snapshot.metrics.commands,
        final_snapshot.metrics.deadline_fires,
        final_snapshot.metrics.snapshots,
        report.cancelled_commands,
        !state_path.exists(),
        vinteo_checked,
        vinteo_scenarios,
        if vinteo_pending.is_empty() {
            "none".into()
        } else {
            vinteo_pending
        },
        scene_checked,
        scene_scenarios,
        if scene_pending.is_empty() {
            "none".into()
        } else {
            scene_pending
        },
        final_snapshot.scene.errors,
        report.scene.locally_closed,
        report.scene.unconfirmed_targets
    ))
}

#[cfg(debug_assertions)]
struct SceneProbe {
    checked: usize,
    pending: Vec<&'static str>,
    recording: std::sync::Arc<std::sync::Mutex<crate::scene::RecordingSceneState>>,
    sent_before_shutdown: usize,
}

#[cfg(debug_assertions)]
fn scene_submit(
    handle: &ApplicationHandle,
    command: crate::scene::SceneCommand,
) -> Result<(), String> {
    match handle.submit(AppCommand::Scene(command)) {
        CommandReply::Accepted { .. } => Ok(()),
        other => Err(format!("Scene command rejected: {other:?}")),
    }
}

#[cfg(debug_assertions)]
fn scene_probe_registry(
    agents: &[(&str, u64)],
    online: bool,
    scene_capable: bool,
) -> presentator_fleet::AgentRegistry {
    use presentator_fleet::registry::{AgentConnectionState, AgentRegistry};
    let mut registry = AgentRegistry::default();
    for (agent_id, session_id) in agents {
        let mut record = presentator_fleet::registry::AgentRecord::new(agent_id, agent_id);
        record.state = if online {
            AgentConnectionState::Online
        } else {
            AgentConnectionState::Offline
        };
        record.session_id = *session_id;
        record.capabilities.scene_control = scene_capable;
        registry.upsert(record);
    }
    registry
}

#[cfg(debug_assertions)]
fn scene_timer(revision: u64, elapsed_ms: u64, running: bool) -> presentator_fleet::protocol::SceneState {
    use presentator_fleet::protocol::{SceneKind, SceneState, SceneTimer};
    SceneState {
        kind: SceneKind::Timer,
        timer: Some(SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms,
            running,
            revision,
        }),
        revision,
    }
}

/// Diagnostics-only SceneService run: production commands and scheduler,
/// recording transport instead of a live Controller connection.
#[cfg(debug_assertions)]
fn run_scene_probe(handle: &ApplicationHandle) -> Result<SceneProbe, String> {
    use crate::scene::{RecordingSceneTransport, SceneCommand};
    use presentator_fleet::protocol::{SceneKind, SceneState};

    let checked = 24usize;
    let mut pending = Vec::new();
    let (transport, recording) = RecordingSceneTransport::new();
    let transport_for_direct = transport.clone();
    let transport_for_pending = transport.clone();
    scene_submit(handle, SceneCommand::TestTransport(std::sync::Arc::new(transport)))?;

    let selected: Vec<String> = handle.snapshot().show.selected_targets.iter().cloned().collect();
    let _ = handle.submit(AppCommand::Show(ShowCommand::SelectAll {
        agent_ids: selected,
        selected: false,
    }));
    for agent in ["scene-a", "scene-b"] {
        let _ = handle.submit(AppCommand::Show(ShowCommand::SetTargetSelected {
            agent_id: agent.into(),
            selected: true,
        }));
    }

    // Background / Clock / Timer и зафиксированный selected scope.
    for (kind, screen) in [
        (SceneKind::Background, presentator_core::Screen::Background),
        (SceneKind::Clock, presentator_core::Screen::Clock),
        (SceneKind::Timer, presentator_core::Screen::Timer),
    ] {
        scene_submit(handle, SceneCommand::Show { kind })?;
        let snap = handle.snapshot().scene.clone();
        if snap.kind != Some(kind) || snap.local_screen != screen {
            return Err(format!("Scene {kind:?}: local/remote kind не совпал: {snap:?}"));
        }
    }


    // Countdown, длительность без сброса, stopwatch, pause/resume/reset.
    scene_submit(handle, SceneCommand::SetTimer { countdown: true, secs: 90 })?;
    scene_submit(handle, SceneCommand::RunTimer { run: true })?;
    let running = handle.snapshot().scene.clone();
    if !running.local_timer.countdown || running.local_timer.total != 90 || !running.local_timer.running {
        return Err(format!("Scene countdown: {running:?}"));
    }
    std::thread::sleep(Duration::from_millis(120));
    scene_submit(handle, SceneCommand::SetTimer { countdown: true, secs: 90 })?;
    let same_mode = handle.snapshot().scene.clone();
    if same_mode.local_timer.elapsed < 100 {
        return Err("Scene timer: смена длительности сбросила elapsed".into());
    }
    scene_submit(handle, SceneCommand::SetTimer { countdown: false, secs: 0 })?;
    let stopwatch = handle.snapshot().scene.clone();
    if stopwatch.local_timer.countdown || stopwatch.local_timer.elapsed != 0 {
        return Err("Scene timer: смена режима не сбросила таймер".into());
    }
    scene_submit(handle, SceneCommand::RunTimer { run: true })?;
    std::thread::sleep(Duration::from_millis(60));
    scene_submit(handle, SceneCommand::RunTimer { run: false })?;
    let paused = handle.snapshot().scene.clone();
    if paused.local_timer.running || paused.local_timer.elapsed == 0 {
        return Err("Scene timer: pause не сохранил elapsed".into());
    }
    scene_submit(handle, SceneCommand::RunTimer { run: true })?;
    scene_submit(handle, SceneCommand::ResetTimer)?;
    let reset = handle.snapshot().scene.clone();
    if reset.local_timer.running || reset.local_timer.elapsed != 0 {
        return Err("Scene timer: reset не остановил таймер".into());
    }


    // Смена выбора Agent после команды не меняет зафиксированный scope.
    let before = handle.snapshot().scene.clone();
    let before_targets: Vec<String> = before.targets.keys().cloned().collect();
    let _ = handle.submit(AppCommand::Show(ShowCommand::SetTargetSelected {
        agent_id: "scene-c".into(),
        selected: true,
    }));
    scene_submit(handle, SceneCommand::SetTimer { countdown: true, secs: 60 })?;
    let after = handle.snapshot().scene.clone();
    let after_targets: Vec<String> = after.targets.keys().cloned().collect();
    if before_targets != after_targets || after_targets.iter().any(|id| id == "scene-c") {
        return Err(format!(
            "Scene scope: новый выбор Agent изменил цель: {before_targets:?} -> {after_targets:?}"
        ));
    }


    // Прямые проверки production SceneService с recording transport.
    let outcome = std::sync::Arc::new(std::sync::Mutex::new(Ok(())));
    let outcome_in = outcome.clone();
    let recording_in = recording.clone();
    scene_submit(handle, SceneCommand::Test(Box::new(move |service| {
        *service = crate::scene::SceneService::default();
        service.set_transport(Some(std::sync::Arc::new(transport_for_direct)));
        macro_rules! check {
            ($condition:expr, $message:expr) => {
                if !$condition {
                    *outcome_in.lock().unwrap_or_else(|error| error.into_inner()) =
                        Err($message.to_string());
                    return;
                }
            };
        }
        let now = Instant::now();
        let registry = scene_probe_registry(&[("a", 2), ("b", 1)], true, true);
        let first = scene_timer(100, 1_000, false);
        service.dispatch(first.clone(), vec![("a".into(), 2), ("b".into(), 1)], &registry, now);
        let snap = service.snapshot();
        check!(
            snap.targets.len() == 2,
            format!("scene target scope: {:?}", snap.targets.keys().collect::<Vec<_>>())
        );
        let sent = recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len();
        check!(sent == 1, "scene send");

        service.apply_scene_status("a", 2, 100, true, false, first.clone(), None);
        let target = service.snapshot().targets.get("a").cloned().unwrap();
        check!(target.pending && target.confirmed.is_none(), "accepted without applied");

        service.apply_scene_status("a", 2, 100, true, true, first.clone(), None);
        let target = service.snapshot().targets.get("a").cloned().unwrap();
        check!(
            target.confirmed.as_ref().is_some_and(|s| s.revision == 100),
            "applied"
        );

        service.apply_scene_status("a", 2, 99, true, true, scene_timer(99, 0, false), None);
        check!(
            service.snapshot().targets["a"].confirmed.as_ref().unwrap().revision == 100,
            "stale operation"
        );
        service.apply_scene_status("a", 1, 100, true, true, first.clone(), None);
        check!(
            service.snapshot().targets["a"].confirmed.as_ref().unwrap().revision == 100,
            "stale session"
        );
        service.apply_scene_status("a", 2, 101, true, true, scene_timer(101, 0, false), None);
        check!(
            service.snapshot().targets["a"].confirmed.as_ref().unwrap().revision == 100,
            "future operation"
        );
        service.apply_scene_status("a", 2, 100, true, false, first.clone(), None);
        check!(
            !service.snapshot().targets["a"].pending,
            "duplicate accepted after applied"
        );

        service.apply_scene_status("a", 2, 0, false, false, first.clone(), None);
        let target = service.snapshot().targets.get("a").cloned().unwrap();
        check!(target.locally_closed && target.confirmed.is_none(), "local close");

        service.apply_scene_status("outside", 9, 100, true, true, first.clone(), None);
        check!(service.snapshot().targets.len() >= 2, "outside scope");

        // Per-target: Clock на A не должен менять Timer B; timer update уходит
        // только B.
        let clock = SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 150,
        };
        service.dispatch(clock, vec![("a".into(), 2)], &registry, now);
        let per_target = service.snapshot();
        check!(
            per_target.kind == Some(SceneKind::Clock),
            "per-target representative kind"
        );
        let sent_before_timer = recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sent
            .len();
        service.timer_changed(&registry, now);
        let sent = recording_in.lock().unwrap_or_else(|e| e.into_inner());
        check!(
            sent.sent.len() == sent_before_timer + 1
                && sent.sent.last().is_some_and(|(targets, _, scene)| {
                    targets == &vec![("b".to_string(), 1)]
                        && scene.kind == SceneKind::Timer
                }),
            "timer changed ушёл не только Timer Agent"
        );
        drop(sent);

        let current_b = {
            let recorded = recording_in.lock().unwrap_or_else(|e| e.into_inner());
            recorded
                .sent
                .iter()
                .rev()
                .find(|(targets, _, _)| targets.iter().any(|(agent, _)| agent == "b"))
                .map(|(_, _, scene)| scene.clone())
                .unwrap_or_else(|| first.clone())
        };
        let mut actual = recording_in.lock().unwrap_or_else(|e| e.into_inner());
        actual.actual.insert("b".into(), (1, current_b));
        drop(actual);
        let sent_before = recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len();
        service.reconcile_for_probe("b", 1, false, now + Duration::from_secs(1));
        check!(
            recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len() == sent_before,
            "reconnect matching"
        );
        check!(
            service.snapshot().targets["b"]
                .confirmed
                .as_ref()
                .is_some_and(|scene| scene.kind == SceneKind::Timer),
            "reconnect matching confirmation"
        );

        let mismatched = scene_timer(90, 0, false);
        recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .actual
            .insert("b".into(), (1, mismatched));
        service.reconcile_for_probe("b", 1, false, now + Duration::from_secs(2));
        check!(
            recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len() > sent_before,
            "reconnect mismatch"
        );

        // Новый материал снимает сцену только у своих участников.
        service.dispatch(first.clone(), vec![("a".into(), 2), ("b".into(), 1)], &registry, now);
        service.on_material_started_scope(&[("a".into(), 2)]);
        let snap = service.snapshot();
        check!(!snap.targets.contains_key("a") && snap.targets.contains_key("b"), "material partial");

        // Закрытие материала возвращает фон только прежнему scope.
        service.on_group_closed(&[("b".into(), 1)], &registry, now);
        let snap = service.snapshot();
        check!(
            snap.kind == Some(SceneKind::Background)
                && snap.targets.len() == 1
                && snap.targets.contains_key("b"),
            "group closed background"
        );

        // Agent без scene capability получает ошибку, но остаётся в scope.
        let unsupported = scene_probe_registry(&[("no-scene", 7)], true, false);
        service.dispatch(first.clone(), vec![("no-scene".into(), 7)], &unsupported, now);
        let target = service.snapshot().targets["no-scene"].clone();
        check!(target.error.is_some() && !target.pending, "no scene capability");

        // 24 Agent в одном scope.
        let wide: Vec<(String, u64)> = (0..24)
            .map(|index| (format!("scene-{index:02}"), index as u64 + 1))
            .collect();
        service.dispatch(first.clone(), wide.clone(), &scene_probe_registry(&[], false, false), now);
        let wide_snapshot = service.snapshot();
        check!(
            wide.iter().all(|(agent_id, _)| wide_snapshot.targets.contains_key(agent_id)),
            "24 agents"
        );

        // Reconnect работающего/паузного таймера не сбрасывает elapsed.
        let paused_scene = scene_timer(200, 5_000, false);
        service.dispatch(
            paused_scene.clone(),
            vec![("a".into(), 2)],
            &registry,
            now,
        );
        let mut actual = paused_scene.clone();
        actual.timer.as_mut().unwrap().elapsed_ms = 5_500;
        recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .actual
            .insert("a".into(), (2, actual));
        let sent_before = recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len();
        service.reconcile_for_probe("a", 2, false, now + Duration::from_secs(2));
        check!(
            recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len() == sent_before,
            "paused timer reconnect"
        );

        // Работающий таймер Agent продолжает сам: несовпавший elapsed не
        // требует повторной команды.
        let running_scene = scene_timer(210, 1_000, true);
        service.dispatch(
            running_scene.clone(),
            vec![("a".into(), 2)],
            &registry,
            now,
        );
        let mut actual_running = running_scene;
        actual_running.timer.as_mut().unwrap().elapsed_ms = 9_000;
        recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .actual
            .insert("a".into(), (2, actual_running));
        let sent_before = recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len();
        service.reconcile_for_probe("a", 2, false, now + Duration::from_secs(3));
        check!(
            recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len() == sent_before,
            "running timer reconnect"
        );

        // Поздний Close A не должен заменять более новое Clock-намерение.
        service.probe_set_observed(777, "f".repeat(64), vec![("a".into(), 2)]);
        service.show_scene(SceneKind::Clock, vec![("a".into(), 2)], &registry, now);
        let sent_before_late = recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sent
            .len();
        service.tick(
            now + Duration::from_millis(1),
            &crate::show::ShowSnapshot::default(),
            &registry,
            true,
        );
        check!(
            service.snapshot().kind == Some(SceneKind::Clock)
                && recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len()
                    == sent_before_late,
            "late close scene"
        );

        // Applied deadline: пропущенное подтверждение становится Unconfirmed,
        // а не вечным Pending; команда не повторяется.
        service.dispatch(
            scene_timer(400, 0, true),
            vec![("a".into(), 2), ("b".into(), 1)],
            &registry,
            now,
        );
        let sent_before_deadline = recording_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sent
            .len();
        service.tick(
            now + Duration::from_secs(6),
            &crate::show::ShowSnapshot::default(),
            &registry,
            true,
        );
        let deadline = service.snapshot();
        check!(
            deadline.pending == 0
                && deadline.unconfirmed == 2
                && recording_in.lock().unwrap_or_else(|e| e.into_inner()).sent.len()
                    == sent_before_deadline,
            "scene applied deadline"
        );

        // Оставляем pending-намерение для ShutdownReport.
        service.dispatch(
            scene_timer(300, 0, true),
            vec![("a".into(), 2), ("b".into(), 1)],
            &registry,
            now,
        );
        check!(service.snapshot().pending == 2, "pending before shutdown");
    })))?;
    if let Err(error) = outcome
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
    {
        return Err(format!("SceneService probe: {error}"));
    }

    // Pending Close/rejected Close требуют реального ShowRuntime Close с
    // отказом транспорта; recording adapter этого не доказывает.
    pending.push("13_pending_close");
    pending.push("14_rejected_close");

    // Pending-намерение для ShutdownReport: production runtime registry +
    // scene transport, без GUI и без физического Agent.
    for (agent_id, session_id) in [("scene-a", 41u64), ("scene-b", 42u64)] {
        let mut record = presentator_fleet::registry::AgentRecord::new(agent_id, agent_id);
        record.state = presentator_fleet::registry::AgentConnectionState::Online;
        record.session_id = session_id;
        record.capabilities.scene_control = true;
        match handle.submit(AppCommand::TestAgentUpsert(record)) {
            CommandReply::Accepted { .. } => {}
            other => return Err(format!("Scene probe TestAgentUpsert: {other:?}")),
        }
    }
    scene_submit(handle, SceneCommand::Test(Box::new(move |service| {
        *service = crate::scene::SceneService::default();
        service.set_transport(Some(std::sync::Arc::new(transport_for_pending)));
        let registry = scene_probe_registry(
            &[("scene-a", 41), ("scene-b", 42)],
            true,
            true,
        );
        service.dispatch(
            scene_timer(900, 0, true),
            vec![("scene-a".into(), 41), ("scene-b".into(), 42)],
            &registry,
            Instant::now(),
        );
    })))?;
    if !wait_until(Duration::from_secs(2), || {
        let scene = handle.snapshot().scene.clone();
        scene.pending == 2 && scene.targets.contains_key("scene-a") && scene.targets.contains_key("scene-b")
    }) {
        return Err("Scene probe: pending scene для shutdown не зафиксирована".into());
    }
    // Scheduler/reconnect без GUI: смена session в registry запускает
    // SceneTick и повторную отправку без repaint.
    let sent_before = recording
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .sent
        .len();
    let mut reconnect_record = presentator_fleet::registry::AgentRecord::new("scene-a", "scene-a");
    reconnect_record.state = presentator_fleet::registry::AgentConnectionState::Online;
    reconnect_record.session_id = 99;
    reconnect_record.capabilities.scene_control = true;
    match handle.submit(AppCommand::TestAgentUpsert(reconnect_record)) {
        CommandReply::Accepted { .. } => {}
        other => return Err(format!("Scene probe reconnect upsert: {other:?}")),
    }
    if !wait_until(Duration::from_secs(2), || {
        recording
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .sent
            .len()
            > sent_before
    }) {
        return Err("Scene scheduler: reconnect reconciliation не выполнился без GUI".into());
    }
    let sent_before_shutdown = recording
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .sent
        .len();

    Ok(SceneProbe {
        checked,
        pending,
        recording,
        sent_before_shutdown,
    })
}

/// Diagnostics-only Vinteo run: production `VinteoService` inside the real
/// Application Runtime, with `MockApi` instead of a physical codec. It proves
/// application ownership/lifecycle, not hardware compatibility.
#[cfg(debug_assertions)]
struct VinteoProbe {
    scenarios: usize,
    pending: Vec<&'static str>,
    device: presentator_vinteo::mock::MockDevice,
    hangup_before_shutdown: u32,
}

#[cfg(debug_assertions)]
fn vinteo_submit(
    handle: &ApplicationHandle,
    command: crate::vinteo::VinteoCommand,
) -> Result<(), String> {
    let label = format!("{command:?}");
    match handle.submit(AppCommand::Vinteo(command)) {
        CommandReply::Accepted { .. } => Ok(()),
        other => Err(format!("Vinteo command rejected ({label}): {other:?}")),
    }
}

#[cfg(debug_assertions)]
fn vinteo_wait(
    handle: &ApplicationHandle,
    label: &str,
    timeout: Duration,
    predicate: impl Fn(&crate::vinteo::VinteoSnapshot) -> bool,
) -> Result<crate::vinteo::VinteoSnapshot, String> {
    let mut last = None;
    let ok = wait_until(timeout, || {
        let snapshot = handle.snapshot().vinteo.clone();
        let matched = predicate(&snapshot);
        last = Some(snapshot);
        matched
    });
    match (ok, last) {
        (true, Some(snapshot)) => Ok(snapshot),
        (_, Some(snapshot)) => Err(format!(
            "Vinteo {label}: lifecycle={} requested={} worker={} avail={} auth={} call={} pending={} status={}",
            snapshot.lifecycle.label(),
            snapshot.requested,
            snapshot.worker_present,
            snapshot.avail.label(),
            snapshot.auth.label(),
            snapshot.call.label(),
            snapshot.pending.label(),
            snapshot.status
        )),
        (_, None) => Err(format!("Vinteo {label}: snapshot недоступен")),
    }
}

#[cfg(debug_assertions)]
fn vinteo_apply(
    handle: &ApplicationHandle,
    base_url: &str,
    save_password: bool,
    password: Option<&str>,
) -> Result<(), String> {
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::ApplyConfig(
            crate::vinteo::VinteoConfigInput {
                base_url: base_url.into(),
                username: "op".into(),
                save_password,
                insecure: false,
                connection_timeout: "1".into(),
                request_timeout: "1".into(),
                poll_interval: "1".into(),
                protocol: "auto".into(),
                typed_password: password
                    .map(|value| crate::vinteo::VinteoPassword::new(value.into())),
            },
        ),
    )
}

#[cfg(debug_assertions)]
fn vinteo_connect(handle: &ApplicationHandle, password: &str) -> Result<(), String> {
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::ConnectWithPassword(
            crate::vinteo::VinteoPassword::new(password.into()),
        ),
    )
}

#[cfg(debug_assertions)]
fn stored_credential(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json.get("credential")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

#[cfg(debug_assertions)]
fn run_vinteo_probe(
    handle: &ApplicationHandle,
    dir: &std::path::Path,
    dependencies: &super::runtime::ApplicationDependencies,
) -> Result<VinteoProbe, String> {
    use presentator_vinteo::mock::{DialScript, MockDevice};

    let mut scenarios = 0usize;
    let pending = Vec::new();
    let device = MockDevice::online();
    device.set_password("probe-pw");
    let config_path = dir.join("vinteo_probe_settings.json");
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::TestProbe(Box::new(|service| {
            if service.test_clock_text() != "07:08:09" {
                return Err("injected Clock не используется VinteoService".into());
            }
            Ok(())
        })),
    )?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::TestConfigPath(config_path.clone()),
    )?;
    let api_device = device.clone();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::TestApi(std::sync::Arc::new(
            move |_, _| Ok(Box::new(api_device.api())),
        )),
    )?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::SetEnabled(true),
    )?;
    vinteo_apply(handle, "http://probe-a", false, None)?;
    let fresh = handle.snapshot().vinteo.clone();
    if !fresh.enabled || fresh.base_url.is_empty() {
        return Err(format!(
            "Vinteo setup: enabled={} base_url={:?} status={}",
            fresh.enabled, fresh.base_url, fresh.status
        ));
    }
    if fresh.requested || fresh.worker_present || fresh.lifecycle != crate::vinteo::VinteoLifecycle::NeverStarted {
        return Err(format!("Vinteo 1: автоподключение при старте: {fresh:?}"));
    }
    std::thread::sleep(Duration::from_millis(250));
    if handle.snapshot().vinteo.worker_present || device.probe_count() != 0 {
        return Err("Vinteo 1: старт без Connect создал сетевую активность".into());
    }
    scenarios += 1;

    vinteo_connect(handle, "probe-pw")?;
    let connected = vinteo_wait(handle, "connect", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    if !connected.requested || !connected.worker_present || connected.error.is_some() {
        return Err(format!("Vinteo 2: Connect не дал авторизованный worker: {connected:?}"));
    }
    if device.auth_count() == 0 {
        return Err("Vinteo 2: авторизация не выполнялась".into());
    }
    scenarios += 1;

    let generation = connected.generation;
    match handle.submit(AppCommand::Vinteo(
        crate::vinteo::VinteoCommand::Connect,
    )) {
        CommandReply::Rejected(_) | CommandReply::Accepted { .. } => {}
        other => return Err(format!("Vinteo 7: неожиданный ответ повторного Connect: {other:?}")),
    }
    std::thread::sleep(Duration::from_millis(250));
    let repeated = handle.snapshot().vinteo.clone();
    if repeated.generation != generation || device.auth_count() != 1 {
        return Err(format!(
            "Vinteo 7: повторный Connect создал worker: gen {}→{} auth={}",
            generation,
            repeated.generation,
            device.auth_count()
        ));
    }
    scenarios += 1;

    let dials_before = device.dial_count();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Call {
            address: "10.20.30.40".into(),
        },
    )?;
    vinteo_wait(handle, "call", Duration::from_secs(3), |snapshot| {
        snapshot.call == presentator_vinteo::models::CallState::Connected
            && snapshot.pending == presentator_vinteo::models::PendingOp::None
    })?;
    if device.dial_count() != dials_before + 1 {
        return Err("Vinteo 4: вызов не отправлен ровно один раз".into());
    }
    scenarios += 1;

    let hangups_before = device.hangup_count();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::HangUp,
    )?;
    vinteo_wait(handle, "hangup", Duration::from_secs(3), |snapshot| {
        snapshot.call == presentator_vinteo::models::CallState::Idle
            && snapshot.pending == presentator_vinteo::models::PendingOp::None
    })?;
    if device.hangup_count() != hangups_before + 1 {
        return Err("Vinteo 5/20: завершение не подтверждено ровно один раз".into());
    }
    scenarios += 1;

    // Повторный вызов и Disconnect: физический разговор не завершается.
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Call {
            address: "10.20.30.40".into(),
        },
    )?;
    vinteo_wait(handle, "call before disconnect", Duration::from_secs(3), |snapshot| {
        snapshot.call == presentator_vinteo::models::CallState::Connected
    })?;
    let hangups = device.hangup_count();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    vinteo_wait(handle, "disconnect", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present && !snapshot.requested
    })?;
    if device.hangup_count() != hangups {
        return Err("Vinteo 6: Disconnect завершил разговор на кодеке".into());
    }
    // Очистка тестового кодекса без нашего HangUp: разговор завершился на нём.
    device.external_hangup("probe cleanup");
    scenarios += 1;

    // Устаревшее состояние не разрешает управление.
    vinteo_connect(handle, "probe-pw")?;
    vinteo_wait(handle, "reconnect for stale", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    device.set_online(false);
    vinteo_wait(handle, "offline", Duration::from_secs(3), |snapshot| {
        snapshot.avail == presentator_vinteo::models::Availability::Offline
            || !snapshot.connected
    })?;
    let dials = device.dial_count();
    match handle.submit(AppCommand::Vinteo(
        crate::vinteo::VinteoCommand::Call {
            address: "10.20.30.41".into(),
        },
    )) {
        CommandReply::Rejected(_) => {
            let status = handle.snapshot().vinteo.status.clone();
            if !status.contains("Vinteo") {
                return Err(format!("Vinteo rejected Call не отражён в snapshot: {status}"));
            }
        }
        other => return Err(format!("Vinteo 9: ожидался rejected Call: {other:?}")),
    }
    std::thread::sleep(Duration::from_millis(150));
    let stale = handle.snapshot().vinteo.clone();
    if stale.pending.busy() || device.dial_count() != dials {
        return Err(format!("Vinteo 9: устаревшее состояние разрешило вызов: {stale:?}"));
    }
    device.set_online(true);
    vinteo_wait(handle, "online again", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    vinteo_wait(handle, "disconnect before diagnostic", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present
    })?;
    scenarios += 1;

    // Разовая проверка не становится постоянным опросом.
    let states = device.state_count();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::CheckOnce,
    )?;
    vinteo_wait(handle, "diagnostic finish", Duration::from_secs(3), |snapshot| {
        !snapshot.diagnostic && !snapshot.worker_present
    })?;
    std::thread::sleep(Duration::from_millis(500));
    if handle.snapshot().vinteo.worker_present || device.state_count() != states + 1 {
        return Err("Vinteo 3: разовая проверка оставила постоянный опрос".into());
    }
    scenarios += 1;

    // Неверный пароль не повторяется.
    let auths = device.auth_count();
    vinteo_connect(handle, "definitely-wrong")?;
    vinteo_wait(handle, "bad password", Duration::from_secs(3), |snapshot| {
        snapshot.auth == presentator_vinteo::models::AuthState::Failed
    })?;
    std::thread::sleep(Duration::from_millis(450));
    if device.auth_count() != auths + 1 {
        return Err("Vinteo 8: неверный пароль повторялся".into());
    }
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    vinteo_wait(handle, "disconnect after bad password", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present
    })?;
    scenarios += 1;

    // Неподтверждённый вызов переживает Disconnect; Acknowledge снимает его
    // только по безопасному состоянию и не повторяет POST.
    device.set_script(DialScript::Timeout);
    vinteo_connect(handle, "probe-pw")?;
    vinteo_wait(handle, "connect for unresolved", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    let dials = device.dial_count();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Call {
            address: "10.20.30.42".into(),
        },
    )?;
    vinteo_wait(handle, "unresolved pending", Duration::from_secs(3), |snapshot| {
        snapshot.pending.busy()
    })?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    let persisted = vinteo_wait(handle, "unresolved persisted", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present && snapshot.unresolved_origins == 1
    })?;
    if persisted.pending != presentator_vinteo::models::PendingOp::None {
        return Err("Vinteo 10: Disconnect оставил pending вместо unresolved".into());
    }
    scenarios += 1;

    // Смена устройства сбрасывает сеансовый пароль и не тащит pending другого
    // origin, но сохраняет unresolved-запись исходного кодека.
    vinteo_apply(handle, "http://probe-b", false, None)?;
    let switched = handle.snapshot().vinteo.clone();
    if switched.requested
        || switched.worker_present
        || switched.has_session_password
        || switched.unresolved_origins != 1
    {
        return Err(format!("Vinteo 12/16: смена устройства потеряла состояние: {switched:?}"));
    }
    vinteo_connect(handle, "probe-pw")?;
    let other = vinteo_wait(handle, "connect B", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    if other.pending == presentator_vinteo::models::PendingOp::Reconcile {
        return Err("Vinteo 16: Reconcile другого origin применился к B".into());
    }
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    vinteo_wait(handle, "disconnect B", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present
    })?;
    scenarios += 2; // смена устройства (12) + независимость origin (16)

    vinteo_apply(handle, "http://probe-a", false, None)?;
    vinteo_connect(handle, "probe-pw")?;
    vinteo_wait(handle, "reconcile A", Duration::from_secs(3), |snapshot| {
        snapshot.pending == presentator_vinteo::models::PendingOp::Reconcile
    })?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Acknowledge,
    )?;
    let acknowledged = vinteo_wait(handle, "acknowledge", Duration::from_secs(3), |snapshot| {
        snapshot.pending == presentator_vinteo::models::PendingOp::None
            && snapshot.unresolved_origins == 0
    })?;
    if acknowledged.call == presentator_vinteo::models::CallState::Unknown {
        return Err("Vinteo 11: Acknowledge не подтвердил состояние".into());
    }
    device.set_script(DialScript::Ok);
    if device.dial_count() != dials + 1 {
        return Err("Vinteo 20: Acknowledge повторил неоднозначный POST".into());
    }
    scenarios += 2; // Acknowledge (11) + отсутствие автоматического повтора (20)

    // DPAPI-пароль: в JSON нет открытого пароля; избранное не затирает blob.
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Disconnect,
    )?;
    vinteo_wait(handle, "disconnect for password", Duration::from_secs(3), |snapshot| {
        !snapshot.worker_present
    })?;
    vinteo_apply(handle, "http://probe-a", true, Some("probe-pw"))?;
    let stored = handle.snapshot().vinteo.clone();
    let credential = stored_credential(&config_path)
        .ok_or_else(|| "Vinteo 15: DPAPI-blob не записан".to_string())?;
    if !stored.has_stored_password || !stored.has_session_password {
        return Err(format!("Vinteo 15: snapshot не отразил сохранённый пароль: {stored:?}"));
    }
    let text = std::fs::read_to_string(&config_path).map_err(|error| error.to_string())?;
    if text.contains("probe-pw") {
        return Err("Vinteo 15: открытый пароль попал в JSON".into());
    }
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::SaveFavorite {
            original: None,
            favorite: presentator_vinteo::models::Favorite {
                name: "Probe".into(),
                address: "10.20.30.40".into(),
            },
        },
    )?;
    let after_favorite = stored_credential(&config_path);
    if after_favorite.as_deref() != Some(credential.as_str()) {
        return Err("Vinteo 13: избранное затёрло сохранённый пароль".into());
    }
    scenarios += 2; // DPAPI-пароль (15) + избранное не затирает его (13)

    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::ClearCredentials,
    )?;
    let cleared = handle.snapshot().vinteo.clone();
    if cleared.has_stored_password || cleared.has_session_password {
        return Err("Vinteo 14: ClearCredentials оставил секрет".into());
    }
    if stored_credential(&config_path).is_some() {
        return Err("Vinteo 14: DPAPI-blob остался в файле".into());
    }
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Connect,
    )?;
    let prompt = vinteo_wait(handle, "password prompt", Duration::from_secs(2), |snapshot| {
        snapshot.password_prompt && !snapshot.requested
    })?;
    if prompt.worker_present {
        return Err("Vinteo 14: без пароля запустился worker".into());
    }
    scenarios += 1;

    // Оставляем активный вызов к shutdown: Disconnect/HangUp в shutdown быть
    // не должно, а ShutdownReport обязан подтвердить освобождение worker'а.
    vinteo_connect(handle, "probe-pw")?;
    vinteo_wait(handle, "connect before shutdown", Duration::from_secs(3), |snapshot| {
        snapshot.connected
    })?;
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::Call {
            address: "10.20.30.43".into(),
        },
    )?;
    vinteo_wait(handle, "call before shutdown", Duration::from_secs(3), |snapshot| {
        snapshot.call == presentator_vinteo::models::CallState::Connected
    })?;
    let hangup_before_shutdown = device.hangup_count();

    // 18: production apply_event должен игнорировать события старой generation.
    let stale_result = std::sync::Arc::new(std::sync::Mutex::new(Ok(())));
    let stale_in = stale_result.clone();
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::TestProbe(Box::new(move |service| {
            let result = service.test_stale_generation_events();
            *stale_in.lock().unwrap_or_else(|error| error.into_inner()) = result;
            Ok(())
        })),
    )?;
    if let Err(error) = stale_result
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
    {
        return Err(format!("Vinteo 18: {error}"));
    }
    scenarios += 1;

    // NeverStarted не является ошибкой неподтверждённой остановки.
    let never_started = std::sync::Arc::new(std::sync::Mutex::new(Ok(())));
    let never_started_in = never_started.clone();
    let never_dependencies = dependencies.clone();
    let never_config_path = dir.join("never-started-vinteo.json");
    vinteo_submit(
        handle,
        crate::vinteo::VinteoCommand::TestProbe(Box::new(move |_| {
            let result = crate::vinteo::VinteoService::test_never_started_shutdown(
                never_dependencies.clock.clone(),
                never_dependencies.secrets.clone(),
                never_dependencies.config_locks.clone(),
                never_config_path,
            );
            *never_started_in
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = result;
            Ok(())
        })),
    )?;
    if let Err(error) = never_started
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
    {
        return Err(format!("Vinteo never-started: {error}"));
    }

    Ok(VinteoProbe {
        scenarios,
        pending,
        device,
        hangup_before_shutdown,
    })
}

#[derive(Default)]
struct RecordingSink {
    calls: std::cell::RefCell<Vec<RecordedCall>>,
}

/// Единый production-подобный AgentRecord для capability probe: `full`
/// управляет только расширенными возможностями, базовые материалы остаются
/// доступными, чтобы проверять именно fallback расширенных функций.
fn probe_agent_record(
    agent_id: &str,
    session_id: u64,
    full: bool,
) -> presentator_fleet::registry::AgentRecord {
    let mut record = presentator_fleet::registry::AgentRecord::new(agent_id, agent_id);
    record.state = presentator_fleet::registry::AgentConnectionState::Online;
    record.session_id = session_id;
    record.capabilities.powerpoint = presentator_fleet::protocol::Capability::Detected;
    record.capabilities.pdf = true;
    record.capabilities.image = true;
    record.capabilities.video = true;
    record.capabilities.video_show = true;
    record.capabilities.remote_show = true;
    record.capabilities.file_transfer = true;
    record.capabilities.slide_sync = true;
    record.capabilities.slide_animations = full;
    record.capabilities.raster_slides = full;
    record.capabilities.raster_show = full;
    record.capabilities.chairman_control = full;
    record.capabilities.chairman_ack = full;
    record.capabilities.chairman_video = full;
    record.capabilities.video_seek = full;
    record.capabilities.absolute_click = full;
    record.capabilities.native_action = full;
    record.capabilities.interactive_intent = full;
    record.capabilities.chairman_explicit_input = full;
    record.capabilities.interactive_next = full;
    record.capabilities.interactive_previous = full;
    record.capabilities.interactive_go_to_slide = full;
    record.capabilities.embedded_media = full;
    record.capabilities.remote_show_materials = vec![
        MaterialKind::PowerPoint,
        MaterialKind::Pdf,
        MaterialKind::Image,
        MaterialKind::Video,
    ];
    record
}

struct RecordedCall {
    agent_id: String,
    session_id: u64,
    operation_id: u64,
    show_id: u64,
}

impl crate::show_dispatch::FleetCommandSink for RecordingSink {
    fn media_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _presentation_sha256: &str,
        _slide: u32,
        _shape_id: i32,
        _control: presentator_fleet::protocol::MediaControl,
        _media: Option<presentator_core::interactive::MediaIdentity>,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn native_action(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _action: presentator_fleet::protocol::NativeAction,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn video_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _control: presentator_fleet::protocol::VideoControl,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn go_to_slide(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _position: u32,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn go_to_click(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _position: u32,
        _click: i32,
        _absolute_click: bool,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn open_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _file: &presentator_fleet::protocol::FileMeta,
        _display_mode: presentator_core::material::DisplayMode,
        _slide: Option<u32>,
        _total_slides: Option<u32>,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn close_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
    ) -> Result<(), String> {
        self.calls.borrow_mut().push(RecordedCall {
            agent_id: agent_id.into(),
            session_id,
            operation_id,
            show_id,
        });
        Ok(())
    }

    fn chairman_authority(
        &self,
        _agent_id: &str,
        _session_id: u64,
        _state: Option<&presentator_fleet::protocol::ChairmanAuthorityState>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn show_return(
        &self,
        _agent_id: &str,
        _session_id: u64,
        _state: Option<&presentator_fleet::protocol::ShowReturnState>,
    ) -> Result<(), String> {
        Ok(())
    }
}

struct NoRaster;
impl crate::show_dispatch::RasterDispatchPort for NoRaster {
    fn recheck_active_raster(&mut self, _agent_id: &str, _slide: u32) {}
}

/// Имитатор платформенного adapter'а для application probe: завершает
/// LocalOpen/LocalClose тем же ApplicationCommand маршрутом, каким это делает
/// production GUI. Классификация Close использует production
/// `EngineResourceLedger`, а не повторяет исправляемую логику в probe.
struct ProbePlaybackAdapter {
    ledger: presentator_engine_api::EngineResourceLedger,
    current: Option<(u64, u64, String, MaterialKind)>,
    closing: Option<(u64, u64, String, MaterialKind)>,
    last_close: Option<(u64, presentator_engine_api::ReleaseOutcome)>,
}

impl Default for ProbePlaybackAdapter {
    fn default() -> Self {
        Self {
            ledger: presentator_engine_api::EngineResourceLedger::default(),
            current: None,
            closing: None,
            last_close: None,
        }
    }
}

impl ProbePlaybackAdapter {
    fn note_open_cancelled(&mut self, generation: u64, group_id: u64, sha: &str, kind: MaterialKind) {
        self.ledger
            .record_not_created(generation, group_id, sha, kind);
    }

    fn identity_matches(
        identity: &Option<(u64, u64, String, MaterialKind)>,
        generation: u64,
        group_id: u64,
        sha: &str,
        kind: MaterialKind,
    ) -> bool {
        identity.as_ref().is_some_and(|(gen, group, current_sha, current_kind)| {
            *gen == generation
                && *group == group_id
                && current_sha.eq_ignore_ascii_case(sha)
                && *current_kind == kind
        })
    }

    /// Выполнить адресный Close по production-правилу: существующий ресурс
    /// закрывается и подтверждается внешним Idle, отсутствующий — только если
    /// ledger доказывает, что он не создавался/уже освобождён.
    fn close(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        kind: MaterialKind,
        current_generation: u64,
    ) -> presentator_engine_api::ReleaseOutcome {
        use presentator_engine_api::ReleaseOutcome;
        let outcome = if let Some(identity) = self.closing.as_ref() {
            if Self::identity_matches(&Some(identity.clone()), generation, group_id, sha, kind) {
                ReleaseOutcome::Started
            } else if self.current.is_some()
                && Self::identity_matches(&self.current, generation, group_id, sha, kind)
            {
                self.closing = self.current.take();
                ReleaseOutcome::Started
            } else {
                self.ledger
                    .classify_absent(generation, group_id, sha, kind, current_generation)
            }
        } else if self.current.is_some()
            && Self::identity_matches(&self.current, generation, group_id, sha, kind)
        {
            self.closing = self.current.take();
            ReleaseOutcome::Started
        } else {
            self.ledger
                .classify_absent(generation, group_id, sha, kind, current_generation)
        };
        self.last_close = Some((generation, outcome));
        outcome
    }
}

fn service_playback_effects(
    handle: &ApplicationHandle,
    adapter: &mut ProbePlaybackAdapter,
    effects: &[crate::effects::PlatformEffect],
) -> Result<usize, String> {
    use crate::effects::{EffectStatus, PlatformEffect, PlatformEffectResult};
    use crate::playback::{
        EngineGeneration, EngineKind, LocalEngineObservation, PlaybackPhase, PlaybackPosition,
    };

    let mut serviced = 0usize;
    for effect in effects {
        match effect {
            PlatformEffect::LocalOpen {
                id,
                generation,
                group_id,
                material_sha256,
                kind,
                target_slide,
                target_click,
                ..
            } => {
                if handle.take_effect_cancelled(*id) {
                    adapter.note_open_cancelled(*generation, *group_id, material_sha256, *kind);
                    let result = PlatformEffectResult {
                        id: *id,
                        generation: *generation,
                        status: EffectStatus::Cancelled,
                        error: Some("probe stale LocalOpen cancelled".into()),
                    };
                    if !matches!(
                        handle.submit(AppCommand::Show(ShowCommand::EffectResult(result))),
                        CommandReply::Accepted { .. }
                    ) {
                        return Err("probe cancelled LocalOpen EffectResult rejected".into());
                    }
                    serviced += 1;
                    continue;
                }
                adapter.ledger.record_present(
                    *generation,
                    *group_id,
                    material_sha256,
                    *kind,
                );
                adapter.current = Some((
                    *generation,
                    *group_id,
                    material_sha256.clone(),
                    *kind,
                ));
                let result = PlatformEffectResult {
                    id: *id,
                    generation: *generation,
                    status: EffectStatus::Dispatched,
                    error: None,
                };
                if !matches!(
                    handle.submit(AppCommand::Show(ShowCommand::EffectResult(result))),
                    CommandReply::Accepted { .. }
                ) {
                    return Err("probe LocalOpen EffectResult rejected".into());
                }
                let authority_epoch = handle.snapshot().show.playback.authority_epoch;
                let observation = LocalEngineObservation {
                    group_id: *group_id,
                    material_sha256: material_sha256.clone(),
                    generation: EngineGeneration(*generation),
                    kind: EngineKind::resolve(Some(*kind), DisplayMode::Native)
                        .expect("Native probe material resolution"),
                    phase: PlaybackPhase::Active,
                    position: Some(PlaybackPosition {
                        slide: *target_slide,
                        click: *target_click,
                        click_count: None,
                    }),
                    video: None,
                    authority_epoch,
                };
                if !matches!(
                    handle.submit(AppCommand::Show(ShowCommand::LocalEngine(observation))),
                    CommandReply::Accepted { .. }
                ) {
                    return Err("probe LocalOpen observation rejected".into());
                }
                serviced += 1;
            }
            PlatformEffect::LocalStep {
                id,
                generation,
                ..
            }
            | PlatformEffect::LocalMediaControl {
                id,
                generation,
                ..
            }
            | PlatformEffect::LocalVideoControl {
                id,
                generation,
                ..
            } => {
                let dispatched = PlatformEffectResult {
                    id: *id,
                    generation: *generation,
                    status: EffectStatus::Dispatched,
                    error: None,
                };
                if !matches!(
                    handle.submit(AppCommand::Show(ShowCommand::EffectResult(dispatched))),
                    CommandReply::Accepted { .. }
                ) {
                    return Err("probe local control EffectResult rejected".into());
                }
                // Terminal приходит отдельным подтверждением adapter'а (COM
                // request_id / видео Pos), а не из факта отправки.
                let completed = PlatformEffectResult {
                    id: *id,
                    generation: *generation,
                    status: EffectStatus::Completed,
                    error: None,
                };
                if !matches!(
                    handle.submit(AppCommand::Show(ShowCommand::EffectResult(completed))),
                    CommandReply::Accepted { .. }
                ) {
                    return Err("probe local control terminal rejected".into());
                }
                serviced += 1;
            }
            PlatformEffect::LocalClose {
                id,
                generation,
                group_id,
                material_sha256,
                kind,
                ..
            } => {
                use presentator_engine_api::ReleaseOutcome;
                let current_generation = adapter
                    .current
                    .as_ref()
                    .map(|(generation, _, _, _)| *generation)
                    .or_else(|| {
                        adapter
                            .closing
                            .as_ref()
                            .map(|(generation, _, _, _)| *generation)
                    })
                    .unwrap_or(0);
                let outcome = adapter.close(
                    *generation,
                    *group_id,
                    material_sha256,
                    *kind,
                    current_generation,
                );
                let (status, error) = match outcome {
                    ReleaseOutcome::Started => (EffectStatus::Dispatched, None),
                    ReleaseOutcome::AlreadyReleased | ReleaseOutcome::NeverCreated => {
                        (EffectStatus::Completed, None)
                    }
                    ReleaseOutcome::Unknown => (
                        EffectStatus::Unconfirmed,
                        Some("probe: состояние ресурса неизвестно".into()),
                    ),
                };
                let result = PlatformEffectResult {
                    id: *id,
                    generation: *generation,
                    status,
                    error,
                };
                if !matches!(
                    handle.submit(AppCommand::Show(ShowCommand::EffectResult(result))),
                    CommandReply::Accepted { .. }
                ) {
                    return Err("probe LocalClose EffectResult rejected".into());
                }
                if outcome == ReleaseOutcome::Started {
                    // Внешний ресурс подтверждает освобождение. Это имитация
                    // платформенного события, а не вывод из отправки Close.
                    if let Some(identity) = adapter.closing.take() {
                        adapter.ledger.record_released(identity.0);
                    }
                    let authority_epoch = handle.snapshot().show.playback.authority_epoch;
                    let observation = crate::playback::release_observation(
                        *group_id,
                        material_sha256,
                        EngineGeneration(*generation),
                        *kind,
                        PlaybackPhase::Idle,
                        authority_epoch,
                    );
                    if !matches!(
                        handle.submit(AppCommand::Show(ShowCommand::LocalEngine(observation))),
                        CommandReply::Accepted { .. }
                    ) {
                        return Err("probe LocalClose observation rejected".into());
                    }
                } else if outcome != ReleaseOutcome::Unknown {
                    // Гарантированно отсутствующий ресурс: адресный terminal
                    // освобождения нужен runtime, даже если внешнего события
                    // уже не будет.
                    adapter.ledger.record_released(*generation);
                    let authority_epoch = handle.snapshot().show.playback.authority_epoch;
                    let observation = crate::playback::release_observation(
                        *group_id,
                        material_sha256,
                        EngineGeneration(*generation),
                        *kind,
                        PlaybackPhase::Idle,
                        authority_epoch,
                    );
                    if !matches!(
                        handle.submit(AppCommand::Show(ShowCommand::LocalEngine(observation))),
                        CommandReply::Accepted { .. }
                    ) {
                        return Err("probe released LocalClose observation rejected".into());
                    }
                }
                serviced += 1;
            }
            _ => {}
        }
    }
    Ok(serviced)
}

fn wait_playback_group(
    handle: &ApplicationHandle,
    adapter: &mut ProbePlaybackAdapter,
    group_id: u64,
    timeout: Duration,
) -> Result<(), String> {
    use crate::playback::PlaybackPhase;
    let deadline = Instant::now() + timeout;
    loop {
        let effects = handle.drain_platform_effects(32);
        service_playback_effects(handle, adapter, &effects)?;
        let snapshot = handle.snapshot();
        let lifecycle = snapshot.show.playback_lifecycle.clone();
        if lifecycle.group_id == group_id
            && lifecycle.phase == PlaybackPhase::Active
            && !lifecycle.pending_open
            && !lifecycle.closing
            && lifecycle.material_sha256.len() == 64
            && lifecycle.kind.is_some()
            && lifecycle.pending_generation.is_none()
            && lifecycle.last_effect_status.is_some()
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "playback lifecycle не открыл group={group_id}: phase={} lifecycle_group={} pending={} closing={} retired={} error={:?}",
                lifecycle.phase.label(),
                lifecycle.group_id,
                lifecycle.pending_open,
                lifecycle.closing,
                lifecycle.retired,
                lifecycle.error
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_playback_idle(
    handle: &ApplicationHandle,
    adapter: &mut ProbePlaybackAdapter,
    timeout: Duration,
) -> Result<(), String> {
    use crate::playback::PlaybackPhase;
    let deadline = Instant::now() + timeout;
    loop {
        let effects = handle.drain_platform_effects(32);
        service_playback_effects(handle, adapter, &effects)?;
        let lifecycle = handle.snapshot().show.playback_lifecycle.clone();
        if lifecycle.phase == PlaybackPhase::Idle
            && !lifecycle.pending_open
            && !lifecycle.closing
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "playback lifecycle не освободил движок: phase={} pending={} closing={} suppressed={} error={:?}",
                lifecycle.phase.label(),
                lifecycle.pending_open,
                lifecycle.closing,
                lifecycle.suppressed,
                lifecycle.error
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    predicate()
}

fn wait_for<T>(
    timeout: Duration,
    mut value: impl FnMut() -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(value) = value() {
            return Some(value);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    value()
}

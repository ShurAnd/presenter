//! Application-owned audio playlist and playback policy.
//!
//! `audio::Audio`/libmpv remains the platform engine. This service owns the
//! existing policy object through `AudioPort` inside Application Runtime so
//! the GUI cannot maintain a second authoritative track list.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use presentator_engine_api::{
    AudioCommand as PlayerCommand, AudioEvent, AudioInfo, AudioState,
};

#[derive(Clone, Debug)]
pub(crate) enum AudioCommand {
    Add { src: PathBuf, name: String },
    AddMany { tracks: Vec<(PathBuf, String)> },
    Remove { id: u64 },
    Move { id: u64, up: bool },
    Clear,
    Play { id: u64 },
    Insert { id: u64 },
    EndInsert,
    Toggle,
    Stop,
    Next,
    Prev,
    Seek { secs: u32 },
    SetMode { list: bool, repeat: bool },
    SetVolume { volume: u8 },
    Initialize { list: bool, repeat: bool, volume: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AudioTrackView {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) src: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AudioSnapshot {
    pub(crate) revision: u64,
    pub(crate) info: AudioInfo,
    pub(crate) message: Option<String>,
    pub(crate) tracks: Vec<AudioTrackView>,
    pub(crate) removal_revision: u64,
    pub(crate) removed_paths: Vec<PathBuf>,
    /// Адресные пакеты удалённых файлов. Несколько удалений между GUI pump не
    /// теряются: адаптер применяет каждый пакет по его revision.
    pub(crate) removal_batches: VecDeque<(u64, Vec<PathBuf>)>,
}

pub(crate) struct AudioPortConnection {
    pub(crate) port: Box<dyn AudioPort>,
    pub(crate) events: Receiver<AudioEvent>,
}

pub(crate) trait AudioPort {
    fn add(&mut self, src: PathBuf, name: String);
    fn apply(&mut self, command: PlayerCommand) -> Vec<PathBuf>;
    fn on_event(&mut self, event: AudioEvent) -> bool;
    fn configure(&mut self, list: bool, repeat: bool, volume: u8);
    fn info(&self) -> AudioInfo;
    fn message(&self) -> Option<String>;
    fn tracks(&self) -> Vec<AudioTrackView>;
}

pub(crate) trait AudioPortFactory: Send + Sync {
    fn create(&self, list: bool, repeat: bool, volume: u8) -> AudioPortConnection;
}

pub(crate) struct AudioService {
    player: Box<dyn AudioPort>,
    events: Receiver<AudioEvent>,
    revision: u64,
    removal_revision: u64,
    last_removed: Vec<PathBuf>,
    removal_batches: VecDeque<(u64, Vec<PathBuf>)>,
    dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AudioShutdownReport {
    pub(crate) tracks: usize,
    pub(crate) state: AudioState,
    pub(crate) stop_posted: bool,
    /// libmpv/audio worker не подтверждает освобождение отдельным событием.
    /// `false` означает, что остановка только запрошена; это не доказательство
    /// завершения worker'а или освобождения libmpv.
    pub(crate) release_confirmed: bool,
    pub(crate) message: Option<String>,
}

impl AudioService {
    pub(crate) fn new(
        factory: &dyn AudioPortFactory,
        list: bool,
        repeat: bool,
        volume: u8,
    ) -> Self {
        let AudioPortConnection { port, events } = factory.create(list, repeat, volume);
        Self {
            player: port,
            events,
            revision: 1,
            removal_revision: 0,
            last_removed: Vec::new(),
            removal_batches: VecDeque::new(),
            dirty: true,
        }
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn sync_sources(&self) -> Vec<super::material_runtime::MaterialSyncSource> {
        self.player
            .tracks()
            .iter()
            .filter_map(|track| {
                let name = if crate::fleet::transfer::is_supported_name(&track.name) {
                    track.name.clone()
                } else {
                    track.src.file_name()?.to_string_lossy().to_string()
                };
                Some(super::material_runtime::MaterialSyncSource {
                    key: format!("a:{}", track.id),
                    name,
                    path: track.src.clone(),
                    generation: 0,
                })
            })
            .collect()
    }

    pub(crate) fn snapshot(&self) -> AudioSnapshot {
        AudioSnapshot {
            revision: self.revision,
            info: self.player.info(),
            message: self.player.message(),
            tracks: self.player.tracks(),
            removal_revision: self.removal_revision,
            removed_paths: self.last_removed.clone(),
            removal_batches: self.removal_batches.clone(),
        }
    }

    pub(crate) fn handle(
        &mut self,
        command: AudioCommand,
        _now: std::time::Instant,
    ) -> Result<Vec<PathBuf>, String> {
        let cmd = match command {
            AudioCommand::Add { src, name } => {
                self.player.add(src, name);
                self.touch();
                return Ok(Vec::new());
            }
            AudioCommand::AddMany { tracks } => {
                for (src, name) in tracks {
                    self.player.add(src, name);
                }
                self.touch();
                return Ok(Vec::new());
            }
            AudioCommand::Initialize {
                list,
                repeat,
                volume,
            } => {
                self.player.configure(list, repeat, volume);
                self.touch();
                return Ok(Vec::new());
            }
            AudioCommand::Remove { id } => PlayerCommand::Remove { id },
            AudioCommand::Move { id, up } => PlayerCommand::Move { id, up },
            AudioCommand::Clear => PlayerCommand::Clear,
            AudioCommand::Play { id } => PlayerCommand::Play { id },
            AudioCommand::Insert { id } => PlayerCommand::Insert { id },
            AudioCommand::EndInsert => PlayerCommand::EndInsert,
            AudioCommand::Toggle => PlayerCommand::Toggle,
            AudioCommand::Stop => PlayerCommand::Stop,
            AudioCommand::Next => PlayerCommand::Next,
            AudioCommand::Prev => PlayerCommand::Previous,
            AudioCommand::Seek { secs } => PlayerCommand::Seek { secs },
            AudioCommand::SetMode { list, repeat } => PlayerCommand::Mode { list, repeat },
            AudioCommand::SetVolume { volume } => PlayerCommand::Volume { volume: volume.min(100) },
        };
        let removed = self.player.apply(cmd);
        if !removed.is_empty() {
            self.removal_revision = self.removal_revision.saturating_add(1);
            self.last_removed = removed.clone();
            // Bounded адресный журнал: GUI применяет каждый пакет по его
            // revision, а не только последний snapshot.
            const MAX_REMOVAL_BATCHES: usize = 32;
            if self.removal_batches.len() >= MAX_REMOVAL_BATCHES {
                self.removal_batches.pop_front();
            }
            self.removal_batches
                .push_back((self.removal_revision, removed.clone()));
        }
        self.touch();
        Ok(removed)
    }

    pub(crate) fn tick(&mut self) {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            changed |= self.player.on_event(event);
        }
        if changed {
            self.touch();
        }
    }

    pub(crate) fn shutdown(&mut self) -> AudioShutdownReport {
        let info_before = self.player.info();
        let _ = self.player.apply(PlayerCommand::Stop);
        self.touch();
        AudioShutdownReport {
            tracks: info_before.tracks.len(),
            // Stop posted не считается физическим завершением mpv.
            state: info_before.state,
            stop_posted: true,
            // Audio engine не выдаёт подтверждения освобождения libmpv.
            release_confirmed: false,
            message: self.player.message(),
        }
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
    }
}

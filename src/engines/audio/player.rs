//! Плеер: список треков на сервере и правила воспроизведения. Звук — в `audio.rs`.
//!
//! Режим общий на плеер: «один трек» (сыграть и остановиться) или «по списку» (после трека —
//! следующий, после последнего — снова первый), плюс «повтор» — текущий трек по кругу при любом
//! режиме. Отдельно — «вставка» (фанфары): выбранный трек играет один раз, музыка на это время
//! стоит на паузе и потом продолжается с того же места; повторное нажатие обрывает вставку.

use std::path::PathBuf;
use std::sync::Arc;

use crate::engines::audio::{Audio, AudioEvent, Deck};
use presentator_engine_api::{AudioCommand, AudioInfo, AudioState, TrackInfo};

pub struct Track {
    pub id: u64,
    pub name: String,
    pub src: PathBuf,
}

/// Состояние одного проигрывателя (музыка или вставка).
#[derive(Default)]
struct DeckState {
    track: Option<u64>,
    state: AudioState,
    pos: f64,
    dur: f64,
    /// Номер загрузки — события прежних загрузок отбрасываются.
    gen: u64,
}

type OnEvent = Arc<dyn Fn(AudioEvent) + Send + Sync>;

pub struct Player {
    pub tracks: Vec<Track>,
    next_id: u64,
    main: DeckState,
    ins: DeckState,
    /// Музыку поставили на паузу ради вставки — после неё продолжить.
    resume: bool,
    pub list: bool,
    pub repeat: bool,
    pub volume: u8,
    /// Сообщение оператору (ошибка воспроизведения) — забирает `App`.
    pub message: Option<String>,
    /// Звуковой поток запускается при первом треке.
    engine: Option<Audio>,
    on_event: OnEvent,
}

impl Player {
    pub fn new(list: bool, repeat: bool, volume: u8, on_event: impl Fn(AudioEvent) + Send + Sync + 'static) -> Player {
        Player {
            tracks: Vec::new(),
            next_id: 1,
            main: DeckState::default(),
            ins: DeckState::default(),
            resume: false,
            list,
            repeat,
            volume: volume.min(100),
            message: None,
            engine: None,
            on_event: Arc::new(on_event),
        }
    }

    fn engine(&mut self) -> &Audio {
        let on_event = self.on_event.clone();
        let volume = self.volume;
        self.engine.get_or_insert_with(|| Audio::start(volume, move |e| on_event(e)))
    }

    pub fn add(&mut self, src: PathBuf, name: String) {
        let id = self.next_id;
        self.next_id += 1;
        self.tracks.push(Track { id, name, src });
    }

    pub fn info(&self) -> AudioInfo {
        AudioInfo {
            tracks: self.tracks.iter().map(|t| TrackInfo { id: t.id, name: t.name.clone() }).collect(),
            current: self.main.track,
            state: self.main.state,
            pos: self.main.pos as u32,
            dur: self.main.dur as u32,
            insert: self.ins.track,
            insert_state: self.ins.state,
            insert_pos: self.ins.pos as u32,
            insert_dur: self.ins.dur as u32,
            list: self.list,
            repeat: self.repeat,
            volume: self.volume,
        }
    }

    fn src(&self, id: u64) -> Option<PathBuf> {
        self.tracks.iter().find(|t| t.id == id).map(|t| t.src.clone())
    }

    /// Текущий трек по кругу (при любом режиме) — это делает сам mpv, без перезагрузки файла.
    fn loop_file(&self) -> bool {
        self.repeat
    }

    /// Команда плеера. Возвращает файлы, которые больше не нужны (удалённые из списка).
    pub fn apply(&mut self, cmd: impl Into<AudioCommand>) -> Vec<PathBuf> {
        match cmd.into() {
            AudioCommand::Play { id } => self.play(id),
            AudioCommand::Insert { id } => self.insert(id),
            AudioCommand::EndInsert => {
                if self.ins.track.is_some() {
                    self.halt(Deck::Insert);
                    self.end_insert();
                }
            }
            AudioCommand::Toggle => self.toggle(),
            AudioCommand::Stop => self.stop(),
            AudioCommand::Next => self.step(true),
            AudioCommand::Previous => self.step(false),
            AudioCommand::Seek { secs } => {
                let deck = if self.ins.track.is_some() { Deck::Insert } else { Deck::Main };
                if self.engine.is_some() {
                    self.engine().seek(deck, secs as f64);
                }
            }
            AudioCommand::Mode { list, repeat } => {
                (self.list, self.repeat) = (list, repeat);
                if self.engine.is_some() {
                    let lf = self.loop_file();
                    self.engine().repeat(Deck::Main, lf);
                }
            }
            AudioCommand::Volume { volume } => {
                self.volume = volume.min(100);
                if self.engine.is_some() {
                    let v = self.volume;
                    self.engine().volume(v);
                }
            }
            AudioCommand::Remove { id } => {
                if self.main.track == Some(id) {
                    self.halt(Deck::Main);
                    self.main.track = None;
                }
                if self.ins.track == Some(id) {
                    self.halt(Deck::Insert);
                    self.end_insert();
                }
                if let Some(pos) = self.tracks.iter().position(|t| t.id == id) {
                    return vec![self.tracks.remove(pos).src];
                }
            }
            AudioCommand::Move { id, up } => {
                if let Some(pos) = self.tracks.iter().position(|t| t.id == id) {
                    if up && pos > 0 {
                        self.tracks.swap(pos, pos - 1);
                    } else if !up && pos + 1 < self.tracks.len() {
                        self.tracks.swap(pos, pos + 1);
                    }
                }
            }
            AudioCommand::Clear => {
                self.halt(Deck::Main);
                self.halt(Deck::Insert);
                self.main = DeckState { gen: self.main.gen, ..Default::default() };
                self.end_insert();
                return std::mem::take(&mut self.tracks).into_iter().map(|t| t.src).collect();
            }
            AudioCommand::Ignored => {}
        }
        Vec::new()
    }

    /// Музыка: загрузить трек и играть. Вставка, если звучала, прекращается.
    fn play(&mut self, id: u64) {
        let Some(src) = self.src(id) else { return };
        if self.ins.track.is_some() {
            self.halt(Deck::Insert);
            self.ins.track = None;
            self.ins.state = AudioState::Stopped;
        }
        self.resume = false;
        self.main.gen += 1;
        (self.main.track, self.main.state, self.main.pos, self.main.dur) = (Some(id), AudioState::Playing, 0.0, 0.0);
        let (gen, lf) = (self.main.gen, self.loop_file());
        self.engine().load(Deck::Main, gen, &src, lf);
    }

    /// Вставка: музыку на паузу (если играла), трек — один раз.
    fn insert(&mut self, id: u64) {
        let Some(src) = self.src(id) else { return };
        match self.main.state {
            AudioState::Playing => {
                self.engine().pause(Deck::Main, true);
                self.main.state = AudioState::Paused;
                self.resume = true;
            }
            // Затухающую музыку не возобновляем — её остановили.
            AudioState::Stopping => self.halt(Deck::Main),
            _ => {}
        }
        self.ins.gen += 1;
        (self.ins.track, self.ins.state, self.ins.pos, self.ins.dur) = (Some(id), AudioState::Playing, 0.0, 0.0);
        let gen = self.ins.gen;
        self.engine().load(Deck::Insert, gen, &src, false);
    }

    fn toggle(&mut self) {
        if self.ins.track.is_some() {
            // Пауза вставки — и только её: музыка ждёт своей очереди.
            let pause = self.ins.state == AudioState::Playing;
            self.engine().pause(Deck::Insert, pause);
            self.ins.state = if pause { AudioState::Paused } else { AudioState::Playing };
            return;
        }
        match self.main.state {
            AudioState::Playing => {
                self.engine().pause(Deck::Main, true);
                self.main.state = AudioState::Paused;
            }
            AudioState::Paused => {
                self.engine().pause(Deck::Main, false);
                self.main.state = AudioState::Playing;
            }
            AudioState::Stopped | AudioState::Stopping => {
                if let Some(id) = self.main.track.filter(|id| self.src(*id).is_some()).or_else(|| self.tracks.first().map(|t| t.id)) {
                    self.play(id);
                }
            }
        }
    }

    /// «Стоп»: звучащее — плавно; повторный «Стоп» во время затухания или стоящее на паузе — сразу.
    fn stop(&mut self) {
        self.resume = false;
        for deck in [Deck::Main, Deck::Insert] {
            let d = if deck == Deck::Main { &mut self.main } else { &mut self.ins };
            if d.state == AudioState::Stopped {
                continue;
            }
            let fade = d.state == AudioState::Playing;
            d.state = AudioState::Stopping;
            if let Some(e) = &self.engine {
                e.stop(deck, fade);
            }
        }
    }

    /// Сразу, без затухания.
    fn halt(&mut self, deck: Deck) {
        if self.engine.is_some() {
            self.engine().stop(deck, false);
        }
        let d = if deck == Deck::Main { &mut self.main } else { &mut self.ins };
        d.state = AudioState::Stopped;
        d.gen += 1; // события остановленного больше не нужны
    }

    /// Следующий / предыдущий трек (по кругу) — сразу играть.
    fn step(&mut self, forward: bool) {
        let n = self.tracks.len();
        if n == 0 {
            return;
        }
        let cur = self.main.track.and_then(|id| self.tracks.iter().position(|t| t.id == id));
        let i = match cur {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        };
        let id = self.tracks[i].id;
        self.play(id);
    }

    /// Вставка закончилась (доиграла, остановлена, ошибка): музыка — дальше, если её ради вставки ставили на паузу.
    fn end_insert(&mut self) {
        (self.ins.track, self.ins.state, self.ins.pos, self.ins.dur) = (None, AudioState::Stopped, 0.0, 0.0);
        if std::mem::take(&mut self.resume) && self.main.state == AudioState::Paused {
            self.engine().pause(Deck::Main, false);
            self.main.state = AudioState::Playing;
        }
    }

    /// Музыка доиграла (с «повтором» сюда не попадаем — трек крутит сам mpv): по списку — следующий,
    /// после последнего — первый; один трек — стоп.
    fn main_ended(&mut self) {
        self.main.state = AudioState::Stopped;
        self.main.pos = 0.0;
        if self.list && !self.tracks.is_empty() {
            self.step(true);
        }
    }

    /// Событие движка. Возвращает true, если состояние для клиентов изменилось.
    pub fn on_event(&mut self, ev: AudioEvent) -> bool {
        let (deck, gen) = match &ev {
            AudioEvent::Pos { deck, gen, .. } | AudioEvent::Ended { deck, gen } | AudioEvent::Stopped { deck, gen } | AudioEvent::Error { deck, gen, .. } => (*deck, *gen),
        };
        let d = if deck == Deck::Main { &mut self.main } else { &mut self.ins };
        if gen != d.gen {
            return false;
        }
        match ev {
            AudioEvent::Pos { pos, dur, .. } => {
                (d.pos, d.dur) = (pos, dur);
            }
            AudioEvent::Ended { .. } => match deck {
                Deck::Main => self.main_ended(),
                Deck::Insert => self.end_insert(),
            },
            AudioEvent::Stopped { .. } => match deck {
                Deck::Main => {
                    (self.main.state, self.main.pos) = (AudioState::Stopped, 0.0);
                }
                Deck::Insert => self.end_insert(),
            },
            AudioEvent::Error { msg, .. } => {
                let id = d.track;
                let name = id.and_then(|id| self.tracks.iter().find(|t| t.id == id)).map(|t| t.name.clone()).unwrap_or_default();
                self.message = Some(format!("Не удалось воспроизвести «{name}»: {msg}"));
                match deck {
                    Deck::Main => self.main.state = AudioState::Stopped,
                    Deck::Insert => self.end_insert(),
                }
            }
        }
        true
    }
}

pub(crate) struct PlayerAudioPortFactory;

impl crate::application::audio::AudioPortFactory for PlayerAudioPortFactory {
    fn create(
        &self,
        list: bool,
        repeat: bool,
        volume: u8,
    ) -> crate::application::audio::AudioPortConnection {
        let (tx, events) = std::sync::mpsc::channel();
        let player = Player::new(list, repeat, volume, move |event| {
            let _ = tx.send(event);
        });
        crate::application::audio::AudioPortConnection {
            port: Box::new(player),
            events,
        }
    }
}

impl crate::application::audio::AudioPort for Player {
    fn add(&mut self, src: PathBuf, name: String) {
        Player::add(self, src, name);
    }

    fn apply(&mut self, command: AudioCommand) -> Vec<PathBuf> {
        Player::apply(self, command)
    }

    fn on_event(&mut self, event: AudioEvent) -> bool {
        Player::on_event(self, event)
    }

    fn configure(&mut self, list: bool, repeat: bool, volume: u8) {
        self.list = list;
        self.repeat = repeat;
        self.volume = volume.min(100);
    }

    fn info(&self) -> AudioInfo {
        Player::info(self)
    }

    fn message(&self) -> Option<String> {
        self.message.clone()
    }

    fn shutdown(&mut self) -> bool {
        self.engine.take().is_none_or(|audio| audio.stop_async())
    }

    fn tracks(&self) -> Vec<crate::application::audio::AudioTrackView> {
        self.tracks
            .iter()
            .map(|track| crate::application::audio::AudioTrackView {
                id: track.id,
                name: track.name.clone(),
                src: track.src.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "player_flow_tests.rs"]
mod flow_tests;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deck {
    Main = 0,
    Insert = 1,
}

#[derive(Debug)]
pub enum AudioEvent {
    Pos { deck: Deck, gen: u64, pos: f64, dur: f64 },
    Ended { deck: Deck, gen: u64 },
    Stopped { deck: Deck, gen: u64 },
    Error { deck: Deck, gen: u64, msg: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum AudioState {
    #[default]
    Stopped,
    Playing,
    Paused,
    Stopping,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub id: u64,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AudioInfo {
    pub tracks: Vec<TrackInfo>,
    pub current: Option<u64>,
    pub state: AudioState,
    pub pos: u32,
    pub dur: u32,
    pub insert: Option<u64>,
    pub insert_state: AudioState,
    pub insert_pos: u32,
    pub insert_dur: u32,
    pub list: bool,
    pub repeat: bool,
    pub volume: u8,
}

impl Default for AudioInfo {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            current: None,
            state: AudioState::Stopped,
            pos: 0,
            dur: 0,
            insert: None,
            insert_state: AudioState::Stopped,
            insert_pos: 0,
            insert_dur: 0,
            list: true,
            repeat: false,
            volume: 100,
        }
    }
}

#[derive(Clone, Debug)]
pub enum AudioCommand {
    Play { id: u64 },
    Insert { id: u64 },
    EndInsert,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek { secs: u32 },
    Mode { list: bool, repeat: bool },
    Volume { volume: u8 },
    Remove { id: u64 },
    Move { id: u64, up: bool },
    Clear,
    Ignored,
}

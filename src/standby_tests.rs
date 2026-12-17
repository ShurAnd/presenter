use super::*;
use crate::net::{AudioState, ItemInfo, MediaAction, MediaInfo, TrackInfo, VideoInfo, VideoState};

fn item(id: u64, name: &str, hash: &str) -> ItemInfo {
    ItemInfo { id, name: name.into(), kind: "PPTX".into(), pages: 6, ready: true, sha256: hash.into(), ..Default::default() }
}

fn track(id: u64, name: &str, hash: &str) -> TrackInfo {
    TrackInfo { id, name: name.into(), sha256: hash.into() }
}

fn states() -> (StateMsg, StateMsg) {
    let mut primary = StateMsg {
        items: vec![item(15, "same.pptx", "aaa"), item(20, "other.pdf", "bbb"), item(30, "same-2.pptx", "aaa")],
        audio: Default::default(),
        active: Some(20),
        page: 2,
        pages: 6,
        media: vec![MediaInfo { id: 77, name: "clip".into(), video: true, rect: [0.1, 0.2, 0.7, 0.8], ..Default::default() }],
        ..Default::default()
    };
    primary.audio.tracks = vec![track(100, "music.mp3", "mmm"), track(101, "insert.wav", "iii")];
    let mut reserve = StateMsg {
        items: vec![item(200, "other.pdf", "bbb"), item(201, "same.pptx", "aaa"), item(202, "same-2.pptx", "aaa")],
        active: Some(200),
        page: 2,
        pages: 6,
        media: vec![MediaInfo { id: 7007, name: "clip".into(), video: true, rect: [0.1, 0.2, 0.7, 0.8], ..Default::default() }],
        ..Default::default()
    };
    reserve.audio.tracks = vec![track(900, "music.mp3", "mmm"), track(901, "insert.wav", "iii")];
    (primary, reserve)
}

#[test]
fn routes_every_existing_cmd_and_translates_each_id_domain() {
    let (p, r) = states();
    let cases = vec![
        (Cmd::Open { id: 15 }, Cmd::Open { id: 201 }),
        (Cmd::Next, Cmd::Next),
        (Cmd::Prev, Cmd::Prev),
        (Cmd::GoTo { page: 5 }, Cmd::GoTo { page: 5 }),
        (Cmd::Close, Cmd::Close),
        (Cmd::Remove { id: 30 }, Cmd::Remove { id: 202 }),
        (Cmd::Move { id: 20, up: false }, Cmd::Move { id: 200, up: false }),
        (Cmd::Clear, Cmd::Clear),
        (Cmd::Background, Cmd::Background),
        (Cmd::Play, Cmd::Play),
        (Cmd::Clock, Cmd::Clock),
        (Cmd::Timer, Cmd::Timer),
        (Cmd::TimerSet { countdown: true, secs: 95 }, Cmd::TimerSet { countdown: true, secs: 95 }),
        (Cmd::TimerRun { run: true }, Cmd::TimerRun { run: true }),
        (Cmd::TimerReset, Cmd::TimerReset),
        (Cmd::BackgroundReset, Cmd::BackgroundReset),
        (Cmd::AudioPlay { id: 100 }, Cmd::AudioPlay { id: 900 }),
        (Cmd::AudioInsert { id: 101 }, Cmd::AudioInsert { id: 901 }),
        (Cmd::AudioEndInsert, Cmd::AudioEndInsert),
        (Cmd::AudioToggle, Cmd::AudioToggle),
        (Cmd::AudioStop, Cmd::AudioStop),
        (Cmd::AudioNext, Cmd::AudioNext),
        (Cmd::AudioPrev, Cmd::AudioPrev),
        (Cmd::AudioSeek { secs: 42 }, Cmd::AudioSeek { secs: 42 }),
        (Cmd::AudioMode { list: false, repeat: true }, Cmd::AudioMode { list: false, repeat: true }),
        (Cmd::AudioVolume { volume: 37 }, Cmd::AudioVolume { volume: 37 }),
        (Cmd::AudioRemove { id: 100 }, Cmd::AudioRemove { id: 900 }),
        (Cmd::AudioMove { id: 101, up: true }, Cmd::AudioMove { id: 901, up: true }),
        (Cmd::AudioClear, Cmd::AudioClear),
        (Cmd::VideoRepeat { id: 20, on: true }, Cmd::VideoRepeat { id: 200, on: true }),
        (Cmd::Zoom { step: -1 }, Cmd::Zoom { step: -1 }),
        (Cmd::Pan { dx: 1, dy: -1 }, Cmd::Pan { dx: 1, dy: -1 }),
        (Cmd::Cursor { on: true }, Cmd::Cursor { on: true }),
        (Cmd::PptMedia { id: 77, action: MediaAction::Pause }, Cmd::PptMedia { id: 7007, action: MediaAction::Pause }),
        (Cmd::RestorePptFocus, Cmd::RestorePptFocus),
        (Cmd::RestoreStageFocus, Cmd::RestoreStageFocus),
        (Cmd::RestoreFocus, Cmd::RestoreFocus),
        (Cmd::SetPdfEngine { engine: "hayro".into() }, Cmd::SetPdfEngine { engine: "hayro".into() }),
    ];
    assert_eq!(cases.len(), 38, "таблица должна явно покрывать все варианты Cmd");
    for (source, expected) in cases {
        assert_eq!(route_command(&source, &p, &r), Ok(expected), "команда {source:?}");
    }
}

#[test]
fn same_filename_with_different_content_is_not_synchronized() {
    let mut p = StateMsg { items: vec![item(1, "deck.pdf", "new-content")], active: Some(1), ..Default::default() };
    let r = StateMsg { items: vec![item(7, "deck.pdf", "old-content")], active: Some(7), ..Default::default() };
    assert!(route_command(&Cmd::Open { id: 1 }, &p, &r).unwrap_err().contains("нет материала"));
    p.items[0].sha256.clear();
    assert!(route_command(&Cmd::Open { id: 1 }, &p, &r).is_err(), "неизвестный SHA-256 запрещает угадывание");
}

#[test]
fn duplicate_content_keeps_distinct_list_positions() {
    let (p, r) = states();
    assert_eq!(map_item_id(&p, &r, 15), Some(201));
    assert_eq!(map_item_id(&p, &r, 30), Some(202));
    assert_ne!(map_item_id(&p, &r, 15), map_item_id(&p, &r, 30));
    assert_eq!(route_command(&Cmd::Remove { id: 15 }, &p, &r), Ok(Cmd::Remove { id: 201 }));
    assert_eq!(route_command(&Cmd::Remove { id: 30 }, &p, &r), Ok(Cmd::Remove { id: 202 }));
}

#[test]
fn media_mapping_checks_show_slide_and_stable_shape_description() {
    let (mut p, mut r) = states();
    p.media.push(MediaInfo { id: 78, name: "clip".into(), video: true, rect: [0.1, 0.2, 0.7, 0.8], ..Default::default() });
    r.media.push(MediaInfo { id: 7008, name: "clip".into(), video: true, rect: [0.1, 0.2, 0.7, 0.8], ..Default::default() });
    assert_eq!(route_command(&Cmd::PptMedia { id: 78, action: MediaAction::Play }, &p, &r), Ok(Cmd::PptMedia { id: 7008, action: MediaAction::Play }));
    r.page = 3;
    assert!(route_command(&Cmd::PptMedia { id: 78, action: MediaAction::Play }, &p, &r).is_err());
    r.page = 2;
    r.active = Some(201);
    assert!(route_command(&Cmd::PptMedia { id: 78, action: MediaAction::Play }, &p, &r).is_err());
}

#[test]
fn reorder_uses_existing_move_commands_and_reaches_exact_order() {
    let desired = vec![4, 2, 5, 1, 3];
    let mut current = vec![1, 2, 3, 4, 5];
    let commands = reorder_commands(&current, &desired, false).unwrap();
    assert!(!commands.is_empty());
    for cmd in commands {
        let Cmd::Move { id, up: true } = cmd else { panic!("ожидалось перемещение вверх") };
        let pos = current.iter().position(|v| *v == id).unwrap();
        current.swap(pos, pos - 1);
    }
    assert_eq!(current, desired);
    assert!(reorder_commands(&[1, 2], &[1, 9], false).is_none());
    assert!(matches!(reorder_commands(&[2, 1], &[1, 2], true).unwrap().as_slice(), [Cmd::AudioMove { id: 1, up: true }]));
}

#[test]
fn divergence_reports_missing_material_page_and_video_without_claiming_animation_sync() {
    let (mut p, mut r) = states();
    p.media.clear();
    r.media.clear();
    assert!(state_divergence(&p, &r).is_none(), "одинаковый слайд не означает сверку фазы анимаций");
    r.page = 4;
    assert!(state_divergence(&p, &r).unwrap().contains("другой слайд"));
    r.page = p.page;
    r.items[0].sha256 = "changed".into();
    assert!(state_divergence(&p, &r).unwrap().contains("отсутствует"));
    r.items[0].sha256 = "bbb".into();
    p.video = Some(VideoInfo { state: VideoState::Playing, pos: 20, dur: 100 });
    assert!(state_divergence(&p, &r).unwrap().contains("видео"));
    r.video = Some(VideoInfo { state: VideoState::Playing, pos: 0, dur: 100 });
    assert!(state_divergence(&p, &r).is_none(), "позиция видео не корректируется постоянно");
}

#[test]
fn synchronized_count_includes_duplicate_items_and_audio() {
    let (p, r) = states();
    assert_eq!(synchronized_count(&p, &r), (5, 5));
    let mut without_one = r.clone();
    without_one.items.remove(2);
    assert_eq!(synchronized_count(&p, &without_one), (4, 5));
}

#[test]
fn audio_divergence_ignores_position_but_checks_transport() {
    let (mut p, mut r) = states();
    p.audio.current = Some(100);
    r.audio.current = Some(900);
    p.audio.state = AudioState::Playing;
    r.audio.state = AudioState::Playing;
    p.audio.pos = 50;
    r.audio.pos = 2;
    assert!(state_divergence(&p, &r).is_none());
    r.audio.state = AudioState::Paused;
    assert!(state_divergence(&p, &r).unwrap().contains("аудио"));
}


#[test]
fn timer_divergence_detects_obvious_drift_without_time_correction() {
    let mut primary = StateMsg::default();
    let mut reserve = StateMsg::default();
    primary.timer.running = true;
    reserve.timer.running = true;
    primary.timer.elapsed = 10_000;
    reserve.timer.elapsed = 9_000;
    assert!(state_divergence(&primary, &reserve).is_none());
    reserve.timer.elapsed = 2_000;
    assert!(state_divergence(&primary, &reserve).unwrap().contains("автоматическая коррекция"));
}

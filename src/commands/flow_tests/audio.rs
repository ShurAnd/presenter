use super::*;

#[test]
fn ui_draw_player_with_insertion_paused_and_fading_states() {
    for state in [AudioState::Paused, AudioState::Stopping] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote.audio.tracks = vec![
            net::TrackInfo { id: 1, name: "Музыка".into() },
            net::TrackInfo { id: 2, name: "Вставка".into() },
        ];
        a.net.remote.audio.current = Some(1);
        a.net.remote.audio.state = state;
        a.net.remote.audio.insert = Some(2);
        a.net.remote.audio.insert_state = AudioState::Playing;
        a.net.remote.audio.pos = 45;
        a.net.remote.audio.dur = 90;
        a.net.remote.audio.insert_dur = 12;
        stage7_frame(&mut a, |a, ui, state| a.player_panel(ui, state));
    }
}

#[test]
fn command_audio_volume_clamps_without_needing_audio_engine() {
    let mut a = test_app();
    a.apply(Cmd::AudioVolume { volume: 200 });
    assert_eq!(a.player.engine.volume, 100);
    assert_eq!(a.cfg.audio_volume, 100);
    a.apply(Cmd::AudioVolume { volume: 27 });
    assert_eq!(a.player.engine.volume, 27);
    assert_eq!(a.cfg.audio_volume, 27);
}

#[test]
fn stage8_video_repeat_updates_open_player_and_item() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    a.session.items.push(Item { kind: "ВИДЕО".into(), pdf: None, ..pdf_item(41, 0) });
    a.apply(Cmd::VideoRepeat { id: 41, on: true });
    assert!(a.session.items[0].repeat);
    assert!(a.session.show.is_some());
    a.apply(Cmd::VideoRepeat { id: 41, on: false });
    assert!(!a.session.items[0].repeat);
}

use super::*;

#[test]
fn timer_duration_is_clamped_and_mode_switch_resets() {
    let mut timer = screen::Timer::default();
    timer.set(true, 0);
    assert_eq!(timer.info().total, 1);
    timer.set(true, u32::MAX);
    assert_eq!(timer.info().total, 99 * 3600 + 59 * 60 + 59);
    timer.set(false, 0);
    let info = timer.info();
    assert!(!info.countdown);
    assert_eq!(info.total, 1);
    assert_eq!(info.elapsed, 0);
    assert!(!info.running);
}

#[test]
fn timer_text_handles_minute_boundary_and_overtime() {
    let mut info = net::TimerInfo { countdown: true, total: 60, elapsed: 0, running: true };
    assert_eq!(screen::timer_text(&info, 1).0, "01:00");
    assert_eq!(screen::timer_text(&info, 1000).0, "00:59");
    info.elapsed = 60_000;
    assert_eq!(screen::timer_text(&info, 0).0, "00:00");
    assert_eq!(screen::timer_text(&info, 1_000).0, "+00:01");
    info.running = false;
    assert_eq!(screen::timer_text(&info, 10_000).0, "00:00");
}

#[test]
fn timer_repaint_tick_aligns_to_next_second() {
    let info = net::TimerInfo { countdown: false, total: 60, elapsed: 2250, running: true };
    assert_eq!(screen::timer_tick(&info, 0), Duration::from_millis(755));
    assert_eq!(screen::timer_tick(&info, 500), Duration::from_millis(255));
}

#[test]
fn health_good_sample_is_not_false_alarm() {
    let rows = health::assess(Some(&healthy_sample()), Some(25), Some(Duration::from_secs(1)));
    assert_eq!(health::overall(&rows), health::Level::Ok);
}

#[test]
fn health_network_latency_warning_and_failure_thresholds() {
    let healthy = healthy_sample();
    let at = |rtt, silence| health::assess(Some(&healthy), Some(rtt), Some(Duration::from_secs(silence)));
    assert_eq!(level(&at(300, 1), "Связь с сервером"), health::Level::Ok);
    assert_eq!(level(&at(301, 1), "Связь с сервером"), health::Level::Warn);
    assert_eq!(level(&at(1001, 1), "Связь с сервером"), health::Level::Bad);
    assert_eq!(level(&at(20, 7), "Связь с сервером"), health::Level::Bad);
}

#[test]
fn health_powerpoint_lag_warning_and_failure_thresholds() {
    let mut h = healthy_sample();
    for (ms, expected) in [(2999, health::Level::Ok), (3000, health::Level::Warn), (8000, health::Level::Bad)] {
        h.ppt_lag_ms = Some(ms);
        assert_eq!(level(&health::assess(Some(&h), None, None), "PowerPoint"), expected);
    }
}

#[test]
fn health_detects_disconnected_monitor_and_hung_ui() {
    let mut h = healthy_sample();
    h.monitors_max = 2;
    h.ui_ok = false;
    let rows = health::assess(Some(&h), None, None);
    assert_eq!(level(&rows, "Мониторы"), health::Level::Bad);
    assert_eq!(level(&rows, "Программа на сервере"), health::Level::Bad);
}

#[test]
fn player_playlist_reorder_and_remove_without_audio_device() {
    let mut p = crate::engines::audio::player::Player::new(true, false, 40, |_| {});
    p.add(PathBuf::from("alpha.mp3"), "A".into());
    p.add(PathBuf::from("beta.mp3"), "B".into());
    p.add(PathBuf::from("gamma.mp3"), "C".into());
    let ids: Vec<u64> = p.info().tracks.iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), 3);
    p.apply(Cmd::AudioMove { id: ids[2], up: true });
    assert_eq!(p.info().tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["A", "C", "B"]);
    let removed = p.apply(Cmd::AudioRemove { id: ids[0] });
    assert_eq!(removed, vec![PathBuf::from("alpha.mp3")]);
    assert_eq!(p.info().tracks.len(), 2);
}

#[test]
fn player_modes_volume_and_clear_do_not_require_audio_device() {
    let mut p = crate::engines::audio::player::Player::new(true, false, 200, |_| {});
    assert_eq!(p.info().volume, 100);
    p.add(PathBuf::from("one.mp3"), "One".into());
    p.add(PathBuf::from("two.mp3"), "Two".into());
    p.apply(Cmd::AudioMode { list: false, repeat: true });
    p.apply(Cmd::AudioVolume { volume: 250 });
    let info = p.info();
    assert!(!info.list && info.repeat);
    assert_eq!(info.volume, 100);
    assert_eq!(p.apply(Cmd::AudioClear).len(), 2);
    assert!(p.info().tracks.is_empty());
}

use super::*;

#[test]
fn config_defaults_match_portable_client_expectations() {
    let c = Config::default();
    assert_eq!(c.ip, "127.0.0.1");
    assert_eq!(c.port, "14999");
    assert_eq!(c.pdf_engine, "pdfium");
    assert_eq!(c.audio_volume, 100);
    assert!(c.keyboard && c.mirror && c.audio_list);
    assert!(c.servers.is_empty());
}

#[test]
fn config_empty_json_keeps_defaults() {
    let c: Config = serde_json::from_str("{}").unwrap();
    assert_eq!(c.port, Config::default().port);
    assert_eq!(c.pdf_engine, "pdfium");
    assert!(c.servers.is_empty());
}

#[test]
fn config_roundtrip_preserves_pdf_engine_and_reserve() {
    let mut c = Config::default();
    c.pdf_engine = "hayro".into();
    c.reserve = "192.168.1.30:15000".into();
    c.audio_volume = 27;
    c.servers.push(SavedServer {
        name: "Резервный зал".into(),
        ip: "192.168.1.30".into(),
        port: "15000".into(),
        password: "p".into(),
    });
    let copy: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(copy.pdf_engine, "hayro");
    assert_eq!(copy.reserve, "192.168.1.30:15000");
    assert_eq!(copy.audio_volume, 27);
    assert_eq!(copy.servers[0].name, "Резервный зал");
}

#[test]
fn config_ignores_unknown_fields_from_newer_version() {
    let c: Config = serde_json::from_str(r#"{"port":"15000","future_feature":{"x":1}}"#).unwrap();
    assert_eq!(c.port, "15000");
    assert_eq!(c.pdf_engine, "pdfium");
}

#[test]
fn saved_server_key_and_label_trim_whitespace() {
    let s = SavedServer {
        name: "  Основная сцена  ".into(),
        ip: " 192.168.0.4 ".into(),
        port: " 14999 ".into(),
        password: String::new(),
    };
    assert_eq!(s.key(), "192.168.0.4:14999");
    assert_eq!(s.label(), "Основная сцена — 192.168.0.4:14999");
    let s = SavedServer { name: "  ".into(), ..s };
    assert_eq!(s.label(), "192.168.0.4:14999");
}

#[test]
fn upsert_server_updates_same_address_without_changing_order() {
    let make = |ip: &str, name: &str| SavedServer {
        name: name.into(), ip: ip.into(), port: "14999".into(), password: String::new(),
    };
    let mut list = vec![make("1.1.1.1", "Первый"), make("2.2.2.2", "Второй")];
    upsert_server(&mut list, make("1.1.1.1", "Обновлён"));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Обновлён");
    assert_eq!(list[1].name, "Второй");
}

#[test]
fn merge_servers_skips_duplicates_and_respects_limit() {
    let make = |n: usize| SavedServer {
        name: n.to_string(), ip: format!("10.0.0.{n}"), port: "14999".into(), password: String::new(),
    };
    let mut ours = vec![make(1), make(2)];
    let disk: Vec<SavedServer> = (1..=30).map(make).collect();
    let forgotten: HashSet<String> = [make(3).key()].into_iter().collect();
    merge_servers(&mut ours, disk, &forgotten);
    assert_eq!(ours.len(), MAX_SERVERS);
    assert_eq!(ours[0].name, "1");
    assert_eq!(ours[1].name, "2");
    assert!(!ours.iter().any(|s| s.name == "3"));
    assert_eq!(ours.iter().filter(|s| s.name == "1").count(), 1);
}

#[test]
fn state_msg_reads_old_minimal_protocol() {
    let old = r#"{"items":[],"active":null,"page":0,"pages":0}"#;
    let msg: StateMsg = serde_json::from_str(old).unwrap();
    assert!(msg.items.is_empty());
    assert_eq!(msg.screen, Screen::Background);
    assert_eq!(msg.ppt_focus, PptFocus::Unknown);
    assert!(msg.version.is_empty());
    assert!(msg.media.is_empty());
}

#[test]
fn state_msg_roundtrip_preserves_media_timer_and_pdf_view() {
    let mut msg = StateMsg::default();
    msg.active = Some(99);
    msg.page = 3;
    msg.pages = 8;
    msg.zoom = 2.5;
    msg.view = [0.1, 0.2, 0.7, 0.8];
    msg.screen = Screen::Timer;
    msg.timer = net::TimerInfo { countdown: true, total: 95, elapsed: 1100, running: true };
    msg.media = vec![MediaInfo {
        id: 14, name: "clip.mp4".into(), video: true, state: 0,
        pos: 3, dur: 20, rect: [0.1, 0.1, 0.8, 0.8],
    }];
    msg.ppt_focus = PptFocus::Lost { window: "Microsoft Office".into() };
    let copy: StateMsg = serde_json::from_str(&serde_json::to_string(&msg).unwrap()).unwrap();
    assert_eq!(copy.active, Some(99));
    assert_eq!((copy.page, copy.pages), (3, 8));
    assert_eq!(copy.view, [0.1, 0.2, 0.7, 0.8]);
    assert_eq!(copy.screen, Screen::Timer);
    assert_eq!(copy.timer.total, 95);
    assert_eq!(copy.media[0].id, 14);
    assert_eq!(copy.ppt_focus, msg.ppt_focus);
}

#[test]
fn protocol_commands_roundtrip_through_json() {
    let commands = [
        Cmd::Open { id: 123 }, Cmd::Next, Cmd::Prev, Cmd::GoTo { page: 7 },
        Cmd::Close, Cmd::Clear, Cmd::Zoom { step: -1 },
        Cmd::Pan { dx: 1, dy: -1 }, Cmd::TimerSet { countdown: true, secs: 90 },
        Cmd::AudioVolume { volume: 42 }, Cmd::VideoRepeat { id: 9, on: true },
        Cmd::RestorePptFocus,
    ];
    for command in commands {
        let encoded = serde_json::to_string(&command).unwrap();
        let decoded: Cmd = serde_json::from_str(&encoded).unwrap();
        assert_eq!(serde_json::to_value(command).unwrap(), serde_json::to_value(decoded).unwrap());
    }
}

#[test]
fn protocol_rejects_unknown_command() {
    assert!(serde_json::from_str::<Cmd>(r#"{"c":"UnexpectedCommand"}"#).is_err());
}

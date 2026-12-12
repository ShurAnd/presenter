//! Headless probes use the existing isolated Application dependencies.
use presentator_api::{SecretUserCommand, UserCommand};

#[test]
fn operator_wire() {
    for data in [
        r#"{"type":"next"}"#,
        r#"{"type":"go_to_slide","params":{"slide":7}}"#,
        r#"{"type":"start_show","params":{"material_id":"9007199254740993"}}"#,
        r#"{"type":"audio_insert","params":{"track_id":"9007199254740993"}}"#,
        r#"{"type":"audio_end_insert"}"#,
        r#"{"type":"audio_seek","params":{"seconds":75}}"#,
        r#"{"type":"vinteo_set_protocol","params":{"protocol":"h323"}}"#,
        r#"{"type":"vinteo_hang_up"}"#,
        r#"{"type":"video_control","params":{"agent_id":null,"control":{"set_muted":{"muted":true}}}}"#,
    ] {
        let cmd: UserCommand = serde_json::from_str(data).unwrap();
        assert_eq!(
            serde_json::to_value(cmd).unwrap(),
            serde_json::from_str::<serde_json::Value>(data).unwrap()
        );
    }
    let input = r#"{"type":"vinteo_connect_with_password","params":{"password":"synthetic-only"}}"#;
    assert!(serde_json::from_str::<SecretUserCommand>(input).is_ok());
    assert!(serde_json::from_str::<UserCommand>(input).is_err());
}

#[test]
fn operator_application() {
    println!("{}", presentator_application::probe::run().unwrap());
}

#[test]
fn operator_api() {
    println!("{}", presentator_api::probe::run().unwrap());
}

#[test]
fn operator_audio_insert() {
    use presentator_application::audio::{AudioCommand, AudioService};
    use std::time::Instant;

    let deps = presentator_application::probe::probe_dependencies(&std::env::temp_dir());
    let mut audio = AudioService::new(deps.audio.as_ref(), true, false, 70);
    for command in [
        AudioCommand::Add {
            src: "base.wav".into(),
            name: "base".into(),
        },
        AudioCommand::Add {
            src: "cue.wav".into(),
            name: "cue".into(),
        },
        AudioCommand::Play { id: 1 },
        AudioCommand::Seek { secs: 45 },
        AudioCommand::Insert { id: 2 },
    ] {
        audio.handle(command, Instant::now()).unwrap();
    }
    let during = audio.snapshot().info;
    assert_eq!((during.current, during.insert), (Some(1), Some(2)));
    audio
        .handle(AudioCommand::EndInsert, Instant::now())
        .unwrap();
    let after = audio.snapshot().info;
    assert_eq!(
        (after.current, after.insert, after.pos),
        (Some(1), None, 45)
    );
}

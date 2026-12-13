use super::*;

fn native_action_events(
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    sid: u64,
    request_id: u64,
    action: NavAction,
) -> Vec<PptEvent> {
    let started = Instant::now();
    host.native_action(sid, request_id, action)
        .expect("NativeAction must be accepted by the existing COM queue");
    let mut events = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "NativeAction completion timeout");
        let (actual_sid, event) = rx.recv_timeout(left).expect("NativeAction event");
        assert_eq!(actual_sid, sid, "event from unexpected presentation");
        println!(
            "NATIVE_NAV_TRACE request={request_id} action={action:?} event={} elapsed_ms={}",
            event_label(&event),
            started.elapsed().as_millis()
        );
        let completed = matches!(
            &event,
            PptEvent::NativeActionCompleted {
                request_id: actual,
                executed: true,
                result: Ok(()),
                ..
            } if *actual == request_id
        );
        if let PptEvent::NativeActionCompleted { result: Err(error), .. } = &event {
            panic!("NativeAction failed: {error}");
        }
        events.push(event);
        if completed {
            return events;
        }
    }
}

#[test]
#[ignore = "requires real Microsoft PowerPoint and explicit native opt-in"]
fn native_last_animation_completion_stays_until_separate_next() {
    let _ = preflight();
    let fixture = std::env::var_os("PRESENTATOR_NATIVE_NAV_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("prototypes/ooxml-controller/fixtures/long-animation.pptx")
        });
    assert!(fixture.is_file(), "missing navigation fixture: {}", fixture.display());
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });
    const SID: u64 = 13_101;
    host.open(SID, &fixture, true, "", None, 480)
        .expect("PowerPoint worker must start");
    await_event(&rx, SID, "Ready long-animation deck", |event| {
        matches!(event, PptEvent::Ready(2, _))
    });

    let started = native_action_events(&host, &rx, SID, 1, NavAction::Next);
    assert!(started.iter().any(|event| matches!(
        event,
        PptEvent::Click {
            slide: 1,
            click_index: Some(1),
            ..
        }
    )), "first Next did not expose the started click group");
    assert!(!started.iter().any(|event| matches!(event, PptEvent::Pos(2, _))));

    let completed = native_action_events(&host, &rx, SID, 2, NavAction::Next);
    assert!(
        !completed.iter().any(|event| matches!(event, PptEvent::Pos(2, _))),
        "Next during the last active animation prematurely changed slide"
    );

    host.native_action(SID, 3, NavAction::Next)
        .expect("third NativeAction must be queued");
    await_event(&rx, SID, "separate Next changes slide", |event| {
        matches!(event, PptEvent::Pos(2, 2))
    });

    let previous = native_action_events(&host, &rx, SID, 4, NavAction::Previous);
    assert!(previous.iter().any(|event| matches!(event, PptEvent::Pos(1, 2))));
    stage87_close(&host, &rx, SID);
    host.shutdown();
}


#[test]
#[ignore = "requires real Microsoft PowerPoint and explicit native opt-in"]
fn native_automatic_group_completion_does_not_change_slide() {
    let _ = preflight();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("prototypes/ooxml-controller/fixtures/auto-text.pptx");
    assert!(fixture.is_file(), "missing automatic animation fixture");
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });
    const SID: u64 = 13_102;
    host.open(SID, &fixture, true, "", None, 480)
        .expect("PowerPoint worker must start");
    await_event(&rx, SID, "Ready automatic deck", |event| {
        matches!(event, PptEvent::Ready(2, _))
    });
    let completed = native_action_events(&host, &rx, SID, 11, NavAction::Next);
    assert!(
        !completed.iter().any(|event| matches!(event, PptEvent::Pos(2, _))),
        "Next during automatic text changed slide"
    );
    host.native_action(SID, 12, NavAction::Next)
        .expect("second NativeAction must be queued");
    await_event(&rx, SID, "Next after automatic completion changes slide", |event| {
        matches!(event, PptEvent::Pos(2, 2))
    });
    stage87_close(&host, &rx, SID);
    host.shutdown();
}


#[test]
#[ignore = "requires real Microsoft PowerPoint and explicit native opt-in"]
fn native_next_after_natural_completion_changes_slide() {
    let _ = preflight();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("prototypes/ooxml-controller/fixtures/long-animation.pptx");
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });
    const SID: u64 = 13_103;
    host.open(SID, &fixture, true, "", None, 480)
        .expect("PowerPoint worker must start");
    await_event(&rx, SID, "Ready natural-completion deck", |event| {
        matches!(event, PptEvent::Ready(2, _))
    });
    native_action_events(&host, &rx, SID, 21, NavAction::Next);
    std::thread::sleep(Duration::from_millis(4_500));
    host.native_action(SID, 22, NavAction::Next)
        .expect("Next after natural completion must be queued");
    await_event(&rx, SID, "Next after natural completion changes slide", |event| {
        matches!(event, PptEvent::Pos(2, 2))
    });
    stage87_close(&host, &rx, SID);
    host.shutdown();
}

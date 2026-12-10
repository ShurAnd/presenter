use super::*;

#[test]
fn navigation_uses_separate_priority_queue_ahead_of_preview_export() {
    let (host, normal, priority) = fake_host_split();
    host.current.store(1, Ordering::SeqCst);
    assert!(host.goto_checked(1, 88, 4).is_ok());
    assert!(host
        .preview_export(
            1,
            89,
            1,
            1920,
            1080,
            crate::materials::preview::PreviewImageFormat::Jpeg,
            std::path::Path::new("unused.jpg"),
        )
        .is_ok());
    assert!(matches!(
        priority.try_recv().unwrap(),
        Req::GotoChecked { gen: 1, request_id: 88, slide: 4 }
    ));
    assert!(matches!(
        normal.try_recv().unwrap(),
        Req::PreviewExport { request_id: 89, .. }
    ));
    assert!(priority.try_recv().is_err());
}

#[test]
fn host_queues_navigation_in_order_without_com() {
    let (host, rx) = fake_host();
    host.current.store(1, Ordering::SeqCst);
    host.next(); host.prev(); host.goto(7);
    assert!(host.activate(1, 5).is_ok());
    assert!(matches!(rx.try_recv().unwrap(), Req::Next));
    assert!(matches!(rx.try_recv().unwrap(), Req::Prev));
    assert!(matches!(rx.try_recv().unwrap(), Req::Goto(7)));
    assert!(matches!(rx.try_recv().unwrap(), Req::Activate { gen: 1, request_id: 5 }));
    assert!(rx.try_recv().is_err());
}

#[test]
fn host_checked_goto_carries_generation_operation_and_slide() {
    let (host, rx) = fake_host();
    host.current.store(7, Ordering::SeqCst);
    assert!(host.goto_checked(7, 88, 4).is_ok());
    assert!(matches!(
        rx.try_recv().unwrap(),
        Req::GotoChecked { gen: 7, request_id: 88, slide: 4 }
    ));
    assert!(host.goto_checked(6, 89, 5).is_err());
    assert!(rx.try_recv().is_err());
    assert!(activation_request_is_current(7, 7, 7));
    assert!(!activation_request_is_current(6, 7, 7));
    assert!(!activation_request_is_current(7, 6, 7));
    assert!(!activation_request_is_current(7, 7, 6));
}

#[test]
fn host_next_checked_carries_request_and_expected_steps() {
    let (host, rx) = fake_host();
    host.current.store(7, Ordering::SeqCst);
    assert!(host.next_checked(7, 88, 2).is_ok());
    assert!(matches!(
        rx.try_recv().unwrap(),
        Req::NextChecked { gen: 7, request_id: 88, expected_steps: 2 }
    ));
    assert!(host.next_checked(6, 89, 2).is_err());
    assert!(rx.try_recv().is_err());
}

#[test]
fn host_sends_media_cursor_and_zoom_parameters_unmodified() {
    let (host, rx) = fake_host();
    host.set_cursor(true);
    host.media("pause", 52);
    let zoom = PathBuf::from("test_zoom_5.jpg");
    host.export_zoom(5, 1800, &zoom);
    host.set_cursor(false);
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(4)));
    match rx.try_recv().unwrap() {
        Req::Media(action, id) => { assert_eq!(action, "pause"); assert_eq!(id, 52); }
        _ => panic!("expected media command"),
    }
    match rx.try_recv().unwrap() {
        Req::Zoom(page, width, path) => {
            assert_eq!((page, width), (5, 1800));
            assert_eq!(path, zoom);
        }
        _ => panic!("expected zoom command"),
    }
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(3)));
    assert!(!host.cursor.load(Ordering::SeqCst));
}

#[test]
fn host_lag_probe_is_none_until_show_is_active() {
    let host = Host::new(|_, _| {});
    let probe = host.lag_probe();
    assert_eq!(probe(), None);
    host.current.store(1, Ordering::SeqCst);
    assert_eq!(probe(), Some(0));
    host.waiting.store(u64::MAX, Ordering::SeqCst);
    assert_eq!(probe(), Some(0)); // saturating arithmetic on inconsistent clock
    host.current.store(0, Ordering::SeqCst);
    assert_eq!(probe(), None);
}

#[test]
fn host_monotonic_clock_is_nonzero() {
    let first = now_ms();
    let second = now_ms();
    assert!(first >= 1);
    assert!(second >= first);
}

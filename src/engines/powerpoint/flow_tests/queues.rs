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


#[test]
fn open_is_rejected_before_acceptance_when_priority_queue_is_full() {
    let (host, _normal, priority) = fake_host_split();
    for _ in 0..64 {
        host.post_priority_checked(Req::Next).unwrap();
    }
    host.current.store(77, Ordering::SeqCst);
    let error = host
        .open(78, Path::new("next.pptx"), false, "", None, 640)
        .expect_err("Open не должен сообщать Accepted при полной priority queue");
    assert!(error.contains("не принят"), "{error}");
    assert_eq!(host.current_generation(), 77);
    for _ in 0..64 {
        assert!(matches!(priority.try_recv(), Ok(Req::Next)));
    }
    assert!(priority.try_recv().is_err());
}

#[test]
fn close_queue_overflow_emits_close_failed_instead_of_losing_result() {
    let (events, event_rx) = mpsc::sync_channel(4);
    let host = Host::new(move |gen, event| {
        let _ = events.send((gen, event));
    });
    let (normal_tx, _normal_rx) = mpsc::sync_channel(1);
    let (priority_tx, priority_rx) = mpsc::sync_channel(1);
    priority_tx.try_send(Req::Next).unwrap();
    let (done_tx, done_rx) = mpsc::channel();
    drop(done_tx);
    *host.worker.lock().unwrap() = Some(Worker {
        tx: normal_tx,
        priority_tx,
        epoch: 1,
        done: done_rx,
    });
    host.current.store(42, Ordering::SeqCst);
    host.close();
    match event_rx.try_recv().unwrap() {
        (42, PptEvent::CloseFailed(error)) => assert!(error.contains("не принят")),
        _ => panic!("ожидался адресный CloseFailed"),
    }
    assert_eq!(host.current_generation(), 42);
    assert!(matches!(priority_rx.try_recv(), Ok(Req::Next)));
}

#[test]
fn shutdown_uses_priority_quit_when_normal_queue_is_full() {
    let host = Host::new(|_, _| {});
    let (normal_tx, normal_rx) = mpsc::sync_channel(1);
    normal_tx.try_send(Req::Next).unwrap();
    let (priority_tx, priority_rx) = mpsc::sync_channel(1);
    let (_done_tx, done_rx) = mpsc::sync_channel(1);
    *host.worker.lock().unwrap() = Some(Worker {
        tx: normal_tx,
        priority_tx,
        epoch: 1,
        done: done_rx,
    });
    let _done = host.stop_async().expect("есть worker");
    assert!(matches!(priority_rx.try_recv(), Ok(Req::Quit)));
    assert!(matches!(normal_rx.try_recv(), Ok(Req::Next)));
}

#[test]
fn stop_without_worker_does_not_confirm_live_generation_release() {
    let host = Host::new(|_, _| {});
    host.current.store(42, Ordering::SeqCst);
    let done = host.stop_async().expect("неподтверждённый release должен быть виден");
    assert!(matches!(
        done.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}


#[test]
fn normal_navigation_rejection_emits_error_but_cursor_remains_optional() {
    let (events, event_rx) = mpsc::sync_channel(4);
    let host = Host::new(move |gen, event| {
        let _ = events.send((gen, event));
    });
    let (normal_tx, normal_rx) = mpsc::sync_channel(1);
    normal_tx.try_send(Req::Prev).unwrap();
    let (priority_tx, _priority_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = mpsc::channel();
    drop(done_tx);
    *host.worker.lock().unwrap() = Some(Worker {
        tx: normal_tx,
        priority_tx,
        epoch: 1,
        done: done_rx,
    });
    host.current.store(42, Ordering::SeqCst);
    host.next();
    match event_rx.try_recv().unwrap() {
        (42, PptEvent::Error(error)) => assert!(error.contains("не принята")),
        _ => panic!("ожидался адресный Error"),
    }
    host.set_cursor(true);
    assert!(event_rx.try_recv().is_err());
    assert!(matches!(normal_rx.try_recv(), Ok(Req::Prev)));
}

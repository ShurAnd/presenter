use super::*;

#[test]
fn host_does_not_reopen_worker_for_commands_without_open() {
    let host = Host::new(|_, _| {});
    host.next(); host.prev(); host.goto(3); host.close();
    assert!(host.activate(3, 1).is_err(), "закрытый показ не активируется");
    assert!(host.activate(0, 2).is_err(), "нет канала — запрос не считается успешным");
    assert!(host.worker.lock().unwrap().is_none());
    assert_eq!(host.epoch.load(Ordering::SeqCst), 0);
}

#[test]
fn host_open_forwards_cursor_and_all_options() {
    let cases = [
        ("windowed_export_cursor", 72, "C:/presentations/demo.pptx", true, "DISPLAY1", Some("C:/presentations/slides-cache"), 800, true),
        ("windowed_without_export", 2, "deck.pptx", false, "", None, 480, false),
        ("second_monitor_export_cursor", 101, "event_deck.pptx", true, r"\\.\DISPLAY2", Some("cache/slides"), 1280, true),
        ("default_cursor_without_cache", 202, "no_cache.pptx", false, "", None, 900, false),
    ];
    for (case, sid, source, windowed, monitor, export, width, cursor) in cases {
        let (host, rx) = fake_host();
        let path = PathBuf::from(source);
        let slides = export.map(PathBuf::from);
        if cursor {
            host.set_cursor(true);
            assert!(matches!(rx.try_recv(), Ok(Req::Cursor(4))), "{case}: SetCursor");
        }
        host.open(sid, &path, windowed, monitor, slides.as_deref(), width).unwrap();
        assert_eq!(host.current.load(Ordering::SeqCst), sid, "{case}: generation");
        assert!(matches!(rx.try_recv(), Ok(Req::Cursor(cursor_code)) if cursor_code == if cursor { 4 } else { 3 }), "{case}: Open cursor");
        match rx.try_recv().unwrap() {
            Req::Open { sid: actual, path: sent_path, windowed: actual_windowed, monitor: actual_monitor, slides: sent_slides, width: actual_width, .. } => {
                assert_eq!(actual, sid, "{case}: show id");
                assert_eq!(sent_path, path, "{case}: source");
                assert_eq!(actual_windowed, windowed, "{case}: windowed");
                assert_eq!(actual_monitor, monitor, "{case}: monitor");
                assert_eq!(sent_slides.as_deref(), slides.as_deref(), "{case}: export path");
                assert_eq!(actual_width, width, "{case}: width");
            }
            _ => panic!("{case}: expected Open request"),
        }
        assert!(rx.try_recv().is_err(), "{case}: unexpected extra request");
    }
}

#[test]
fn stage9_host_show_close_then_open_reuses_fake_worker() {
    let (host, rx) = fake_host();
    host.current.store(12, Ordering::SeqCst);
    host.close();
    host.open(13, Path::new("second.pptx"), false, "", None, 640).unwrap();
    assert_eq!(host.current.load(Ordering::SeqCst), 13);
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(_)));
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(3)));
    assert!(matches!(rx.try_recv().unwrap(), Req::Open { sid: 13, .. }));
}

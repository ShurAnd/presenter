//! Stage 4: tests for the PowerPoint Host's actual dispatch and failure guards.
//! The worker is an in-memory channel; none of these tests start COM or PowerPoint.
use super::*;

fn fake_host() -> (Host, Receiver<Req>) {
    let host = Host::new(|_, _| {});
    let (tx, rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    drop(done_tx); // prevent Host::shutdown waiting four seconds
    *host.worker.lock().unwrap() = Some(Worker { tx: tx.clone(), priority_tx: tx, epoch: 1, done: done_rx });
    host.epoch.store(1, Ordering::SeqCst);
    (host, rx)
}

fn fake_host_split() -> (Host, Receiver<Req>, Receiver<Req>) {
    let host = Host::new(|_, _| {});
    let (tx, rx) = mpsc::channel();
    let (priority_tx, priority_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    drop(done_tx);
    *host.worker.lock().unwrap() = Some(Worker {
        tx: tx.clone(),
        priority_tx,
        epoch: 1,
        done: done_rx,
    });
    host.epoch.store(1, Ordering::SeqCst);
    (host, rx, priority_rx)
}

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
            crate::preview::PreviewImageFormat::Jpeg,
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
fn host_close_keeps_generation_until_confirmed_closed_event() {
    let (host, rx) = fake_host();
    host.current.store(71, Ordering::SeqCst);
    host.close();
    assert_eq!(host.current_generation(), 71, "до Closed локальный участник не освобождён");
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(71)));
    (host.on_event)(71, PptEvent::Closed);
    assert_eq!(host.current_generation(), 0);
    assert!(rx.try_recv().is_err(), "без активного показа Close не отправляется");
    assert!(host.worker.lock().unwrap().is_some(), "мост не завершается");
}

#[test]
fn host_close_of_stale_generation_does_not_clear_the_new_one() {
    let (host, rx) = fake_host();
    host.current.store(72, Ordering::SeqCst);
    (host.on_event)(71, PptEvent::Closed);
    assert_eq!(host.current.load(Ordering::SeqCst), 72, "старое Closed не сбрасывает новый показ");
    assert!(rx.try_recv().is_err());
}

#[test]
fn host_close_generation_addresses_old_show_without_changing_current_b() {
    let (host, rx) = fake_host();
    host.current.store(78, Ordering::SeqCst);
    host.close_generation(77);
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(77)));
    assert_eq!(host.current_generation(), 78, "Close A не меняет текущий B");
}

#[test]
fn host_close_retry_after_failed_keeps_generation_and_posts_again() {
    let (host, rx) = fake_host();
    host.current.store(73, Ordering::SeqCst);
    host.close();
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(73)));
    (host.on_event)(73, PptEvent::CloseFailed("busy".into()));
    assert_eq!(host.current_generation(), 73, "ошибка не считается освобождением");
    host.close();
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(73)), "повторный Close отправляется");
}

#[test]
fn host_close_with_no_presentation_sends_nothing() {
    let (host, rx) = fake_host();
    host.close();
    assert!(rx.try_recv().is_err());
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
fn host_restart_discards_stale_queue_without_killing_process() {
    let (host, rx) = fake_host();
    host.current.store(42, Ordering::SeqCst);
    host.waiting.store(1234, Ordering::SeqCst);
    host.next();
    host.restart(); // pid == 0; cannot terminate any Windows process
    assert_eq!(host.current.load(Ordering::SeqCst), 0);
    assert_eq!(host.waiting.load(Ordering::SeqCst), 0);
    assert!(host.worker.lock().unwrap().is_none());
    assert!(matches!(rx.try_recv().unwrap(), Req::Next));
    assert!(rx.try_recv().is_err());
}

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
fn host_async_stop_returns_completion_and_is_not_repeated() {
    let (host, _rx) = fake_host();
    let done = host.stop_async().expect("мост был запущен");
    // В fake_host отправитель done уже закрыт: завершение видно сразу.
    assert!(matches!(
        done.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
    assert!(host.stop_async().is_none(), "повторно ждать нечего");
}

#[test]
fn end_guard_emits_error_for_current_live_presentation() {
    let (event_tx, event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 5, done: done_rx });
    host.current.store(93, Ordering::SeqCst);
    let guard = EndGuard {
        _done: done_tx, epoch: 5,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(guard);
    assert!(host.worker.lock().unwrap().is_none());
    match event_rx.try_recv().unwrap() {
        (93, PptEvent::Error(message)) => assert!(message.contains("завершился")),
        _ => panic!("expected bridge-terminated event"),
    }
}

#[test]
fn end_guard_does_not_send_false_alarm_after_show_closed() {
    let (event_tx, event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 2, done: done_rx });
    // current = 0: no presentation is active
    let guard = EndGuard {
        _done: done_tx, epoch: 2,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(guard);
    assert!(host.worker.lock().unwrap().is_none());
    assert!(event_rx.try_recv().is_err());
}

#[test]
fn current_zero_without_release_does_not_confirm_shutdown() {
    let (event_tx, _event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (_worker_done_tx, worker_done_rx) = mpsc::channel();
    let (guard_done_tx, guard_done_rx) = mpsc::channel();
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 4, done: worker_done_rx });
    host.current.store(0, Ordering::SeqCst); // так делает restart()
    let guard = EndGuard {
        _done: guard_done_tx,
        epoch: 4,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(guard);
    assert!(
        !matches!(guard_done_rx.try_recv(), Ok(())),
        "restart/current == 0 не подтверждает освобождение COM"
    );
}

#[test]
fn end_guard_does_not_signal_success_without_confirmed_close() {
    let (event_tx, _event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (_worker_done_tx, worker_done_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 7, done: worker_done_rx });
    host.current.store(77, Ordering::SeqCst);
    let guard = EndGuard {
        _done: done_tx, epoch: 7,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(guard);
    assert!(
        done_rx.try_recv().is_err(),
        "ошибка закрытия не должна выглядеть как успешное завершение runtime"
    );
}

#[test]
fn end_guard_does_not_accept_release_of_previous_generation_for_new_show() {
    let (event_tx, _event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (_worker_done_tx, worker_done_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 9, done: worker_done_rx });
    host.current.store(78, Ordering::SeqCst);
    let guard = EndGuard {
        _done: done_tx, epoch: 9,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(guard);
    assert!(done_rx.try_recv().is_err(), "Closed A не подтверждает освобождение B");
}

#[test]
fn end_guard_ignores_stale_worker_after_restart() {
    let (event_tx, event_rx) = mpsc::channel();
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::channel();
    let (done_tx, _done_rx) = mpsc::channel();
    let (new_done_tx, new_done_rx) = mpsc::channel::<()>();
    drop(new_done_tx);
    *host.worker.lock().unwrap() = Some(Worker { tx: worker_tx.clone(), priority_tx: worker_tx, epoch: 3, done: new_done_rx });
    host.current.store(88, Ordering::SeqCst);
    let old_guard = EndGuard {
        _done: done_tx, epoch: 2,
        worker: Arc::downgrade(&host.worker),
        current: host.current.clone(),
        show_released: Arc::new(AtomicBool::new(false)),
        preview_released: Arc::new(AtomicBool::new(true)),
        on_event: host.on_event.clone(),
    };
    drop(old_guard);
    assert!(host.worker.lock().unwrap().is_some());
    assert!(event_rx.try_recv().is_err());
}

// Stage 8: inspect the exact requests the host would send, without starting COM.
#[test]
fn stage8_host_open_sends_cursor_and_all_open_parameters() {
    let (host, rx) = fake_host();
    let path = PathBuf::from("C:/presentations/demo.pptx");
    let slides = PathBuf::from("C:/presentations/slides-cache");
    host.set_cursor(true);
    assert!(matches!(rx.try_recv(), Ok(Req::Cursor(4))));
    host.open(72, &path, true, "DISPLAY1", Some(&slides), 800).unwrap();
    assert_eq!(host.current.load(Ordering::SeqCst), 72);
    assert!(matches!(rx.try_recv(), Ok(Req::Cursor(4))));
    match rx.try_recv().unwrap() {
        Req::Open { sid, path: sent_path, windowed, monitor, slides: sent_slides, width, .. } => {
            assert_eq!(sid, 72);
            assert_eq!(sent_path, path);
            assert!(windowed);
            assert_eq!(monitor, "DISPLAY1");
            assert_eq!(sent_slides, Some(slides));
            assert_eq!(width, 800);
        }
        _ => panic!("expected open request"),
    }
}

#[test]
fn stage8_host_open_without_slide_export_retains_none() {
    let (host, rx) = fake_host();
    let path = PathBuf::from("deck.pptx");
    host.open(2, &path, false, "", None, 480).unwrap();
    assert!(matches!(rx.try_recv(), Ok(Req::Cursor(3))));
    assert!(matches!(rx.try_recv(), Ok(Req::Open { sid: 2, windowed: false, slides: None, .. })));
}

#[test]
fn stage8_host_shutdown_sends_quit_and_discards_mock_worker() {
    let (host, rx) = fake_host();
    host.shutdown();
    assert!(host.worker.lock().unwrap().is_none());
    assert!(matches!(rx.try_recv(), Ok(Req::Quit)));
    assert!(rx.try_recv().is_err());
}


// Stage 9: a fake channel observes the real Host request sequencing.
#[test]
fn stage9_host_open_forwards_all_options_and_cursor_setting() {
    let (host, rx) = fake_host();
    host.set_cursor(true);
    let source = PathBuf::from("event_deck.pptx");
    let slides = PathBuf::from("cache/slides");
    host.open(101, &source, true, r"\\.\DISPLAY2", Some(&slides), 1280).unwrap();
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(4)));
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(4)));
    match rx.try_recv().unwrap() {
        Req::Open { sid, path, windowed, monitor, slides: cache, width, .. } => {
            assert_eq!(sid, 101);
            assert_eq!(path, source);
            assert!(windowed);
            assert_eq!(monitor, r"\\.\DISPLAY2");
            assert_eq!(cache.as_deref(), Some(slides.as_path()));
            assert_eq!(width, 1280);
        }
        _ => panic!("expected Open request"),
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn stage9_host_open_default_cursor_and_no_slide_cache() {
    let (host, rx) = fake_host();
    host.open(202, Path::new("no_cache.pptx"), false, "", None, 900).unwrap();
    assert!(matches!(rx.try_recv().unwrap(), Req::Cursor(3)));
    match rx.try_recv().unwrap() {
        Req::Open { sid, path, windowed, monitor, slides, width, .. } => {
            assert_eq!(sid, 202);
            assert_eq!(path, PathBuf::from("no_cache.pptx"));
            assert!(!windowed);
            assert!(monitor.is_empty());
            assert!(slides.is_none());
            assert_eq!(width, 900);
        }
        _ => panic!("expected Open request"),
    }
}

#[test]
fn stage9_host_shutdown_sends_quit_and_clears_worker() {
    let (host, rx) = fake_host();
    host.shutdown();
    assert!(host.worker.lock().unwrap().is_none());
    assert!(matches!(rx.try_recv().unwrap(), Req::Quit));
    host.shutdown(); // idempotent
    assert!(rx.try_recv().is_err());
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

#[test]
fn stage9_host_monotonic_clock_is_nonzero() {
    let first = now_ms();
    let second = now_ms();
    assert!(first >= 1);
    assert!(second >= first);
}

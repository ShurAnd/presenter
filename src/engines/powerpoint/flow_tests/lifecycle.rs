use super::*;

#[test]
fn host_close_keeps_generation_until_confirmed_closed_event() {
    let (host, rx) = fake_host();
    host.current.store(71, Ordering::SeqCst);
    host.close();
    assert_eq!(host.current_generation(), 71, "до Closed локальный участник не освобождён");
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(request) if request.generation == 71));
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
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(request) if request.generation == 77));
    assert_eq!(host.current_generation(), 78, "Close A не меняет текущий B");
}

#[test]
fn host_close_retry_after_failed_keeps_generation_and_posts_again() {
    let (host, rx) = fake_host();
    host.current.store(73, Ordering::SeqCst);
    host.close();
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(request) if request.generation == 73));
    (host.on_event)(73, PptEvent::CloseFailed("busy".into()));
    assert_eq!(host.current_generation(), 73, "ошибка не считается освобождением");
    host.close();
    assert!(matches!(rx.try_recv().unwrap(), Req::Close(request) if request.generation == 73), "повторный Close отправляется");
}

#[test]
fn host_close_with_no_presentation_sends_nothing() {
    let (host, rx) = fake_host();
    host.close();
    assert!(rx.try_recv().is_err());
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
    let (event_tx, event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::sync_channel(64);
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
    let (event_tx, event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::sync_channel(64);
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
    let (event_tx, _event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (_worker_done_tx, worker_done_rx) = mpsc::sync_channel(64);
    let (guard_done_tx, guard_done_rx) = mpsc::sync_channel(64);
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
    let (event_tx, _event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (_worker_done_tx, worker_done_rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::sync_channel(64);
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
    let (event_tx, _event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (_worker_done_tx, worker_done_rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::sync_channel(64);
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
    let (event_tx, event_rx) = mpsc::sync_channel(64);
    let host = Host::new(move |sid, ev| { let _ = event_tx.send((sid, ev)); });
    let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
    let (done_tx, _done_rx) = mpsc::sync_channel(64);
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

#[test]
fn host_shutdown_sends_quit_once_and_clears_worker() {
    let (host, rx) = fake_host();
    host.shutdown();
    assert!(host.worker.lock().unwrap().is_none());
    assert!(matches!(rx.try_recv(), Ok(Req::Quit)));
    host.shutdown();
    assert!(rx.try_recv().is_err(), "повторный Shutdown не создаёт второй Quit");
}

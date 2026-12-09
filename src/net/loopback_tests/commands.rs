use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_reconnect_updates_client_count() {
    let server = Sandbox::new().await;
    for attempt in 0..3 {
        let mut ws = server.connect(false).await;
        assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
        expect_clients(server.event().await, 1);
        ws.send(js(&C2S::Ping { ts: attempt })).await.unwrap();
        assert!(matches!(next_reply(&mut ws).await, S2C::Pong { ts } if ts == attempt));
        ws.close(None).await.unwrap();
        expect_clients(server.event().await, 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_real_client_sends_command_and_receives_state() {
    let server = Sandbox::new().await;
    let (tx, rx) = mpsc::channel();
    // В отличие от остальных сценариев здесь используется настоящий start_client,
    // но он подключается только к изолированному серверу этого теста.
    let client = start_client("127.0.0.1".into(), server.addr.port(),
        TEST_PASSWORD.into(), tx, || {});
    let mut connected = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::Connected) => { connected = true; break; }
            Ok(CliEvent::Closed(reason)) => panic!("клиент не подключился: {reason}"),
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("канал клиента закрыт"),
        }
    }
    assert!(connected, "таймаут подключения настоящего клиента");
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);

    client.send(CliReq::Cmd(Cmd::RestorePptFocus));
    assert!(matches!(server.event().await, SrvEvent::Cmd(Cmd::RestorePptFocus)));
    client.send(CliReq::Cmd(Cmd::RestoreStageFocus));
    assert!(matches!(server.event().await, SrvEvent::Cmd(Cmd::RestoreStageFocus)));
    let mut state = StateMsg::default();
    state.pages = 4;
    state.ppt_focus = PptFocus::Lost { window: "Office".into() };
    server.state.send_replace(serde_json::to_string(&S2C::State { state }).unwrap());
    let mut received = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::State(s)) => {
                assert_eq!(s.pages, 4);
                assert!(matches!(s.ppt_focus, PptFocus::Lost { .. }));
                received = true;
                break;
            }
            Ok(CliEvent::Closed(reason)) => panic!("соединение оборвалось: {reason}"),
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("канал клиента закрыт"),
        }
    }
    assert!(received, "клиент не получил состояние сервера");
    drop(client);
    expect_clients(server.event().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_three_clients_receive_independent_replies() {
    let server = Sandbox::new().await;
    let (mut a, mut b, mut c) = tokio::join!(
        server.connect(false), server.connect(false), server.connect(false)
    );
    let mut counts = Vec::new();
    let mut hellos = 0;
    for _ in 0..6 {
        match server.event().await {
            SrvEvent::Hello { .. } => hellos += 1,
            SrvEvent::Clients(n) => counts.push(n),
            _ => panic!("unexpected server event during connection"),
        }
    }
    counts.sort_unstable();
    assert_eq!(hellos, 3);
    assert_eq!(counts, [1, 2, 3]);

    for (ws, stamp) in [(&mut a, 11u64), (&mut b, 22), (&mut c, 33)] {
        ws.send(js(&C2S::Ping { ts: stamp })).await.unwrap();
        assert!(matches!(next_reply(ws).await, S2C::Pong { ts } if ts == stamp));
    }
    let (a_result, b_result, c_result) = tokio::join!(a.close(None), b.close(None), c.close(None));
    a_result.unwrap();
    b_result.unwrap();
    c_result.unwrap();
    let mut disconnects = Vec::new();
    for _ in 0..3 {
        match server.event().await {
            SrvEvent::Clients(n) => disconnects.push(n),
            _ => panic!("unexpected event during disconnection"),
        }
    }
    disconnects.sort_unstable();
    assert_eq!(disconnects, [0, 1, 2]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_bad_commands_and_unsolicited_binary_are_ignored() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(false).await;
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);
    ws.send(Message::text("[]")).await.unwrap();
    ws.send(Message::text(r#"{"t":"Cmd","cmd":{"c":"Missing"}}"#)).await.unwrap();
    ws.send(Message::binary(b"garbage".to_vec())).await.unwrap();
    ws.send(js(&C2S::Ping { ts: 23 })).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Pong { ts: 23 }));
    assert!(server.events.try_recv().is_err(), "invalid traffic must not emit a command");
    ws.close(None).await.unwrap();
    expect_clients(server.event().await, 0);
}

#[test]
fn publisher_does_not_notify_on_identical_state() {
    let (publisher, mut receiver, _, _) = test_publisher();
    let mut state = StateMsg::default();
    state.pages = 3;
    publisher.publish(&state);
    assert!(receiver.has_changed().unwrap());
    let first = receiver.borrow_and_update().clone();
    assert!(matches!(serde_json::from_str::<S2C>(&first).unwrap(), S2C::State { state } if state.pages == 3));
    publisher.publish(&state);
    assert!(!receiver.has_changed().unwrap(), "no repeated notification for same state");
    state.pages = 4;
    publisher.publish(&state);
    assert!(receiver.has_changed().unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_real_client_reports_server_disconnect() {
    // Dedicated fake peer disconnects cleanly after accepting an actual start_client.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (disconnect_tx, disconnect_rx) = oneshot::channel::<()>();
    let peer = tokio::spawn(async move {
        let (socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
        let hello = timeout(WAIT, ws.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(hello, Message::Text(_)));
        ws.send(js(&S2C::Welcome)).await.unwrap();
        disconnect_rx.await.unwrap();
        ws.close(None).await.unwrap();
    });
    let (tx, rx) = mpsc::channel();
    let client = start_client("127.0.0.1".into(), port, TEST_PASSWORD.into(), tx, || {});
    let mut connected = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::Connected) => { connected = true; break; }
            Ok(CliEvent::Closed(reason)) => panic!("client prematurely disconnected: {reason}"),
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("client event channel closed"),
        }
    }
    assert!(connected, "real client must connect to the local fake peer");
    disconnect_tx.send(()).unwrap();
    timeout(WAIT, peer).await.unwrap().unwrap();
    let mut disconnected = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::Closed(reason)) => {
                assert!(reason.contains("потеряно"), "unexpected disconnect reason: {reason}");
                disconnected = true;
                break;
            }
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("client event channel closed"),
        }
    }
    assert!(disconnected, "client must report loss of the server connection");
    drop(client);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_task_breaks_silent_connection_after_pongs_stop() {
    // Тихая смерть канала: сервер ответил на первый пинг и замолчал, НЕ закрывая TCP
    // (так выглядит пропавший Wi-Fi или закрытый NAT). Раньше клиент ждал, пока TCP
    // сдастся сам, — автопереподключение не начиналось минутами. Теперь молчание
    // дольше `silence` (здесь 800 мс) разрывает соединение самому — с этого события
    // и начинается переподключение.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = tokio::spawn(async move {
        let (socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
        let hello = timeout(WAIT, ws.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(hello, Message::Text(_)));
        ws.send(js(&S2C::Welcome)).await.unwrap();
        // Первый пинг — Pong, дальше читаем и молчим; соединение не закрываем.
        let mut answered = false;
        while let Some(Ok(msg)) = ws.next().await {
            let Message::Text(text) = msg else { continue };
            let Ok(C2S::Ping { ts }) = serde_json::from_str::<C2S>(text.as_str()) else { continue };
            if !answered {
                answered = true;
                ws.send(js(&S2C::Pong { ts })).await.unwrap();
            }
        }
    });
    let (req_tx, req_rx) = tokio::sync::mpsc::unbounded_channel::<CliReq>();
    let (ev_tx, _ev_rx) = mpsc::channel();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let ev = ev_tx.clone();
    // Тишина — 800 мс, чтобы не ждать боевые 10 с; пинги идут раз в 2 с.
    let task = tokio::spawn(async move {
        client_task("127.0.0.1".into(), port, TEST_PASSWORD.into(), req_rx, &ev, &wake,
            Duration::from_millis(800)).await
    });
    let reason = timeout(Duration::from_secs(6), task).await.unwrap().unwrap();
    assert!(reason.contains("не отвечает"), "тихое молчание должно разрывать соединение: {reason}");
    // Пока держим канал запросов живым — «отключились сами» не должно случиться.
    drop(req_tx);
    timeout(WAIT, peer).await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_server_breaks_silent_client_connection() {
    // Симметрия с клиентским разрывом тишины: клиент попинговал и замолчал, НЕ закрывая
    // TCP (тихая смерть канала глазами сервера). Раньше такое соединение висело до
    // переполнения TCP-буфера (Health каждые 2 с — это минуты) и портило счётчик «N кл.».
    // Теперь молчание дольше `silence` (здесь 800 мс) закрывается сервером: клиент видит
    // обрыв, счётчик возвращается к нулю.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (ev_tx, _ev_rx) = mpsc::channel();
    // Отправители держим живыми, иначе watch::Receiver::changed() завершится преждевременно.
    let (_state, state_rx) = watch::channel(String::new());
    let (_health, health_rx) = watch::channel(String::new());
    let (_thumbs, thumbs_rx) = watch::channel(Thumbs::default());
    let clients = Arc::new(AtomicUsize::new(0));
    let clients_after = clients.clone();
    let dir = std::env::temp_dir().join(format!(
        "presentator_test_silent_{}_{}", std::process::id(), unique_prefix()
    ));
    std::fs::create_dir_all(&dir).expect("временный каталог");
    let task_dir = dir.clone();
    let task = tokio::spawn(async move {
        let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        serve_client(stream, TEST_PASSWORD.to_string(), task_dir, state_rx, health_rx, thumbs_rx,
            &ev_tx, &wake, &clients, Duration::from_millis(800)).await;
    });
    let mut ws = timeout(WAIT, tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/", addr.port())))
        .await.expect("таймаут WebSocket").expect("подключение WebSocket").0;
    ws.send(js(&C2S::Hello {
        password: TEST_PASSWORD.into(), upload: false, version: "test".into(),
    })).await.expect("Hello");
    assert!(matches!(next_reply(&mut ws).await, S2C::Welcome), "авторизация тестового клиента");
    // Один пинг — включаем проверку тишины, дальше молчим и TCP не закрываем.
    ws.send(js(&C2S::Ping { ts: 1 })).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Pong { ts: 1 }));
    let mut closed = false;
    for _ in 0..100 {
        match timeout(Duration::from_millis(100), ws.next()).await {
            Ok(Some(Ok(_))) => continue, // лишних сообщений быть не должно, но пропустим
            Ok(Some(Err(_))) | Ok(None) | Err(_) => { closed = true; break; }
        }
    }
    assert!(closed, "сервер должен закрыть молчащее соединение сам");
    timeout(WAIT, task).await.unwrap().unwrap();
    assert_eq!(clients_after.load(Ordering::SeqCst), 0, "счётчик клиентов должен вернуться к нулю");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stage19_older_server_state_has_no_remote_pdf_capability() {
    let state: StateMsg = serde_json::from_str(r#"{"items":[],"active":7,"page":0,"pages":1}"#).unwrap();
    assert_eq!(state.pdf_engine, None);
    assert_eq!(state.pdf_engine_error, None);
    assert_eq!(state.ppt_focus, PptFocus::Unknown);
}

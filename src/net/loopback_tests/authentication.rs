use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_rejects_wrong_password_without_counting_client() {
    let server = Sandbox::new().await;
    let mut ws = server.connect_raw().await;
    ws.send(js(&C2S::Hello {
        password: "wrong".into(), upload: false, version: "test".into(),
    })).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::Denied { reason } => assert!(reason.contains("пароль")),
        _ => panic!("неверный пароль должен отклоняться"),
    }
    assert!(server.events.try_recv().is_err(), "запрещённый клиент не должен считаться подключённым");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_rejects_command_before_authentication() {
    let server = Sandbox::new().await;
    let mut ws = server.connect_raw().await;
    ws.send(js(&C2S::Cmd { cmd: Cmd::Clear })).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Denied { .. }));
    assert!(server.events.try_recv().is_err(), "команда до авторизации не должна исполняться");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_accepts_legacy_hello_and_forwards_commands() {
    let server = Sandbox::new().await;
    let mut ws = server.connect_raw().await;
    // Старый клиент не отправляет version и upload.
    ws.send(Message::text(format!(r#"{{"t":"Hello","password":"{}"}}"#, TEST_PASSWORD)))
        .await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Welcome));
    match server.event().await {
        SrvEvent::Hello { version } => assert_eq!(version, ""),
        _ => panic!("ожидался Hello от старого клиента"),
    }
    expect_clients(server.event().await, 1);
    ws.send(js(&C2S::Cmd { cmd: Cmd::GoTo { page: 7 } })).await.unwrap();
    match server.event().await {
        SrvEvent::Cmd(Cmd::GoTo { page }) => assert_eq!(page, 7),
        _ => panic!("сервер не передал команду GoTo"),
    }
    ws.send(js(&C2S::Ping { ts: u64::MAX - 42 })).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::Pong { ts } => assert_eq!(ts, u64::MAX - 42),
        _ => panic!("сервер не ответил на Ping"),
    }
    ws.close(None).await.unwrap();
    expect_clients(server.event().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_rejects_short_upload_and_deletes_partial_file() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "short.pdf".into(), size: 7, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"123".to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadErr { name, msg } => {
            assert_eq!(name, "short.pdf");
            assert!(msg.contains("3") && msg.contains("7"));
        }
        _ => panic!("сервер обязан отклонить укороченный файл"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0);
    assert!(server.events.try_recv().is_err(), "неполный файл не должен попадать в список");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_invalid_json_does_not_disconnect_authorized_client() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(false).await;
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);
    ws.send(Message::text("not json")).await.unwrap();
    ws.send(js(&C2S::Ping { ts: 1984 })).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Pong { ts: 1984 }));
    assert!(server.events.try_recv().is_err(), "некорректный JSON не должен создавать команду");
    ws.close(None).await.unwrap();
    expect_clients(server.event().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage10_wrong_password_cannot_create_files_or_publish_events() {
    let server = Sandbox::new().await;
    let mut ws = server.connect_raw().await;
    ws.send(js(&C2S::Hello {
        password: "incorrect-password".into(), upload: true, version: "stage10".into(),
    })).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::Denied { .. }));
    // Deliberately do not send another frame after Denied: the server has closed
    // the authenticated session; the observable security guarantee is no file/event.
    assert!(server.events.try_recv().is_err(), "wrong password must not produce events");
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0,
        "wrong password must not touch the uploads directory");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage11_zero_length_upload_rejects_bytes_but_accepts_real_empty_file() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "not_empty.bin".into(), size: 0, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"x".to_vec())).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await,
        S2C::UploadErr { name, .. } if name == "not_empty.bin"));
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0);
    assert!(server.events.try_recv().is_err());

    ws.send(js(&C2S::UploadBegin {
        name: "empty.bin".into(), size: 0, background: false,
    })).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await,
        S2C::UploadOk { name } if name == "empty.bin"));
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, "empty.bin");
            assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        }
        _ => panic!("empty file should be successfully published"),
    }
    ws.close(None).await.unwrap();
}

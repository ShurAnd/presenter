use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_publishes_state_and_binary_thumbnails() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(false).await;
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);

    let mut state = StateMsg::default();
    state.active = Some(8);
    state.page = 2;
    state.pages = 11;
    state.ppt_focus = PptFocus::Lost { window: "Update".into() };
    server.state.send_replace(serde_json::to_string(&S2C::State { state }).unwrap());
    match next_reply(&mut ws).await {
        S2C::State { state } => {
            assert_eq!((state.active, state.page, state.pages), (Some(8), 2, 11));
            assert!(matches!(state.ppt_focus, PptFocus::Lost { .. }));
        }
        _ => panic!("сервер не отправил актуальное состояние"),
    }

    server.thumbs.send_replace(Arc::new(vec![(8, 2, Arc::new(b"jpegdata".to_vec()))]));
    let Message::Binary(frame) = next_message(&mut ws).await else {
        panic!("ожидалась бинарная миниатюра");
    };
    assert_eq!(parse_thumb(&frame), Some((8, 2, &b"jpegdata"[..])));
    ws.close(None).await.unwrap();
    expect_clients(server.event().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_upload_only_sanitizes_name_and_preserves_bytes() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    let body = b"PDF_TEST_123";
    ws.send(js(&C2S::UploadBegin {
        name: "deck:2026?.pdf".into(), size: body.len() as u64, background: false,
    })).await.unwrap();
    ws.send(Message::binary(body.to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadOk { name } => assert_eq!(name, "deck_2026_.pdf"),
        _ => panic!("сервер не подтвердил целую загрузку"),
    }
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, "deck_2026_.pdf");
            assert!(path.starts_with(&server.dir));
            assert_eq!(std::fs::read(path).unwrap(), body.to_vec());
        }
        _ => panic!("ожидалось событие загруженного файла"),
    }
    assert!(server.events.try_recv().is_err(), "загрузчик не должен считаться управляющим клиентом");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_background_upload_uses_background_event() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "wallpaper.png".into(), size: 3, background: true,
    })).await.unwrap();
    ws.send(Message::binary(b"abc".to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::UploadOk { .. }));
    match server.event().await {
        SrvEvent::Background { name, path } => {
            assert_eq!(name, "wallpaper.png");
            assert_eq!(std::fs::read(path).unwrap(), b"abc".to_vec());
        }
        _ => panic!("фоновое изображение должно иметь отдельный тип события"),
    }
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_new_client_gets_prepublished_state_and_thumbnails() {
    let server = Sandbox::new().await;
    let mut state = StateMsg::default();
    state.active = Some(515);
    state.page = 3;
    state.pages = 9;
    server.state.send_replace(serde_json::to_string(&S2C::State { state }).unwrap());
    server.thumbs.send_replace(Arc::new(vec![(515, 3, Arc::new(b"slide".to_vec()))]));

    let mut ws = server.connect(false).await;
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);
    match next_reply(&mut ws).await {
        S2C::State { state } => assert_eq!((state.active, state.page, state.pages), (Some(515), 3, 9)),
        _ => panic!("new client must receive the current state"),
    }
    match next_message(&mut ws).await {
        Message::Binary(frame) => assert_eq!(parse_thumb(&frame), Some((515, 3, &b"slide"[..]))),
        _ => panic!("new client must receive the current thumbnail"),
    }
    ws.close(None).await.unwrap();
    expect_clients(server.event().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_aborted_upload_removes_partial_file() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "interrupted.pdf".into(), size: 100, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"half".to_vec())).await.unwrap();

    // Wait until the partial file is actually created; otherwise an empty
    // directory could make this test falsely pass before the server processes it.
    let mut observed_partial = false;
    for _ in 0..500 {
        if std::fs::read_dir(&server.dir).unwrap().next().is_some() {
            observed_partial = true;
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert!(observed_partial, "server did not start receiving the upload");
    ws.close(None).await.unwrap();
    let mut removed = false;
    for _ in 0..500 {
        if std::fs::read_dir(&server.dir).unwrap().next().is_none() {
            removed = true;
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert!(removed, "partial file must be deleted when upload is interrupted");
    assert!(server.events.try_recv().is_err(), "incomplete upload must not emit File");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_multichunk_upload_preserves_full_content() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    let bytes: Vec<u8> = (0..(CHUNK * 2 + 17)).map(|i| (i % 251) as u8).collect();
    ws.send(js(&C2S::UploadBegin {
        name: "chunks.pdf".into(), size: bytes.len() as u64, background: false,
    })).await.unwrap();
    for chunk in bytes.chunks(CHUNK) {
        ws.send(Message::binary(chunk.to_vec())).await.unwrap();
    }
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::UploadOk { name } if name == "chunks.pdf"));
    match server.event().await {
        SrvEvent::File { path, name } => {
            assert_eq!(name, "chunks.pdf");
            assert_eq!(std::fs::read(path).unwrap(), bytes);
        }
        _ => panic!("complete upload must emit File"),
    }
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_empty_upload_is_accepted_without_fake_bytes() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "empty.pdf".into(), size: 0, background: false,
    })).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await, S2C::UploadOk { name } if name == "empty.pdf"));
    match server.event().await {
        SrvEvent::File { path, .. } => assert_eq!(std::fs::metadata(path).unwrap().len(), 0),
        _ => panic!("empty upload must generate a file event"),
    }
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_concurrent_uploads_use_unique_paths() {
    let server = Sandbox::new().await;
    let (mut a, mut b) = tokio::join!(server.connect(true), server.connect(true));
    for (ws, data) in [(&mut a, &b"first"[..]), (&mut b, &b"second"[..])] {
        ws.send(js(&C2S::UploadBegin {
            name: "same-name.pdf".into(), size: data.len() as u64, background: false,
        })).await.unwrap();
        ws.send(Message::binary(data.to_vec())).await.unwrap();
        ws.send(js(&C2S::UploadEnd)).await.unwrap();
    }
    assert!(matches!(next_reply(&mut a).await, S2C::UploadOk { .. }));
    assert!(matches!(next_reply(&mut b).await, S2C::UploadOk { .. }));
    let mut paths = Vec::new();
    let mut contents = Vec::new();
    for _ in 0..2 {
        match server.event().await {
            SrvEvent::File { path, name } => {
                assert_eq!(name, "same-name.pdf");
                contents.push(std::fs::read(&path).unwrap());
                paths.push(path);
            }
            _ => panic!("each uploaded file must create one event"),
        }
    }
    assert_ne!(paths[0], paths[1], "equal original filenames must not overwrite each other");
    contents.sort();
    assert_eq!(contents, [b"first".to_vec(), b"second".to_vec()]);
    a.close(None).await.unwrap();
    b.close(None).await.unwrap();
}

#[test]
fn publisher_thumbnails_notify_only_when_keys_change() {
    let (publisher, _, mut receiver, _) = test_publisher();
    publisher.publish_thumbs(vec![(4, 1, Arc::new(b"jpg1".to_vec()))]);
    assert!(receiver.has_changed().unwrap());
    assert_eq!(receiver.borrow_and_update().len(), 1);
    publisher.publish_thumbs(vec![(4, 1, Arc::new(b"jpg2".to_vec()))]);
    assert!(!receiver.has_changed().unwrap(), "same slide keys should not re-publish thumbnails");
    publisher.publish_thumbs(vec![(4, 2, Arc::new(b"jpg3".to_vec()))]);
    assert!(receiver.has_changed().unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_real_uploader_reports_missing_file() {
    let server = Sandbox::new().await;
    let (tx, rx) = mpsc::channel();
    let uploader = start_uploader("127.0.0.1".into(), server.addr.port(),
        TEST_PASSWORD.into(), tx, || {});
    let missing = server.dir.join("file_does_not_exist.pdf");
    uploader.send(missing);
    let mut failed = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::UploadErr { name, msg }) => {
                assert_eq!(name, "file_does_not_exist.pdf");
                assert!(!msg.is_empty());
                failed = true;
                break;
            }
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("uploader event channel closed"),
        }
    }
    assert!(failed, "real uploader must report the missing local file");
    assert!(server.events.try_recv().is_err(), "failed upload must not create server File event");
    drop(uploader);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_real_uploader_sends_file_and_progress() {
    let server = Sandbox::new().await;
    let source = server.dir.join("source_fixture.bin");
    let payload = b"client-uploader-fixture";
    std::fs::write(&source, payload).unwrap();
    let (tx, rx) = mpsc::channel();
    let uploader = start_uploader("127.0.0.1".into(), server.addr.port(),
        TEST_PASSWORD.into(), tx, || {});
    uploader.send(source);
    let mut progress = false;
    let mut uploaded = false;
    for _ in 0..500 {
        match rx.try_recv() {
            Ok(CliEvent::Progress { sent, total, .. }) => {
                assert_eq!((sent, total), (payload.len() as u64, payload.len() as u64));
                progress = true;
            }
            Ok(CliEvent::UploadOk(name)) => {
                assert_eq!(name, "source_fixture.bin");
                uploaded = true;
                break;
            }
            Ok(CliEvent::UploadErr { msg, .. }) => panic!("unexpected upload error: {msg}"),
            Ok(_) | Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            Err(TryRecvError::Disconnected) => panic!("uploader event channel closed"),
        }
    }
    assert!(progress && uploaded, "uploader must emit progress and final confirmation");
    match server.event().await {
        SrvEvent::File { path, name } => {
            assert_eq!(name, "source_fixture.bin");
            assert_eq!(std::fs::read(path).unwrap(), payload);
        }
        _ => panic!("real uploader must create server File event"),
    }
    drop(uploader);
}

/// Regression: rejected oversized frames must never be stored or published.
/// Uses the real WebSocket server and inspects the actual upload directory.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn known_issue_upload_must_not_exceed_declared_size_on_disk() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "extra.pdf".into(), size: 2, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"too-many-bytes".to_vec())).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadErr { name, msg } => {
            assert_eq!(name, "extra.pdf");
            assert!(msg.contains("2") && msg.contains("размер"), "reason: {msg}");
        }
        other => panic!("overlong frame must be rejected before writing: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0,
        "oversized upload must leave no file on disk");
    assert!(server.events.try_recv().is_err(), "rejected upload must not be published");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage10_failed_upload_does_not_poison_next_upload_on_same_connection() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;

    // First transaction is malformed (shorter than declared). Must fail and clean up.
    ws.send(js(&C2S::UploadBegin {
        name: "incomplete.pdf".into(), size: 9, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"bad".to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadErr { name, .. } => assert_eq!(name, "incomplete.pdf"),
        other => panic!("expected upload rejection, got {other:?}"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0,
        "failed upload must be removed before the next transaction");
    assert!(server.events.try_recv().is_err(), "failed upload must not be published");

    // Recover without disconnecting. This uses the same live WebSocket server.
    let valid_bytes = b"recovered document payload";
    ws.send(js(&C2S::UploadBegin {
        name: "recovered.pdf".into(), size: valid_bytes.len() as u64, background: false,
    })).await.unwrap();
    ws.send(Message::binary(valid_bytes.to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadOk { name } => assert_eq!(name, "recovered.pdf"),
        other => panic!("expected recovery to succeed, got {other:?}"),
    }
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, "recovered.pdf");
            assert!(path.starts_with(&server.dir));
            assert_eq!(std::fs::read(path).unwrap(), valid_bytes);
        }
        _ => panic!("recovered upload must publish a real file event"),
    }
    assert!(server.events.try_recv().is_err(), "unexpected extra file event");
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 1,
        "only the successfully uploaded file should remain");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage10_path_traversal_upload_is_sanitized_and_confined_to_test_directory() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    let payload = b"inside sandbox only";
    ws.send(js(&C2S::UploadBegin {
        name: r"..\..\../../external.pdf".into(), size: payload.len() as u64,
        background: false,
    })).await.unwrap();
    ws.send(Message::binary(payload.to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    let sanitized = match next_reply(&mut ws).await {
        S2C::UploadOk { name } => name,
        other => panic!("expected sanitized upload, got {other:?}"),
    };
    assert!(!sanitized.contains('/') && !sanitized.contains('\\') && !sanitized.contains(':'),
        "server must strip path separators: {sanitized:?}");
    assert!(std::path::Path::new(&sanitized).components().count() == 1,
        "sanitized name must be one file component");
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, sanitized);
            assert_eq!(path.parent(), Some(server.dir.as_path()),
                "upload must remain immediately under the isolated server directory");
            assert_eq!(std::fs::read(path).unwrap(), payload);
        }
        _ => panic!("successful upload must publish the actual file location"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 1);
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage11_overrun_on_second_chunk_aborts_and_recovers_on_same_socket() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;

    ws.send(js(&C2S::UploadBegin {
        name: "multi.pdf".into(), size: 5, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"1234".to_vec())).await.unwrap();
    ws.send(Message::binary(b"56".to_vec())).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadErr { name, msg } => {
            assert_eq!(name, "multi.pdf");
            assert!(msg.contains("размер"), "unexpected error: {msg}");
        }
        other => panic!("second chunk exceeded declared quota: {other:?}"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0);
    assert!(server.events.try_recv().is_err());

    // UploadEnd from the rejected transaction must not affect the next one.
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    let payload = b"working again";
    ws.send(js(&C2S::UploadBegin {
        name: "valid.pdf".into(), size: payload.len() as u64, background: false,
    })).await.unwrap();
    ws.send(Message::binary(payload.to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await,
        S2C::UploadOk { name } if name == "valid.pdf"));
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, "valid.pdf");
            assert_eq!(std::fs::read(path).unwrap(), payload);
        }
        _ => panic!("expected only valid upload event"),
    }
    assert!(server.events.try_recv().is_err());
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage11_repeated_upload_begin_deletes_old_partial_file() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;

    ws.send(js(&C2S::UploadBegin {
        name: "abandoned.pdf".into(), size: 8, background: false,
    })).await.unwrap();
    ws.send(Message::binary(b"123".to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadBegin {
        name: "replacement.pdf".into(), size: 4, background: false,
    })).await.unwrap();
    match next_reply(&mut ws).await {
        S2C::UploadErr { name, msg } => {
            assert_eq!(name, "abandoned.pdf");
            assert!(msg.contains("UploadBegin"), "cancellation reason: {msg}");
        }
        other => panic!("replacing transfer must cancel old one: {other:?}"),
    }
    ws.send(Message::binary(b"done".to_vec())).await.unwrap();
    ws.send(js(&C2S::UploadEnd)).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await,
        S2C::UploadOk { name } if name == "replacement.pdf"));
    match server.event().await {
        SrvEvent::File { name, path } => {
            assert_eq!(name, "replacement.pdf");
            assert_eq!(path.parent(), Some(server.dir.as_path()));
            assert_eq!(std::fs::read(path).unwrap(), b"done");
        }
        _ => panic!("replacement must be the only published file"),
    }
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 1,
        "repeated UploadBegin must not leak the abandoned file");
    assert!(server.events.try_recv().is_err());
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage11_oversize_background_upload_does_not_publish_background_event() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(true).await;
    ws.send(js(&C2S::UploadBegin {
        name: "background.png".into(), size: 1, background: true,
    })).await.unwrap();
    ws.send(Message::binary(b"PNG".to_vec())).await.unwrap();
    assert!(matches!(next_reply(&mut ws).await,
        S2C::UploadErr { name, .. } if name == "background.png"));
    assert_eq!(std::fs::read_dir(&server.dir).unwrap().count(), 0);
    assert!(server.events.try_recv().is_err(), "bad background must not be applied");
    ws.close(None).await.unwrap();
}

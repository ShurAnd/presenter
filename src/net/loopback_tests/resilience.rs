use super::*;

#[test]
fn publisher_health_updates_are_serialized() {
    let (publisher, _, _, mut receiver) = test_publisher();
    let publish = publisher.health_publisher();
    let mut health = HealthInfo::default();
    health.ui_ok = true;
    health.cpu = 18.5;
    publish(&health);
    assert!(receiver.has_changed().unwrap());
    let json = receiver.borrow_and_update().clone();
    match serde_json::from_str::<S2C>(&json).unwrap() {
        S2C::Health { health: received } => assert_eq!(received, health),
        _ => panic!("health publisher must send a Health message"),
    }
}

/// Optional, limited load test. Not run by ordinary `cargo test`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "run explicitly with cargo test stress_loopback_ -- --ignored --nocapture"]
async fn stress_loopback_repeated_connect_and_ping() {
    let server = Sandbox::new().await;
    for count in 0..50u64 {
        let mut ws = server.connect(false).await;
        assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
        expect_clients(server.event().await, 1);
        ws.send(js(&C2S::Ping { ts: count })).await.unwrap();
        assert!(matches!(next_reply(&mut ws).await, S2C::Pong { ts } if ts == count));
        ws.close(None).await.unwrap();
        expect_clients(server.event().await, 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage19_loopback_focus_and_pdf_settings_roundtrip() {
    let server = Sandbox::new().await;
    let mut ws = server.connect(false).await;
    assert!(matches!(server.event().await, SrvEvent::Hello { .. }));
    expect_clients(server.event().await, 1);

    for focus in [
        PptFocus::Lost { window: "Server Office".into() },
        PptFocus::Restoring { window: "Server Office".into() },
        PptFocus::RestoreFailed { window: "Server Office".into() },
        PptFocus::Ok,
    ] {
        let state = StateMsg {
            active: Some(55), ppt_focus: focus.clone(),
            pdf_engine: Some("hayro".into()),
            pdf_engine_error: Some("server PDFium unavailable".into()),
            ..Default::default()
        };
        server.state.send_replace(serde_json::to_string(&S2C::State { state }).unwrap());
        match next_reply(&mut ws).await {
            S2C::State { state } => {
                assert_eq!(state.ppt_focus, focus);
                assert_eq!(state.pdf_engine.as_deref(), Some("hayro"));
                assert_eq!(state.pdf_engine_error.as_deref(), Some("server PDFium unavailable"));
            }
            _ => panic!("expected server state"),
        }
    }
    ws.send(js(&C2S::Cmd { cmd: Cmd::RestoreFocus })).await.unwrap();
    assert!(matches!(server.event().await, SrvEvent::Cmd(Cmd::RestoreFocus)));
    ws.send(js(&C2S::Cmd { cmd: Cmd::SetPdfEngine { engine: "pdfium".into() } })).await.unwrap();
    assert!(matches!(server.event().await,
        SrvEvent::Cmd(Cmd::SetPdfEngine { engine }) if engine == "pdfium"));
    ws.close(None).await.unwrap();
}

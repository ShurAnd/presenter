use super::*;

    #[test]
    fn only_capable_agents_count_in_denominator() {
        let root = scratch("unsupported");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"x").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (ctrl_tx, _ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, _data_rx) = tokio::sync::mpsc::channel(8);
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: "old-agent".into(),
            session_id: 9,
            file_transfer: false,
            raster_slides: false,
            resume_transfer: false,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: tokio::sync::mpsc::unbounded_channel().0, reset: tokio::sync::mpsc::unbounded_channel().0, session_id: 9 },
        });
        std::thread::sleep(Duration::from_millis(200));
        let snap = handle.snapshot();
        assert_eq!(snap.capable_agents, 0);
        assert_eq!(snap.unsupported_agents, 1);
        assert_eq!(snap.files.get("i:1").unwrap().total, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_material_stops_tracking_without_touching_other_files() {
        let root = scratch("remove");
        let a = root.join("a.pptx");
        let b = root.join("b.pdf");
        std::fs::write(&a, b"aaa").unwrap();
        std::fs::write(&b, b"bbb").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.pptx".into(), path: a.clone() },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b.clone() },
        ]);
        std::thread::sleep(Duration::from_millis(200));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "a.pptx".into(),
            path: a,
        }]);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if !snap.files.contains_key("i:2") {
                assert_eq!(snap.files.len(), 1);
                break;
            }
            assert!(Instant::now() < deadline, "удалённый материал остался: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_response_is_rejected_if_source_changed_after_offer() {
        let root = scratch("cached_stale");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"one").unwrap();
        let old_sha = crate::fleet::transfer::hex(&Sha256::digest(b"one"));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer v1");
        let id = match offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => {
                assert_eq!(file.sha256, old_sha);
                transfer_id
            }
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        // Cached приходит уже после изменения источника: старую копию нельзя
        // объявлять готовой для нового содержимого.
        std::fs::write(&file, b"version two is longer").unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult { transfer_id: id, result: FileOfferResult::Cached },
        });
        let new_sha = crate::fleet::transfer::hex(&Sha256::digest(b"version two is longer"));
        let new_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer v2");
        let (new_id, offered_sha) = match new_offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(offered_sha, new_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult { transfer_id: new_id, result: FileOfferResult::Cached },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

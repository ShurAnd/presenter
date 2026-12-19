use super::*;

    #[test]
    fn known_material_survives_offline_and_reconnect_until_reverified() {
        let root = scratch("known_offline");
        let file = root.join("deck.pptx");
        let data = vec![9u8; 4096];
        std::fs::write(&file, &data).unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let mut receivers = Vec::new();
        let mut data_receivers = Vec::new();
        for index in 0..24usize {
            let (ctrl, data_rx, _cancel) = agent_online_named(
                &handle,
                &format!("agent-{index}"),
                index as u64 + 1,
                true,
                true,
            );
            receivers.push(ctrl);
            data_receivers.push(data_rx);
        }
        for _ in 0..8 {
            let (index, transfer_id) = next_offer(&mut receivers, Duration::from_secs(5))
                .expect("FileOffer");
            let _ = handle.sender().send(Input::Response {
                agent_id: format!("agent-{index}"),
                session_id: index as u64 + 1,
                response: TransferResponse::OfferResult {
                    transfer_id,
                    result: FileOfferResult::Cached,
                },
            });
        }
        let snap = wait_ready_count(&handle, "i:1", 8);
        assert_eq!(snap.capable_agents, 24);
        assert_eq!(snap.known_agents, 24);
        assert_eq!(snap.files["i:1"].total, 24);
        assert_eq!(snap.files["i:1"].known, 8);
        assert_eq!(snap.files["i:1"].online, 24);
        // Остальные предложения в тесте не подтверждаем: сначала проверяем
        // стабильную индикацию при двух offline, затем освобождаем слоты
        // планировщика и проверяем возврат одного Agent.
        let _ = handle.sender().send(Input::AgentOffline {
            agent_id: "agent-0".into(),
            session_id: 1,
        });
        let _ = handle.sender().send(Input::AgentOffline {
            agent_id: "agent-1".into(),
            session_id: 2,
        });
        std::thread::sleep(Duration::from_millis(150));
        let snap = handle.snapshot();
        assert_eq!(snap.capable_agents, 24, "offline не уменьшает выбранную базу");
        assert_eq!(snap.online_agents, 22);
        assert_eq!(snap.files["i:1"].known, 8, "полученное ранее не теряется");
        assert_eq!(snap.files["i:1"].ready, 6, "готовность текущей сессии отдельно");
        assert_eq!(
            snap.materials["i:1"].agents["agent-0"],
            MaterialAgentStatus {
                known: true,
                ready: false,
                online: false,
                recheck: false,
                error: None
            }
        );

        for index in 0..24u64 {
            let _ = handle.sender().send(Input::AgentOffline {
                agent_id: format!("agent-{index}"),
                session_id: if index == 0 { 1 } else if index == 1 { 2 } else { index + 1 },
            });
        }
        std::thread::sleep(Duration::from_millis(150));
        let snap = handle.snapshot();
        assert_eq!(snap.files["i:1"].known, 8, "known переживает полный offline");
        assert_eq!(snap.files["i:1"].ready, 0);
        assert_eq!(snap.online_agents, 0);

        // Возврат с новым session_id: историческое наличие остаётся, готовность
        // появляется только после нового Cached.
        let (ctrl, _data, _cancel) = agent_online_named(&handle, "agent-0", 100, true, true);
        receivers[0] = ctrl;
        std::thread::sleep(Duration::from_millis(150));
        let snap = handle.snapshot();
        assert_eq!(snap.files["i:1"].known, 8);
        assert_eq!(snap.files["i:1"].ready, 0);
        assert_eq!(snap.online_agents, 1);
        assert_eq!(snap.files["i:1"].recheck, 0, "активная повторная проверка не считается unsynced");
        let offer = recv_tokio(&mut receivers[0], Duration::from_secs(5))
            .expect("повторный FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-0".into(),
            session_id: 100,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready_count(&handle, "i:1", 1);
        assert_eq!(snap.files["i:1"].known, 8);
        assert_eq!(snap.files["i:1"].recheck, 0);

        // Устаревший ответ старой сессии не меняет индикацию.
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-1".into(),
            session_id: 2,
            response: TransferResponse::OfferResult {
                transfer_id: 999_999,
                result: FileOfferResult::Cached,
            },
        });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(handle.snapshot().files["i:1"].ready, 1);

        // AgentRemoved освобождает историческое состояние.
        let _ = handle.sender().send(Input::AgentRemoved {
            agent_id: "agent-0".into(),
        });
        std::thread::sleep(Duration::from_millis(100));
        let snap = handle.snapshot();
        assert_eq!(snap.capable_agents, 23);
        assert_eq!(snap.known_agents, 23);
        assert_eq!(snap.files["i:1"].known, 7);
        assert!(!snap.materials["i:1"].agents.contains_key("agent-0"));
        drop(data_receivers);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retry_repeats_only_failed_material_and_clears_error() {
        let root = scratch("retry");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"retry payload").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let first = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let first_id = match first {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: first_id,
                result: FileOfferResult::Rejected("кэш заполнен".into()),
            },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            let st = snap.files.get("i:1").expect("material");
            if st.failed == 1 && snap.errors > 0 {
                break;
            }
            assert!(Instant::now() < deadline, "ошибка не появилась: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.retry();
        let second = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("повторный FileOffer");
        let second_id = match second {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(second_id, first_id);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: second_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        // Повторное нажатие не должно предлагать уже готовый материал.
        let _ = handle.retry();
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(400)).is_none());
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retry_while_agent_busy_queues_failed_material() {
        let root = scratch("retry_busy");
        let a = root.join("a.pptx");
        let b = root.join("b.pdf");
        std::fs::write(&a, b"file a").unwrap();
        std::fs::write(&b, b"file b").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.pptx".into(), path: a },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b },
        ]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let a_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A");
        let (a_id, a_sha) = match a_offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: a_id,
                result: FileOfferResult::Rejected("кэш заполнен".into()),
            },
        });
        let b_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer B");
        let (b_id, b_sha) = match b_offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(a_sha, b_sha);
        // B ещё активен: повтор A должен встать в ожидание, не отменяя B.
        let _ = handle.retry();
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(300)).is_none());
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: b_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:2", 1);
        let a_retry = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A после B");
        let (a_retry_id, a_retry_sha) = match a_retry {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(a_retry_sha, a_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: a_retry_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        assert_eq!(snap.files.get("i:2").unwrap().ready, 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_agent_refreshes_changed_source_for_all_agents() {
        let root = scratch("refresh_on_connect");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"version one").unwrap();
        let old_sha = crate::transfer::hex(&Sha256::digest(b"version one"));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl1, _data1, _cancel1) = agent_online_as(&handle, "agent-1", 1);
        let offer1 = recv_tokio(&mut ctrl1, Duration::from_secs(5)).expect("FileOffer v1");
        let id1 = match offer1 {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-1".into(),
            session_id: 1,
            response: TransferResponse::OfferResult { transfer_id: id1, result: FileOfferResult::Cached },
        });
        wait_ready(&handle, "i:1", 1);

        // Источник изменился без вызова set_materials; подключается новый Agent.
        std::fs::write(&file, b"version two is longer").unwrap();
        let new_sha = crate::transfer::hex(&Sha256::digest(b"version two is longer"));
        let (mut ctrl2, _data2, _cancel2) = agent_online_as(&handle, "agent-2", 2);

        let offer_new = recv_tokio(&mut ctrl2, Duration::from_secs(5)).expect("FileOffer v2 agent-2");
        let (id2, sha2) = match offer_new {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(sha2, old_sha);
        assert_eq!(sha2, new_sha);
        // Первый Agent тоже должен получить актуальную версию.
        let offer_new1 = recv_tokio(&mut ctrl1, Duration::from_secs(5)).expect("FileOffer v2 agent-1");
        let (id1_new, sha1_new) = match offer_new1 {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(sha1_new, new_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-2".into(),
            session_id: 2,
            response: TransferResponse::OfferResult { transfer_id: id2, result: FileOfferResult::Cached },
        });
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-1".into(),
            session_id: 1,
            response: TransferResponse::OfferResult { transfer_id: id1_new, result: FileOfferResult::Cached },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.get("i:1").is_some_and(|f| f.ready == 2 && !f.active) {
                assert_eq!(snap.errors, 0);
                break;
            }
            assert!(Instant::now() < deadline, "актуальная версия не разошлась: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

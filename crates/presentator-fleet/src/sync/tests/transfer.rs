use super::*;

    #[test]
    fn schedule_plan_reserves_raster_slot_and_alternates_at_parallel_one() {
        // Без ожидающих Raster обычные материалы используют все слоты.
        let mut turn = false;
        for parallel in 1..=4usize {
            assert_eq!(schedule_plan(false, parallel, &mut turn), (parallel, [false, true]));
        }
        // Raster ждёт: один слот резервируется, обычные не занимают последний.
        for parallel in 2..=4usize {
            let (normal_limit, order) = schedule_plan(true, parallel, &mut turn);
            assert_eq!(normal_limit, parallel - 1);
            assert_eq!(order, [false, true], "raster pass выполняется всегда");
        }
        // max_parallel=1: проходы чередуются, Raster не голодает.
        assert_eq!(schedule_plan(true, 1, &mut turn), (1, [false, true]));
        assert_eq!(schedule_plan(true, 1, &mut turn), (1, [true, false]));
        assert_eq!(schedule_plan(true, 1, &mut turn), (1, [false, true]));
    }

    #[test]
    fn manager_skips_upload_when_agent_reports_cached() {
        let root = scratch("cached");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"already there").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.capable_agents, 1);
        assert_eq!(snap.errors, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn need_upload_and_removed_material_clear_historical_presence() {
        let root = scratch("known_invalidate");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"payload").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        assert_eq!(wait_ready(&handle, "i:1", 1).files["i:1"].known, 1);

        // Новая сессия просит загрузку: старое подтверждение инвалидируется.
        let _ = handle.sender().send(Input::AgentOffline {
            agent_id: "agent-test".into(),
            session_id: 7,
        });
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online_named(&handle, "agent-test", 8, true, true);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5))
            .expect("FileOffer после reconnect");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 8,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files["i:1"].known == 0 && snap.files["i:1"].ready == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "NeedUpload не очистил наличие: {snap:?}");
            std::thread::yield_now();
        }

        // Удаление материала из списка Controller очищает историю.
        handle.set_materials(Vec::new());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "удалённый материал остался в снимке: {snap:?}");
            std::thread::yield_now();
        }
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_resumes_from_agent_offset_and_sends_only_the_tail() {
        let root = scratch("resume_upload");
        let file = root.join("deck.pptx");
        let data: Vec<u8> = (0..(CHUNK_BYTES * 3 + 777)).map(|i| (i % 197) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let sha = crate::transfer::hex(&Sha256::digest(&data));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, mut data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let offset = (CHUNK_BYTES + 123) as u64;
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Resume { offset },
            },
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snap = handle.snapshot();
            if snap.files["i:1"].resumed_from == offset {
                break;
            }
            assert!(Instant::now() < deadline, "смещение докачки не опубликовано: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut tail = Vec::new();
        let mut finished = false;
        while let Some(item) = recv_tokio(&mut data_rx, Duration::from_secs(5)) {
            match item {
                SessionData::Chunk(frame) => {
                    let (id, chunk_offset, chunk) = decode_chunk(&frame).unwrap();
                    assert_eq!(id, transfer_id);
                    assert_eq!(chunk_offset, offset + tail.len() as u64);
                    tail.extend_from_slice(chunk);
                }
                SessionData::Control(ControllerToAgent::FileFinish { transfer_id: id }) => {
                    assert_eq!(id, transfer_id);
                    finished = true;
                    break;
                }
                SessionData::Control(other) => panic!("неожиданное сообщение: {other:?}"),
            }
        }
        assert!(finished);
        assert_eq!(tail, data[offset as usize..]);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Ready { transfer_id, sha256: sha },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_rejects_resume_offset_beyond_file() {
        let root = scratch("resume_invalid");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"payload").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, mut data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Resume { offset: 999 },
            },
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(recv_tokio(&mut data_rx, Duration::from_millis(100)).is_none());
        assert!(handle.snapshot().files["i:1"].failed > 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bandwidth_limiter_is_bounded_and_cancel_aware() {
        let limiter = BandwidthLimiter::new(125_000);
        let cancel = AtomicBool::new(false);
        assert!(limiter.wait(32 * 1024, &cancel));
        let started = Instant::now();
        assert!(limiter.wait(32 * 1024, &cancel));
        assert!(started.elapsed() >= Duration::from_millis(180), "лимит не применён");
        limiter.set_rate(0);
        let started = Instant::now();
        assert!(limiter.wait(32 * 1024, &cancel));
        assert!(started.elapsed() < Duration::from_millis(100), "без лимита ожидание не нужно");
        let cancelled = AtomicBool::new(true);
        assert!(!limiter.wait(32 * 1024, &cancelled));
    }

    #[test]
    fn parallel_limit_can_be_lowered_and_raised_live() {
        let root = scratch("parallel_live");
        let mut materials = Vec::new();
        for index in 0..4u64 {
            let path = root.join(format!("file-{index}.pptx"));
            std::fs::write(&path, vec![index as u8; 2048]).unwrap();
            materials.push(MaterialSource {
                key: format!("i:{index}"),
                name: format!("file-{index}.pptx"),
                path,
            });
        }
        let handle = Handle::start_with_limits(Arc::new(|| {}), 1, 0);
        handle.set_materials(materials);
        let mut receivers = Vec::new();
        for index in 0..4usize {
            receivers.push(agent_online_named(
                &handle,
                &format!("agent-{index}"),
                index as u64 + 1,
                true,
                false,
            ));
        }
        let active = |handle: &Handle| handle.snapshot().active_transfers;
        let deadline = Instant::now() + Duration::from_secs(3);
        while active(&handle) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(active(&handle), 1, "параллельность 1");
        let _ = handle.set_network_limits(2, 0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while active(&handle) < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(active(&handle), 2, "повышение лимита применяется без перезапуска");
        let _ = handle.set_network_limits(1, 0);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(active(&handle), 2, "понижение не прерывает уже идущие передачи");
        drop(receivers);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_applies_global_rate_limit_to_upload() {
        let root = scratch("rate_upload");
        let file = root.join("deck.pptx");
        let data: Vec<u8> = (0..(64 * 1024)).map(|i| (i % 239) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let sha = crate::transfer::hex(&Sha256::digest(&data));
        let handle = Handle::start_with_limits(Arc::new(|| {}), 1, 1);
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, mut data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let started = Instant::now();
        let mut received = 0usize;
        while let Some(item) = recv_tokio(&mut data_rx, Duration::from_secs(5)) {
            match item {
                SessionData::Chunk(frame) => received += decode_chunk(&frame).unwrap().2.len(),
                SessionData::Control(ControllerToAgent::FileFinish { .. }) => break,
                SessionData::Control(other) => panic!("неожиданное сообщение: {other:?}"),
            }
        }
        assert_eq!(received, data.len());
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "глобальный лимит скорости не применён"
        );
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Ready { transfer_id, sha256: sha },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_stop_cancels_blocked_transfer_without_consumer() {
        let root = scratch("stop_blocked");
        let file = root.join("video.mp4");
        let data: Vec<u8> = vec![7u8; CHUNK_BYTES * 20];
        std::fs::write(&file, &data).unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "video.mp4".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        // data_rx намеренно не вычитывается: очередь заполняется, worker ждёт.
        std::thread::sleep(Duration::from_millis(150));
        let done = handle.stop_async().expect("stop receiver");
        assert!(
            done.recv_timeout(Duration::from_secs(5)).is_ok(),
            "остановка не должна зависеть от приёмника данных"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_sends_ordered_chunks_then_finish_for_upload() {
        let root = scratch("upload");
        let file = root.join("video.mp4");
        let data: Vec<u8> = (0..(CHUNK_BYTES * 2 + 777)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let sha = crate::transfer::hex(&Sha256::digest(&data));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:2".into(),
            name: "video.mp4".into(),
            path: file,
        }]);
        let (mut ctrl_rx, mut data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => {
                assert_eq!(file.sha256, sha);
                assert_eq!(file.size, data.len() as u64);
                transfer_id
            }
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let mut assembled = Vec::new();
        let mut finished = false;
        while let Some(item) = recv_tokio(&mut data_rx, Duration::from_secs(5)) {
            match item {
                SessionData::Chunk(frame) => {
                    let (id, offset, chunk) = decode_chunk(&frame).unwrap();
                    assert_eq!(id, transfer_id);
                    assert_eq!(offset, assembled.len() as u64);
                    assembled.extend_from_slice(chunk);
                }
                SessionData::Control(ControllerToAgent::FileFinish { transfer_id: id }) => {
                    assert_eq!(id, transfer_id);
                    finished = true;
                    break;
                }
                SessionData::Control(other) => panic!("неожиданное управляющее сообщение: {other:?}"),
            }
        }
        assert!(finished, "FileFinish должен идти после всех блоков");
        assert_eq!(assembled, data);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Ready { transfer_id, sha256: sha },
        });
        wait_ready(&handle, "i:2", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_content_links_share_one_transfer() {
        let root = scratch("duplicate");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"same bytes").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "deck.pptx".into(), path: file.clone() },
            MaterialSource { key: "i:2".into(), name: "Копия.pptx".into(), path: file },
        ]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:1", 1);
        let snap = wait_ready(&handle, "i:2", 1);
        assert_eq!(snap.files.get("i:1").unwrap().ready, 1);
        // Второго предложения того же содержимого быть не должно.
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(300)).is_none());
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn local_read_failure_cancels_agent_and_next_transfer_works() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = scratch("local_fail_cancel");
        let a = root.join("a.mp4");
        let b = root.join("b.pdf");
        let a_data = b"source a payload".to_vec();
        let b_data = b"source b payload".to_vec();
        std::fs::write(&a, &a_data).unwrap();
        std::fs::write(&b, &b_data).unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.mp4".into(), path: a.clone() },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b.clone() },
        ]);
        let (mut ctrl_rx, _data_rx, mut cancel_rx) = agent_online(&handle);
        let first = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A");
        let (first_id, first_sha) = match first {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        // Agent уже ответил NeedUpload, но источник нельзя открыть: блокировка
        // с share_mode(0) не меняет размер и mtime файла.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&a)
            .unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: first_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let cancel = recv_unbounded(&mut cancel_rx, Duration::from_secs(5)).expect("FileCancel для A");
        assert_eq!(cancel.transfer_id, first_id);
        assert_eq!(cancel.reason, "ошибка Controller при передаче");
        // Agent подтверждает освобождение ресурсов (в протоколе — FileFailed).
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Failed {
                transfer_id: first_id,
                reason: "передача отменена".into(),
            },
        });
        drop(lock);
        // Следующий файл должен начаться без переподключения Agent.
        let (second_id, second_file) = loop {
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(5)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file, .. }) if file.sha256 != first_sha => {
                    break (transfer_id, file);
                }
                Some(_) => continue,
                None => panic!("следующий материал не предложен"),
            }
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: second_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:2", 1);
        assert_eq!(second_file.sha256, crate::transfer::hex(&Sha256::digest(&b_data)));

        // Повторяем только неудачный A; источник уже доступен.
        let _ = handle.retry();
        let (retry_id, retry_file) = loop {
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(5)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file, .. }) if file.sha256 != second_file.sha256 => {
                    break (transfer_id, file);
                }
                Some(_) => continue,
                None => panic!("повторная передача A не началась"),
            }
        };
        assert_eq!(retry_file.sha256, first_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: retry_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn source_change_before_upload_cancels_and_rehashes() {
        let root = scratch("source_change");
        let file = root.join("deck.pptx");
        let first = b"first version".to_vec();
        std::fs::write(&file, &first).unwrap();
        let sha1 = crate::transfer::hex(&Sha256::digest(&first));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl_rx, _data_rx, mut cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let (transfer_id, offered_sha) = match offer {
            ControllerToAgent::FileOffer { transfer_id, file, .. } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(offered_sha, sha1);
        // Источник меняется, пока Agent ещё не подтвердил загрузку.
        let second = b"second version is longer".to_vec();
        std::fs::write(&file, &second).unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        // FileCancel уходит отдельным неограниченным каналом, затем новое
        // предложение уже с другим SHA-256.
        let cancel = recv_unbounded(&mut cancel_rx, Duration::from_secs(5)).expect("FileCancel");
        assert_eq!(cancel.transfer_id, transfer_id);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Failed {
                transfer_id,
                reason: "передача отменена".into(),
            },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let (new_id, new_sha) = loop {
            assert!(Instant::now() < deadline, "новое предложение не пришло");
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(1)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file, .. }) => break (transfer_id, file.sha256),
                Some(_) => continue,
                None => panic!("менеджер не пересинхронизировал материал"),
            }
        };
        assert_ne!(new_sha, sha1);
        assert_eq!(new_sha, crate::transfer::hex(&Sha256::digest(&second)));
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: new_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

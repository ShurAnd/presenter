use super::*;
    use crate::protocol::FileOfferResult;
    use crate::transfer::decode_chunk;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    fn unique_prefix() -> String {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        format!("{ms}_{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    pub(crate) fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "presentator_sync_{tag}_{}",
            unique_prefix()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    pub(crate) fn recv_tokio<T>(
        rx: &mut tokio::sync::mpsc::Receiver<T>,
        timeout: Duration,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            match rx.try_recv() {
                Ok(v) => return Some(v),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    pub(crate) fn recv_unbounded<T>(
        rx: &mut tokio::sync::mpsc::Receiver<T>,
        timeout: Duration,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            match rx.try_recv() {
                Ok(v) => return Some(v),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    pub(crate) fn wait_ready(handle: &Handle, key: &str, ready: usize) -> Snapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.get(key).is_some_and(|s| s.ready == ready && !s.active) {
                return snap;
            }
            assert!(Instant::now() < deadline, "готовность не наступила: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_ready_count(handle: &Handle, key: &str, ready: usize) -> Snapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.get(key).is_some_and(|status| status.ready >= ready) {
                return snap;
            }
            assert!(Instant::now() < deadline, "готовность не наступила: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn agent_online_named(
        handle: &Handle,
        agent_id: &str,
        session_id: u64,
        file_transfer: bool,
        raster_slides: bool,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::channel(64);
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::channel(64);
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: agent_id.into(),
            session_id,
            file_transfer,
            raster_slides,
            resume_transfer: true,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: cancel_tx, reset: reset_tx, session_id },
        });
        (ctrl_rx, data_rx, cancel_rx)
    }

    fn agent_online(
        handle: &Handle,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
    ) {
        agent_online_named(handle, "agent-test", 7, true, true)
    }

    fn next_offer(
        receivers: &mut [tokio::sync::mpsc::Receiver<ControllerToAgent>],
        timeout: Duration,
    ) -> Option<(usize, u64)> {
        let deadline = Instant::now() + timeout;
        loop {
            for (index, rx) in receivers.iter_mut().enumerate() {
                match rx.try_recv() {
                    Ok(ControllerToAgent::FileOffer { transfer_id, .. }) => {
                        return Some((index, transfer_id));
                    }
                    Ok(_) => {}
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {}
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn agent_online_as(
        handle: &Handle,
        agent_id: &str,
        session_id: u64,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::channel(64);
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::channel(64);
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: agent_id.into(),
            session_id,
            file_transfer: true,
            raster_slides: true,
            resume_transfer: false,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: cancel_tx, reset: reset_tx, session_id },
        });
        (ctrl_rx, data_rx, cancel_rx)
    }

    fn test_manager() -> (Manager, Arc<Mutex<Snapshot>>, Receiver<()>, Arc<AtomicBool>) {
        let (ordinary, rx) = sync_channel(SYNC_INPUT_QUEUE);
        let stop = Arc::new(AtomicBool::new(false));
        let tx = InputSender::new(ordinary, stop.clone());
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let (wake_tx, wake_rx) = channel();
        let manager = Manager {
            rx,
            tx,
            snapshot: snapshot.clone(),
            wake: Arc::new(move || {
                let _ = wake_tx.send(());
            }),
            materials: Vec::new(),
            raster_tasks: Vec::new(),
            agents: HashMap::new(),
            offline_known: HashMap::new(),
            next_transfer: 1,
            max_parallel: MAX_ACTIVE_TRANSFERS,
            bandwidth: Arc::new(BandwidthLimiter::new(0)),
            raster_turn: false,
            hash_tx: None,
            hash_join: None,
            stop: stop.clone(),
            workers: Arc::new(Mutex::new(WorkerRetirement::default())),
            worker_saturated: false,
        };
        (manager, snapshot, wake_rx, stop)
    }

    fn test_io_with_cancel_capacity(
        session_id: u64,
        cancel_capacity: usize,
    ) -> (
        SessionIo,
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
        tokio::sync::mpsc::Receiver<()>,
    ) {
        let (ctrl, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel, cancel_rx) = tokio::sync::mpsc::channel(cancel_capacity);
        let (reset, reset_rx) = tokio::sync::mpsc::channel(SYNC_RESET_QUEUE);
        (
            SessionIo { ctrl, data, cancel, reset, session_id },
            ctrl_rx,
            data_rx,
            cancel_rx,
            reset_rx,
        )
    }

    fn test_io(session_id: u64) -> (
        SessionIo,
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
        tokio::sync::mpsc::Receiver<()>,
    ) {
        test_io_with_cancel_capacity(session_id, SYNC_CANCEL_QUEUE)
    }

    fn test_agent_conn(io: SessionIo) -> AgentConn {
        AgentConn {
            session_id: io.session_id,
            capable: true,
            raster_capable: false,
            resume_capable: true,
            io,
            files: HashMap::new(),
            known: HashSet::new(),
            raster_files: HashMap::new(),
            active: None,
            cancelling: None,
        }
    }

    fn test_active(
        transfer_id: u64,
        key: &str,
        sha: &str,
        path: PathBuf,
        size: u64,
    ) -> (Active, Receiver<Decision>) {
        let (decision, decision_rx) = channel();
        (
            Active {
                transfer_id,
                key: key.into(),
                sha: sha.into(),
                size,
                path,
                raster: None,
                cancel: Arc::new(AtomicBool::new(false)),
                decision,
                deadline: Instant::now() + TRANSFER_TIMEOUT,
                phase: Phase::AwaitingReady,
                percent: 99,
                resume_from: 0,
                thread: None,
            },
            decision_rx,
        )
    }

    fn test_material(key: &str, sha: &str, path: PathBuf) -> Material {
        let (size, mtime_ms) = meta(&path);
        Material {
            key: key.into(),
            name: "deck.pptx".into(),
            path,
            generation: 1,
            hash_token: 1,
            sha: Some(sha.into()),
            size,
            mtime_ms,
            hashing: false,
            local_error: None,
        }
    }

    fn wait_test_ready(
        snapshot: &Arc<Mutex<Snapshot>>,
        wake: &Receiver<()>,
        key: &str,
    ) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let ready = snapshot
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .files
                .get(key)
                .is_some_and(|status| status.ready == 1 && !status.active);
            if ready {
                return;
            }
            assert!(Instant::now() < deadline, "FileReady не применён: {key}");
            let _ = wake.recv_timeout(Duration::from_millis(100));
        }
    }

    fn stop_test_manager(stop: &AtomicBool, tx: &InputSender, join: std::thread::JoinHandle<()>) {
        stop.store(true, Ordering::SeqCst);
        let _ = tx.try_send(Input::Stop);
        join.join().expect("fleet-sync test worker");
    }

    #[test]
    fn file_ready_bypasses_saturated_progress_queue() {
        let root = scratch("critical_ready");
        let path = root.join("deck.pptx");
        std::fs::write(&path, b"verified payload").unwrap();
        let sha = "a".repeat(64);
        let (mut manager, snapshot, wake, stop) = test_manager();
        manager.materials.push(test_material("i:ready", &sha, path.clone()));
        let (io, _ctrl, _data, _cancel, _reset) = test_io(7);
        let mut agent = test_agent_conn(io);
        let (active, _decision) = test_active(41, "i:ready", &sha, path, 16);
        agent.active = Some(active);
        manager.agents.insert("a".into(), agent);
        for sent in 0..SYNC_INPUT_QUEUE {
            manager.tx.try_send(Input::Progress {
                agent_id: "a".into(),
                transfer_id: 41,
                sent: sent as u64,
            }).unwrap();
        }
        assert!(manager.tx.try_send(Input::Progress {
            agent_id: "a".into(),
            transfer_id: 41,
            sent: 999,
        }).is_err());
        manager.tx.try_send(Input::Response {
            agent_id: "a".into(),
            session_id: 7,
            response: TransferResponse::Ready {
                transfer_id: 41,
                sha256: sha,
            },
        }).unwrap();
        let tx = manager.tx.clone();
        let join = std::thread::spawn(move || manager.run());
        wait_test_ready(&snapshot, &wake, "i:ready");
        stop_test_manager(&stop, &tx, join);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn critical_overflow_fails_only_matching_agent_and_preserves_next_ready() {
        let root = scratch("critical_overflow");
        let path_a = root.join("a.pptx");
        let path_b = root.join("b.pptx");
        std::fs::write(&path_a, b"a").unwrap();
        std::fs::write(&path_b, b"b").unwrap();
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let (mut manager, snapshot, wake, stop) = test_manager();
        manager.materials.push(test_material("i:a", &sha_a, path_a.clone()));
        manager.materials.push(test_material("i:b", &sha_b, path_b.clone()));
        let (io_a, _ctrl_a, _data_a, _cancel_a, mut reset_a) = test_io(1);
        let (io_b, _ctrl_b, _data_b, _cancel_b, _reset_b) = test_io(2);
        let mut agent_a = test_agent_conn(io_a);
        let mut agent_b = test_agent_conn(io_b);
        let (active_a, _decision_a) = test_active(51, "i:a", &sha_a, path_a, 1);
        let (active_b, _decision_b) = test_active(52, "i:b", &sha_b, path_b, 1);
        agent_a.active = Some(active_a);
        agent_b.active = Some(active_b);
        manager.agents.insert("a".into(), agent_a);
        manager.agents.insert("b".into(), agent_b);
        for transfer_id in 1..=SYNC_CRITICAL_QUEUE as u64 {
            manager.tx.try_send(Input::Response {
                agent_id: "stale".into(),
                session_id: 999,
                response: TransferResponse::Failed {
                    transfer_id,
                    reason: "saturation".into(),
                },
            }).unwrap();
        }
        assert!(manager.tx.try_send(Input::Response {
            agent_id: "a".into(),
            session_id: 1,
            response: TransferResponse::Ready {
                transfer_id: 51,
                sha256: sha_a,
            },
        }).is_err());
        let tx = manager.tx.clone();
        let join = std::thread::spawn(move || manager.run());
        recv_unbounded(&mut reset_a, Duration::from_secs(2)).expect("Reset только Agent A");
        tx.try_send(Input::Response {
            agent_id: "b".into(),
            session_id: 2,
            response: TransferResponse::Ready {
                transfer_id: 52,
                sha256: sha_b,
            },
        }).unwrap();
        wait_test_ready(&snapshot, &wake, "i:b");
        stop_test_manager(&stop, &tx, join);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn every_critical_variant_bypasses_saturated_progress_in_order() {
        let (manager, _snapshot, _wake, _stop) = test_manager();
        for sent in 0..SYNC_INPUT_QUEUE {
            assert!(manager.tx.try_send(Input::Progress {
                agent_id: "a".into(),
                transfer_id: 41,
                sent: sent as u64,
            }).is_ok());
        }
        let (io, _ctrl, _data, _cancel, _reset) = test_io(7);
        let inputs = vec![
            Input::Response {
                agent_id: "a".into(), session_id: 7,
                response: TransferResponse::OfferResult { transfer_id: 41, result: FileOfferResult::Cached },
            },
            Input::Response {
                agent_id: "a".into(), session_id: 7,
                response: TransferResponse::Ready { transfer_id: 41, sha256: "a".repeat(64) },
            },
            Input::Response {
                agent_id: "a".into(), session_id: 7,
                response: TransferResponse::Failed { transfer_id: 41, reason: "terminal".into() },
            },
            Input::AgentOnline {
                agent_id: "a".into(), session_id: 7, file_transfer: true,
                raster_slides: false, resume_transfer: true, io,
            },
            Input::AgentOffline { agent_id: "a".into(), session_id: 7 },
            Input::AgentRemoved { agent_id: "a".into() },
            Input::WorkerFinished { agent_id: "a".into(), session_id: 7, transfer_id: 41 },
            Input::SourceChanged {
                agent_id: "a".into(), session_id: 7, transfer_id: 41, key: "i:1".into(),
            },
            Input::LocalFail {
                agent_id: "a".into(), session_id: 7, transfer_id: 41, reason: "local".into(),
            },
        ];
        for (index, input) in inputs.into_iter().enumerate() {
            let name = format!("critical[{index}]");
            let kind = std::mem::discriminant(&input);
            assert!(manager.tx.try_send(input).is_ok(), "{name} не принят при полном Progress");
            let delivered = manager.tx.next_critical().expect(&name);
            assert_eq!(std::mem::discriminant(&delivered), kind, "{name} вытеснен или переупорядочен");
        }
        assert!(manager.tx.next_critical().is_none());
        assert!(matches!(manager.rx.try_recv(), Ok(Input::Progress { sent: 0, .. })));
    }

    #[test]
    fn reset_full_is_equivalent_and_disconnected_finishes_agent() {
        let (mut manager, _snapshot, _wake, _stop) = test_manager();
        let (io, _ctrl, _data, _cancel, mut reset) = test_io(1);
        io.reset.try_send(()).unwrap();
        let mut agent = test_agent_conn(io);
        agent.cancelling = Some(CancelPending {
            transfer_id: 61,
            reason: "test".into(),
            deadline: Instant::now() - Duration::from_millis(1),
            cancel_sent: true,
            reset_sent: false,
        });
        manager.agents.insert("a".into(), agent);
        manager.expire_cancels();
        manager.expire_cancels();
        assert!(manager.agents["a"].cancelling.as_ref().unwrap().reset_sent);
        assert_eq!(reset.try_recv(), Ok(()));
        assert!(reset.try_recv().is_err());

        let (io, _ctrl, _data, _cancel, reset) = test_io(2);
        drop(reset);
        let mut agent = test_agent_conn(io);
        agent.cancelling = Some(CancelPending {
            transfer_id: 62,
            reason: "test".into(),
            deadline: Instant::now() - Duration::from_millis(1),
            cancel_sent: true,
            reset_sent: false,
        });
        manager.agents.insert("b".into(), agent);
        manager.expire_cancels();
        assert!(!manager.agents.contains_key("b"));
        assert!(manager.agents.contains_key("a"));
    }

    #[test]
    fn cancel_retries_after_capacity_then_late_ack_and_repeat_are_coalesced() {
        let (mut manager, _snapshot, _wake, _stop) = test_manager();
        let (io, _ctrl, _data, mut cancel_rx, mut reset_rx) =
            test_io_with_cancel_capacity(1, 1);
        io.cancel.try_send(CancelRequest {
            transfer_id: 99,
            reason: "occupant".into(),
        }).unwrap();
        let mut agent = test_agent_conn(io);
        request_cancel(&mut agent, 71, "test");
        assert!(!agent.cancelling.as_ref().unwrap().cancel_sent);
        manager.agents.insert("a".into(), agent);
        manager.expire_cancels();
        assert!(!manager.agents["a"].cancelling.as_ref().unwrap().cancel_sent);
        assert_eq!(cancel_rx.try_recv().unwrap().transfer_id, 99);
        manager.expire_cancels();
        assert!(manager.agents["a"].cancelling.as_ref().unwrap().cancel_sent);
        assert_eq!(cancel_rx.try_recv().unwrap().transfer_id, 71);
        request_cancel(manager.agents.get_mut("a").unwrap(), 71, "repeat");
        assert!(cancel_rx.try_recv().is_err());

        manager.agents.get_mut("a").unwrap().cancelling.as_mut().unwrap().deadline =
            Instant::now() - Duration::from_millis(1);
        manager.expire_cancels();
        assert!(manager.agents["a"].cancelling.as_ref().unwrap().reset_sent);
        assert_eq!(reset_rx.try_recv(), Ok(()));
        manager.response("a", 1, TransferResponse::Failed {
            transfer_id: 71,
            reason: "late cancel ack".into(),
        });
        assert!(manager.agents["a"].cancelling.is_none());
    }

    #[test]
    fn late_cancel_ack_from_previous_session_is_ignored() {
        let (mut manager, _snapshot, _wake, _stop) = test_manager();
        let (old_io, _ctrl, _data, _cancel, _reset) = test_io(1);
        let mut old_agent = test_agent_conn(old_io);
        old_agent.cancelling = Some(CancelPending {
            transfer_id: 81,
            reason: "old".into(),
            deadline: Instant::now() + CANCEL_ACK_TIMEOUT,
            cancel_sent: true,
            reset_sent: true,
        });
        manager.agents.insert("a".into(), old_agent);
        let (new_io, _ctrl, _data, _cancel, mut new_reset) = test_io(2);
        manager.agent_online("a".into(), 2, true, false, true, new_io);
        manager.response("a", 1, TransferResponse::Failed {
            transfer_id: 81,
            reason: "late old ack".into(),
        });
        assert_eq!(manager.agents["a"].session_id, 2);
        assert!(manager.agents["a"].cancelling.is_none());
        assert!(new_reset.try_recv().is_err());
    }

    #[test]
    fn blocked_reader_retires_without_stopping_other_agents() {
        struct BlockingReader {
            started: Arc<AtomicBool>,
            release: Arc<Mutex<Receiver<()>>>,
        }
        impl Read for BlockingReader {
            fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
                self.started.store(true, Ordering::SeqCst);
                let _ = self
                    .release
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .recv();
                Ok(0)
            }
        }
        impl Seek for BlockingReader {
            fn seek(&mut self, _position: std::io::SeekFrom) -> std::io::Result<u64> {
                Ok(0)
            }
        }

        let root = scratch("blocked_reader_retirement");
        let path = root.join("deck.pptx");
        std::fs::write(&path, b"payload").unwrap();
        let sha = "a".repeat(64);
        let started = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        *TEST_TRANSFER_SOURCE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((
            path.clone(),
            Arc::new({
                let started = started.clone();
                let release_rx = release_rx.clone();
                move || {
                    Ok(Box::new(BlockingReader {
                        started: started.clone(),
                        release: release_rx.clone(),
                    }))
                }
            }),
        ));

        let (mut manager, snapshot, wake, stop) = test_manager();
        manager.materials.push(test_material("i:b", &sha, path.clone()));
        let (io_a, _ctrl_a, _data_a, _cancel_a, _reset_a) = test_io(1);
        let mut agent_a = test_agent_conn(io_a.clone());
        let (mut active, decision_rx) = test_active(41, "i:b", &sha, path.clone(), 7);
        active.phase = Phase::Uploading;
        active.decision.send(Decision::Upload).unwrap();
        let worker_cancel = active.cancel.clone();
        let worker_sync = manager.tx.clone();
        let worker_io = io_a.clone();
        let mtime_ms = meta(&path).1;
        active.thread = Some(std::thread::spawn(move || {
            transfer_worker(
                41,
                "a".into(),
                "i:b".into(),
                worker_io,
                FileMeta { sha256: sha.clone(), size: 7, name: "deck.pptx".into() },
                path,
                7,
                mtime_ms,
                None,
                decision_rx,
                worker_cancel,
                worker_sync,
                Arc::new(BandwidthLimiter::new(0)),
            );
        }));
        agent_a.active = Some(active);
        manager.agents.insert("a".into(), agent_a);
        let tx = manager.tx.clone();
        let join = std::thread::spawn(move || manager.run());
        let wait_started = Instant::now();
        while !started.load(Ordering::SeqCst) && wait_started.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }

        tx.try_send(Input::AgentOffline { agent_id: "a".into(), session_id: 1 }).unwrap();
        let (io_b, mut ctrl_b, _data_b, _cancel_b, _reset_b) = test_io(2);
        tx.try_send(Input::AgentOnline {
            agent_id: "b".into(),
            session_id: 2,
            file_transfer: true,
            raster_slides: false,
            resume_transfer: true,
            io: io_b,
        }).unwrap();
        let offer = recv_tokio(&mut ctrl_b, Duration::from_millis(300));
        let transfer_id = match offer {
            Some(ControllerToAgent::FileOffer { transfer_id, .. }) => Some(transfer_id),
            _ => None,
        };
        if let Some(transfer_id) = transfer_id {
            tx.try_send(Input::Response {
                agent_id: "b".into(),
                session_id: 2,
                response: TransferResponse::OfferResult {
                    transfer_id,
                    result: FileOfferResult::Cached,
                },
            }).unwrap();
        }
        let ready_before_release = transfer_id.is_some() && {
            let deadline = Instant::now() + Duration::from_millis(300);
            loop {
                let ready = snapshot
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .files
                    .get("i:b")
                    .is_some_and(|status| status.ready == 1 && !status.active);
                if ready || Instant::now() >= deadline {
                    break ready;
                }
                let _ = wake.recv_timeout(Duration::from_millis(10));
            }
        };

        let retained_before_release = {
            let snapshot = snapshot.lock().unwrap_or_else(|error| error.into_inner());
            snapshot.retiring_workers > 0 && snapshot.active_transfers > 0
        };
        let _ = release_tx.send(());
        if transfer_id.is_none() {
            if let Some(ControllerToAgent::FileOffer { transfer_id, .. }) =
                recv_tokio(&mut ctrl_b, Duration::from_secs(2))
            {
                tx.try_send(Input::Response {
                    agent_id: "b".into(),
                    session_id: 2,
                    response: TransferResponse::OfferResult {
                        transfer_id,
                        result: FileOfferResult::Cached,
                    },
                }).unwrap();
            }
        }
        stop_test_manager(&stop, &tx, join);
        *TEST_TRANSFER_SOURCE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
        let _ = std::fs::remove_dir_all(root);

        assert!(started.load(Ordering::SeqCst), "blocking reader не запущен");
        assert!(transfer_id.is_some(), "Agent B не получил FileOffer до освобождения reader A");
        assert!(ready_before_release, "Agent B не подтвердил кэш независимо от worker A");
        assert!(retained_before_release, "retiring worker потерян или выдан за освобождённый");
    }

    #[test]
    fn retired_worker_exhausts_budget_without_orphaning_replacement() {
        let root = scratch("retirement_budget");
        let path = root.join("deck.pptx");
        std::fs::write(&path, b"payload").unwrap();
        let sha = "b".repeat(64);
        let (mut manager, _snapshot, _wake, stop) = test_manager();
        manager.max_parallel = 1;
        manager.materials.push(test_material("i:b", &sha, path.clone()));
        let (io_a, _ctrl_a, _data_a, _cancel_a, _reset_a) = test_io(1);
        let mut agent_a = test_agent_conn(io_a);
        let (mut active, _decision) = test_active(71, "i:b", &sha, path, 7);
        let started = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = channel();
        active.thread = Some(std::thread::spawn({
            let started = started.clone();
            move || {
                started.store(true, Ordering::SeqCst);
                let _ = release_rx.recv();
            }
        }));
        agent_a.active = Some(active);
        manager.agents.insert("a".into(), agent_a);
        let tx = manager.tx.clone();
        let join = std::thread::spawn(move || manager.run());
        while !started.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }

        tx.try_send(Input::AgentOffline { agent_id: "a".into(), session_id: 1 }).unwrap();
        let (io_b, mut ctrl_b, _data_b, _cancel_b, _reset_b) = test_io(2);
        tx.try_send(Input::AgentOnline {
            agent_id: "b".into(),
            session_id: 2,
            file_transfer: true,
            raster_slides: false,
            resume_transfer: true,
            io: io_b,
        }).unwrap();
        let premature_offer = recv_tokio(&mut ctrl_b, Duration::from_millis(250));
        let _ = release_tx.send(());
        let offer = recv_tokio(&mut ctrl_b, Duration::from_secs(2));
        let offered = offer.is_some();
        if let Some(ControllerToAgent::FileOffer { transfer_id, .. }) = offer {
            tx.try_send(Input::Response {
                agent_id: "b".into(),
                session_id: 2,
                response: TransferResponse::OfferResult {
                    transfer_id,
                    result: FileOfferResult::Cached,
                },
            }).unwrap();
        }
        stop_test_manager(&stop, &tx, join);
        let _ = std::fs::remove_dir_all(root);

        assert!(premature_offer.is_none(), "новый worker превысил ограниченный retirement budget");
        assert!(offered, "освобождённый budget не позволил продолжить синхронизацию");
    }

    #[test]
    fn stop_confirmation_waits_for_blocked_transfer_worker() {
        struct BlockingReader {
            started: Arc<AtomicBool>,
            release: Arc<Mutex<Receiver<()>>>,
        }
        impl Read for BlockingReader {
            fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
                self.started.store(true, Ordering::SeqCst);
                let _ = self
                    .release
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .recv();
                Ok(0)
            }
        }
        impl Seek for BlockingReader {
            fn seek(&mut self, _position: std::io::SeekFrom) -> std::io::Result<u64> {
                Ok(0)
            }
        }

        let root = scratch("retirement_shutdown");
        let path = root.join("deck.pptx");
        std::fs::write(&path, b"payload").unwrap();
        let started = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        *TEST_TRANSFER_SOURCE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((
            path.clone(),
            Arc::new({
                let started = started.clone();
                let release_rx = release_rx.clone();
                move || {
                    Ok(Box::new(BlockingReader {
                        started: started.clone(),
                        release: release_rx.clone(),
                    }))
                }
            }),
        ));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:a".into(),
            name: "deck.pptx".into(),
            path: path.clone(),
        }]);
        let (mut ctrl, _data, _cancel) = agent_online_as(&handle, "a", 1);
        let transfer_id = match recv_tokio(&mut ctrl, Duration::from_secs(2)) {
            Some(ControllerToAgent::FileOffer { transfer_id, .. }) => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        handle.sender().try_send(Input::Response {
            agent_id: "a".into(),
            session_id: 1,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        }).unwrap();
        while !started.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        handle.sender().try_send(Input::AgentOffline {
            agent_id: "a".into(),
            session_id: 1,
        }).unwrap();
        let stopped = handle.stop_async().expect("stop receiver");
        std::thread::sleep(Duration::from_millis(100));
        let premature = stopped.try_recv().is_ok();
        let _ = release_tx.send(());
        let confirmed = stopped.recv_timeout(Duration::from_secs(2)).is_ok();
        *TEST_TRANSFER_SOURCE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
        let _ = std::fs::remove_dir_all(root);

        assert!(!premature, "shutdown подтверждён до завершения blocked worker");
        assert!(confirmed, "shutdown не завершился после освобождения worker");
    }

    mod materials;
    mod recovery;
    mod transfer;

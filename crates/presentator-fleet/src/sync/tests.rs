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
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<T>,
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
        tokio::sync::mpsc::UnboundedReceiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::unbounded_channel();
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::unbounded_channel();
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
        tokio::sync::mpsc::UnboundedReceiver<CancelRequest>,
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
        tokio::sync::mpsc::UnboundedReceiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::unbounded_channel();
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::unbounded_channel();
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

    mod materials;
    mod recovery;
    mod transfer;

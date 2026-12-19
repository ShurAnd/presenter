//! Stage 4: tests for the PowerPoint Host's actual dispatch and failure guards.
//! The worker is an in-memory channel; none of these tests start COM or PowerPoint.
use super::*;

fn fake_host() -> (Host, Receiver<Req>) {
    let host = Host::new(|_, _| {});
    let (tx, rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::channel::<()>();
    drop(done_tx); // prevent Host::shutdown waiting four seconds
    *host.worker.lock().unwrap() = Some(Worker { tx: tx.clone(), priority_tx: tx, epoch: 1, done: done_rx });
    host.epoch.store(1, Ordering::SeqCst);
    (host, rx)
}

fn fake_host_split() -> (Host, Receiver<Req>, Receiver<Req>) {
    let host = Host::new(|_, _| {});
    let (tx, rx) = mpsc::sync_channel(64);
    let (priority_tx, priority_rx) = mpsc::sync_channel(64);
    let (done_tx, done_rx) = mpsc::channel::<()>();
    drop(done_tx);
    *host.worker.lock().unwrap() = Some(Worker {
        tx: tx.clone(),
        priority_tx,
        epoch: 1,
        done: done_rx,
    });
    host.epoch.store(1, Ordering::SeqCst);
    (host, rx, priority_rx)
}

// Stage 8: inspect the exact requests the host would send, without starting COM.

// Stage 9: a fake channel observes the real Host request sequencing.

mod lifecycle;
mod open;
mod queues;

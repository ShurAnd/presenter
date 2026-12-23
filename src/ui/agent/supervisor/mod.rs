mod emergency;
mod lifecycle;
mod stage;

use emergency::{EmergencyOwner, ResetRequest};
use lifecycle::{LifecycleOwner, LifecycleSnapshot};
pub(crate) use lifecycle::engines_may_overlap;
use stage::{StageEvidence, StageHost, StagePresentation};
use super::native_stage::{NativeStageInput, SceneOverlay};
use crate::engines::image::frame::AgentFrame;
use presentator_engine_api::{
    PlayerApply, PlayerEvent, PlayerIdentity, PlayerRecord, PlayerShutdown, PlayerSlotPolicy,
    PlayerStart,
};
use presentator_fleet::agent::{EmergencyResetCompletion, EmergencyResetHandler};
use presentator_fleet::protocol::PresentationCommand;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NORMAL_QUEUE: usize = 64;
const EMERGENCY_QUEUE: usize = 16;
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);
const IDLE_POLL: Duration = Duration::from_millis(120);
const ACTIVE_POLL: Duration = Duration::from_millis(20);

#[derive(Debug)]
enum Command {
    Start(PlayerIdentity, SyncSender<PlayerStart>),
    Apply(PlayerEvent, SyncSender<PlayerApply>),
    Close(PlayerIdentity, SyncSender<PlayerApply>),
    Reset(PlayerIdentity, SyncSender<PlayerApply>),
    ResetManaged(u64, u64, u64, u64, SyncSender<bool>),
    Retire(PlayerIdentity, SyncSender<PlayerApply>),
    TakeQueued(SyncSender<Option<PlayerIdentity>>),
    TakeExpiredQueued(SyncSender<Option<PlayerIdentity>>),
    UpdateQueued(PlayerIdentity, SyncSender<PlayerApply>),
    Reap(SyncSender<()>),
    Shutdown(SyncSender<PlayerShutdown>),
    StageEnsure(SyncSender<Result<StageEvidence, String>>),
    StagePresent {
        frame: Option<AgentFrame>,
        cover: bool,
        overlay: Option<SceneOverlay>,
        top: bool,
        focus: bool,
        reply: SyncSender<Result<StagePresentation, String>>,
    },
    StageReload(SyncSender<()>),
    StageHide(SyncSender<()>),
    StageShutdown(SyncSender<()>),
}

enum EmergencyCommand {
    Reset(ResetRequest),
    #[cfg(test)]
    ExpireResets(SyncSender<()>),
    #[cfg(test)]
    ExpireLifecycle(SyncSender<()>),
    Stop,
}

struct Shared {
    snapshot: Mutex<LifecycleSnapshot>,
    stage: Mutex<StageEvidence>,
    last_start_stage: Mutex<StageEvidence>,
    stage_inputs: Mutex<std::collections::VecDeque<NativeStageInput>>,
    stage_visible: AtomicBool,
    done: AtomicBool,
    worker_unconfirmed: AtomicBool,
    normal_paused: AtomicBool,
    normal_processed: AtomicU64,
    emergency_processed: AtomicU64,
}

impl Shared {
    fn new() -> Self {
        Self {
            snapshot: Mutex::new(LifecycleSnapshot::default()),
            stage: Mutex::new(StageEvidence::default()),
            last_start_stage: Mutex::new(StageEvidence::default()),
            stage_inputs: Mutex::new(std::collections::VecDeque::new()),
            stage_visible: AtomicBool::new(false),
            done: AtomicBool::new(false),
            worker_unconfirmed: AtomicBool::new(false),
            normal_paused: AtomicBool::new(false),
            normal_processed: AtomicU64::new(0),
            emergency_processed: AtomicU64::new(0),
        }
    }
}

struct Inner {
    tx: SyncSender<Command>,
    emergency_tx: SyncSender<EmergencyCommand>,
    shared: Arc<Shared>,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _ = self.emergency_tx.try_send(EmergencyCommand::Stop);
    }
}

#[derive(Clone)]
pub(crate) struct PlayerSupervisorHandle {
    inner: Arc<Inner>,
}

impl PlayerSupervisorHandle {
    pub(crate) fn spawn(policy: PlayerSlotPolicy) -> Self {
        let (tx, rx) = sync_channel(NORMAL_QUEUE);
        let (emergency_tx, emergency_rx) = sync_channel(EMERGENCY_QUEUE);
        let shared = Arc::new(Shared::new());
        let worker_shared = shared.clone();
        let join = std::thread::Builder::new()
            .name("presentator-player-supervisor".into())
            .spawn(move || run(rx, emergency_rx, worker_shared, policy))
            .expect("Player Supervisor thread must be creatable");
        Self {
            inner: Arc::new(Inner {
                tx,
                emergency_tx,
                shared,
                join: Mutex::new(Some(join)),
            }),
        }
    }

    pub(crate) fn stage(&self) -> StageHostHandle {
        StageHostHandle { inner: self.inner.clone() }
    }

    fn request<T>(&self, make: impl FnOnce(SyncSender<T>) -> Command) -> Result<T, String> {
        let (reply, rx) = sync_channel(1);
        self.inner.tx.try_send(make(reply)).map_err(|error| match error {
            TrySendError::Full(_) => "очередь Player Supervisor заполнена".to_string(),
            TrySendError::Disconnected(_) => "Player Supervisor остановлен".to_string(),
        })?;
        rx.recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| "Player Supervisor не подтвердил lifecycle request".to_string())
    }

    fn apply_fallback(&self, result: Result<PlayerApply, String>) -> PlayerApply {
        result.unwrap_or_else(|error| {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] LIFECYCLE_REQUEST_UNCONFIRMED reason={error}"
            );
            PlayerApply::Rejected
        })
    }

    pub(crate) fn start(&self, identity: PlayerIdentity) -> PlayerStart {
        self.request(|reply| Command::Start(identity, reply)).unwrap_or_else(|error| {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] START_UNCONFIRMED reason={error}"
            );
            PlayerStart::rejected()
        })
    }

    pub(crate) fn apply(&self, event: PlayerEvent) -> PlayerApply {
        self.apply_fallback(self.request(|reply| Command::Apply(event, reply)))
    }

    pub(crate) fn close(&self, identity: &PlayerIdentity) -> PlayerApply {
        let identity = identity.clone();
        self.apply_fallback(self.request(|reply| Command::Close(identity, reply)))
    }

    pub(crate) fn reset(&self, identity: &PlayerIdentity) -> PlayerApply {
        let identity = identity.clone();
        self.apply_fallback(self.request(|reply| Command::Reset(identity, reply)))
    }

    pub(crate) fn is_reset_managed(
        &self,
        session_id: u64,
        session_epoch: u64,
        operation_id: u64,
        show_id: u64,
    ) -> bool {
        self.request(|reply| Command::ResetManaged(
            session_id,
            session_epoch,
            operation_id,
            show_id,
            reply,
        )).unwrap_or(false)
    }

    pub(crate) fn submit_emergency_reset(
        &self,
        session_id: u64,
        session_epoch: u64,
        command: PresentationCommand,
        completion: EmergencyResetCompletion,
    ) -> Result<(), String> {
        let PresentationCommand::ForceReset { operation_id, show_id } = command else {
            return Err("emergency mailbox принимает только ForceReset".into());
        };
        let (accepted, acceptance) = sync_channel(1);
        self.inner.emergency_tx.try_send(EmergencyCommand::Reset(ResetRequest::new(
            session_id,
            session_epoch,
            operation_id,
            show_id,
            completion,
            accepted,
        ))).map_err(|error| match error {
            TrySendError::Full(_) => "очередь emergency Supervisor заполнена".to_string(),
            TrySendError::Disconnected(_) => "emergency Supervisor остановлен".to_string(),
        })?;
        acceptance
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| "Supervisor не подтвердил Reset boundary".to_string())?
    }

    pub(crate) fn emergency_handler(&self) -> EmergencyResetHandler {
        let supervisor = self.clone();
        Arc::new(move |session_id, session_epoch, command, completion| {
            supervisor.submit_emergency_reset(session_id, session_epoch, command, completion)
        })
    }

    pub(crate) fn retire(&self, identity: &PlayerIdentity) -> PlayerApply {
        let identity = identity.clone();
        self.apply_fallback(self.request(|reply| Command::Retire(identity, reply)))
    }

    pub(crate) fn take_queued(&self) -> Option<PlayerIdentity> {
        self.request(Command::TakeQueued).unwrap_or_else(|error| {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] QUEUED_TAKE_UNCONFIRMED reason={error}"
            );
            None
        })
    }

    pub(crate) fn take_expired_queued(&self) -> Option<PlayerIdentity> {
        self.request(Command::TakeExpiredQueued).unwrap_or_else(|error| {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] QUEUED_DEADLINE_UNCONFIRMED reason={error}"
            );
            None
        })
    }

    pub(crate) fn update_queued_operation(&self, identity: &PlayerIdentity) -> PlayerApply {
        let identity = identity.clone();
        self.apply_fallback(self.request(|reply| Command::UpdateQueued(identity, reply)))
    }

    pub(crate) fn reap(&self) {
        if let Err(error) = self.request(Command::Reap) {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] REAP_UNCONFIRMED reason={error}"
            );
        }
    }

    pub(crate) fn shutdown(&self) -> PlayerShutdown {
        self.request(Command::Shutdown).unwrap_or_else(|error| {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] SHUTDOWN_UNCONFIRMED reason={error}"
            );
            PlayerShutdown { retained: 1, unknown: 1, cancelled_queued: 0 }
        })
    }

    #[cfg(test)]
    pub(crate) fn start_stage_evidence(&self) -> StageEvidence {
        self.inner.shared.last_start_stage.lock().unwrap_or_else(|error| error.into_inner()).clone()
    }

    pub(crate) fn current(&self) -> Option<PlayerRecord> {
        self.inner.shared.snapshot.lock().unwrap_or_else(|error| error.into_inner()).current.clone()
    }

    pub(crate) fn lifecycle_snapshot(&self) -> LifecycleSnapshot {
        self.inner.shared.snapshot.lock().unwrap_or_else(|error| error.into_inner()).clone()
    }

    pub(crate) fn queued(&self) -> Option<PlayerIdentity> {
        self.inner.shared.snapshot.lock().unwrap_or_else(|error| error.into_inner()).queued.clone()
    }

    pub(crate) fn retired_len(&self) -> usize {
        self.inner.shared.snapshot.lock().unwrap_or_else(|error| error.into_inner()).retired
    }

    #[cfg(test)]
    pub(crate) fn expire_emergency_for_test(&self) {
        let (reply, rx) = sync_channel(1);
        let _ = self.inner.emergency_tx.try_send(EmergencyCommand::ExpireResets(reply));
        let _ = rx.recv_timeout(REPLY_TIMEOUT);
    }

    #[cfg(test)]
    pub(crate) fn expire_lifecycle_for_test(&self) {
        let (reply, rx) = sync_channel(1);
        let _ = self.inner.emergency_tx.try_send(EmergencyCommand::ExpireLifecycle(reply));
        let _ = rx.recv_timeout(REPLY_TIMEOUT);
    }

    #[cfg(test)]
    pub(crate) fn processed(&self) -> (u64, u64) {
        (
            self.inner.shared.normal_processed.load(Ordering::SeqCst),
            self.inner.shared.emergency_processed.load(Ordering::SeqCst),
        )
    }

    pub(crate) fn shutdown_and_wait(&self, timeout: Duration) -> bool {
        let _ = self.inner.emergency_tx.try_send(EmergencyCommand::Stop);
        let deadline = std::time::Instant::now() + timeout;
        while !self.inner.shared.done.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !self.inner.shared.done.load(Ordering::SeqCst) {
            return false;
        }
        if let Some(join) = self.inner.join.lock().unwrap_or_else(|error| error.into_inner()).take() {
            let _ = join.join();
        }
        !self.inner.shared.worker_unconfirmed.load(Ordering::SeqCst)
    }
}

#[derive(Clone)]
pub(crate) struct StageHostHandle {
    inner: Arc<Inner>,
}

impl StageHostHandle {
    fn request<T>(&self, make: impl FnOnce(SyncSender<T>) -> Command) -> Result<T, String> {
        let (reply, rx) = sync_channel(1);
        self.inner.tx.try_send(make(reply)).map_err(|error| match error {
            TrySendError::Full(_) => "очередь StageHost заполнена".to_string(),
            TrySendError::Disconnected(_) => "StageHost остановлен".to_string(),
        })?;
        rx.recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| "StageHost не подтвердил request".to_string())
    }

    pub(crate) fn ensure_covered(&self) -> Result<StageEvidence, String> {
        self.request(Command::StageEnsure)?
    }

    pub(crate) fn present(
        &self,
        frame: Option<AgentFrame>,
        cover: bool,
        overlay: Option<SceneOverlay>,
        top: bool,
        focus: bool,
    ) -> Result<StagePresentation, String> {
        self.request(|reply| Command::StagePresent { frame, cover, overlay, top, focus, reply })?
    }

    pub(crate) fn reload_background(&self) {
        if let Err(error) = self.request(Command::StageReload) {
            presentator_diagnostics::jlog_critical!("[StageHost] RELOAD_UNCONFIRMED reason={error}");
        }
    }

    pub(crate) fn hide(&self) {
        if let Err(error) = self.request(Command::StageHide) {
            presentator_diagnostics::jlog_critical!("[StageHost] HIDE_UNCONFIRMED reason={error}");
        }
    }

    pub(crate) fn shutdown(&self) {
        if self.inner.shared.done.load(Ordering::SeqCst) {
            return;
        }
        if let Err(error) = self.request(Command::StageShutdown) {
            presentator_diagnostics::jlog_critical!("[StageHost] SHUTDOWN_UNCONFIRMED reason={error}");
        }
    }

    pub(crate) fn evidence(&self) -> StageEvidence {
        self.inner.shared.stage.lock().unwrap_or_else(|error| error.into_inner()).clone()
    }

    pub(crate) fn background_attempted(&self) -> bool {
        self.evidence().background_attempted
    }

    pub(crate) fn take_inputs(&self) -> Vec<NativeStageInput> {
        let mut inputs = self.inner.shared.stage_inputs.lock().unwrap_or_else(|error| error.into_inner());
        inputs.drain(..).collect()
    }
}

fn publish(shared: &Shared, owner: &LifecycleOwner) {
    *shared.snapshot.lock().unwrap_or_else(|error| error.into_inner()) = owner.snapshot();
}

fn publish_stage(shared: &Shared, stage: &mut StageHost) {
    *shared.stage.lock().unwrap_or_else(|error| error.into_inner()) = stage.evidence();
    let mut queue = shared.stage_inputs.lock().unwrap_or_else(|error| error.into_inner());
    for input in stage.take_inputs() {
        if queue.len() >= 64 {
            queue.pop_front();
        }
        queue.push_back(input);
    }
}

fn run(
    rx: Receiver<Command>,
    emergency_rx: Receiver<EmergencyCommand>,
    shared: Arc<Shared>,
    policy: PlayerSlotPolicy,
) {
    let mut owner = LifecycleOwner::new(policy);
    let mut emergency = EmergencyOwner::default();
    let mut stage = StageHost::new();
    publish(&shared, &owner);
    publish_stage(&shared, &mut stage);
    'run: loop {
        loop {
            match emergency_rx.try_recv() {
                Ok(EmergencyCommand::Reset(request)) => {
                    let accepted = request.accepted.clone();
                    let result = emergency.accept(request, &mut owner, &mut stage, Instant::now());
                    if let Err(error) = &result {
                        presentator_diagnostics::jlog_critical!(
                            "[PlayerSupervisor] EMERGENCY_RESET_REJECTED reason={error}"
                        );
                    }
                    let _ = accepted.send(result);
                    shared.emergency_processed.fetch_add(1, Ordering::SeqCst);
                    shared.stage_visible.store(true, Ordering::SeqCst);
                    publish(&shared, &owner);
                    publish_stage(&shared, &mut stage);
                }
                #[cfg(test)]
                Ok(EmergencyCommand::ExpireResets(reply)) => {
                    emergency.expire_deadlines();
                    let _ = reply.send(());
                }
                #[cfg(test)]
                Ok(EmergencyCommand::ExpireLifecycle(reply)) => {
                    owner.expire_deadlines_for_test();
                    owner.tick(Instant::now());
                    publish(&shared, &owner);
                    let _ = reply.send(());
                }
                Ok(EmergencyCommand::Stop) => break 'run,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break 'run,
            }
        }
        let active = owner.snapshot().current.is_some()
            || owner.snapshot().queued.is_some()
            || owner.snapshot().retired != 0
            || emergency.is_active()
            || shared.stage_visible.load(Ordering::SeqCst);
        let received = if cfg!(test) && shared.normal_paused.load(Ordering::SeqCst) {
            std::thread::sleep(ACTIVE_POLL);
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        } else {
            rx.recv_timeout(if active { ACTIVE_POLL } else { IDLE_POLL })
        };
        match received {
            Ok(command) => {
                shared.normal_processed.fetch_add(1, Ordering::SeqCst);
                match command {
                    Command::Start(identity, reply) => {
                        *shared.last_start_stage.lock().unwrap_or_else(|error| error.into_inner()) = stage.evidence();
                        let result = owner.start(identity);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::Apply(event, reply) => {
                        emergency.observe_event(&event, Instant::now());
                        let result = owner.apply(event);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::Close(identity, reply) => {
                        emergency.close_dispatched(&identity, Instant::now());
                        let result = owner.close(&identity, false);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::Reset(identity, reply) => {
                        emergency.close_dispatched(&identity, Instant::now());
                        let result = owner.close(&identity, true);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::ResetManaged(session_id, session_epoch, operation_id, show_id, reply) => {
                        let _ = reply.send(emergency.is_managed(session_id, session_epoch, operation_id, show_id));
                    }
                    Command::Retire(identity, reply) => {
                        let result = owner.slot().retire(&identity);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::TakeQueued(reply) => {
                        let result = owner.take_queued();
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::TakeExpiredQueued(reply) => {
                        let result = owner.take_expired_queued(Instant::now());
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::UpdateQueued(identity, reply) => {
                        let result = owner.update_queued_operation(&identity);
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::Reap(reply) => {
                        owner.reap();
                        publish(&shared, &owner);
                        let _ = reply.send(());
                    }
                    Command::Shutdown(reply) => {
                        let result = owner.shutdown();
                        publish(&shared, &owner);
                        let _ = reply.send(result);
                    }
                    Command::StageEnsure(reply) => {
                        shared.stage_visible.store(true, Ordering::SeqCst);
                        let result = stage.ensure_covered();
                        publish_stage(&shared, &mut stage);
                        let _ = reply.send(result);
                    }
                    Command::StagePresent { frame, cover, overlay, top, focus, reply } => {
                        shared.stage_visible.store(true, Ordering::SeqCst);
                        let result = stage.present(frame, cover, overlay, top, focus);
                        publish_stage(&shared, &mut stage);
                        let _ = reply.send(result);
                    }
                    Command::StageReload(reply) => {
                        stage.reload_background();
                        publish_stage(&shared, &mut stage);
                        let _ = reply.send(());
                    }
                    Command::StageHide(reply) => {
                        stage.hide();
                        shared.stage_visible.store(false, Ordering::SeqCst);
                        publish_stage(&shared, &mut stage);
                        let _ = reply.send(());
                    }
                    Command::StageShutdown(reply) => {
                        stage.shutdown();
                        shared.stage_visible.store(false, Ordering::SeqCst);
                        publish_stage(&shared, &mut stage);
                        let _ = reply.send(());
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        stage.tick();
        owner.tick(Instant::now());
        emergency.tick(&mut owner, &stage.evidence(), Instant::now());
        publish(&shared, &owner);
        publish_stage(&shared, &mut stage);
    }
    stage.shutdown();
    shared.worker_unconfirmed.store(!stage.workers_done(), Ordering::SeqCst);
    shared.stage_visible.store(false, Ordering::SeqCst);
    publish_stage(&shared, &mut stage);
    shared.done.store(true, Ordering::SeqCst);
}

pub(crate) fn stage_host_probe() -> Result<String, String> {
    let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
    let stage = supervisor.stage();
    let initial = stage.ensure_covered()?;
    if !(initial.created && initial.positioned && initial.background_painted && initial.background_visible) {
        return Err(format!("StageHost coverage evidence incomplete: {initial:?}"));
    }
    let frame = AgentFrame::from_rgba([1, 1], vec![255, 0, 0, 255]);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut shown = stage.present(Some(frame.clone()), false, None, true, false)?;
    while !shown.painted && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        shown = stage.present(Some(frame.clone()), false, None, true, false)?;
    }
    if !shown.painted {
        return Err("StageHost не подтвердил кадр player".into());
    }
    let covered = stage.ensure_covered()?;
    if covered.window_id != initial.window_id || !covered.background_visible {
        return Err("StageHost пересоздал окно или не восстановил фон".into());
    }
    stage.shutdown();
    let stopped = supervisor.shutdown_and_wait(Duration::from_secs(45));
    if !stopped {
        return Err("StageHost/Supervisor shutdown не подтверждён".into());
    }
    Ok(format!(
        "STAGE_HOST_PROBE OK hwnd={} dpi={:?} persistent=true coverage=confirmed shutdown=confirmed",
        initial.window_id, initial.dpi
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use presentator_engine_api::{EngineGeneration, EngineKind, PlayerEventKind, PlayerResource, PlayerScope};
    use presentator_fleet::protocol::{PresentationPhase, PresentationStatus};

    fn completion(tx: SyncSender<PresentationStatus>) -> EmergencyResetCompletion {
        Arc::new(move |status| match tx.try_send(status) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(status)) | Err(TrySendError::Disconnected(status)) => Err(status),
        })
    }

    fn player(engine: EngineKind, show: u64, generation: u64, operation: u64, sha: &str) -> PlayerIdentity {
        PlayerIdentity {
            scope: PlayerScope { group_id: show, ..PlayerScope::default() },
            show_id: show,
            generation: EngineGeneration(generation),
            player: generation,
            operation_id: operation,
            material_sha256: sha.repeat(64),
            engine,
        }
    }

    fn identity() -> PlayerIdentity {
        player(EngineKind::Image, 10, 1, 20, "a")
    }

    #[test]
    fn supervisor_is_the_only_slot_mutator() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        assert_eq!(supervisor.start(identity()).decision, presentator_engine_api::PlayerStartDecision::Start);
        assert_eq!(supervisor.current().unwrap().identity().show_id, 10);
        assert_eq!(supervisor.processed().0, 1);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn emergency_input_does_not_use_normal_mailbox() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        supervisor.inner.shared.normal_paused.store(true, Ordering::SeqCst);
        for _ in 0..NORMAL_QUEUE {
            supervisor.inner.tx.try_send(Command::Reap(sync_channel(1).0)).unwrap();
        }
        assert!(matches!(
            supervisor.inner.tx.try_send(Command::Reap(sync_channel(1).0)),
            Err(TrySendError::Full(_))
        ));
        let before = supervisor.processed();
        let (tx, rx) = sync_channel(1);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 100, show_id: 10 },
            completion(tx),
        ).unwrap();
        let status = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(status.phase, PresentationPhase::Idle);
        let after = supervisor.processed();
        assert_eq!(after.0, before.0, "ordinary commands remained paused");
        assert!(after.1 > before.1);
        supervisor.inner.shared.normal_paused.store(false, Ordering::SeqCst);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn supervisor_enforces_compatibility_and_bounded_retirement() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let pdf = player(EngineKind::Pdf, 10, 1, 100, "a");
        supervisor.start(pdf.clone());
        supervisor.apply(PlayerEvent::new(pdf.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        let image = player(EngineKind::Image, 20, 2, 200, "b");
        assert_eq!(supervisor.start(image.clone()).decision, presentator_engine_api::PlayerStartDecision::Start);
        supervisor.apply(PlayerEvent::new(image, PlayerEventKind::ResourceCreated { surface: None }));
        assert_eq!(supervisor.retired_len(), 1);
        let pse = player(EngineKind::OoxmlPowerPoint, 30, 3, 300, "c");
        assert_eq!(supervisor.start(pse.clone()).decision, presentator_engine_api::PlayerStartDecision::Queue);
        assert_eq!(supervisor.queued().unwrap().operation_id, 300);
        supervisor.expire_lifecycle_for_test();
        assert_eq!(supervisor.take_expired_queued().unwrap().operation_id, 300);

        supervisor.apply(PlayerEvent::new(pdf.clone(), PlayerEventKind::Closed));
        supervisor.apply(PlayerEvent::new(pdf, PlayerEventKind::ResourceReleased));
        supervisor.reap();
        assert_eq!(supervisor.start(pse).decision, presentator_engine_api::PlayerStartDecision::Start);
        assert_eq!(supervisor.retired_len(), 1);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));

        for (old, new) in [
            (EngineKind::OoxmlPowerPoint, EngineKind::OoxmlPowerPoint),
            (EngineKind::NativePowerPoint, EngineKind::Image),
            (EngineKind::Video, EngineKind::Video),
        ] {
            let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
            let old_player = player(old, 10, 1, 100, "a");
            supervisor.start(old_player.clone());
            supervisor.close(&old_player);
            let decision = supervisor.start(player(new, 20, 2, 200, "b")).decision;
            assert_eq!(decision, presentator_engine_api::PlayerStartDecision::Queue, "{old:?} -> {new:?}");
            assert!(supervisor.current().unwrap().identity().engine == old);
            assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
        }
    }

    #[test]
    fn supervisor_close_deadline_retains_unknown_resource() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let original = identity();
        supervisor.start(original.clone());
        supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        let mut close = original;
        close.operation_id = 500;
        assert_eq!(supervisor.close(&close), PlayerApply::Applied);
        supervisor.expire_lifecycle_for_test();
        let retained = supervisor.current().unwrap();
        assert_eq!(retained.resource(), PlayerResource::Unknown);
        assert!(retained.operation().unconfirmed);
        assert_eq!(supervisor.retired_len(), 0);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn emergency_reset_survives_stopped_show_polling_and_allows_late_release() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let original = identity();
        assert_eq!(supervisor.start(original.clone()).decision, presentator_engine_api::PlayerStartDecision::Start);
        supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        let initial_stage = supervisor.stage().ensure_covered().unwrap();
        let (tx, rx) = sync_channel(4);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 100, show_id: 10 },
            completion(tx.clone()),
        ).unwrap();
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 101, show_id: 10 },
            completion(tx),
        ).unwrap();
        assert!(supervisor.is_reset_managed(7, 11, 100, 10));
        assert!(supervisor.is_reset_managed(7, 11, 101, 10));

        supervisor.expire_emergency_for_test();
        let mut results = vec![
            rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        ];
        results.sort_by_key(|status| status.operation_id);
        assert_eq!(results.iter().map(|status| status.operation_id).collect::<Vec<_>>(), [100, 101]);
        assert!(results.iter().all(|status| {
            status.phase == PresentationPhase::Failed
                && !status.confirmed
                && status.error.as_deref().is_some_and(|error| {
                    error.contains("background_returned=true") && error.contains("player_release=unconfirmed")
                })
        }));
        let retained = supervisor.current().unwrap();
        assert_eq!(retained.resource(), PlayerResource::Unknown);
        assert_eq!(retained.operation().id, 100, "повторный Reset не создал новый lifecycle");
        assert!(supervisor.stage().evidence().background_visible);

        supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::Closed));
        supervisor.apply(PlayerEvent::new(original, PlayerEventKind::ResourceReleased));
        supervisor.reap();
        assert!(supervisor.current().is_none());
        let mut next = identity();
        next.show_id = 20;
        next.scope.group_id = 20;
        next.generation = EngineGeneration(2);
        next.player = 2;
        next.operation_id = 200;
        assert_eq!(supervisor.start(next).decision, presentator_engine_api::PlayerStartDecision::Start);
        assert_eq!(supervisor.stage().evidence().window_id, initial_stage.window_id);
        assert!(rx.try_recv().is_err(), "поздний release не породил второй Reset result");
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn s16_reset_cancels_queued_start_without_touching_closing_current() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let native = player(EngineKind::NativePowerPoint, 10, 1, 100, "a");
        supervisor.start(native.clone());
        supervisor.apply(PlayerEvent::new(native.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        supervisor.close(&native);
        let queued = player(EngineKind::NativePowerPoint, 20, 2, 200, "b");
        assert_eq!(supervisor.start(queued).decision, presentator_engine_api::PlayerStartDecision::Queue);
        let (tx, rx) = sync_channel(1);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 900, show_id: 20 },
            completion(tx),
        ).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap().phase, PresentationPhase::Idle);
        assert!(supervisor.queued().is_none());
        assert_eq!(supervisor.current().unwrap().identity().show_id, 10);
        assert!(supervisor.current().unwrap().evidence().close_requested);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn s17_s18_reset_during_opening_and_closing_retains_unconfirmed_resource() {
        for closing in [false, true] {
            let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
            let original = identity();
            supervisor.start(original.clone());
            supervisor.apply(PlayerEvent::new(
                original.clone(),
                PlayerEventKind::CommandAccepted(presentator_engine_api::PlayerOperationKind::Open),
            ));
            if closing {
                supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::ResourceCreated { surface: None }));
                supervisor.close(&original);
            }
            let (tx, rx) = sync_channel(1);
            supervisor.submit_emergency_reset(
                7,
                11,
                PresentationCommand::ForceReset { operation_id: 900, show_id: 10 },
                completion(tx),
            ).unwrap();
            supervisor.expire_emergency_for_test();
            let status = rx.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_eq!(status.phase, PresentationPhase::Failed, "closing={closing}");
            assert!(supervisor.stage().evidence().background_visible);
            let deadline = Instant::now() + Duration::from_secs(1);
            let record = loop {
                let record = supervisor.current().unwrap();
                if record.resource() == PlayerResource::Unknown {
                    break record;
                }
                assert!(Instant::now() < deadline, "closing={closing}: resource={:?}", record.resource());
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(record.resource(), PlayerResource::Unknown, "closing={closing}");
            assert!(record.operation().unconfirmed);
            assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
        }
    }

    #[test]
    fn s15_s19_s28_fast_sequence_multi_retire_reset_and_late_show() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy {
            max_retired: 4,
            allow_concurrent: true,
        });
        let players = [
            player(EngineKind::Pdf, 10, 1, 100, "a"),
            player(EngineKind::Image, 20, 2, 200, "b"),
            player(EngineKind::OoxmlPowerPoint, 30, 3, 300, "c"),
            player(EngineKind::OoxmlPowerPoint, 40, 4, 400, "d"),
        ];
        for identity in &players {
            assert_eq!(supervisor.start(identity.clone()).decision, presentator_engine_api::PlayerStartDecision::Start);
            supervisor.apply(PlayerEvent::new(identity.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        }
        assert_eq!(supervisor.retired_len(), 3);
        let (tx, rx) = sync_channel(2);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 900, show_id: 10 },
            completion(tx),
        ).unwrap();
        supervisor.expire_emergency_for_test();
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap().phase, PresentationPhase::Failed);
        assert_eq!(supervisor.current().unwrap().identity().show_id, 40);
        assert_eq!(supervisor.retired_len(), 3);
        assert!(supervisor.stage().evidence().background_visible);

        supervisor.apply(PlayerEvent::new(players[0].clone(), PlayerEventKind::Closed));
        supervisor.apply(PlayerEvent::new(players[0].clone(), PlayerEventKind::ResourceReleased));
        supervisor.reap();
        assert_eq!(supervisor.retired_len(), 2);
        assert_eq!(supervisor.apply(PlayerEvent::new(players[0].clone(), PlayerEventKind::Shown)), PlayerApply::Stale);
        assert_eq!(supervisor.current().unwrap().identity().show_id, 40);
        let next = player(EngineKind::Image, 50, 5, 500, "e");
        assert_eq!(supervisor.start(next).decision, presentator_engine_api::PlayerStartDecision::Start);
        assert_eq!(supervisor.current().unwrap().identity().show_id, 50);
        assert_eq!(supervisor.retired_len(), 3);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn s20_s22_session_change_and_stale_reset_preserve_new_show() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let original = identity();
        supervisor.start(original.clone());
        supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        supervisor.stage().ensure_covered().unwrap();
        let (tx, rx) = sync_channel(8);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 100, show_id: 10 },
            completion(tx.clone()),
        ).unwrap();
        supervisor.submit_emergency_reset(
            8,
            12,
            PresentationCommand::ForceReset { operation_id: 1, show_id: 20 },
            completion(tx.clone()),
        ).unwrap();
        let new_session = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(new_session.session_id, 8);
        assert_eq!(new_session.phase, PresentationPhase::Idle);
        assert!(rx.try_recv().is_err(), "старый Reset не завершился чужой сессией");

        supervisor.expire_emergency_for_test();
        let old = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(old.session_id, 7);
        assert_eq!(old.phase, PresentationPhase::Failed);
        supervisor.apply(PlayerEvent::new(original.clone(), PlayerEventKind::Closed));
        supervisor.apply(PlayerEvent::new(original, PlayerEventKind::ResourceReleased));
        supervisor.reap();

        let mut current = player(EngineKind::Image, 10, 3, 300, "b");
        current.scope.session_id = 7;
        current.scope.session_epoch = 11;
        assert_eq!(supervisor.start(current).decision, presentator_engine_api::PlayerStartDecision::Start);
        supervisor.submit_emergency_reset(
            7,
            11,
            PresentationCommand::ForceReset { operation_id: 99, show_id: 10 },
            completion(tx),
        ).unwrap();
        let stale = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(stale.phase, PresentationPhase::Failed);
        let record = supervisor.current().unwrap();
        assert_eq!(record.identity().generation, EngineGeneration(3));
        assert!(!record.evidence().close_requested);
        assert_eq!(record.resource(), PlayerResource::NotCreated);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }

    #[test]
    fn stage_persists_across_materials_and_repeated_cover_requests() {
        let supervisor = PlayerSupervisorHandle::spawn(PlayerSlotPolicy::default());
        let stage = supervisor.stage();
        assert!(!stage.evidence().created);
        let initial = stage.ensure_covered().unwrap();
        assert!(initial.created && initial.positioned);
        assert!(initial.background_painted && initial.background_visible);

        let red = AgentFrame::from_rgba([1, 1], vec![255, 0, 0, 255]);
        let shown = stage.present(Some(red), false, None, true, false).unwrap();
        assert!(shown.painted);
        assert!(!shown.evidence.background_visible);
        let green = AgentFrame::from_rgba([1, 1], vec![0, 255, 0, 255]);
        stage.present(Some(green), false, None, true, false).unwrap();
        let covered = stage.ensure_covered().unwrap();
        assert_eq!(covered.window_id, initial.window_id);
        assert!(covered.background_visible);

        stage.hide();
        assert!(stage.evidence().created);
        assert!(!stage.evidence().background_visible);
        let reopened = stage.ensure_covered().unwrap();
        assert_eq!(reopened.window_id, initial.window_id);
        stage.shutdown();
        assert!(!stage.evidence().created);
        assert!(supervisor.shutdown_and_wait(Duration::from_secs(1)));
    }
}

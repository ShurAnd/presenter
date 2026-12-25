use super::super::*;
use crate::agent_session::{
    AgentSession, PendingPresentationKind, MAX_PENDING_PRESENTATIONS_PER_AGENT,
};
use crate::reconciliation::ReconciliationDecision;
use crate::show_coordinator::{DisplayTransitionPhase, RecoveryPhase, RestoreOutcome, SlideSyncState};
use presentator_fleet::protocol::{AgentCapabilities, ChairmanAuthorityState, PresentationStatus};
use presentator_fleet::registry::{AgentConnectionState, AgentRecord};
use presentator_fleet::FleetEvent;
use std::cell::RefCell;
use std::path::Path;
use std::sync::mpsc::Receiver;

#[derive(Clone, Debug)]
struct RecordedCommand {
    kind: &'static str,
    agent_id: String,
    session_id: u64,
    operation_id: u64,
    show_id: u64,
    position: Option<u32>,
    mode: Option<DisplayMode>,
    file: Option<FileMeta>,
}

#[derive(Default)]
struct RecordingSink {
    commands: RefCell<Vec<RecordedCommand>>,
    attempts: RefCell<Vec<RecordedCommand>>,
    failures: RefCell<BTreeMap<(String, &'static str), String>>,
    show_failures: RefCell<BTreeMap<(String, &'static str, u64), String>>,
}

impl RecordingSink {
    fn clear(&self) {
        self.commands.borrow_mut().clear();
        self.attempts.borrow_mut().clear();
    }

    fn fail(&self, agent_id: &str, kind: &'static str, error: &str) {
        self.failures
            .borrow_mut()
            .insert((agent_id.into(), kind), error.into());
    }

    fn fail_show(&self, agent_id: &str, kind: &'static str, show_id: u64, error: &str) {
        self.show_failures
            .borrow_mut()
            .insert((agent_id.into(), kind, show_id), error.into());
    }

    fn commands(&self) -> Vec<RecordedCommand> {
        self.commands.borrow().clone()
    }

    fn for_agent(&self, kind: &str, agent_id: &str) -> Vec<RecordedCommand> {
        self.commands
            .borrow()
            .iter()
            .filter(|command| command.kind == kind && command.agent_id == agent_id)
            .cloned()
            .collect()
    }

    fn execute(&self, command: RecordedCommand) -> Result<(), String> {
        self.attempts.borrow_mut().push(command.clone());
        let error = self
            .show_failures
            .borrow()
            .get(&(command.agent_id.clone(), command.kind, command.show_id))
            .cloned()
            .or_else(|| {
                self.failures
                    .borrow()
                    .get(&(command.agent_id.clone(), command.kind))
                    .cloned()
            });
        if let Some(error) = error {
            return Err(error);
        }
        self.commands.borrow_mut().push(command);
        Ok(())
    }
}

fn recorded(
    kind: &'static str,
    agent_id: &str,
    session_id: u64,
    operation_id: u64,
    show_id: u64,
) -> RecordedCommand {
    RecordedCommand {
        kind,
        agent_id: agent_id.into(),
        session_id,
        operation_id,
        show_id,
        position: None,
        mode: None,
        file: None,
    }
}

impl FleetCommandSink for RecordingSink {
    fn media_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _presentation_sha256: &str,
        _slide: u32,
        _shape_id: i32,
        _control: MediaControl,
        _media: Option<presentator_core::interactive::MediaIdentity>,
    ) -> Result<(), String> {
        self.execute(recorded("media", agent_id, session_id, operation_id, show_id))
    }

    fn native_action(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _action: NativeAction,
    ) -> Result<(), String> {
        self.execute(recorded("native", agent_id, session_id, operation_id, show_id))
    }

    fn video_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        _control: VideoControl,
    ) -> Result<(), String> {
        self.execute(recorded("video", agent_id, session_id, operation_id, show_id))
    }

    fn go_to_slide(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
    ) -> Result<(), String> {
        let mut command = recorded("go_to", agent_id, session_id, operation_id, show_id);
        command.position = Some(position);
        self.execute(command)
    }

    fn pse_go_to(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
        _semantic_step: Option<i32>,
    ) -> Result<(), String> {
        let mut command = recorded("pse_go_to", agent_id, session_id, operation_id, show_id);
        command.position = Some(position);
        self.execute(command)
    }

    fn go_to_click(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
        _click: i32,
        _absolute_click: bool,
    ) -> Result<(), String> {
        let mut command = recorded("go_to_click", agent_id, session_id, operation_id, show_id);
        command.position = Some(position);
        self.execute(command)
    }

    fn open_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        file: &FileMeta,
        display_mode: DisplayMode,
        slide: Option<u32>,
        _total_slides: Option<u32>,
    ) -> Result<(), String> {
        let mut command = recorded("open", agent_id, session_id, operation_id, show_id);
        command.position = slide;
        command.mode = Some(display_mode);
        command.file = Some(file.clone());
        self.execute(command)
    }

    fn close_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
    ) -> Result<(), String> {
        self.execute(recorded("close", agent_id, session_id, operation_id, show_id))
    }

    fn force_reset(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
    ) -> Result<(), String> {
        self.execute(recorded("reset", agent_id, session_id, operation_id, show_id))
    }

    fn chairman_authority(
        &self,
        _agent_id: &str,
        _session_id: u64,
        _state: Option<&ChairmanAuthorityState>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn show_return(
        &self,
        _agent_id: &str,
        _session_id: u64,
        _state: Option<&ShowReturnState>,
    ) -> Result<(), String> {
        Ok(())
    }
}

struct TestFileLock;
impl presentator_storage::ports::FileLockGuard for TestFileLock {}

#[derive(Clone, Copy)]
struct TestFileLocks;

impl presentator_storage::ports::FileLockProvider for TestFileLocks {
    fn acquire(
        &self,
        _path: &Path,
    ) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        Ok(Box::new(TestFileLock))
    }

    fn acquire_with(
        &self,
        _path: &Path,
        _wait: Duration,
    ) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        Ok(Box::new(TestFileLock))
    }
}

struct Harness {
    runtime: ShowRuntime,
    sink: Arc<RecordingSink>,
    registry: AgentRegistry,
    recovery: crate::recovery::RecoveryService,
    _effects: Receiver<PlatformEffect>,
    now: Instant,
    modes: BTreeMap<String, DisplayMode>,
    count: usize,
    group_id: u64,
    show_base: u64,
    material: FileMeta,
    sequences: BTreeMap<String, u64>,
}

impl Harness {
    fn new(count: usize) -> Self {
        let (effects, receiver) = std::sync::mpsc::sync_channel(256);
        let mut runtime = ShowRuntime::new(effects);
        let sink = Arc::new(RecordingSink::default());
        runtime.test_dispatch_sink = Some(sink.clone());
        let mut registry = AgentRegistry::default();
        let mut modes = BTreeMap::new();
        for index in 0..count {
            let agent_id = Self::agent(index);
            let mut record = AgentRecord::new(&agent_id, &agent_id);
            record.state = AgentConnectionState::Online;
            record.session_id = Self::session(index);
            record.capabilities = AgentCapabilities {
                slide_sync: true,
                slide_animations: false,
                native_action: true,
                absolute_click: true,
                embedded_media: true,
                embedded_media_mute: true,
                ..AgentCapabilities::default()
            };
            record.preferred_display_mode = DisplayMode::Pse;
            registry.upsert(record);
            modes.insert(agent_id, DisplayMode::Pse);
        }
        Self {
            runtime,
            sink,
            registry,
            recovery: crate::recovery::RecoveryService::disabled("agent session test", Arc::new(TestFileLocks)),
            _effects: receiver,
            now: Instant::now(),
            modes,
            count,
            group_id: 0,
            show_base: 0,
            material: material("deck.pptx"),
            sequences: BTreeMap::new(),
        }
    }

    fn agent(index: usize) -> String {
        format!("agent-{index:02}")
    }

    fn session(index: usize) -> u64 {
        index as u64 + 1
    }

    fn show(&self, index: usize) -> u64 {
        self.show_base + index as u64 + 1
    }

    fn seed(&self, index: usize) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: Self::agent(index),
            session_id: self
                .registry
                .get(&Self::agent(index))
                .map_or(Self::session(index), |record| record.session_id),
            show_id: self.show(index),
            slide_sync: true,
            chairman_control: false,
            chairman_ack: false,
        }
    }

    fn start(&mut self) -> ShowDispatch {
        self.start_material("deck.pptx")
    }

    fn start_material(&mut self, name: &str) -> ShowDispatch {
        self.group_id += 1;
        self.show_base += 1000;
        self.material = material(name);
        self.sink.clear();
        let seeds = (0..self.count).map(|index| self.seed(index)).collect();
        self.runtime
            .start(
                self.group_id,
                self.material.clone(),
                seeds,
                &self.modes,
                &mut self.recovery,
                None,
                &self.registry,
                self.now,
            )
            .unwrap()
            .1
    }

    fn participant(&self, index: usize) -> &AgentSession {
        self.runtime
            .service
            .active()
            .and_then(|active| active.participants.get(&Self::agent(index)))
            .unwrap_or_else(|| panic!("{} is not active", Self::agent(index)))
    }

    fn pending(&self, index: usize) -> usize {
        let agent_id = Self::agent(index);
        self.runtime
            .service
            .active()
            .and_then(|active| active.participants.get(&agent_id))
            .map(AgentSession::pending_presentation_count)
            .unwrap_or(0)
            + self
                .runtime
                .service
                .retired()
                .filter(|retired| retired.participant.agent_id == agent_id)
                .map(|retired| retired.participant.pending_presentation_count())
                .sum::<usize>()
    }

    fn open(&self, index: usize) -> RecordedCommand {
        self.sink
            .for_agent("open", &Self::agent(index))
            .last()
            .cloned()
            .unwrap_or_else(|| panic!("no Open for {}", Self::agent(index)))
    }

    fn status(&mut self, command: &RecordedCommand, phase: PresentationPhase, slide: Option<u32>) -> PresentationStatus {
        let sequence = self.sequences.entry(command.agent_id.clone()).or_insert(0);
        *sequence += 1;
        let mut status = PresentationStatus::idle();
        status.session_id = command.session_id;
        status.operation_id = command.operation_id;
        status.show_id = command.show_id;
        status.phase = phase;
        status.confirmed = true;
        status.current_slide = slide;
        status.total_slides = Some(5);
        status.state_seq = *sequence;
        status.display_mode = command.mode.unwrap_or_else(|| {
            self.modes
                .get(&command.agent_id)
                .copied()
                .unwrap_or(DisplayMode::Pse)
        });
        if phase != PresentationPhase::Idle {
            status.file = Some(command.file.clone().unwrap_or_else(|| self.material.clone()));
        }
        status
    }

    fn observe(&mut self, index: usize, status: &PresentationStatus) {
        self.runtime.handle_fleet_event(
            &FleetEvent::PresentationState {
                agent_id: Self::agent(index),
                status: status.clone(),
            },
            &self.registry,
            self.now,
        );
    }

    fn reject(&mut self, index: usize, command: &RecordedCommand, error: &str) {
        self.runtime.handle_fleet_event(
            &FleetEvent::PresentationRejected {
                agent_id: Self::agent(index),
                session_id: command.session_id,
                operation_id: command.operation_id,
                show_id: command.show_id,
                error: error.into(),
            },
            &self.registry,
            self.now,
        );
    }

    fn shown(&mut self, index: usize) {
        let command = self.open(index);
        let status = self.status(&command, PresentationPhase::Shown, Some(1));
        self.observe(index, &status);
    }

    fn show_all(&mut self) {
        for index in 0..self.count {
            self.shown(index);
        }
    }

    fn acknowledge_navigation(&mut self, command: &RecordedCommand, index: usize, slide: u32) {
        let status = self.status(command, PresentationPhase::Shown, Some(slide));
        self.observe(index, &status);
    }

    fn disconnect(&mut self, index: usize) {
        let agent_id = Self::agent(index);
        let session_id = self.registry.get(&agent_id).unwrap().session_id;
        self.registry.offline(&agent_id, session_id, "test disconnect");
        self.runtime.handle_fleet_event(
            &FleetEvent::AgentOffline {
                agent_id,
                session_id,
                error: "test disconnect".into(),
            },
            &self.registry,
            self.now,
        );
    }

    fn reconnect(&mut self, index: usize) -> u64 {
        let agent_id = Self::agent(index);
        let previous = self.runtime.service.active()
            .and_then(|active| active.participants.get(&agent_id))
            .map(|participant| participant.session_id)
            .unwrap_or_else(|| Self::session(index));
        let session_id = previous + 100;
        let mut record = self.registry.get(&agent_id).cloned().unwrap_or_else(|| {
            AgentRecord::new(&agent_id, &agent_id)
        });
        record.state = AgentConnectionState::Online;
        record.session_id = session_id;
        record.capabilities.slide_sync = true;
        self.registry.upsert(record);
        self.runtime.handle_fleet_event(
            &FleetEvent::AgentActivity {
                agent_id,
                session_id,
                heartbeat: false,
            },
            &self.registry,
            self.now,
        );
        session_id
    }

    fn close(&mut self) -> ShowDispatch {
        self.sink.clear();
        self.runtime
            .close(None, &mut self.recovery, &self.registry, self.now)
            .unwrap()
            .1
    }

    fn acknowledge_close(&mut self, index: usize) {
        let command = self
            .sink
            .for_agent("close", &Self::agent(index))
            .last()
            .cloned()
            .unwrap();
        let status = self.status(&command, PresentationPhase::Idle, None);
        self.observe(index, &status);
    }

    fn dispatch_recovery(&mut self, index: usize) {
        let agent_id = Self::agent(index);
        self.runtime.restore(Some(&agent_id), self.now, &self.registry).unwrap();
        self.dispatch_automatic_recovery(index);
    }

    fn dispatch_automatic_recovery(&mut self, index: usize) {
        let agent_id = Self::agent(index);
        let request = self
            .runtime
            .service
            .recovery_requests()
            .into_iter()
            .find(|request| request.agent_id == agent_id)
            .expect("recovery Open request");
        let mut next = || next_presentation_id();
        let plan = self
            .runtime
            .service
            .recovery_open_plan(&request, self.now, &mut next);
        self.runtime
            .dispatch_plan(plan, &self.registry, self.now, &mut next);
    }

    fn observe_initial_idle(&mut self, index: usize) {
        let mut status = PresentationStatus::idle();
        status.session_id = self.participant(index).session_id;
        status.confirmed = true;
        self.observe(index, &status);
    }

    fn complete_reset(&mut self, index: usize) {
        let command = self
            .sink
            .for_agent("reset", &Self::agent(index))
            .last()
            .cloned()
            .unwrap();
        let status = self.status(&command, PresentationPhase::Idle, None);
        self.observe(index, &status);
    }

    fn complete_local_reset(&mut self) {
        let local = self
            .runtime
            .emergency
            .values()
            .filter_map(|reset| reset.local.as_ref())
            .last()
            .map(|local| (local.effect_id, local.generation));
        if let Some((id, generation)) = local {
            self.runtime.complete_effect(PlatformEffectResult {
                id,
                generation,
                status: EffectStatus::BackgroundVisible,
                error: None,
            });
        }
    }
}

fn material(name: &str) -> FileMeta {
    let byte = match name {
        "deck.pptx" => 'a',
        "image.png" => 'b',
        "document.pdf" => 'c',
        _ => 'd',
    };
    FileMeta {
        sha256: byte.to_string().repeat(64),
        size: 1,
        name: name.into(),
    }
}

#[test]
fn a01_one_normal_agent_completes_open() {
    let mut h = Harness::new(1);
    let dispatch = h.start();
    assert_eq!(dispatch.open_sent, 1);
    assert_eq!(h.pending(0), 1);
    h.shown(0);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(0).phase, PresentationPhase::Shown);
}

#[test]
fn a02_two_agents_acknowledge_independently() {
    let mut h = Harness::new(2);
    h.start();
    h.shown(1);
    assert_eq!(h.pending(0), 1);
    assert_eq!(h.pending(1), 0);
    h.shown(0);
    assert_eq!(h.runtime.service.pending_presentation_count(), 0);
}

#[test]
fn a03_unanswered_start_fails_only_one_of_three() {
    let mut h = Harness::new(3);
    h.start();
    h.shown(1);
    h.shown(2);
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert_eq!(h.participant(0).phase, PresentationPhase::Failed);
    assert!(h.participant(0).error.is_some());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
}

#[test]
fn a04_unanswered_close_preserves_unconfirmed_resource() {
    let mut h = Harness::new(3);
    h.start();
    h.show_all();
    h.close();
    h.acknowledge_close(1);
    h.acknowledge_close(2);
    h.runtime.tick(h.now + Duration::from_secs(46), &h.registry);
    assert!(h.runtime.service.active().is_none());
    let retired: Vec<_> = h.runtime.service.retired().collect();
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].participant.agent_id, Harness::agent(0));
    assert!(retired[0].participant.error.is_some());
    assert_ne!(retired[0].participant.phase, PresentationPhase::Idle);
}

#[test]
fn close_operation_zero_completion_uses_full_show_identity() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    let old_show = h.show(0);
    h.start_material("image.png");
    let new_show = h.show(0);
    let session = Harness::session(0);
    h.runtime.service.track_presentation(
        &Harness::agent(0),
        session,
        old_show,
        0,
        PendingPresentationKind::Close,
        h.now + Duration::from_secs(30),
    ).unwrap();
    h.runtime.service.track_presentation(
        &Harness::agent(0),
        session,
        new_show,
        0,
        PendingPresentationKind::Close,
        h.now + Duration::from_secs(30),
    ).unwrap();
    assert_eq!(h.pending(0), 3, "retired Close=0, active Close=0 и active Open");

    let mut status = PresentationStatus::idle();
    status.session_id = session;
    status.show_id = old_show;
    status.operation_id = 0;
    status.phase = PresentationPhase::Idle;
    assert!(h.runtime.service.complete_presentation(&Harness::agent(0), &status));
    assert_eq!(h.pending(0), 2);
    assert!(h.participant(0).matches_presentation(session, new_show, 0));

    status.show_id = new_show;
    assert!(h.runtime.service.complete_presentation(&Harness::agent(0), &status));
    assert_eq!(h.pending(0), 1, "новый Open остаётся независимым");
}

#[test]
fn a05_starting_agent_does_not_block_shown_agent_navigation() {
    let mut h = Harness::new(2);
    h.start();
    let opening = h.open(0);
    let starting = h.status(&opening, PresentationPhase::Starting, None);
    h.observe(0, &starting);
    h.shown(1);
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    assert!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).is_empty());
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(1)).len(), 1);
}

#[test]
fn a06_failed_agent_does_not_fail_healthy_peer() {
    let mut h = Harness::new(2);
    h.start();
    let command = h.open(0);
    let mut failed = h.status(&command, PresentationPhase::Failed, None);
    failed.error = Some("native launch failed".into());
    h.observe(0, &failed);
    h.shown(1);
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert!(h.participant(1).error.is_none());
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(1)).len(), 1);
}

#[test]
fn a07_unconfirmed_agent_keeps_diagnostic_error() {
    let mut h = Harness::new(2);
    h.start();
    h.shown(1);
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert!(h.participant(0).error.as_deref().unwrap().contains("срок"));
    assert_eq!(h.participant(0).phase, PresentationPhase::Failed);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn a08_slow_first_ack_does_not_block_second_navigation() {
    let mut h = Harness::new(2);
    h.start();
    h.shown(1);
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(1)).len(), 1);
    assert_eq!(h.pending(0), 1);
    assert_eq!(h.participant(1).current_position, Some(ShowPosition::Indexed(1)));
}

#[test]
fn a09_disconnect_during_start_keeps_peer_operational() {
    let mut h = Harness::new(2);
    h.start();
    h.disconnect(0);
    h.shown(1);
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    assert!(!h.participant(0).online);
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(1)).len(), 1);
}

#[test]
fn a10_disconnect_during_close_is_not_release_evidence() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.close();
    h.disconnect(0);
    h.acknowledge_close(1);
    assert!(!h.participant(0).online);
    assert_ne!(h.participant(0).phase, PresentationPhase::Idle);
    assert!(h.runtime.service.active().is_some());
}

#[test]
fn a11_reconnect_invalidates_only_old_session_pending() {
    let mut h = Harness::new(2);
    h.start();
    h.disconnect(0);
    let session = h.reconnect(0);
    assert_eq!(h.participant(0).session_id, session);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.pending(1), 1);
    assert_eq!(h.participant(1).session_id, Harness::session(1));
}

#[test]
fn a12_late_old_session_ack_cannot_complete_new_operation() {
    let mut h = Harness::new(1);
    h.start();
    let old = h.open(0);
    h.disconnect(0);
    let session = h.reconnect(0);
    h.runtime.service.track_presentation(
        &Harness::agent(0),
        session,
        old.show_id,
        old.operation_id + 10_000,
        PendingPresentationKind::Open,
        h.now + Duration::from_secs(30),
    ).unwrap();
    let stale = h.status(&old, PresentationPhase::Shown, Some(4));
    h.observe(0, &stale);
    assert!(h.participant(0).matches_presentation(
        session,
        old.show_id,
        old.operation_id + 10_000,
    ));
    assert_ne!(h.participant(0).current_position, Some(ShowPosition::Indexed(4)));
}

#[test]
fn a13_late_old_show_event_does_not_change_new_material() {
    let mut h = Harness::new(1);
    h.start();
    let old = h.open(0);
    h.shown(0);
    h.start_material("image.png");
    let new_show = h.participant(0).show_id;
    let stale = h.status(&old, PresentationPhase::Shown, Some(4));
    h.observe(0, &stale);
    assert_eq!(h.participant(0).show_id, new_show);
    assert_ne!(h.participant(0).actual_show_id, Some(old.show_id));
    assert_ne!(h.participant(0).current_position, Some(ShowPosition::Indexed(4)));
    assert_eq!(h.pending(0), 1);
}

#[test]
fn a14_duplicate_ack_is_idempotent() {
    let mut h = Harness::new(2);
    h.start();
    h.shown(1);
    h.shown(0);
    let command = h.open(0);
    let duplicate = h.status(&command, PresentationPhase::Shown, Some(1));
    h.sink.clear();
    h.observe(0, &duplicate);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.pending(1), 0);
    assert!(h.sink.commands().is_empty());
}

#[test]
fn a15_individual_force_reset_targets_only_one_agent() {
    let mut h = Harness::new(3);
    h.start();
    h.show_all();
    h.sink.clear();
    let dispatch = h.runtime.force_reset_agent(&Harness::agent(0), &h.registry, h.now).unwrap();
    assert_eq!(dispatch.sent, 1);
    assert_eq!(h.sink.for_agent("reset", &Harness::agent(0)).len(), 1);
    assert!(h.sink.for_agent("reset", &Harness::agent(1)).is_empty());
    assert!(h.sink.for_agent("reset", &Harness::agent(2)).is_empty());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
    h.complete_reset(0);
    assert!(h.runtime.service.active().is_some());
}

#[test]
fn a16_group_reset_reports_partial_terminal_result() {
    let mut h = Harness::new(3);
    h.start();
    h.show_all();
    h.sink.clear();
    h.sink.fail(&Harness::agent(1), "reset", "reset queue full");
    let dispatch = h.runtime.force_reset_show(&h.registry, h.now);
    assert_eq!(dispatch.sent, 2);
    assert_eq!(dispatch.failed, 1);
    h.complete_local_reset();
    h.complete_reset(0);
    h.complete_reset(2);
    let reset = h.runtime.emergency.values().last().unwrap();
    assert_ne!(reset.state, "confirmed");
    assert!(reset.targets.values().any(|target| target.state == "failed"));
    assert!(reset.targets.values().any(|target| target.state == "confirmed"));
}

#[test]
fn a17_individual_restore_uses_current_show_material_and_mode() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.runtime.force_reset_agent(&Harness::agent(0), &h.registry, h.now).unwrap();
    h.complete_reset(0);
    h.sink.clear();
    h.dispatch_recovery(0);
    let open = h.open(0);
    assert_eq!(open.file, Some(h.material.clone()));
    assert_eq!(open.mode, Some(DisplayMode::Pse));
    assert_eq!(open.show_id, h.participant(0).show_id);
    assert!(h.sink.for_agent("open", &Harness::agent(1)).is_empty());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn a18_participation_exclusion_does_not_close_group() {
    let mut h = Harness::new(3);
    h.start();
    h.show_all();
    h.sink.clear();
    h.runtime.exclude_participant(&Harness::agent(1), h.now, &h.registry).unwrap();
    assert_eq!(h.sink.for_agent("close", &Harness::agent(1)).len(), 1);
    assert!(h.sink.for_agent("close", &Harness::agent(0)).is_empty());
    assert_eq!(h.participant(0).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
}

#[test]
fn a19_confirmation_queue_overflow_rejects_only_one_agent() {
    let mut h = Harness::new(2);
    h.start();
    for offset in 0..(MAX_PENDING_PRESENTATIONS_PER_AGENT - 1) as u64 {
        h.runtime.service.track_presentation(
            &Harness::agent(0),
            Harness::session(0),
            h.show(0),
            50_000 + offset,
            PendingPresentationKind::Open,
            h.now + Duration::from_secs(30),
        ).unwrap();
    }
    h.sink.clear();
    let mut plan = NavigationPlan::default();
    for index in 0..2 {
        plan.open.push(OpenCommand {
            agent_id: Harness::agent(index),
            session_id: Harness::session(index),
            show_id: h.show(index),
            operation_id: 70_000 + index as u64,
            intent_seq: h.group_id,
            file: h.material.clone(),
            display_mode: DisplayMode::Pse,
            slide: Some(1),
            total_slides: Some(5),
        });
    }
    let mut next = || next_presentation_id();
    h.runtime.dispatch_plan(plan, &h.registry, h.now, &mut next);
    assert!(h.sink.attempts.borrow().iter().all(|command| command.agent_id != Harness::agent(0)));
    assert_eq!(h.sink.for_agent("open", &Harness::agent(1)).len(), 1);
    assert!(h.participant(0).error.as_deref().unwrap().contains("заполнена"));
    assert_eq!(h.pending(0), MAX_PENDING_PRESENTATIONS_PER_AGENT);
}

#[test]
fn a20_reconnect_does_not_replay_completed_next() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    let navigation = h.sink.for_agent("pse_go_to", &Harness::agent(0)).last().cloned().unwrap();
    h.acknowledge_navigation(&navigation, 0, 2);
    h.disconnect(0);
    h.reconnect(0);
    h.sink.clear();
    let resumed = RecordedCommand {
        operation_id: 0,
        ..navigation
    };
    let status = h.status(&resumed, PresentationPhase::Shown, Some(2));
    h.observe(0, &status);
    assert!(h.sink.commands().is_empty());
    assert_eq!(h.participant(0).current_position, Some(ShowPosition::Indexed(2)));
}

#[test]
fn a21_navigation_sequences_are_independent() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    let first_a = h.sink.for_agent("pse_go_to", &Harness::agent(0)).last().cloned().unwrap();
    let first_b = h.sink.for_agent("pse_go_to", &Harness::agent(1)).last().cloned().unwrap();
    h.acknowledge_navigation(&first_b, 1, 2);
    h.sink.clear();
    h.runtime.go_to(3, h.now, &h.registry).unwrap();
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).len(), 1);
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(1)).len(), 1);
    let second_a = h.sink.for_agent("pse_go_to", &Harness::agent(0)).last().cloned().unwrap();
    let second_b = h.sink.for_agent("pse_go_to", &Harness::agent(1)).last().cloned().unwrap();
    assert_ne!(second_a.operation_id, second_b.operation_id);
    h.acknowledge_navigation(&first_a, 0, 2);
    assert_eq!(h.participant(0).pending.as_ref().unwrap().operation_id, second_a.operation_id);
    assert_eq!(h.participant(0).inflight.map(|inflight| inflight.0), Some(second_a.operation_id));
    h.acknowledge_navigation(&second_a, 0, 3);
    assert!(h.participant(0).pending.is_none());
    assert_eq!(h.participant(0).current_position, Some(ShowPosition::Indexed(3)));
}

#[test]
fn a22_mixed_pse_native_keep_individual_engine_identity() {
    let mut h = Harness::new(3);
    h.modes.insert(Harness::agent(1), DisplayMode::Native);
    h.start();
    h.show_all();
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).len(), 1);
    assert_eq!(h.sink.for_agent("go_to", &Harness::agent(1)).len(), 1);
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(2)).len(), 1);
    assert_eq!(h.participant(0).actual_display_mode, Some(DisplayMode::Pse));
    assert_eq!(h.participant(1).actual_display_mode, Some(DisplayMode::Native));
}

#[test]
fn a23_material_change_does_not_propagate_one_agent_failure() {
    let mut h = Harness::new(3);
    h.start();
    h.show_all();
    h.sink.fail(&Harness::agent(0), "open", "agent unavailable");
    let dispatch = h.start_material("image.png");
    assert_eq!(dispatch.open_sent, 2);
    assert_eq!(dispatch.open_failed, 1);
    assert_eq!(h.participant(1).phase, PresentationPhase::Preparing);
    assert_eq!(h.participant(2).phase, PresentationPhase::Preparing);
    assert!(h.participant(1).error.is_none());
    assert!(h.participant(2).error.is_none());
    h.shown(1);
    h.shown(2);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
}

#[test]
fn a24_repeated_reconnect_does_not_accumulate_pending() {
    let mut h = Harness::new(1);
    h.start();
    for _ in 0..12 {
        h.disconnect(0);
        let session = h.reconnect(0);
        assert_eq!(h.pending(0), 0);
        h.runtime.service.track_presentation(
            &Harness::agent(0),
            session,
            h.show(0),
            next_presentation_id(),
            PendingPresentationKind::Open,
            h.now + Duration::from_secs(30),
        ).unwrap();
        assert_eq!(h.pending(0), 1);
    }
    assert_eq!(h.pending(0), 1);
    h.disconnect(0);
    h.reconnect(0);
    assert_eq!(h.pending(0), 0);
}

#[test]
fn a25_terminal_event_is_not_lost_when_peer_queue_is_full() {
    let mut h = Harness::new(2);
    h.start();
    for offset in 0..(MAX_PENDING_PRESENTATIONS_PER_AGENT - 1) as u64 {
        h.runtime.service.track_presentation(
            &Harness::agent(0),
            Harness::session(0),
            h.show(0),
            80_000 + offset,
            PendingPresentationKind::Open,
            h.now + Duration::from_secs(30),
        ).unwrap();
    }
    h.shown(1);
    assert_eq!(h.pending(1), 0);
    assert_eq!(h.pending(0), MAX_PENDING_PRESENTATIONS_PER_AGENT);
    let terminal = PresentationStatus {
        operation_id: 80_000,
        ..h.status(&h.open(0), PresentationPhase::Failed, None)
    };
    h.observe(0, &terminal);
    assert_eq!(h.pending(0), MAX_PENDING_PRESENTATIONS_PER_AGENT - 1);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn r01_async_ordinary_open_rejection_has_terminal_outcome() {
    let mut h = Harness::new(3);
    h.start();
    let rejected = h.open(0);
    h.reject(0, &rejected, "agent command queue full");
    h.reject(0, &rejected, "duplicate rejection");
    h.shown(1);
    h.shown(2);
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(0).phase, PresentationPhase::Failed);
    assert!(h.participant(0).error.as_deref().unwrap().contains("queue full"));
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
}

#[test]
fn r02_async_ordinary_close_rejection_is_unconfirmed_not_release() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.close();
    let rejected = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    h.reject(0, &rejected, "close queue full");
    let rejected_retired = h.runtime.service.retired().find(|retired| retired.participant.agent_id == Harness::agent(0)).unwrap();
    assert_eq!(rejected_retired.participant.phase, PresentationPhase::Failed);
    assert!(rejected_retired.participant.error.as_deref().unwrap().contains("close queue full"));
    h.acknowledge_close(1);
    assert_eq!(h.runtime.service.pending_presentation_count(), 0);
    assert!(h.runtime.service.active().is_none());
    let retired = h.runtime.service.retired().find(|retired| retired.participant.agent_id == Harness::agent(0)).unwrap();
    assert_eq!(retired.participant.phase, PresentationPhase::Failed);
}

#[test]
fn r03_async_retired_close_rejection_keeps_bounded_retry() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    h.runtime.exclude_participant(&Harness::agent(0), h.now, &h.registry).unwrap();
    let rejected = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    h.reject(0, &rejected, "retired close queue full");
    assert_eq!(h.pending(0), 0);
    h.sink.clear();
    h.runtime.tick(h.now + Duration::from_secs(3), &h.registry);
    assert_eq!(h.sink.for_agent("close", &Harness::agent(0)).len(), 1);
    assert!(h.runtime.service.retired().any(|retired| retired.participant.agent_id == Harness::agent(0)));
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn r04_r05_r06_rejections_respect_terminal_session_and_show_identity() {
    let mut h = Harness::new(1);
    h.start();
    let old = h.open(0);
    h.shown(0);
    h.reject(0, &old, "late rejection after Shown");
    assert_eq!(h.participant(0).phase, PresentationPhase::Shown);
    assert!(h.participant(0).error.is_none());

    h.start_material("image.png");
    let current = h.open(0);
    let mut stale_session = current.clone();
    stale_session.session_id += 100;
    h.reject(0, &stale_session, "stale session");
    assert_eq!(h.pending(0), 1);
    h.reject(0, &old, "stale show");
    assert_eq!(h.pending(0), 1);
    assert_eq!(h.participant(0).show_id, current.show_id);
}

fn close_identity_case(failed_show: usize) {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    let old_show = h.show(0);
    h.start_material("image.png");
    let new_show = h.show(0);
    let session = Harness::session(0);
    let agent = Harness::agent(0);
    let failed_show = if failed_show == 0 { old_show } else { new_show };
    h.sink.fail_show(&agent, "close", failed_show, "targeted close failure");
    h.close();
    let accepted_show = if failed_show == old_show { new_show } else { old_show };
    assert!(h.runtime.service.pending_presentation_count() >= 2);
    let status = PresentationStatus {
        session_id: session,
        show_id: accepted_show,
        operation_id: 0,
        phase: PresentationPhase::Idle,
        confirmed: true,
        ..PresentationStatus::idle()
    };
    assert!(h.runtime.service.complete_presentation(&agent, &status));
    assert_eq!(h.pending(0), 1, "только active Open должен остаться");
}

#[test]
fn r07_close_zero_failure_only_retired_preserves_active() {
    close_identity_case(0);
}

#[test]
fn r08_close_zero_failure_only_active_preserves_retired() {
    close_identity_case(1);
}

#[test]
fn r09_stale_state_seq_does_not_complete_current_open() {
    let mut h = Harness::new(1);
    h.start();
    let command = h.open(0);
    let mut starting = h.status(&command, PresentationPhase::Starting, None);
    starting.state_seq = 10;
    h.observe(0, &starting);
    let mut stale = h.status(&command, PresentationPhase::Shown, Some(1));
    stale.state_seq = 9;
    h.observe(0, &stale);
    assert_eq!(h.pending(0), 1);
    assert_eq!(h.participant(0).phase, PresentationPhase::Starting);
    assert_eq!(h.participant(0).current_position, None);
    let mut wrong_operation = h.status(&command, PresentationPhase::Shown, Some(1));
    wrong_operation.state_seq = 11;
    wrong_operation.operation_id += 100;
    h.observe(0, &wrong_operation);
    assert_eq!(h.pending(0), 1, "unsolicited Shown не завершает чужой OperationId");
}

#[test]
fn r10_unconfirmed_status_does_not_complete_open() {
    let mut h = Harness::new(1);
    h.start();
    let command = h.open(0);
    let mut unconfirmed = h.status(&command, PresentationPhase::Shown, Some(1));
    unconfirmed.confirmed = false;
    h.observe(0, &unconfirmed);
    assert_eq!(h.pending(0), 1);
    assert!(!h.participant(0).online);
}

#[test]
fn r11_wrong_material_does_not_complete_open() {
    let mut h = Harness::new(1);
    h.start();
    let command = h.open(0);
    let mut wrong = h.status(&command, PresentationPhase::Shown, Some(1));
    wrong.file = Some(material("other.pptx"));
    h.observe(0, &wrong);
    assert_eq!(h.pending(0), 1);
    assert_eq!(h.participant(0).phase, PresentationPhase::Preparing);
    assert_ne!(h.participant(0).actual_material, wrong.file);
}

#[test]
fn r12_duplicate_terminal_event_is_idempotent() {
    let mut h = Harness::new(2);
    h.start();
    let command = h.open(0);
    let mut failed = h.status(&command, PresentationPhase::Failed, None);
    failed.error = Some("open failed".into());
    h.observe(0, &failed);
    h.observe(0, &failed);
    h.shown(1);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(0).phase, PresentationPhase::Failed);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn r13_r14_r15_r16_unresponsive_agent_does_not_block_peers_or_next_start() {
    let mut h = Harness::new(3);
    h.start();
    h.shown(1);
    h.shown(2);
    h.sink.clear();
    h.runtime.go_to(2, h.now, &h.registry).unwrap();
    for index in [1, 2] {
        let navigation = h.sink.for_agent("pse_go_to", &Harness::agent(index)).last().cloned().unwrap();
        h.acknowledge_navigation(&navigation, index, 2);
    }
    assert!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).is_empty());
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert_eq!(h.participant(0).phase, PresentationPhase::Failed);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).current_position, Some(ShowPosition::Indexed(2)));
    assert_eq!(h.participant(2).current_position, Some(ShowPosition::Indexed(2)));

    h.start_material("image.png");
    h.shown(1);
    h.shown(2);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
    h.sink.clear();
    h.runtime.force_reset_agent(&Harness::agent(0), &h.registry, h.now).unwrap();
    let resets = h.sink.for_agent("reset", &Harness::agent(0));
    assert_eq!(resets.len(), 2, "active и прежний unconfirmed resource сбрасываются раздельно");
    for reset in resets {
        let idle = h.status(&reset, PresentationPhase::Idle, None);
        h.observe(0, &idle);
    }
    assert_eq!(h.sink.for_agent("reset", &Harness::agent(1)).len(), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(h.participant(2).phase, PresentationPhase::Shown);
    h.close();
    for index in [1, 2] {
        let closes = h.sink.for_agent("close", &Harness::agent(index));
        assert_eq!(closes.len(), 2, "active и retired Close подтверждаются раздельно");
        for close in closes {
            let idle = h.status(&close, PresentationPhase::Idle, None);
            h.observe(index, &idle);
        }
    }
    assert_eq!(h.runtime.service.pending_presentation_count(), 0);
}

#[test]
fn r17_late_legitimate_retired_idle_releases_only_retired_resource() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    h.runtime.exclude_participant(&Harness::agent(0), h.now, &h.registry).unwrap();
    let close = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    let idle = h.status(&close, PresentationPhase::Idle, None);
    h.observe(0, &idle);
    assert_eq!(h.pending(0), 0);
    assert!(h.runtime.service.retired().all(|retired| retired.participant.agent_id != Harness::agent(0)));
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn r18_terminal_failed_and_timeout_leave_no_pending() {
    let mut h = Harness::new(3);
    h.start();
    let command = h.open(0);
    let mut failed = h.status(&command, PresentationPhase::Failed, None);
    failed.error = Some("terminal failure".into());
    h.observe(0, &failed);
    h.shown(1);
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert_eq!(h.participant(2).phase, PresentationPhase::Failed);
    assert_eq!(h.runtime.service.pending_presentation_count(), 0);
}

#[test]
fn async_recovery_and_display_transition_rejections_keep_existing_contract() {
    let mut recovery = Harness::new(2);
    recovery.start();
    recovery.show_all();
    recovery.runtime.force_reset_agent(&Harness::agent(0), &recovery.registry, recovery.now).unwrap();
    recovery.complete_reset(0);
    recovery.sink.clear();
    recovery.dispatch_recovery(0);
    let open = recovery.open(0);
    recovery.reject(0, &open, "recovery queue full");
    assert_eq!(recovery.pending(0), 0);
    assert!(recovery.participant(0).recovery.as_ref().is_some_and(|state| {
        matches!(state.phase, RecoveryPhase::WaitingMaterial | RecoveryPhase::Failed)
    }));
    assert_eq!(recovery.participant(1).phase, PresentationPhase::Shown);

    let mut transition_close = Harness::new(1);
    transition_close.start();
    transition_close.shown(0);
    transition_close.runtime.request_display_mode(&Harness::agent(0), DisplayMode::Native, transition_close.now).unwrap();
    let mut next = || next_presentation_id();
    let close = transition_close.runtime.service.transition_close_command(&Harness::agent(0), transition_close.now, &mut next).unwrap().unwrap();
    let mut plan = NavigationPlan::default();
    plan.close.push(close);
    transition_close.runtime.dispatch_plan(plan, &transition_close.registry, transition_close.now, &mut next);
    let close = transition_close.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    transition_close.reject(0, &close, "transition close queue full");
    assert_eq!(transition_close.pending(0), 0);
    assert_eq!(transition_close.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);

    let mut transition_open = Harness::new(1);
    transition_open.start();
    transition_open.shown(0);
    transition_open.runtime.request_display_mode(&Harness::agent(0), DisplayMode::Native, transition_open.now).unwrap();
    let mut next = || next_presentation_id();
    let close = transition_open.runtime.service.transition_close_command(&Harness::agent(0), transition_open.now, &mut next).unwrap().unwrap();
    let mut plan = NavigationPlan::default();
    plan.close.push(close);
    transition_open.runtime.dispatch_plan(plan, &transition_open.registry, transition_open.now, &mut next);
    let close = transition_open.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    let idle = transition_open.status(&close, PresentationPhase::Idle, None);
    transition_open.observe(0, &idle);
    let open = transition_open.open(0);
    transition_open.reject(0, &open, "transition open queue full");
    assert_eq!(transition_open.pending(0), 0);
    assert_eq!(transition_open.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
}

#[test]
fn simulated_agent_sessions_1_2_10_24_50_have_linear_start_and_bounded_lifecycle() {
    for count in [1usize, 2, 10, 24, 50] {
        let mut h = Harness::new(count);
        let dispatch = h.start();
        assert_eq!(dispatch.open_sent, count, "count={count}");
        assert_eq!(dispatch.planning_snapshots, 1, "count={count}");
        assert_eq!(dispatch.planning_lookups, 4 * count, "count={count}");
        assert_eq!(h.runtime.service.active().unwrap().participants.len(), count);
        assert_eq!(h.runtime.service.pending_presentation_count(), count);

        for index in (0..count).rev() {
            h.shown(index);
            assert_eq!(h.pending(index), 0);
        }
        let disconnected = count / 3;
        for index in 0..disconnected {
            h.disconnect(index);
            assert!(!h.participant(index).online);
        }
        let reset_index = count - 1;
        h.sink.clear();
        h.runtime.force_reset_agent(&Harness::agent(reset_index), &h.registry, h.now).unwrap();
        assert_eq!(h.sink.commands().iter().filter(|command| command.kind == "reset").count(), 1);
        h.complete_reset(reset_index);
        for index in 0..disconnected {
            h.reconnect(index);
            assert_eq!(h.pending(index), 0);
        }
        h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
        assert!(h.runtime.service.pending_presentation_count() <= count);
        for index in 0..count {
            h.runtime.handle_fleet_event(
                &FleetEvent::AgentRemoved { agent_id: Harness::agent(index) },
                &h.registry,
                h.now,
            );
        }
        assert!(h.runtime.service.active().is_none(), "count={count}");
        assert_eq!(h.runtime.service.retired().count(), 0, "count={count}");
        assert_eq!(h.runtime.service.pending_presentation_count(), 0, "count={count}");
    }
}


#[test]
fn d36_runtime_scale_1_3_10_24_50_heartbeats_form_zero_commands() {
    for count in [1usize, 3, 10, 24, 50] {
        let mut h = Harness::new(count);
        h.start();
        h.show_all();
        let opens: Vec<RecordedCommand> = (0..count).map(|index| h.open(index)).collect();
        h.sink.clear();
        let mut decisions = 0usize;
        for round in 0..4u64 {
            for (index, open) in opens.iter().enumerate() {
                let status = h.status(open, PresentationPhase::Shown, Some(1));
                h.observe(index, &status);
                let agent_id = Harness::agent(index);
                h.runtime.handle_fleet_event(
                    &FleetEvent::AgentActivity {
                        agent_id: agent_id.clone(),
                        session_id: open.session_id,
                        heartbeat: true,
                    },
                    &h.registry,
                    h.now + Duration::from_millis(round * 10),
                );
                let plan = h.runtime.service.reconciliation_plan(
                    &agent_id,
                    true,
                    h.now + Duration::from_millis(round * 10),
                ).unwrap();
                assert_eq!(plan.decision, ReconciliationDecision::AlreadySynchronized);
                decisions += 1;
            }
            h.runtime.tick(h.now + Duration::from_millis(round * 10), &h.registry);
        }
        let commands = h.sink.commands().len();
        assert_eq!(decisions, count * 4);
        assert_eq!(commands, 0, "count={count}");
        eprintln!("D36_SCALE agents={count} decisions={decisions} commands={commands}");
    }
}


#[test]
fn fix1571_f01_f02_f03_reconnected_opening_has_bounded_lifecycle() {
    for phase in [PresentationPhase::Preparing, PresentationPhase::Starting, PresentationPhase::Closing] {
        let mut h = Harness::new(2);
        h.start();
        let original = h.open(0);
        let initial = h.status(&original, phase, None);
        h.observe(0, &initial);
        h.shown(1);
        h.disconnect(0);
        let mut session = h.reconnect(0);
        let mut resumed = h.status(&original, phase, None);
        resumed.session_id = session;
        h.observe(0, &resumed);
        h.sink.clear();
        for round in 0..4 {
            resumed.state_seq += 1;
            h.observe(0, &resumed);
            if round == 1 {
                h.disconnect(0);
                session = h.reconnect(0);
                resumed.session_id = session;
                h.observe(0, &resumed);
            }
            h.runtime.handle_fleet_event(
                &FleetEvent::AgentActivity {
                    agent_id: Harness::agent(0),
                    session_id: session,
                    heartbeat: true,
                },
                &h.registry,
                h.now,
            );
        }
        h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
        assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed, "phase={phase:?}");
        assert!(h.participant(0).error.is_some(), "phase={phase:?}");
        assert_eq!(h.pending(0), 0, "phase={phase:?}");
        assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty(), "phase={phase:?}");
        assert_eq!(h.participant(1).phase, PresentationPhase::Shown, "phase={phase:?}");
        h.runtime.tick(h.now + Duration::from_secs(300), &h.registry);
        assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty(), "phase={phase:?}");
    }
}

#[test]
fn fix1571_f11_f12_f13_reconnect_does_not_renew_automatic_open_budget() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    let mut opens = 0;
    for attempt in 0..5 {
        h.disconnect(0);
        h.reconnect(0);
        h.observe_initial_idle(0);
        h.now += Duration::from_secs(2);
        if h.runtime.service.recovery_requests().is_empty() {
            break;
        }
        h.dispatch_automatic_recovery(0);
        opens += 1;
        let open = h.open(0);
        h.reject(0, &open, "unstable connection");
        h.runtime.handle_fleet_event(
            &FleetEvent::AgentActivity {
                agent_id: Harness::agent(0),
                session_id: open.session_id,
                heartbeat: true,
            },
            &h.registry,
            h.now,
        );
        if attempt >= 2 {
            assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
        }
    }
    assert_eq!(opens, 3);
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().open_attempts, 3);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
    h.dispatch_recovery(0);
    assert_eq!(h.sink.for_agent("open", &Harness::agent(0)).len(), 4);
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().open_attempts, 1);
}

#[test]
fn fix1571_f15_f16_f23_material_conflict_survives_deadline_and_reconnect() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.disconnect(0);
    h.reconnect(0);
    h.observe_initial_idle(0);
    h.dispatch_automatic_recovery(0);
    let open = h.open(0);
    let mut wrong = h.status(&open, PresentationPhase::Shown, Some(1));
    wrong.file = Some(FileMeta { size: h.material.size + 1, ..h.material.clone() });
    h.observe(0, &wrong);
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    let conflict = h.participant(0).error.clone();
    h.sink.clear();
    h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert_eq!(h.participant(0).error, conflict);
    assert_eq!(h.pending(0), 0);
    h.observe(0, &wrong);
    h.runtime.tick(h.now + Duration::from_secs(300), &h.registry);
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    h.disconnect(0);
    h.reconnect(0);
    wrong.session_id = h.participant(0).session_id;
    h.observe(0, &wrong);
    h.runtime.tick(h.now + Duration::from_secs(301), &h.registry);
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert_eq!(h.participant(0).error, conflict);
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert!(h.sink.for_agent("close", &Harness::agent(0)).is_empty());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1571_policy_recovery_failed_cannot_be_bypassed_by_late_shown() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.disconnect(0);
    h.reconnect(0);
    h.observe_initial_idle(0);
    h.dispatch_automatic_recovery(0);
    let mut open = h.open(0);
    h.reject(0, &open, "recovery failed");
    for _ in 1..3 {
        h.now += Duration::from_secs(2);
        h.dispatch_automatic_recovery(0);
        open = h.open(0);
        h.reject(0, &open, "recovery failed");
    }
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    let late = h.status(&open, PresentationPhase::Shown, Some(4));
    h.sink.clear();
    h.observe(0, &late);
    assert!(h.sink.commands().is_empty());
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
}


#[test]
fn fix1571_f04_f18_legitimate_late_shown_preserves_live_player() {
    let mut h = Harness::new(2);
    h.start();
    let original = h.open(0);
    let starting = h.status(&original, PresentationPhase::Starting, None);
    h.observe(0, &starting);
    h.shown(1);
    h.disconnect(0);
    let session = h.reconnect(0);
    let original_show = h.participant(0).show_id;
    let mut shown = h.status(&original, PresentationPhase::Shown, Some(1));
    shown.session_id = session;
    h.sink.clear();
    h.observe(0, &shown);
    assert!(h.sink.commands().is_empty());
    assert!(h.participant(0).recovery.is_none());
    assert_eq!(h.participant(0).show_id, original_show);
    assert_eq!(h.participant(0).actual_show_id, Some(original_show));
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1571_f05_close_and_reset_cancel_recovery_wait() {
    let mut close = Harness::new(1);
    close.start();
    close.disconnect(0);
    close.reconnect(0);
    close.observe_initial_idle(0);
    close.dispatch_automatic_recovery(0);
    close.sink.clear();
    close.close();
    assert!(close.runtime.service.recovery_requests().is_empty());
    assert_eq!(close.sink.for_agent("close", &Harness::agent(0)).len(), 1);

    let mut reset = Harness::new(1);
    reset.start();
    reset.disconnect(0);
    reset.reconnect(0);
    reset.observe_initial_idle(0);
    reset.dispatch_automatic_recovery(0);
    reset.sink.clear();
    reset.runtime.force_reset_agent(&Harness::agent(0), &reset.registry, reset.now).unwrap();
    assert!(reset.runtime.service.active().and_then(|active| active.participants.get(&Harness::agent(0))).is_none());
    assert!(reset.runtime.service.recovery_requests().is_empty());
}

#[test]
fn fix1571_f06_f09_f10_f24_policy_controls_absolute_correction() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.runtime.go_to(5, h.now, &h.registry).unwrap();
    for index in 0..2 {
        let navigation = h.sink.for_agent("pse_go_to", &Harness::agent(index)).last().cloned().unwrap();
        h.acknowledge_navigation(&navigation, index, 5);
    }
    h.disconnect(0);
    let session = h.reconnect(0);
    let old_open = RecordedCommand {
        session_id: session,
        operation_id: 0,
        ..h.open(0)
    };
    let resumed = h.status(&old_open, PresentationPhase::Shown, Some(2));
    h.sink.clear();
    h.observe(0, &resumed);
    let corrections = h.sink.for_agent("pse_go_to", &Harness::agent(0));
    assert_eq!(corrections.len(), 1);
    assert_eq!(corrections[0].position, Some(5));
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert!(h.sink.for_agent("native", &Harness::agent(0)).is_empty());
    for _ in 0..4 {
        h.observe(0, &resumed);
    }
    assert_eq!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).len(), 1);
    h.acknowledge_navigation(&corrections[0], 0, 5);
    h.sink.clear();
    h.observe(0, &resumed);
    assert!(h.participant(0).recovery.is_none());
    assert!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).is_empty());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1571_f07_limited_capability_forbids_recovery_correction() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.disconnect(0);
    let session = h.reconnect(0);
    let mut record = h.registry.get(&Harness::agent(0)).unwrap().clone();
    record.capabilities.slide_sync = false;
    h.registry.upsert(record.clone());
    h.runtime.handle_fleet_event(&FleetEvent::AgentUpsert(record), &h.registry, h.now);
    let old_open = RecordedCommand { session_id: session, operation_id: 0, ..h.open(0) };
    let resumed = h.status(&old_open, PresentationPhase::Shown, Some(4));
    h.sink.clear();
    h.observe(0, &resumed);
    assert!(h.sink.commands().is_empty());
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert_ne!(h.participant(0).state(1), SlideSyncState::Synchronized);
}

#[test]
fn fix1571_f14_new_material_receives_new_recovery_budget() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.disconnect(0);
    h.start_material("image.png");
    h.reconnect(0);
    h.observe_initial_idle(0);
    h.sink.clear();
    h.dispatch_automatic_recovery(0);
    let open = h.open(0);
    assert_eq!(open.file, Some(material("image.png")));
    assert_eq!(h.participant(0).recovery.as_ref().unwrap().open_attempts, 1);
}

#[test]
fn fix1571_f19_reconnect_applies_only_latest_of_a_b_c_d() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    let old = h.open(0);
    h.disconnect(0);
    h.start_material("image.png");
    h.start_material("document.pdf");
    h.start_material("other.pptx");
    h.shown(1);
    let latest = h.material.clone();
    let latest_show = h.show(0);
    let session = h.reconnect(0);
    let mut live_old = h.status(&old, PresentationPhase::Shown, Some(1));
    live_old.session_id = session;
    h.sink.clear();
    h.observe(0, &live_old);
    h.runtime.tick(h.now + Duration::from_secs(1), &h.registry);
    let closes = h.sink.for_agent("close", &Harness::agent(0));
    assert_eq!(closes.len(), 1, "известный живой A закрывается перед D");
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty(), "Open D ждёт release A");
    h.acknowledge_close(0);
    if h.runtime.service.recovery_requests().iter().any(|request| request.agent_id == Harness::agent(0)) {
        h.dispatch_automatic_recovery(0);
    }
    let opens = h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0].file.as_ref(), Some(&latest));
    assert_eq!(opens[0].show_id, latest_show);
    assert!(h.sink.for_agent("open", &Harness::agent(1)).is_empty());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1571_f20_force_reset_blocks_late_shown_and_heartbeats() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    let old = h.open(0);
    h.runtime.force_reset_agent(&Harness::agent(0), &h.registry, h.now).unwrap();
    h.complete_reset(0);
    h.disconnect(0);
    let session = h.reconnect(0);
    h.sink.clear();
    let mut late = h.status(&old, PresentationPhase::Shown, Some(1));
    late.session_id = session;
    h.observe(0, &late);
    for _ in 0..4 {
        h.runtime.handle_fleet_event(
            &FleetEvent::AgentActivity {
                agent_id: Harness::agent(0),
                session_id: session,
                heartbeat: true,
            },
            &h.registry,
            h.now,
        );
        h.runtime.tick(h.now, &h.registry);
    }
    assert!(h.sink.commands().is_empty());
    assert!(h.runtime.service.active().and_then(|active| active.participants.get(&Harness::agent(0))).is_none());
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1571_f21_video_recovery_is_bounded_across_reconnect() {
    let mut h = Harness::new(2);
    h.start_material("movie.mp4");
    h.show_all();
    h.sink.clear();
    h.disconnect(0);
    h.reconnect(0);
    h.observe_initial_idle(0);
    let open = h.open(0);
    h.reject(0, &open, "video open failed");
    assert_eq!(h.participant(0).video_recovery.as_ref().unwrap().phase, crate::show_coordinator::VideoRecoveryPhase::Failed);
    for _ in 0..4 {
        h.disconnect(0);
        h.reconnect(0);
        h.observe_initial_idle(0);
        h.now += Duration::from_secs(2);
        h.runtime.tick(h.now, &h.registry);
    }
    assert_eq!(h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);

    let mut opening = Harness::new(1);
    opening.start_material("movie.mp4");
    let original = opening.open(0);
    let preparing = opening.status(&original, PresentationPhase::Preparing, None);
    opening.observe(0, &preparing);
    opening.disconnect(0);
    let session = opening.reconnect(0);
    let mut resumed = preparing;
    resumed.session_id = session;
    opening.observe(0, &resumed);
    opening.sink.clear();
    opening.runtime.tick(opening.now + Duration::from_secs(121), &opening.registry);
    assert_eq!(opening.participant(0).video_recovery.as_ref().unwrap().phase, crate::show_coordinator::VideoRecoveryPhase::Failed);
    assert!(opening.sink.commands().is_empty());
    assert_eq!(opening.pending(0), 0);
}


struct Fix1572Recovery {
    h: Harness,
    old: RecordedCommand,
    close: RecordedCommand,
    live_old: PresentationStatus,
}

fn fix1572_recovery() -> Fix1572Recovery {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    let old = h.open(0);
    h.disconnect(0);
    h.start_material("image.png");
    h.start_material("document.pdf");
    h.start_material("other.pptx");
    h.shown(1);
    let session = h.reconnect(0);
    let mut live_old = h.status(&old, PresentationPhase::Shown, Some(1));
    live_old.session_id = session;
    h.sink.clear();
    h.observe(0, &live_old);
    h.runtime.tick(h.now + Duration::from_secs(1), &h.registry);
    let close = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    Fix1572Recovery { h, old, close, live_old }
}

impl Fix1572Recovery {
    fn failed_close(&mut self) -> PresentationStatus {
        let mut failed = self.h.status(&self.close, PresentationPhase::Failed, None);
        failed.file = self.old.file.clone();
        failed.error = Some("retired close failed".into());
        self.h.observe(0, &failed);
        failed
    }

    fn expire_close(&mut self) {
        self.h.now += Duration::from_secs(46);
        self.h.runtime.tick(self.h.now, &self.h.registry);
        let recovery = self.h.participant(0).recovery.as_ref().unwrap();
        assert_eq!(recovery.phase, RecoveryPhase::Failed);
        assert_eq!(recovery.operation_id, None);
        assert_eq!(recovery.operation_deadline, None);
        assert!(recovery.error.as_deref().unwrap().contains("45"));
    }

    fn open_latest(&mut self) {
        if self.h.runtime.service.recovery_requests().iter().any(|request| request.agent_id == Harness::agent(0)) {
            self.h.dispatch_automatic_recovery(0);
        }
    }

    fn assert_no_new_player_commands(&self) {
        assert!(self.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
        assert!(self.h.sink.for_agent("go_to", &Harness::agent(0)).is_empty());
    }
}

#[test]
fn fix1572_t01_retired_failed_is_not_release() {
    let mut scenario = fix1572_recovery();
    scenario.failed_close();
    assert!(scenario.h.runtime.service.retired().any(|retired| retired.participant.agent_id == Harness::agent(0)));
    assert_ne!(scenario.h.participant(0).phase, PresentationPhase::Idle);
    assert_ne!(scenario.h.participant(0).observation_confirmed && scenario.h.participant(0).actual_show_id.is_none(), true);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert!(scenario.h.participant(0).error.as_deref().unwrap().contains("retired close failed"));
    assert_eq!(scenario.h.pending(0), 0);
}

#[test]
fn fix1572_t02_retired_failed_does_not_open_latest() {
    let mut scenario = fix1572_recovery();
    scenario.failed_close();
    scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(2), &scenario.h.registry);
    scenario.open_latest();
    scenario.assert_no_new_player_commands();
    assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 1);
    assert_eq!(scenario.h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1572_t03_t04_rejected_retired_idle_preserves_recovery() {
    for case in ["stale", "material", "size", "session", "show"] {
        let mut scenario = fix1572_recovery();
        let deadline = scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline;
        let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
        match case {
            "stale" => idle.state_seq = scenario.h.runtime.service.retired()
                .find(|retired| retired.participant.agent_id == Harness::agent(0))
                .unwrap().participant.state_seq - 1,
            "material" => idle.file = Some(material("image.png")),
            "size" => idle.file = Some(FileMeta { size: 2, ..material("deck.pptx") }),
            "session" => idle.session_id += 10_000,
            "show" => idle.show_id += 10_000,
            _ => unreachable!(),
        }
        scenario.h.sink.clear();
        scenario.h.observe(0, &idle);
        scenario.open_latest();
        assert!(scenario.h.runtime.service.retired().any(|retired| retired.participant.agent_id == Harness::agent(0)), "case={case}");
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Closing, "case={case}");
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline, deadline, "case={case}");
        scenario.assert_no_new_player_commands();
    }
}

#[test]
fn fix1572_t05_unconfirmed_idle_preserves_evidence() {
    let mut scenario = fix1572_recovery();
    let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle.confirmed = false;
    scenario.h.sink.clear();
    scenario.h.observe(0, &idle);
    scenario.open_latest();
    assert!(scenario.h.runtime.service.retired().any(|retired| retired.participant.agent_id == Harness::agent(0)));
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Closing);
    scenario.assert_no_new_player_commands();
}

#[test]
fn fix1572_t06_t07_t08_accepted_idle_releases_once() {
    for with_file in [true, false] {
        let mut scenario = fix1572_recovery();
        let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
        if with_file {
            idle.file = scenario.old.file.clone();
        }
        scenario.h.observe(0, &idle);
        scenario.open_latest();
        let opens = scenario.h.sink.for_agent("open", &Harness::agent(0));
        assert_eq!(opens.len(), 1, "with_file={with_file}");
        assert_eq!(opens[0].file, Some(material("other.pptx")));
        assert!(scenario.h.runtime.service.retired().all(|retired| retired.participant.agent_id != Harness::agent(0) || retired.participant.show_id != scenario.old.show_id));
        scenario.h.sink.clear();
        scenario.h.observe(0, &idle);
        scenario.open_latest();
        scenario.assert_no_new_player_commands();
    }

    let mut restarted = fix1572_recovery();
    restarted.h.sink.clear();
    restarted.h.observe_initial_idle(0);
    restarted.open_latest();
    assert_eq!(restarted.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert!(restarted.h.runtime.service.retired().all(|retired| retired.participant.agent_id != Harness::agent(0)));
}

#[test]
fn fix1572_t09_close_timeout_is_terminal_and_bounded() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    scenario.open_latest();
    scenario.assert_no_new_player_commands();
    assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 1);
    assert_eq!(scenario.h.pending(0), 0);
}

#[test]
fn fix1572_t10_t11_late_telemetry_does_not_revive_terminal_close() {
    for phase in [PresentationPhase::Shown, PresentationPhase::Preparing, PresentationPhase::Starting, PresentationPhase::Closing] {
        let mut scenario = fix1572_recovery();
        scenario.expire_close();
        let original_error = scenario.h.participant(0).recovery.as_ref().unwrap().error.clone();
        scenario.h.sink.clear();
        for _ in 0..3 {
            let mut late = scenario.h.status(&scenario.old, phase, Some(1));
            late.session_id = scenario.close.session_id;
            scenario.h.observe(0, &late);
            scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(1), &scenario.h.registry);
        }
        let recovery = scenario.h.participant(0).recovery.as_ref().unwrap();
        assert_eq!(recovery.phase, RecoveryPhase::Failed, "phase={phase:?}");
        assert_eq!(recovery.operation_deadline, None, "phase={phase:?}");
        assert_eq!(recovery.error, original_error, "phase={phase:?}");
        assert!(scenario.h.sink.commands().is_empty(), "phase={phase:?}");
        assert!(scenario.h.runtime.service.retired().any(|retired| retired.participant.agent_id == Harness::agent(0)));
    }
}

#[test]
fn fix1572_t12_reconnect_and_heartbeat_preserve_terminal_close() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    let session = scenario.h.reconnect(0);
    scenario.h.sink.clear();
    let mut late = scenario.live_old.clone();
    late.session_id = session;
    late.state_seq += 1;
    scenario.h.observe(0, &late);
    scenario.h.runtime.handle_fleet_event(&FleetEvent::AgentActivity {
        agent_id: Harness::agent(0), session_id: session, heartbeat: true,
    }, &scenario.h.registry, scenario.h.now);
    scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(1), &scenario.h.registry);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert!(scenario.h.sink.commands().is_empty());
}

#[test]
fn fix1572_t13_repeated_closing_does_not_extend_deadline() {
    let mut scenario = fix1572_recovery();
    let deadline = scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline;
    scenario.h.sink.clear();
    for elapsed in [2, 3, 4] {
        let mut closing = scenario.h.status(&scenario.old, PresentationPhase::Closing, None);
        closing.session_id = scenario.close.session_id;
        scenario.h.observe(0, &closing);
        scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(elapsed), &scenario.h.registry);
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline, deadline);
    }
    assert!(scenario.h.sink.commands().is_empty());
}

#[test]
fn fix1572_t14_late_legitimate_release_after_timeout_is_accepted() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle.operation_id = idle.operation_id.wrapping_add(1000);
    scenario.h.sink.clear();
    scenario.h.observe(0, &idle);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert!(scenario.h.runtime.service.retired().all(|retired| retired.participant.agent_id != Harness::agent(0) || retired.participant.show_id != scenario.old.show_id));
    assert!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.is_empty());
}

#[test]
fn fix1572_t15_force_reset_after_timeout_remains_available() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    scenario.h.sink.clear();
    scenario.h.runtime.force_reset_agent(&Harness::agent(0), &scenario.h.registry, scenario.h.now).unwrap();
    assert_eq!(scenario.h.sink.for_agent("reset", &Harness::agent(0)).len(), 4);
    assert!(scenario.h.sink.for_agent("reset", &Harness::agent(1)).is_empty());
    scenario.h.complete_reset(0);
    assert_eq!(scenario.h.pending(0), 0);
    assert_eq!(scenario.h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn fix1572_t16_restore_after_timeout_recloses_known_resource() {
    for terminal in ["failed", "timeout"] {
        let mut scenario = fix1572_recovery();
        if terminal == "failed" {
            scenario.failed_close();
        } else {
            scenario.expire_close();
        }
        scenario.h.sink.clear();
        scenario.h.runtime.restore(Some(&Harness::agent(0)), scenario.h.now, &scenario.h.registry).unwrap();
        assert!(scenario.h.runtime.service.recovery_requests().iter().all(|request| request.agent_id != Harness::agent(0)));
        let mut live = scenario.h.status(&scenario.old, PresentationPhase::Shown, Some(1));
        live.session_id = scenario.close.session_id;
        scenario.h.observe(0, &live);
        assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 1, "terminal={terminal}");
        assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty(), "terminal={terminal}");
        scenario.h.acknowledge_close(0);
        scenario.open_latest();
        assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1, "terminal={terminal}");
    }

    let mut new_start = fix1572_recovery();
    new_start.expire_close();
    new_start.h.start_material("image.png");
    let opens = new_start.h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0].file, Some(material("image.png")));
    assert!(new_start.h.pending(0) <= MAX_PENDING_PRESENTATIONS_PER_AGENT * 4);
}

#[test]
fn fix1572_t17_t18_failure_is_scoped_and_leaves_no_orphans() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    let pending_before = scenario.h.pending(0);
    let healthy_pending_before = scenario.h.pending(1);
    for _ in 0..5 {
        let mut late = scenario.live_old.clone();
        late.state_seq += 1;
        scenario.h.observe(0, &late);
        scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(1), &scenario.h.registry);
    }
    assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 1);
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert!(scenario.h.sink.for_agent("go_to", &Harness::agent(0)).is_empty());
    assert!(scenario.h.sink.for_agent("reset", &Harness::agent(0)).is_empty());
    assert_eq!(scenario.h.pending(0), pending_before);
    assert_eq!(scenario.h.participant(0).pending_presentation_count(), 0);
    assert_eq!(scenario.h.runtime.service.retired().find(|retired| retired.participant.agent_id == Harness::agent(0) && retired.participant.show_id == scenario.old.show_id).unwrap().participant.pending_presentation_count(), 0);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.len(), 1);
    assert_eq!(scenario.h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(scenario.h.pending(1), healthy_pending_before);
    scenario.h.acknowledge_close(0);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.is_empty());
}

fn p1582_restore_direct_idle(terminal: &str) {
    let mut scenario = fix1572_recovery();
    if terminal == "timeout" {
        scenario.expire_close();
    } else {
        scenario.failed_close();
    }
    scenario.h.sink.clear();
    scenario.h.runtime.restore(
        Some(&Harness::agent(0)),
        scenario.h.now,
        &scenario.h.registry,
    ).unwrap();
    let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle.operation_id = idle.operation_id.wrapping_add(1000);
    let mut historical = idle.clone();
    historical.show_id = historical.show_id.wrapping_add(10_000);
    scenario.h.observe(0, &historical);
    scenario.open_latest();
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::AwaitingStatus);
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty(),
        "terminal={terminal}: чужой ShowId не считается release");
    scenario.h.observe(0, &idle);
    assert_eq!(
        scenario.h.participant(0).recovery.as_ref().unwrap().phase,
        RecoveryPhase::WaitingMaterial,
        "terminal={terminal}"
    );
    scenario.open_latest();
    let opens = scenario.h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1, "terminal={terminal}");
    assert_eq!(opens[0].file, Some(material("other.pptx")), "terminal={terminal}");
    assert!(scenario.h.runtime.service.retired().all(|retired| {
        retired.participant.agent_id != Harness::agent(0)
            || retired.participant.show_id != scenario.old.show_id
    }), "terminal={terminal}");
    scenario.h.observe(0, &idle);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1,
        "terminal={terminal}: duplicate Idle не создаёт второй Open");
}

#[test]
fn p1582_p01_timeout_restore_then_direct_idle_opens_latest_once() {
    p1582_restore_direct_idle("timeout");
}

#[test]
fn p1582_p02_failed_restore_then_direct_idle_opens_latest_once() {
    p1582_restore_direct_idle("failed");
}

fn p1582_two_restored_blockers() -> (Fix1572Recovery, PresentationStatus) {
    let mut scenario = fix1572_recovery();
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let mut shown_other = scenario.live_old.clone();
    shown_other.show_id = other_show;
    shown_other.file = Some(other_material);
    shown_other.phase = PresentationPhase::Shown;
    shown_other.state_seq = scenario.h.participant(0).state_seq + 1;
    scenario.h.observe(0, &shown_other);
    assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 2);
    scenario.expire_close();
    (scenario, shown_other)
}

#[test]
fn p1582_p04_p05_p08_p26_restore_preserves_all_blocking_show_ids() {
    for first_release in ["b", "a"] {
        let (mut scenario, shown_b) = p1582_two_restored_blockers();
        scenario.h.sink.clear();
        scenario.h.runtime.restore(
            Some(&Harness::agent(0)),
            scenario.h.now,
            &scenario.h.registry,
        ).unwrap();
        let recovery = scenario.h.participant(0).recovery.as_ref().unwrap();
        assert!(recovery.close_operations.contains_key(&scenario.old.show_id));
        assert!(recovery.close_operations.contains_key(&shown_b.show_id));
        assert!(recovery.close_operations.values().all(|operation| *operation == 0));
        assert_eq!(recovery.phase, RecoveryPhase::AwaitingStatus);

        let mut idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
        idle_a.operation_id = idle_a.operation_id.wrapping_add(1000);
        let mut idle_b = shown_b.clone();
        idle_b.phase = PresentationPhase::Idle;
        idle_b.file = None;
        idle_b.operation_id = idle_b.operation_id.wrapping_add(2000);
        idle_b.state_seq += 1;
        let (first, second) = if first_release == "b" {
            (idle_b.clone(), idle_a.clone())
        } else {
            (idle_a.clone(), idle_b.clone())
        };
        scenario.h.observe(0, &first);
        scenario.h.runtime.tick(scenario.h.now, &scenario.h.registry);
        scenario.open_latest();
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Closing);
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.len(), 1);
        assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty(),
            "release {first_release} не освобождает второй ресурс");

        scenario.h.observe(0, &second);
        scenario.h.runtime.tick(scenario.h.now, &scenario.h.registry);
        scenario.open_latest();
        let opens = scenario.h.sink.for_agent("open", &Harness::agent(0));
        assert_eq!(opens.len(), 1, "order={first_release}");
        assert_eq!(opens[0].file, Some(material("other.pptx")));
        scenario.h.shown(0);
        scenario.h.runtime.tick(scenario.h.now, &scenario.h.registry);
        assert!(scenario.h.participant(0).recovery.is_none());
        assert_eq!(scenario.h.pending(0), 0, "P25: terminal completion не оставляет pending");
        assert_eq!(scenario.h.participant(1).phase, PresentationPhase::Shown);

        scenario.h.observe(0, &first);
        scenario.h.observe(0, &second);
        scenario.open_latest();
        assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1,
            "P08: duplicate release не создаёт Open");
    }
}

#[test]
fn p1582_p07_reconnect_between_restore_and_direct_release() {
    let mut scenario = fix1572_recovery();
    scenario.expire_close();
    scenario.h.sink.clear();
    scenario.h.runtime.restore(
        Some(&Harness::agent(0)),
        scenario.h.now,
        &scenario.h.registry,
    ).unwrap();
    let session = scenario.h.reconnect(0);
    let mut idle = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle.session_id = session;
    idle.operation_id = idle.operation_id.wrapping_add(1000);
    scenario.h.observe(0, &idle);
    scenario.h.runtime.tick(scenario.h.now, &scenario.h.registry);
    scenario.open_latest();
    let opens = scenario.h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0].session_id, session);
    assert_eq!(opens[0].file, Some(material("other.pptx")));
    scenario.h.shown(0);
    assert!(scenario.h.participant(0).recovery.is_none());
    assert_eq!(scenario.h.pending(0), 0);
    assert_eq!(scenario.h.participant(1).phase, PresentationPhase::Shown);
}

fn p1582_begin_native_transition(h: &mut Harness) -> RecordedCommand {
    h.runtime.request_display_mode(&Harness::agent(0), DisplayMode::Native, h.now).unwrap();
    let mut next = || next_presentation_id();
    let close = h.runtime.service
        .transition_close_command(&Harness::agent(0), h.now, &mut next)
        .unwrap()
        .expect("transition Close");
    let mut plan = NavigationPlan::default();
    plan.close.push(close);
    h.runtime.dispatch_plan(plan, &h.registry, h.now, &mut next);
    h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap()
}

#[test]
fn p1582_p16_p23_reconnect_during_transition_close_has_one_recovery_open() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    let close = p1582_begin_native_transition(&mut h);
    h.disconnect(0);
    let session = h.reconnect(0);
    assert!(h.participant(0).display_transition.is_none());
    assert!(h.participant(0).recovery.as_ref().unwrap().resume_transition);
    let mut idle = h.status(&close, PresentationPhase::Idle, None);
    idle.session_id = session;
    idle.operation_id = idle.operation_id.wrapping_add(1000);
    h.observe(0, &idle);
    h.runtime.tick(h.now, &h.registry);
    h.dispatch_automatic_recovery(0);
    let opens = h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1, "Recovery и DisplayTransition не дублируют Open");
    assert_eq!(opens[0].mode, Some(DisplayMode::Native));
    assert!(h.participant(0).display_transition.is_none());
    h.shown(0);
    h.runtime.tick(h.now, &h.registry);
    assert!(h.participant(0).recovery.is_none());
    assert_eq!(h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn p1582_p17_p22_reconnect_during_transition_open_rejects_stale_ack() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    let close = p1582_begin_native_transition(&mut h);
    let idle = h.status(&close, PresentationPhase::Idle, None);
    h.observe(0, &idle);
    let interrupted = h.open(0);
    assert_eq!(interrupted.mode, Some(DisplayMode::Native));
    h.disconnect(0);
    let session = h.reconnect(0);
    h.sink.clear();
    let stale = h.status(&interrupted, PresentationPhase::Shown, Some(1));
    h.observe(0, &stale);
    assert!(h.sink.commands().is_empty(), "stale ACK прежней SessionId не завершает recovery");

    let mut idle_new = h.status(&interrupted, PresentationPhase::Idle, None);
    idle_new.session_id = session;
    idle_new.operation_id = idle_new.operation_id.wrapping_add(1000);
    h.observe(0, &idle_new);
    h.runtime.tick(h.now, &h.registry);
    h.dispatch_automatic_recovery(0);
    let opens = h.sink.for_agent("open", &Harness::agent(0));
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0].show_id, interrupted.show_id);
    assert_ne!(opens[0].operation_id, interrupted.operation_id);
    assert!(h.participant(0).display_transition.is_none());
    h.shown(0);
    h.runtime.tick(h.now, &h.registry);
    assert!(h.participant(0).recovery.is_none());
    assert_eq!(h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn p1582_p18_p19_close_and_open_failures_stop_transition() {
    let mut close_failure = Harness::new(1);
    close_failure.start();
    close_failure.shown(0);
    close_failure.sink.clear();
    let close = p1582_begin_native_transition(&mut close_failure);
    let mut failed = close_failure.status(&close, PresentationPhase::Failed, None);
    failed.error = Some("close failed".into());
    close_failure.observe(0, &failed);
    assert_eq!(close_failure.participant(0).display_transition.as_ref().unwrap().phase,
        DisplayTransitionPhase::Failed);
    assert!(close_failure.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert_eq!(close_failure.pending(0), 0);
    close_failure.runtime.tick(close_failure.now + Duration::from_secs(31), &close_failure.registry);
    assert!(close_failure.sink.for_agent("open", &Harness::agent(0)).is_empty());

    let mut open_failure = Harness::new(1);
    open_failure.start();
    open_failure.shown(0);
    open_failure.sink.clear();
    let close = p1582_begin_native_transition(&mut open_failure);
    let idle = open_failure.status(&close, PresentationPhase::Idle, None);
    open_failure.observe(0, &idle);
    let open = open_failure.open(0);
    let mut failed = open_failure.status(&open, PresentationPhase::Failed, None);
    failed.error = Some("open failed".into());
    open_failure.observe(0, &failed);
    assert_eq!(open_failure.participant(0).display_transition.as_ref().unwrap().phase,
        DisplayTransitionPhase::Failed);
    assert_eq!(open_failure.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    assert_eq!(open_failure.pending(0), 0);
    open_failure.runtime.tick(open_failure.now + Duration::from_secs(31), &open_failure.registry);
    assert_eq!(open_failure.sink.for_agent("open", &Harness::agent(0)).len(), 1);
}

#[test]
fn p1582_p20_force_reset_cancels_display_transition_without_affecting_peer() {
    let mut h = Harness::new(2);
    h.start();
    h.show_all();
    h.sink.clear();
    let close = p1582_begin_native_transition(&mut h);
    h.runtime.force_reset_agent(&Harness::agent(0), &h.registry, h.now).unwrap();
    h.complete_reset(0);
    assert!(h.runtime.service.active().unwrap().participants.get(&Harness::agent(0)).is_none());
    h.sink.clear();
    let late_idle = h.status(&close, PresentationPhase::Idle, None);
    h.observe(0, &late_idle);
    h.runtime.tick(h.now + Duration::from_secs(31), &h.registry);
    assert!(h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert_eq!(h.pending(0), 0);
    assert_eq!(h.participant(1).phase, PresentationPhase::Shown);
}

fn p1581_other_retired(scenario: &Fix1572Recovery) -> (u64, FileMeta) {
    let agent = Harness::agent(0);
    scenario.h.runtime.service.retired()
        .find(|retired| {
            retired.participant.agent_id == agent && retired.participant.show_id != scenario.old.show_id
        })
        .map(|retired| (retired.participant.show_id, retired.material.clone()))
        .expect("fixture must contain several retired shows for one Agent")
}

#[test]
fn p1581_m01_m02_m05_m07_independent_idle_and_duplicate() {
    let mut scenario = fix1572_recovery();
    let agent = Harness::agent(0);
    assert!(scenario.h.runtime.service.retired()
        .filter(|retired| retired.participant.agent_id == agent)
        .count() >= 3, "M01: fixture contains A, B and C");
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let before = scenario.h.participant(0).recovery.as_ref().unwrap().clone();
    let mut idle_other = scenario.live_old.clone();
    idle_other.show_id = other_show;
    idle_other.operation_id = scenario.close.operation_id.wrapping_add(1000);
    idle_other.phase = PresentationPhase::Idle;
    idle_other.file = Some(other_material);
    idle_other.state_seq = 1;

    scenario.h.sink.clear();
    scenario.h.observe(0, &idle_other);
    scenario.h.observe(0, &idle_other);
    scenario.open_latest();

    let after = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(after.phase, RecoveryPhase::Closing);
    assert_eq!(after.operation_id, before.operation_id);
    assert_eq!(after.operation_deadline, before.operation_deadline);
    assert_eq!(after.close_operations.get(&scenario.old.show_id), before.close_operations.get(&scenario.old.show_id));
    assert!(!after.close_operations.contains_key(&other_show));
    assert!(scenario.h.sink.for_agent("open", &agent).is_empty());
    assert!(scenario.h.runtime.service.retired().any(|retired| {
        retired.participant.agent_id == agent && retired.participant.show_id == scenario.old.show_id
    }));

    let idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    scenario.h.observe(0, &idle_a);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &agent).len(), 1, "M05: late Idle A releases its own wait");
    assert!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.is_empty());
}

#[test]
fn p1581_m03_failed_other_show_preserves_close_wait() {
    let mut scenario = fix1572_recovery();
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let before = scenario.h.participant(0).recovery.as_ref().unwrap().clone();
    let mut failed = scenario.live_old.clone();
    failed.show_id = other_show;
    failed.phase = PresentationPhase::Failed;
    failed.file = Some(other_material);
    failed.error = Some("unrelated retired failure".into());
    failed.state_seq = 1;
    scenario.h.sink.clear();
    scenario.h.observe(0, &failed);
    scenario.open_latest();
    let after = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(after.phase, RecoveryPhase::Closing);
    assert_eq!(after.operation_id, before.operation_id);
    assert_eq!(after.operation_deadline, before.operation_deadline);
    assert_eq!(after.close_operations, before.close_operations);
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
}

#[test]
fn p1581_m04_two_live_retired_shows_close_independently() {
    let mut scenario = fix1572_recovery();
    let agent = Harness::agent(0);
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let before = scenario.h.participant(0).recovery.as_ref().unwrap().clone();
    let mut shown_other = scenario.live_old.clone();
    shown_other.show_id = other_show;
    shown_other.file = Some(other_material);
    shown_other.phase = PresentationPhase::Shown;
    shown_other.state_seq = scenario.h.participant(0).state_seq + 1;
    scenario.h.sink.clear();
    scenario.h.observe(0, &shown_other);
    let closes = scenario.h.sink.for_agent("close", &agent);
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].show_id, other_show);
    assert_ne!(closes[0].operation_id, scenario.close.operation_id);
    let after = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(after.operation_id, before.operation_id, "Shown B does not replace identity A");
    assert_eq!(after.operation_deadline, before.operation_deadline);
    assert!(after.close_operations.contains_key(&scenario.old.show_id));
    assert!(after.close_operations.contains_key(&other_show));

    let idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    scenario.h.observe(0, &idle_a);
    scenario.open_latest();
    let after_a = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(after_a.phase, RecoveryPhase::Closing);
    assert!(!after_a.close_operations.contains_key(&scenario.old.show_id));
    assert!(after_a.close_operations.contains_key(&other_show));
    assert!(scenario.h.sink.for_agent("open", &agent).is_empty());

    shown_other.phase = PresentationPhase::Idle;
    shown_other.file = None;
    shown_other.state_seq += 1;
    scenario.h.observe(0, &shown_other);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &agent).len(), 1,
        "recovery={:?} requests={} pending={}",
        scenario.h.participant(0).recovery,
        scenario.h.runtime.service.recovery_requests().len(),
        scenario.h.pending(0));
}

#[test]
fn p1581_m06_historical_idle_preserves_terminal_material_conflict() {
    let mut scenario = fix1572_recovery();
    let idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    scenario.h.observe(0, &idle_a);
    scenario.open_latest();
    let open = scenario.h.sink.for_agent("open", &Harness::agent(0)).last().cloned().unwrap();
    let mut conflict = scenario.h.status(&open, PresentationPhase::Shown, Some(1));
    conflict.file = Some(FileMeta { sha256: "e".repeat(64), ..material("other.pptx") });
    scenario.h.observe(0, &conflict);
    assert!(scenario.h.participant(0).recovery.as_ref().unwrap().terminal_conflict);

    let (other_show, other_material) = p1581_other_retired(&scenario);
    let mut idle_other = conflict.clone();
    idle_other.show_id = other_show;
    idle_other.phase = PresentationPhase::Idle;
    idle_other.file = Some(other_material);
    idle_other.state_seq += 1;
    scenario.h.sink.clear();
    scenario.h.observe(0, &idle_other);
    scenario.open_latest();
    let recovery = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::Failed);
    assert!(recovery.terminal_conflict);
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
}

#[test]
fn p1581_m08_reconnect_between_independent_releases() {
    let mut scenario = fix1572_recovery();
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let before = scenario.h.participant(0).recovery.as_ref().unwrap().clone();
    let session = scenario.h.reconnect(0);
    let mut idle_other = scenario.live_old.clone();
    idle_other.session_id = session;
    idle_other.show_id = other_show;
    idle_other.phase = PresentationPhase::Idle;
    idle_other.file = Some(other_material);
    idle_other.state_seq = 1;
    scenario.h.sink.clear();
    scenario.h.observe(0, &idle_other);
    scenario.open_latest();
    let after = scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(after.phase, RecoveryPhase::Closing);
    assert_eq!(after.operation_id, before.operation_id);
    assert_eq!(after.operation_deadline, before.operation_deadline);
    assert!(after.close_operations.contains_key(&scenario.old.show_id));
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());

    let mut idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle_a.session_id = session;
    scenario.h.observe(0, &idle_a);
    scenario.open_latest();
    assert_eq!(scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1,
        "recovery={:?} requests={} pending={}",
        scenario.h.participant(0).recovery,
        scenario.h.runtime.service.recovery_requests().len(),
        scenario.h.pending(0));
}

#[test]
fn p1581_m13_m14_replacement_and_remove_agent_are_scoped() {
    let mut replacement = fix1572_recovery();
    let (other_show, other_material) = p1581_other_retired(&replacement);
    replacement.h.start_material("image.png");
    let replacement_show = replacement.h.participant(0).show_id;
    let mut idle_other = replacement.live_old.clone();
    idle_other.show_id = other_show;
    idle_other.phase = PresentationPhase::Idle;
    idle_other.file = Some(other_material);
    idle_other.state_seq += 1;
    replacement.h.observe(0, &idle_other);
    let idle_a = replacement.h.status(&replacement.close, PresentationPhase::Idle, None);
    replacement.h.observe(0, &idle_a);
    assert_eq!(replacement.h.participant(0).show_id, replacement_show);
    assert_eq!(replacement.h.runtime.service.active().unwrap().material, material("image.png"));
    assert!(replacement.h.sink.for_agent("close", &Harness::agent(0)).iter()
        .all(|command| command.show_id != replacement_show));

    let mut removed = fix1572_recovery();
    let healthy_pending = removed.h.pending(1);
    removed.h.runtime.handle_fleet_event(
        &FleetEvent::AgentRemoved { agent_id: Harness::agent(0) },
        &removed.h.registry,
        removed.h.now,
    );
    assert!(removed.h.runtime.service.retired().all(|retired| retired.participant.agent_id != Harness::agent(0)));
    assert!(removed.h.runtime.service.active().unwrap().participants.get(&Harness::agent(0)).is_none());
    assert_eq!(removed.h.participant(1).phase, PresentationPhase::Shown);
    assert_eq!(removed.h.pending(1), healthy_pending);
}


struct P15821PartialRecovery {
    scenario: Fix1572Recovery,
    idle_a: PresentationStatus,
    idle_b: PresentationStatus,
    shown_b: PresentationStatus,
    remaining_show: u64,
}

fn p15821_partial_recovery(terminal: &str, first_release: &str) -> P15821PartialRecovery {
    let mut scenario = fix1572_recovery();
    let (other_show, other_material) = p1581_other_retired(&scenario);
    let mut shown_b = scenario.live_old.clone();
    shown_b.show_id = other_show;
    shown_b.file = Some(other_material);
    shown_b.phase = PresentationPhase::Shown;
    shown_b.state_seq = scenario.h.participant(0).state_seq + 1;
    scenario.h.observe(0, &shown_b);
    assert_eq!(scenario.h.sink.for_agent("close", &Harness::agent(0)).len(), 2);
    if terminal == "timeout" {
        scenario.expire_close();
    } else {
        scenario.failed_close();
    }
    scenario.h.sink.clear();
    scenario.h.runtime.restore(
        Some(&Harness::agent(0)),
        scenario.h.now,
        &scenario.h.registry,
    ).unwrap();

    let mut idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle_a.operation_id = idle_a.operation_id.wrapping_add(1000);
    let mut idle_b = shown_b.clone();
    idle_b.phase = PresentationPhase::Idle;
    idle_b.file = None;
    idle_b.operation_id = idle_b.operation_id.wrapping_add(2000);
    idle_b.state_seq += 1;
    let remaining_show = if first_release == "a" { other_show } else { scenario.old.show_id };
    let first = if first_release == "a" { idle_a.clone() } else { idle_b.clone() };
    scenario.h.observe(0, &first);
    P15821PartialRecovery { scenario, idle_a, idle_b, shown_b, remaining_show }
}

#[test]
fn p15821_x01_x03_partial_recovery_close_has_bounded_terminal_outcome() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    let started = partial.scenario.h.now;
    for elapsed in [46, 151, 300] {
        partial.scenario.h.now = started + Duration::from_secs(elapsed);
        partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
        let participant = partial.scenario.h.participant(0);
        let recovery = participant.recovery.as_ref().unwrap();
        let restore = partial.scenario.h.runtime.service.restore_result(&Harness::agent(0));
        eprintln!(
            "P15821 elapsed={elapsed} recovery={:?} restore={:?} deadline={:?} close_operations={:?} pending={} retired={} opens={}",
            recovery.phase,
            restore.map(|result| result.outcome),
            recovery.operation_deadline,
            recovery.close_operations,
            partial.scenario.h.pending(0),
            partial.scenario.h.runtime.service.retired().filter(|retired| retired.participant.agent_id == Harness::agent(0)).count(),
            partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).len(),
        );
    }
    let recovery = partial.scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::Failed);
    assert!(recovery.error.as_deref().is_some_and(|error| error.contains("45")));
    assert_eq!(recovery.close_operations.len(), 1);
    assert!(recovery.close_operations.contains_key(&partial.remaining_show));
    assert_eq!(partial.scenario.h.pending(0), 0);
    assert!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    assert!(partial.scenario.h.runtime.service.retired().any(|retired| {
        retired.participant.agent_id == Harness::agent(0)
            && retired.participant.show_id == partial.remaining_show
    }));
    assert_eq!(partial.scenario.h.participant(1).phase, PresentationPhase::Shown);
}

fn p15821_begin_display_open(h: &mut Harness, desired: DisplayMode) -> RecordedCommand {
    h.runtime.request_display_mode(&Harness::agent(0), desired, h.now).unwrap();
    h.runtime.transition_close(&Harness::agent(0), h.now, &h.registry).unwrap();
    let close = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    let idle = h.status(&close, PresentationPhase::Idle, None);
    h.observe(0, &idle);
    h.open(0)
}

#[test]
fn p15821_x11_x23_foreign_operation_shown_does_not_complete_display_open() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.sink.clear();
    let open = p15821_begin_display_open(&mut h, DisplayMode::Native);
    let mut shown = h.status(&open, PresentationPhase::Shown, Some(1));
    shown.operation_id = shown.operation_id.wrapping_add(10_000);
    h.observe(0, &shown);
    assert_eq!(
        h.participant(0).display_transition.as_ref().map(|transition| transition.phase),
        Some(DisplayTransitionPhase::OpeningNew),
    );
    assert_eq!(h.pending(0), 1);
    assert!(h.sink.for_agent("go_to", &Harness::agent(0)).is_empty());
    assert!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).is_empty());
}


#[test]
fn p15821_x02_failed_restore_partial_release_is_bounded() {
    let mut partial = p15821_partial_recovery("failed", "b");
    let deadline = partial.scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline;
    assert!(deadline.is_some());
    partial.scenario.h.now += Duration::from_secs(46);
    partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
    let recovery = partial.scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::Failed);
    assert_eq!(recovery.operation_deadline, None);
    assert_eq!(recovery.close_operations.len(), 1);
    assert!(recovery.close_operations.contains_key(&partial.remaining_show));
    assert_eq!(partial.scenario.h.runtime.service.restore_result(&Harness::agent(0)).map(|result| result.outcome), Some(RestoreOutcome::Impossible));
    assert!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
}

#[test]
fn p15821_x04_telemetry_and_each_release_preserve_original_deadline() {
    let mut scenario = fix1572_recovery();
    let others: Vec<(u64, FileMeta)> = scenario.h.runtime.service.retired()
        .filter(|retired| retired.participant.agent_id == Harness::agent(0) && retired.participant.show_id != scenario.old.show_id)
        .map(|retired| (retired.participant.show_id, retired.material.clone()))
        .collect();
    assert_eq!(others.len(), 2);
    let mut shown = Vec::new();
    for (show_id, material) in &others {
        let mut status = scenario.live_old.clone();
        status.show_id = *show_id;
        status.file = Some(material.clone());
        status.phase = PresentationPhase::Shown;
        status.state_seq = scenario.h.participant(0).state_seq + 1;
        scenario.h.observe(0, &status);
        shown.push(status);
    }
    scenario.expire_close();
    scenario.h.sink.clear();
    scenario.h.runtime.restore(Some(&Harness::agent(0)), scenario.h.now, &scenario.h.registry).unwrap();
    let mut releases = Vec::new();
    let mut idle_a = scenario.h.status(&scenario.close, PresentationPhase::Idle, None);
    idle_a.operation_id = idle_a.operation_id.wrapping_add(1000);
    releases.push(idle_a.clone());
    for status in &shown {
        let mut idle = status.clone();
        idle.phase = PresentationPhase::Idle;
        idle.file = None;
        idle.operation_id = idle.operation_id.wrapping_add(2000);
        idle.state_seq += 1;
        releases.push(idle);
    }
    scenario.h.observe(0, &releases[0]);
    let deadline = scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline.unwrap();
    for round in 0..3 {
        scenario.h.observe(0, &idle_a);
        scenario.h.runtime.handle_fleet_event(&FleetEvent::AgentActivity {
            agent_id: Harness::agent(0),
            session_id: scenario.h.participant(0).session_id,
            heartbeat: true,
        }, &scenario.h.registry, scenario.h.now + Duration::from_secs(round));
        scenario.h.runtime.tick(scenario.h.now + Duration::from_secs(round), &scenario.h.registry);
        assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline, Some(deadline));
    }
    scenario.h.observe(0, &releases[1]);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Closing);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline, Some(deadline));
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().close_operations.len(), 1);
    scenario.h.runtime.tick(deadline + Duration::from_secs(1), &scenario.h.registry);
    assert_eq!(scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert!(scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
}

#[test]
fn p15821_x05_reconnect_after_partial_release_preserves_deadline() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    let deadline = partial.scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline;
    partial.scenario.h.disconnect(0);
    let session = partial.scenario.h.reconnect(0);
    let recovery = partial.scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::Closing);
    assert_eq!(recovery.operation_deadline, deadline);
    let mut idle = if partial.remaining_show == partial.shown_b.show_id {
        partial.idle_b.clone()
    } else {
        partial.idle_a.clone()
    };
    idle.session_id = session;
    partial.scenario.h.observe(0, &idle);
    assert_eq!(partial.scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::WaitingMaterial);
    partial.scenario.open_latest();
    assert_eq!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
}

#[test]
fn p15821_x06_late_last_idle_after_timeout_releases_without_new_close() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    partial.scenario.h.now += Duration::from_secs(46);
    partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
    assert_eq!(partial.scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    let mut idle = partial.idle_b.clone();
    idle.operation_id = idle.operation_id.wrapping_add(5000);
    idle.state_seq += 1;
    partial.scenario.h.observe(0, &idle);
    assert_eq!(partial.scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::WaitingMaterial);
    assert!(partial.scenario.h.sink.for_agent("close", &Harness::agent(0)).is_empty());
    partial.scenario.open_latest();
    assert_eq!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
    partial.scenario.h.shown(0);
    assert!(partial.scenario.h.participant(0).recovery.is_none());
    assert_eq!(partial.scenario.h.pending(0), 0);
}

#[test]
fn p15821_x07_repeated_explicit_restore_after_partial_timeout_works() {
    let mut partial = p15821_partial_recovery("failed", "b");
    partial.scenario.h.now += Duration::from_secs(46);
    partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
    partial.scenario.h.runtime.restore(Some(&Harness::agent(0)), partial.scenario.h.now, &partial.scenario.h.registry).unwrap();
    let recovery = partial.scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::AwaitingStatus);
    assert_eq!(recovery.operation_deadline, None);
    assert_eq!(recovery.close_operations.values().copied().collect::<Vec<_>>(), vec![0]);
    partial.scenario.h.observe(0, &partial.idle_a.clone());
    partial.scenario.open_latest();
    assert_eq!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).len(), 1);
}

#[test]
fn p15821_x08_force_reset_handles_remaining_blocker_only_for_target_agent() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    partial.scenario.h.now += Duration::from_secs(46);
    partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
    partial.scenario.h.sink.clear();
    partial.scenario.h.runtime.force_reset_agent(&Harness::agent(0), &partial.scenario.h.registry, partial.scenario.h.now).unwrap();
    let resets = partial.scenario.h.sink.for_agent("reset", &Harness::agent(0));
    assert!(resets.iter().any(|command| command.show_id == partial.remaining_show));
    assert!(partial.scenario.h.sink.for_agent("reset", &Harness::agent(1)).is_empty());
    for reset in resets {
        let idle = partial.scenario.h.status(&reset, PresentationPhase::Idle, None);
        partial.scenario.h.observe(0, &idle);
    }
    assert!(partial.scenario.h.runtime.service.active().unwrap().participants.get(&Harness::agent(0)).is_none());
    assert_eq!(partial.scenario.h.pending(0), 0);
    assert_eq!(partial.scenario.h.participant(1).phase, PresentationPhase::Shown);
}

#[test]
fn p15821_x09_shown_remaining_resource_recloses_without_extending_deadline() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    let deadline = partial.scenario.h.participant(0).recovery.as_ref().unwrap().operation_deadline;
    let mut shown = partial.shown_b.clone();
    shown.state_seq += 1;
    partial.scenario.h.observe(0, &shown);
    let closes = partial.scenario.h.sink.for_agent("close", &Harness::agent(0));
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].show_id, partial.remaining_show);
    let recovery = partial.scenario.h.participant(0).recovery.as_ref().unwrap();
    assert_eq!(recovery.operation_deadline, deadline);
    assert_ne!(recovery.close_operations.get(&partial.remaining_show), Some(&0));
    assert!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
    partial.scenario.h.runtime.tick(deadline.unwrap() + Duration::from_secs(1), &partial.scenario.h.registry);
    assert_eq!(partial.scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
}

#[test]
fn p15821_manual_retry_after_partial_timeout_keeps_resource_blocker() {
    let mut partial = p15821_partial_recovery("timeout", "a");
    partial.scenario.h.now += Duration::from_secs(46);
    partial.scenario.h.runtime.tick(partial.scenario.h.now, &partial.scenario.h.registry);
    partial.scenario.h.runtime.synchronize(partial.scenario.h.now, &partial.scenario.h.registry).unwrap();
    assert_eq!(partial.scenario.h.participant(0).recovery.as_ref().unwrap().phase, RecoveryPhase::AwaitingStatus);
    assert!(partial.scenario.h.runtime.service.recovery_requests().iter().all(|request| request.agent_id != Harness::agent(0)));
    partial.scenario.open_latest();
    assert!(partial.scenario.h.sink.for_agent("open", &Harness::agent(0)).is_empty());
}

#[test]
fn p15821_x12_x13_x14_x15_x16_invalid_open_observations_do_not_advance_transition() {
    for case in ["size", "sha", "missing", "unconfirmed", "stale"] {
        let mut h = Harness::new(1);
        h.start();
        h.shown(0);
        h.sink.clear();
        let open = p15821_begin_display_open(&mut h, DisplayMode::Native);
        let mut shown = h.status(&open, PresentationPhase::Shown, Some(1));
        match case {
            "size" => shown.file = Some(FileMeta { size: h.material.size + 1, ..h.material.clone() }),
            "sha" => shown.file = Some(material("other.pptx")),
            "missing" => shown.file = None,
            "unconfirmed" => shown.confirmed = false,
            "stale" => {
                let starting = h.status(&open, PresentationPhase::Starting, None);
                h.observe(0, &starting);
                shown.state_seq = starting.state_seq - 1;
            }
            _ => unreachable!(),
        }
        h.observe(0, &shown);
        assert_eq!(h.participant(0).display_transition.as_ref().map(|transition| transition.phase), Some(DisplayTransitionPhase::OpeningNew), "case={case}");
        assert_eq!(h.pending(0), 1, "case={case}");
        assert!(h.sink.for_agent("go_to", &Harness::agent(0)).is_empty(), "case={case}");
        assert!(h.sink.for_agent("pse_go_to", &Harness::agent(0)).is_empty(), "case={case}");
    }
}

#[test]
fn p15821_x17_stale_failed_does_not_finish_current_display_open() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.sink.clear();
    let open = p15821_begin_display_open(&mut h, DisplayMode::Native);
    let mut failed = h.status(&open, PresentationPhase::Failed, None);
    failed.operation_id = failed.operation_id.wrapping_add(10_000);
    failed.error = Some("previous operation failed".into());
    h.observe(0, &failed);
    assert_eq!(h.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::OpeningNew);
    assert_eq!(h.pending(0), 1);
    let shown = h.status(&open, PresentationPhase::Shown, Some(1));
    h.observe(0, &shown);
    assert!(h.participant(0).display_transition.is_none());
    assert_eq!(h.participant(0).phase, PresentationPhase::Shown);
    assert_eq!(h.pending(0), 0);
}

#[test]
fn p15821_x18_x19_x20_x21_x22_successful_switches_have_no_orphan_or_late_timeout_damage() {
    for (initial, desired) in [(DisplayMode::Pse, DisplayMode::Native), (DisplayMode::Native, DisplayMode::Pse)] {
        let mut h = Harness::new(1);
        h.modes.insert(Harness::agent(0), initial);
        h.start();
        h.shown(0);
        h.sink.clear();
        let open = p15821_begin_display_open(&mut h, desired);
        let shown = h.status(&open, PresentationPhase::Shown, Some(1));
        h.observe(0, &shown);
        assert!(h.participant(0).display_transition.is_none(), "{initial:?} -> {desired:?}");
        assert_eq!(h.participant(0).actual_display_mode, Some(desired));
        assert_eq!(h.participant(0).current_position, Some(ShowPosition::Indexed(1)));
        assert_eq!(h.pending(0), 0, "{initial:?} -> {desired:?}");
        let mut duplicate = shown.clone();
        duplicate.state_seq += 1;
        h.observe(0, &duplicate);
        assert!(h.sink.for_agent("open", &Harness::agent(0)).len() == 1);
        h.runtime.tick(h.now + Duration::from_secs(121), &h.registry);
        assert_eq!(h.participant(0).phase, PresentationPhase::Shown);
        assert_eq!(h.participant(0).actual_display_mode, Some(desired));
        assert!(h.participant(0).error.is_none());
        assert_eq!(h.pending(0), 0);
    }
}

#[test]
fn p15821_x23_x24_physical_idle_without_file_cancels_only_its_scoped_pending() {
    let mut closing = Harness::new(1);
    closing.start();
    closing.shown(0);
    closing.sink.clear();
    closing.runtime.request_display_mode(&Harness::agent(0), DisplayMode::Native, closing.now).unwrap();
    closing.runtime.transition_close(&Harness::agent(0), closing.now, &closing.registry).unwrap();
    let close = closing.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    let mut idle = closing.status(&close, PresentationPhase::Idle, None);
    idle.operation_id = idle.operation_id.wrapping_add(10_000);
    closing.observe(0, &idle);
    assert_eq!(closing.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
    assert_eq!(closing.pending(0), 0);

    let mut opening = Harness::new(1);
    opening.start();
    opening.shown(0);
    opening.sink.clear();
    let open = p15821_begin_display_open(&mut opening, DisplayMode::Native);
    let other_operation = open.operation_id.wrapping_add(20_000);
    opening.runtime.service.track_presentation(
        &Harness::agent(0), open.session_id, open.show_id, other_operation,
        PendingPresentationKind::Open, opening.now + Duration::from_secs(120),
    ).unwrap();
    let mut idle = opening.status(&open, PresentationPhase::Idle, None);
    idle.operation_id = idle.operation_id.wrapping_add(10_000);
    opening.observe(0, &idle);
    assert_eq!(opening.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
    assert_eq!(opening.pending(0), 1);
    assert!(opening.participant(0).matches_presentation(open.session_id, open.show_id, other_operation));
    assert!(!opening.participant(0).matches_presentation(open.session_id, open.show_id, open.operation_id));
}

#[test]
fn p15821_mode_change_during_opening_finishes_latest_mode_without_orphan() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.sink.clear();
    let native_open = p15821_begin_display_open(&mut h, DisplayMode::Native);
    h.runtime.request_display_mode(&Harness::agent(0), DisplayMode::Pse, h.now).unwrap();
    let native_shown = h.status(&native_open, PresentationPhase::Shown, Some(1));
    h.observe(0, &native_shown);
    assert_eq!(h.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Preparing);
    assert_eq!(h.pending(0), 0);
    h.runtime.transition_close(&Harness::agent(0), h.now, &h.registry).unwrap();
    let close = h.sink.for_agent("close", &Harness::agent(0)).last().cloned().unwrap();
    let idle = h.status(&close, PresentationPhase::Idle, None);
    h.observe(0, &idle);
    let pse_open = h.open(0);
    assert_eq!(pse_open.mode, Some(DisplayMode::Pse));
    let pse_shown = h.status(&pse_open, PresentationPhase::Shown, Some(1));
    h.observe(0, &pse_shown);
    assert!(h.participant(0).display_transition.is_none());
    assert_eq!(h.participant(0).actual_display_mode, Some(DisplayMode::Pse));
    assert_eq!(h.pending(0), 0);
}


#[test]
fn p15821_current_navigation_failed_still_fails_display_transition() {
    let mut h = Harness::new(1);
    h.start();
    h.shown(0);
    h.sink.clear();
    let open = p15821_begin_display_open(&mut h, DisplayMode::Native);
    let shown = h.status(&open, PresentationPhase::Shown, Some(2));
    h.observe(0, &shown);
    assert_eq!(h.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Navigating);
    h.runtime.tick(h.now, &h.registry);
    let navigation = h.sink.for_agent("go_to", &Harness::agent(0)).last().cloned().unwrap();
    let mut failed = h.status(&navigation, PresentationPhase::Failed, None);
    failed.error = Some("navigation failed".into());
    h.observe(0, &failed);
    assert_eq!(h.participant(0).display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
    assert_eq!(h.pending(0), 0);
}

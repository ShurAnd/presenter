//! Прикладной приём Fleet-событий и владение Agent registry.
//!
//! Runtime — единственный потребитель authoritative `Receiver<FleetEvent>`.
//! GUI получает:
//!
//! - read-only `FleetSnapshot` с registry/server state;
//! - ограниченный поток `FleetForward` только для визуальных панелей.
//!
//! Прикладные show-события обрабатывает `ShowRuntime` до GUI-forward. Поэтому
//! заполнение визуальной очереди GUI не останавливает приём show-событий и
//! подтверждений: registry/ShowService уже применены, а snapshot остаётся
//! authoritative. Переполнение визуального канала может потерять только
//! промежуточное отображение, но не прикладное состояние.

use std::collections::VecDeque;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use presentator_fleet::controller::{ControlResultRecord, ControllerHandle};
use presentator_fleet::{AgentRegistry, FleetEvent};

pub const FORWARD_CAPACITY: usize = 256;
pub const MAX_PENDING_FORWARD: usize = 512;
const MAX_EVENTS_PER_POLL: usize = 256;
const RECONCILE_INTERVAL: Duration = Duration::from_millis(250);

/// Событие для GUI. Scene reconnect обрабатывает SceneService по registry,
/// без зависимости от уже обновлённого GUI snapshot.
pub enum FleetForward {
    AgentUpsert {
        generation: u64,
        record: presentator_fleet::registry::AgentRecord,
    },
    Event {
        generation: u64,
        event: FleetEvent,
    },
}

/// Read-only снимок прикладной части Fleet Controller.
#[derive(Clone, Debug)]
pub struct FleetSnapshot {
    pub registry: Arc<AgentRegistry>,
    pub attached: bool,
    pub generation: u64,
    pub server_running: bool,
    pub server_address: String,
    pub server_error: String,
    pub pending_forward: usize,
    pub backpressure: bool,
    pub forwarded_events: u64,
    pub event_overflows: u64,
}

impl Default for FleetSnapshot {
    fn default() -> Self {
        Self {
            registry: Arc::new(AgentRegistry::default()),
            attached: false,
            generation: 0,
            server_running: false,
            server_address: String::new(),
            server_error: String::new(),
            pending_forward: 0,
            backpressure: false,
            forwarded_events: 0,
            event_overflows: 0,
        }
    }
}

pub struct FleetService {
    registry: AgentRegistry,
    snapshot: Arc<AgentRegistry>,
    snapshot_dirty: bool,
    receiver: Option<Receiver<FleetEvent>>,
    handle: Option<Arc<ControllerHandle>>,
    forward_tx: SyncSender<FleetForward>,
    pending: VecDeque<FleetForward>,
    /// Подтверждения ControlResultRecord никогда не отбрасываются: они
    /// пережидают заполненный визуальный канал в отдельном backlog.
    control_backlog: VecDeque<FleetForward>,
    attached: bool,
    generation: u64,
    server_running: bool,
    server_address: String,
    server_error: String,
    last_reconcile: Option<Instant>,
    forwarded_events: u64,
    backpressure: bool,
    dirty: bool,
}

impl FleetService {
    pub fn new() -> (Self, Receiver<FleetForward>) {
        let (forward_tx, forward_rx) = sync_channel(FORWARD_CAPACITY);
        let service = Self {
            registry: AgentRegistry::default(),
            snapshot: Arc::new(AgentRegistry::default()),
            snapshot_dirty: true,
            receiver: None,
            handle: None,
            forward_tx,
            pending: VecDeque::new(),
            control_backlog: VecDeque::new(),
            attached: false,
            generation: 0,
            server_running: false,
            server_address: String::new(),
            server_error: String::new(),
            last_reconcile: None,
            forwarded_events: 0,
            backpressure: false,
            dirty: true,
        };
        (service, forward_rx)
    }

    pub fn attach(
        &mut self,
        receiver: Receiver<FleetEvent>,
        handle: Option<Arc<ControllerHandle>>,
        reset: bool,
    ) -> Result<(), String> {
        if self.attached || self.receiver.is_some() {
            return Err("Fleet receiver уже привязан к application runtime".into());
        }
        if reset {
            self.registry.clear();
            self.snapshot_dirty = true;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.pending.clear();
        self.control_backlog.clear();
        self.backpressure = false;
        self.receiver = Some(receiver);
        self.handle = handle;
        self.attached = true;
        self.server_running = false;
        self.server_error.clear();
        self.last_reconcile = None;
        self.dirty = true;
        Ok(())
    }

    pub fn detach(&mut self, clear: bool) {
        // Generation меняется только на Attach: финальные ControlResult
        // остановленного Controller должны дойти до того же поколения GUI.
        // Новый Attach инвалидирует всё, что осталось в forward channel.
        self.receiver = None;
        // Терминальные ControlResult принадлежат runtime и на остановке:
        // забираем их до освобождения service handle. Pending/backlog не
        // очищаем — generation отфильтрует их в GUI, а snapshot сохранит
        // диагностику; события не пропадают молча.
        self.drain_control_results();
        self.flush_forward();
        self.handle = None;
        self.attached = false;
        self.server_running = false;
        // Причина аварийной остановки остаётся видимой до нового Attach.
        self.backpressure = false;
        if clear {
            self.registry.clear();
            self.snapshot_dirty = true;
        }
        self.dirty = true;
    }

    pub fn snapshot(&mut self) -> FleetSnapshot {
        if self.snapshot_dirty {
            self.snapshot = Arc::new(self.registry.clone());
            self.snapshot_dirty = false;
        }
        FleetSnapshot {
            registry: self.snapshot.clone(),
            attached: self.attached,
            generation: self.generation,
            server_running: self.server_running,
            server_address: self.server_address.clone(),
            server_error: self.server_error.clone(),
            pending_forward: self.pending_len(),
            backpressure: self.backpressure,
            forwarded_events: self.forwarded_events,
            event_overflows: presentator_fleet::controller::event_overflows(),
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn handle(&self) -> Option<Arc<ControllerHandle>> {
        self.handle.clone()
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len() + self.control_backlog.len()
    }

    pub fn forget(&mut self, agent_id: &str) {
        self.registry.remove(agent_id);
        self.snapshot_dirty = true;
        self.dirty = true;
    }

    #[cfg(debug_assertions)]
    pub fn test_upsert(&mut self, record: presentator_fleet::registry::AgentRecord) {
        self.registry.upsert(record);
        self.snapshot_dirty = true;
        self.dirty = true;
    }

    pub fn rename(&mut self, agent_id: &str, name: &str) {
        self.registry.rename(agent_id, name);
        self.snapshot_dirty = true;
        self.dirty = true;
    }

    /// Один срок: drain control results, reconcile snapshot, приём событий и
    /// отправка накопленного GUI-backlog. `on_event` вызывается до forwarding:
    /// прикладной show-владелец обрабатывает событие независимо от того,
    /// успела ли GUI-очередь освободиться. Никогда не блокирует runtime.
    pub fn poll(
        &mut self,
        now: Instant,
        mut on_event: impl FnMut(&FleetEvent, &AgentRegistry),
    ) {
        self.flush_forward();
        self.drain_control_results();

        let Some(receiver) = self.receiver.take() else {
            if self
                .last_reconcile
                .is_none_or(|at| now.duration_since(at) >= RECONCILE_INTERVAL)
            {
                self.last_reconcile = Some(now);
                self.reconcile_from_handle();
            }
            return;
        };
        let mut processed = 0usize;
        let mut disconnected = false;
        while processed < MAX_EVENTS_PER_POLL {
            match receiver.try_recv() {
                Ok(event) => {
                    processed += 1;
                    // Сначала применяем registry, затем прикладной show-владелец:
                    // PresentationState в том же batch должен видеть новый
                    // session_id от предшествующего AgentUpsert.
                    let forward = self.apply(&event);
                    on_event(&event, &self.registry);
                    let forward = forward.unwrap_or(FleetForward::Event {
                    generation: self.generation,
                    event,
                });
                    self.enqueue(forward);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    self.attached = false;
                    self.registry.mark_all_offline("соединение Controller закрыто");
                    on_event(&FleetEvent::ServerStopped, &self.registry);
                    self.snapshot_dirty = true;
                    self.dirty = true;
                    break;
                }
            }
        }
        if !disconnected {
            self.receiver = Some(receiver);
        }
        // Reconcile только когда в этой итерации не было событий: snapshot
        // транспорта не должен затирать более новое событие.
        if processed == 0
            && self
                .last_reconcile
                .is_none_or(|at| now.duration_since(at) >= RECONCILE_INTERVAL)
        {
            self.last_reconcile = Some(now);
            self.reconcile_from_handle();
        }
        if self.pending.len() >= MAX_PENDING_FORWARD {
            self.backpressure = true;
        }
        self.flush_forward();
    }

    fn drain_control_results(&mut self) {
        let Some(handle) = self.handle.as_ref() else { return };
        let room = MAX_PENDING_FORWARD.saturating_sub(self.control_backlog.len());
        if room == 0 {
            self.backpressure = true;
            return;
        }
        // Не вынимаем из очереди ControllerHandle больше, чем помещается в
        // прикладной backlog: критические подтверждения не теряются.
        let results: Vec<ControlResultRecord> =
            handle.drain_control_results_limit(room.min(MAX_EVENTS_PER_POLL));
        for record in results {
            self.control_backlog.push_back(FleetForward::Event {
                generation: self.generation,
                event: FleetEvent::ControlResult {
                    op_id: record.op_id,
                    agent_id: record.agent_id,
                    action: record.action,
                    ok: record.ok,
                    message: record.message,
                },
            });
        }
    }

    fn reconcile_from_handle(&mut self) {
        let Some(handle) = self.handle.as_ref() else { return };
        let snapshot = handle.snapshot();
        let mut registry = self.registry.clone();
        registry.reconcile(snapshot.agents.into_values().collect());
        if !snapshot.running && !snapshot.server_error.is_empty() {
            registry.mark_all_offline("сервер остановлен для reconciliation");
        }
        let registry_changed = registry != self.registry;
        let server_changed = self.server_running != snapshot.running
            || self.server_address != snapshot.address
            || self.server_error != snapshot.server_error;
        if registry_changed {
            self.registry = registry;
            self.snapshot_dirty = true;
        }
        if server_changed {
            self.server_running = snapshot.running;
            self.server_address = snapshot.address;
            self.server_error = snapshot.server_error;
        }
        self.dirty |= registry_changed || server_changed;
    }

    fn apply(&mut self, event: &FleetEvent) -> Option<FleetForward> {
        let mut forward = None;
        match event {
            FleetEvent::ServerStarted { address } => {
                self.server_running = true;
                self.server_address = address.clone();
                self.server_error.clear();
            }
            FleetEvent::ServerError { message } => {
                self.server_running = false;
                self.server_error = message.clone();
                self.registry.mark_all_offline("ошибка сервера");
            }
            FleetEvent::ServerStopped => {
                self.server_running = false;
                // server_error сохраняется, если это была аварийная остановка;
                // штатная остановка уже имеет пустое поле.
                self.registry.mark_all_offline("сервер остановлен");
            }
            FleetEvent::AgentUpsert(record) => {
                self.registry.upsert(record.clone());
                forward = Some(FleetForward::AgentUpsert {
                    generation: self.generation,
                    record: record.clone(),
                });
            }
            FleetEvent::AgentActivity { agent_id, session_id, heartbeat } => {
                self.registry.apply_activity(agent_id, *session_id, *heartbeat);
            }
            FleetEvent::AgentOffline { agent_id, session_id, error } => {
                self.registry.offline(agent_id, *session_id, error);
            }
            FleetEvent::AgentRejected { agent_id, name, address, reason, .. } => {
                self.registry.note_rejection_history(agent_id, name, address, reason);
            }
            FleetEvent::AgentRemoved { agent_id } => {
                self.registry.remove(agent_id);
            }
            FleetEvent::CommandResult {
                command_id,
                agent_id,
                session_id,
                command,
                outcome,
                message,
                rtt_ms,
            } => {
                let text = if message.is_empty() {
                    format!("{}: {}", command.label(), outcome.label())
                } else {
                    format!("{}: {} — {message}", command.label(), outcome.label())
                };
                self.registry
                    .apply_result(agent_id, *session_id, *command_id, &text, *outcome, *rtt_ms);
            }
            FleetEvent::PresentationState { .. }
            | FleetEvent::SceneStatus { .. }
            | FleetEvent::ShowReturnRequest { .. }
            | FleetEvent::ChairmanNavigation { .. }
            | FleetEvent::ChairmanVideoCommand { .. }
            | FleetEvent::ChairmanMediaCommand { .. }
            | FleetEvent::ChairmanAuthorityDelivery { .. }
            | FleetEvent::ChairmanAuthorityAck { .. }
            | FleetEvent::InteractiveIntent { .. }
            | FleetEvent::PresentationRejected { .. }
            | FleetEvent::ControlResult { .. } => {}
        }
        self.snapshot_dirty = true;
        self.dirty = true;
        forward
    }

    fn enqueue(&mut self, event: FleetForward) {
        if self.pending.len() >= MAX_PENDING_FORWARD {
            // Визуальный forward может быть отброшен только при переполнении:
            // registry/ShowService уже применены, snapshot остаётся
            // authoritative. Критические ControlResult ждут в отдельном
            // backlog и не теряются.
            self.backpressure = true;
            return;
        }
        self.pending.push_back(event);
        self.forwarded_events = self.forwarded_events.saturating_add(1);
    }

    fn flush_forward(&mut self) {
        while self.pending.len() < MAX_PENDING_FORWARD {
            let Some(event) = self.control_backlog.pop_front() else { break };
            self.pending.push_back(event);
        }
        while let Some(event) = self.pending.pop_front() {
            match self.forward_tx.try_send(event) {
                Ok(()) => {}
                Err(TrySendError::Full(event)) => {
                    self.pending.push_front(event);
                    self.backpressure = true;
                    return;
                }
                Err(TrySendError::Disconnected(_)) => {
                    // GUI/runtime receiver закрыт: сохраняем backlog до
                    // остановки, не теряя критические события.
                    self.backpressure = true;
                    return;
                }
            }
        }
        self.backpressure = false;
    }
}

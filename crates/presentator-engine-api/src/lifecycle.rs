use std::collections::VecDeque;

use presentator_core::material::MaterialKind;
use presentator_diagnostics::jlog;

use crate::{EngineObservation, PlaybackPhase, ReleaseOutcome};

const MAX_PENDING_ENGINE_OBSERVATIONS: usize = 8;
/// Terminal lifecycle results (Idle/Failed/Unconfirmed) не вытесняются
/// промежуточными наблюдениями. Ограничение действует только на патологический
/// backlog: при переполнении старейший terminal превращается в адресный
/// Unconfirmed, а не исчезает молча.
const MAX_PENDING_TERMINAL_OBSERVATIONS: usize = 16;
const MAX_TERMINAL_OVERFLOW_OBSERVATIONS: usize = 64;
const MAX_ENGINE_LIFECYCLE_RECORDS: usize = 64;

/// Прикладная очередь наблюдений локального движка.
///
/// Промежуточные phase (Opening/Active/Closing/Preparing) коалесцируются: для
/// одной identity актуальна последняя позиция/authority. Terminal
/// (Idle/Failed/Unconfirmed) хранятся отдельно и не могут быть вытеснены
/// промежуточным наблюдением. Даже при переполнении terminal превращается в
/// адресный Unconfirmed той же identity, а не теряется молча.
pub struct EngineObservationQueue {
    intermediate: VecDeque<EngineObservation>,
    terminal: VecDeque<EngineObservation>,
    /// Адресные Unconfirmed, полученные при переполнении terminal queue.
    /// Ограничены, но не перезаписывают друг друга одним слотом. При
    /// исчерпании резерва старейший адресный результат фиксируется в журнале
    /// как потерянный, а не выдаётся за доставленный.
    terminal_overflow: VecDeque<EngineObservation>,
    coalesced: u64,
    dropped_intermediate: u64,
    terminal_overflowed: u64,
    terminal_overflow_dropped: u64,
}

impl Default for EngineObservationQueue {
    fn default() -> Self {
        Self {
            intermediate: VecDeque::new(),
            terminal: VecDeque::new(),
            terminal_overflow: VecDeque::new(),
            coalesced: 0,
            dropped_intermediate: 0,
            terminal_overflowed: 0,
            terminal_overflow_dropped: 0,
        }
    }
}

fn engine_observation_is_terminal(observation: &EngineObservation) -> bool {
    matches!(
        observation.phase,
        PlaybackPhase::Idle | PlaybackPhase::Failed | PlaybackPhase::Unconfirmed
    )
}

impl EngineObservationQueue {
    pub fn push(&mut self, observation: EngineObservation) {
        if engine_observation_is_terminal(&observation) {
            // Для одного поколения актуален только последний terminal phase.
            if let Some(existing) = self.terminal.iter_mut().find(|existing| {
                existing.group_id == observation.group_id
                    && existing.generation == observation.generation
                    && existing
                        .material_sha256
                        .eq_ignore_ascii_case(&observation.material_sha256)
            }) {
                *existing = observation;
                return;
            }
            if self.terminal.len() >= MAX_PENDING_TERMINAL_OBSERVATIONS {
                self.terminal_overflowed = self.terminal_overflowed.saturating_add(1);
                if let Some(mut evicted) = self.terminal.pop_front() {
                    jlog!(
                        "[OperatorRuntime] ENGINE_TERMINAL_OBSERVATION_OVERFLOW gen={} phase={} -> Unconfirmed",
                        evicted.generation.0,
                        evicted.phase.label()
                    );
                    evicted.phase = PlaybackPhase::Unconfirmed;
                    evicted.position = None;
                    if self.terminal_overflow.len() >= MAX_TERMINAL_OVERFLOW_OBSERVATIONS {
                        self.terminal_overflow_dropped =
                            self.terminal_overflow_dropped.saturating_add(1);
                        jlog!(
                            "[OperatorRuntime] ENGINE_TERMINAL_OVERFLOW_DROPPED gen={}",
                            evicted.generation.0
                        );
                    } else {
                        self.terminal_overflow.push_back(evicted);
                    }
                }
            }
            self.terminal.push_back(observation);
            return;
        }
        // Для одной (group, generation, phase) сохраняется только самое
        // свежее наблюдение: позиция и authority входят в замену, а не
        // игнорируются.
        if let Some(last) = self.intermediate.back_mut() {
            if last.group_id == observation.group_id
                && last.generation == observation.generation
                && last.phase == observation.phase
                && last.kind == observation.kind
                && last
                    .material_sha256
                    .eq_ignore_ascii_case(&observation.material_sha256)
            {
                let same = last.position == observation.position
                    && last.authority_epoch == observation.authority_epoch;
                if same {
                    return;
                }
                *last = observation;
                self.coalesced = self.coalesced.saturating_add(1);
                return;
            }
        }
        if self.intermediate.len() >= MAX_PENDING_ENGINE_OBSERVATIONS {
            self.intermediate.pop_front();
            self.dropped_intermediate = self.dropped_intermediate.saturating_add(1);
        }
        self.intermediate.push_back(observation);
    }

    /// Вернуть уже извлечённое наблюдение в начало своей очереди. Нужно для
    /// non-blocking доставки: terminal result не теряется при runtime_busy.
    pub fn push_front(&mut self, observation: EngineObservation) {
        if engine_observation_is_terminal(&observation) {
            self.terminal.push_front(observation);
        } else {
            self.intermediate.push_front(observation);
        }
    }

    /// Terminal доставляются первыми: промежуточный backlog не должен
    /// задерживать освобождение ресурса.
    pub fn pop_front(&mut self) -> Option<EngineObservation> {
        if let Some(overflow) = self.terminal_overflow.pop_front() {
            return Some(overflow);
        }
        if let Some(observation) = self.terminal.pop_front() {
            return Some(observation);
        }
        self.intermediate.pop_front()
    }

    pub fn len(&self) -> usize {
        self.intermediate.len() + self.terminal.len() + self.terminal_overflow.len()
    }

    pub fn terminal_len(&self) -> usize {
        self.terminal.len()
    }

    pub fn intermediate_len(&self) -> usize {
        self.intermediate.len()
    }

    pub fn overflowed(&self) -> (u64, u64, u64) {
        (
            self.coalesced,
            self.dropped_intermediate,
            self.terminal_overflowed,
        )
    }
}

/// Фактический исход ресурса конкретного поколения. Adapter — единственный
/// создатель платформенного ресурса, поэтому только этот журнал может
/// подтвердить, что ресурс не создавался или уже освобождён.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineResourceState {
    /// Open был отменён/не исполнялся: ресурс не создавался.
    NotCreated,
    /// Ресурс создан (или переиспользован) для этого поколения.
    Present,
    /// Освобождение подтверждено платформенным событием.
    Released,
}

#[derive(Clone, Debug)]
struct EngineLifecycleRecord {
    generation: u64,
    group_id: u64,
    material_sha256: String,
    kind: MaterialKind,
    state: EngineResourceState,
}

/// Ограниченный журнал lifecycle поколений. Не заменяет `closing`: он лишь
/// позволяет отличить «ресурса нет» от «состояние неизвестно». Один backend
/// на adapter, поэтому поколения образуют монотонную последовательность.
pub struct EngineResourceLedger {
    records: VecDeque<EngineLifecycleRecord>,
    /// Все поколения <= этого значения гарантированно не имеют ресурса:
    /// подтверждённое освобождение более позднего поколения освобождает и
    /// переиспользованный предыдущий backend.
    released_through: u64,
}

impl Default for EngineResourceLedger {
    fn default() -> Self {
        Self {
            records: VecDeque::new(),
            released_through: 0,
        }
    }
}

impl EngineResourceLedger {
    fn record(
        &mut self,
        generation: u64,
        group_id: u64,
        material_sha256: &str,
        kind: MaterialKind,
        state: EngineResourceState,
    ) {
        if generation == 0 {
            return;
        }
        if let Some(existing) = self
            .records
            .iter_mut()
            .find(|record| record.generation == generation)
        {
            existing.group_id = group_id;
            existing.material_sha256 = material_sha256.to_ascii_lowercase();
            existing.kind = kind;
            existing.state = state;
            return;
        }
        self.records.push_back(EngineLifecycleRecord {
            generation,
            group_id,
            material_sha256: material_sha256.to_ascii_lowercase(),
            kind,
            state,
        });
        while self.records.len() > MAX_ENGINE_LIFECYCLE_RECORDS {
            if let Some(evicted) = self.records.pop_front() {
                if evicted.state == EngineResourceState::Released {
                    self.released_through = self.released_through.max(evicted.generation);
                }
            }
        }
    }

    pub fn record_not_created(
        &mut self,
        generation: u64,
        group_id: u64,
        material_sha256: &str,
        kind: MaterialKind,
    ) {
        self.record(
            generation,
            group_id,
            material_sha256,
            kind,
            EngineResourceState::NotCreated,
        );
    }

    pub fn record_present(
        &mut self,
        generation: u64,
        group_id: u64,
        material_sha256: &str,
        kind: MaterialKind,
    ) {
        self.record(
            generation,
            group_id,
            material_sha256,
            kind,
            EngineResourceState::Present,
        );
    }

    pub fn record_released(&mut self, generation: u64) {
        if let Some(record) = self
            .records
            .iter_mut()
            .find(|record| record.generation == generation)
        {
            record.state = EngineResourceState::Released;
        }
        // Освобождение более позднего поколения доказывает отсутствие
        // ресурса и у всех переиспользованных предыдущих.
        self.records
            .retain(|record| record.generation > generation || record.state != EngineResourceState::Present);
        self.released_through = self.released_through.max(generation);
    }

    /// Классифицировать Close, для которого adapter не нашёл текущий/closing
    /// ресурс. `current_generation` — поколение, которое adapter считает
    /// актуальным; более новый Close без записи создать ресурс ещё не мог.
    pub fn classify_absent(
        &self,
        generation: u64,
        group_id: u64,
        material_sha256: &str,
        kind: MaterialKind,
        current_generation: u64,
    ) -> ReleaseOutcome {
        if generation == 0 {
            return ReleaseOutcome::Unknown;
        }
        if let Some(record) = self
            .records
            .iter()
            .find(|record| record.generation == generation)
        {
            if record.group_id != group_id
                || record.kind != kind
                || !record
                    .material_sha256
                    .eq_ignore_ascii_case(material_sha256)
            {
                // Тот же номер поколения с другой identity не доказывает
                // освобождение чужого ресурса.
                return ReleaseOutcome::Unknown;
            }
            return match record.state {
                EngineResourceState::NotCreated => ReleaseOutcome::NeverCreated,
                EngineResourceState::Released => ReleaseOutcome::AlreadyReleased,
                EngineResourceState::Present => ReleaseOutcome::Unknown,
            };
        }
        if generation <= self.released_through && generation < current_generation {
            return ReleaseOutcome::AlreadyReleased;
        }
        ReleaseOutcome::Unknown
    }

    #[cfg(any(test, debug_assertions))]
    pub fn state(&self, generation: u64) -> Option<EngineResourceState> {
        self.records
            .iter()
            .find(|record| record.generation == generation)
            .map(|record| record.state)
    }
}

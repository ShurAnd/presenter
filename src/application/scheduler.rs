//! Планировщик сроков прикладного runtime.
//!
//! Одна очередь deadline'ов на поток runtime. Цикл ждёт команду/событие или
//! ближайший срок через `recv_timeout`; busy loop и sleep-поллинг отсутствуют.
//! Частота перерисовки egui не участвует в вычислении сроков.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ScheduledTask {
    /// Проверить состояние store, результаты фоновой записи и сроки 250 мс.
    RecoveryTick,
    /// Проверить необходимость отправить Close восстановленного мероприятия.
    RecoveryFinishPoll,
    /// Прикладные сроки показа: expire, transitions, chairman, retired close.
    ShowTick,
    /// Materials: autosave, повторная публикация preparation/hash/sync effects.
    MaterialTick,
    SyncTick,
    VinteoTick,
    SceneTick,
    PlaybackTick,
    AudioTick,
}

pub(crate) struct Scheduler {
    next_sequence: u64,
    deadlines: BTreeMap<(Instant, u64), ScheduledTask>,
}

impl Scheduler {
    pub(crate) fn new() -> Self {
        Self { next_sequence: 0, deadlines: BTreeMap::new() }
    }

    pub(crate) fn schedule_at(&mut self, at: Instant, task: ScheduledTask) {
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.deadlines.insert((at, self.next_sequence), task);
    }

    pub(crate) fn schedule_after(&mut self, delay: Duration, task: ScheduledTask) {
        self.schedule_at(Instant::now() + delay, task);
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.deadlines.keys().next().map(|(at, _)| *at)
    }

    /// Снять не более `limit` сроков, наступивших к `now`.
    pub(crate) fn due(&mut self, now: Instant, limit: usize) -> Vec<ScheduledTask> {
        let mut due = Vec::new();
        while due.len() < limit {
            let Some((key, _)) = self.deadlines.iter().next() else { break };
            if key.0 > now {
                break;
            }
            let key = *key;
            if let Some(task) = self.deadlines.remove(&key) {
                due.push(task);
            }
        }
        due
    }

    pub(crate) fn wait_timeout(&self, now: Instant, max_wait: Duration) -> Duration {
        match self.next_deadline() {
            Some(deadline) => deadline.saturating_duration_since(now).min(max_wait),
            None => max_wait,
        }
    }
}

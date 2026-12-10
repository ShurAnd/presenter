/// Локальное календарное время для часов сцены, журналов и прикладных отметок.
/// День недели: 0 — воскресенье. Миллисекунды относятся к текущей секунде.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub h: u32,
    pub m: u32,
    pub s: u32,
    pub day: u32,
    pub month: u32,
    pub year: u32,
    pub dow: u32,
    pub ms: u32,
}

/// Единый источник локального времени, передаваемый composition root.
/// Таймеры продолжают использовать монотонный `Instant` и не зависят от этого порта.
pub trait Clock: Send + Sync {
    fn now(&self) -> LocalTime;
}

//! Прикладной слой Controller: команды, события, snapshot и независимый
//! runtime.
//!
//! Граница сознательно узкая. В пакете №5 runtime становится единственным
//! владельцем долговременного состояния восстановления мероприятия и
//! планировщика его сроков. Остальные смешанные подсистемы (ShowCoordinator,
//! FleetState, OperatorRuntime, VinteoState) пока остаются в legacy-адаптере
//! egui и перечислены в `docs/architecture-v2/17_APPLICATION_SEPARATION.md`.
//! Runtime не импортирует egui и не зависит от частоты перерисовки окна.

pub(crate) mod commands;
pub(crate) mod events;
pub(crate) mod fleet;
pub(crate) mod legacy;
pub(crate) mod operations;
pub(crate) mod probe;
pub(crate) mod recovery;
pub(crate) mod runtime;
pub(crate) mod scheduler;
pub(crate) mod show;
pub(crate) mod show_dispatch;
pub(crate) mod snapshot;

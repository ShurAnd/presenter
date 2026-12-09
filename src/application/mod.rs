//! Прикладной слой Controller: команды, события, snapshot и независимый
//! runtime.
//!
//! Runtime владеет RecoveryService, FleetService, AgentRegistry и ShowService.
//! Legacy GUI получает immutable snapshots и отправляет типизированные команды;
//! платформенные effects (COM/HWND/локальные движки/Raster) исполняет GUI на
//! допустимом потоке. Runtime не импортирует egui и не зависит от перерисовки
//! окна.

pub(crate) mod commands;
pub(crate) mod effects;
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
pub(crate) mod show_runtime;
pub(crate) mod snapshot;

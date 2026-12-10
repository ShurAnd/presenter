//! Прикладной слой Controller: команды, события, snapshot и независимый
//! runtime.
//!
//! Runtime владеет RecoveryService, FleetService, AgentRegistry, ShowService
//! и прикладным списком материалов/мероприятия.
//! Legacy GUI получает immutable snapshots и отправляет типизированные команды;
//! платформенные effects (COM/HWND/локальные движки/Raster/preparation workers)
//! исполняет GUI на допустимом потоке. Runtime не импортирует egui и не зависит
//! от перерисовки окна.

pub(crate) mod audio;
pub(crate) mod commands;
pub(crate) mod effects;
pub(crate) mod event_session;
pub(crate) mod events;
pub(crate) mod fleet;
pub(crate) mod legacy;
pub(crate) mod material_runtime;
pub(crate) mod material_snapshot;
pub(crate) mod materials;
pub(crate) mod offline;
pub(crate) mod operations;
pub(crate) mod playback;
pub(crate) mod playback_runtime;
pub(crate) mod preview;
pub(crate) mod probe;
pub(crate) mod raster;
pub(crate) mod recovery;
pub(crate) mod runtime;
pub(crate) mod scheduler;
pub(crate) mod show;
pub(crate) mod show_coordinator;
pub(crate) mod show_dispatch;
pub(crate) mod show_runtime;
pub(crate) mod snapshot;
pub(crate) mod scene;
pub(crate) mod sync;
pub(crate) mod vinteo;

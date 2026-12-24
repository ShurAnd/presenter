//! Прикладной слой Controller: команды, события, snapshot и независимый
//! runtime.
//!
//! Runtime владеет RecoveryService, FleetService, AgentRegistry, ShowService
//! и прикладным списком материалов/мероприятия.
//! Legacy GUI получает immutable snapshots и отправляет типизированные команды;
//! платформенные effects (COM/HWND/локальные движки/preparation workers)
//! исполняет GUI на допустимом потоке. Runtime не импортирует egui и не зависит
//! от перерисовки окна.

pub mod agent_session;
pub mod audio;
pub mod commands;
pub mod effects;
pub mod event_dispatch;
pub mod event_session;
pub mod events;
pub mod fleet;
pub mod material_runtime;
pub mod material_snapshot;
pub mod materials;
pub mod offline;
pub mod operations;
pub mod participation;
pub mod playback;
pub mod playback_runtime;
pub mod preview;
pub mod probe;
pub mod recovery;
pub mod reconciliation;
pub mod runtime;
pub mod scheduler;
pub mod show;
pub mod show_coordinator;
pub mod show_dispatch;
pub mod show_runtime;
pub mod snapshot;
pub mod scene;
pub mod sync;
pub mod vinteo;

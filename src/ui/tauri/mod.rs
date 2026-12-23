pub(crate) mod agent;
pub(crate) mod agent_ipc;
pub(crate) mod composition;
pub(crate) mod events;
pub(crate) mod geometry;
pub(crate) mod integrated_probe;
pub(crate) mod ipc;
pub(crate) mod lifecycle;
pub(crate) mod offline_host;
pub(crate) mod ooxml;
pub(crate) mod players;
pub(crate) mod preview_host;
pub(crate) mod resources;
pub(crate) mod role_switch;
pub(crate) mod shell;
pub(crate) mod stage;
pub(crate) mod visual_lab;
pub(crate) mod visual_lab_metrics;
pub(crate) mod webview2;

pub(crate) fn run(mode: presentator_core::AppMode) -> Result<(), String> {
    lifecycle::run(mode)
}

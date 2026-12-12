pub(crate) mod composition;
pub(crate) mod events;
pub(crate) mod ipc;
pub(crate) mod lifecycle;
pub(crate) mod offline_host;
pub(crate) mod preview_host;
pub(crate) mod resources;
pub(crate) mod stage;
pub(crate) mod webview2;

pub(crate) fn run() -> Result<(), String> {
    lifecycle::run()
}

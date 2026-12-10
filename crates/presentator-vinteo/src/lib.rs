//! Транспорт, модели и исполнитель ВКС Vinteo. Прикладным владельцем остаётся
//! `VinteoService` в desktop Application Runtime; здесь нет GUI-состояния.

pub mod client;
pub mod config;
pub mod models;
pub mod protocol;
pub mod wire;
pub mod worker;
#[cfg(any(test, debug_assertions))]
#[cfg_attr(not(test), allow(dead_code))]
pub mod mock;
#[cfg(test)]
mod http_tests;

pub use config::VinteoConfig;

use models::{AuthState, Availability, CallState, Freshness, PendingOp};
use presentator_diagnostics::jlog;
use protocol::{CallParams, CallProtocol, VinteoApi};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// Запросы в исполнитель.
#[derive(Clone)]
pub enum VinteoRequest {
    Check,
    Call { address: String, op: u64, protocol: CallProtocol },
    HangUp { op: u64, participant: String },
    Acknowledge { op: u64 },
    /// Только для тестов и Debug probe: перевести операцию в неопределённое
    /// состояние без 30-секундного ожидания.
    #[cfg(any(test, debug_assertions))]
    ForceReconcile { op: u64 },
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VinteoWhat {
    Check,
    Call,
    HangUp,
    Reconcile,
}

/// События исполнителя → прикладной владелец. `gen` — поколение подключения.
pub enum VinteoEvent {
    Availability { gen: u64, state: Availability, note: String, confirmed: bool, auth_required: bool, hardware_tested: bool },
    Auth { gen: u64, state: AuthState, note: String },
    Params { gen: u64, params: CallParams },
    /// Успешный опрос состояния: обновляет время данных, даже если само состояние
    /// не изменилось (14.3). Отправляется не чаще интервала опроса.
    StateOk { gen: u64 },
    /// Авторитетное состояние управляющей операции от исполнителя (6).
    Operation { gen: u64, op: u64, state: PendingOp },
    Call {
        gen: u64,
        state: CallState,
        peer: String,
        started: Option<Duration>,
        fresh: Freshness,
        note: String,
        protocol: String,
        participant: String,
        participants: usize,
    },
    CommandDone { gen: u64, op: u64, what: VinteoWhat, ok: bool, uncertain: bool, note: String },
    StartFailed { gen: u64, note: String },
    Stopped { gen: u64 },
}

/// Ручка исполнителя: приоритетная отмена и признак фактического выхода потока.
pub struct VinteoHandle {
    tx: std::sync::mpsc::SyncSender<VinteoRequest>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl VinteoHandle {
    pub fn send(&self, req: VinteoRequest) -> Result<(), &'static str> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("исполнитель остановлен");
        }
        self.tx.try_send(req).map_err(|_| "исполнитель занят, команда не отправлена")
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(VinteoRequest::Stop);
    }

    pub fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn from_parts(
        tx: std::sync::mpsc::SyncSender<VinteoRequest>,
        cancel: Arc<AtomicBool>,
        done: Arc<AtomicBool>,
    ) -> Self {
        Self { tx, cancel, done }
    }
}

impl Drop for VinteoHandle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn<F>(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, once: bool, unresolved: Option<(u64, VinteoWhat)>, make_api: F, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle
where
    F: FnOnce(&config::VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel(16);
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    let api_cancel = cancel.clone();
    let worker_done = done.clone();
    std::thread::spawn(move || {
        match make_api(&cfg, api_cancel) {
            Ok(api) => worker::run(gen, cfg, secret, api, rx, ev, wake, worker_cancel, once, unresolved),
            Err(e) => {
                jlog!("[Vinteo] Не удалось создать HTTP-клиент: {e}");
                let _ = ev.send(VinteoEvent::StartFailed { gen, note: format!("не удалось создать HTTP-клиент: {e}") });
                (wake)();
            }
        }
        worker_done.store(true, Ordering::SeqCst);
    });
    VinteoHandle { tx, cancel, done }
}

#[cfg(any(test, debug_assertions))]
pub fn start_with(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, api: Box<dyn VinteoApi>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle {
    spawn(gen, cfg, secret, false, None, move |_, _| Ok(api), ev, wake)
}

pub fn start(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, unresolved: Option<(u64, VinteoWhat)>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, false, unresolved, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

/// Разовая диагностическая проверка: один цикл (доступность, вход, параметры,
/// состояние) и остановка. Постоянный опрос не запускается.
pub fn start_diagnostic(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, true, None, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

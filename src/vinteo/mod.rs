//! ВКС Vinteo: управление аппаратным кодеком через подтверждённый веб-протокол.
//! Подсистема отдельная: не связана с показом и WebSocket-протоколом Presentator.
//!
//! Протокол Vinteo ГТ2-1080 (ПО 2.9.7.1) реализован в `client.rs` по обезличенным
//! HAR-записям: вход, параметры, вызов, состояние, завершение. Эта сборка ещё не
//! проходила испытание на физическом кодеке — `hardware_tested == false`.
//!
//! Потоки: исполнитель — свой поток с reqwest::blocking, с GUI — только каналы.
//! Все изменения состояния — только в GUI-потоке. Vinteo не выставляет
//! `session.dirty`, не трогает показ и не рассылается клиентам.

pub(crate) mod client;
pub(crate) mod config;
pub(crate) mod credentials;
pub(crate) mod models;
pub(crate) mod protocol;
pub(crate) mod wire;
#[cfg(test)]
mod http_tests;
#[cfg(any(test, debug_assertions))]
// Diagnostic probe использует только MockApi; остальные helpers — для unit tests.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod mock;
#[cfg(test)]
mod tests;
pub(crate) mod worker;

pub(crate) use config::VinteoConfig;

use super::*;
use models::{AuthState, Availability, CallState, Favorite, Freshness, PendingOp};
use protocol::{CallParams, CallProtocol, VinteoApi};
use std::sync::atomic::{AtomicBool, Ordering};

/// Действия оператора — отдельно от `App::act`/`apply` показа.
#[derive(Clone)]
pub(crate) enum VinteoAction {
    Check,
    Call { address: String },
    HangUp,
    /// Явное подтверждение оператором после неоднозначного результата: кодек
    /// опрашивается ещё раз, и только безопасное состояние снимает блокировку.
    Acknowledge,
}

/// Запросы в исполнитель.
#[derive(Clone)]
pub(crate) enum VinteoRequest {
    Check,
    Call { address: String, op: u64, protocol: CallProtocol },
    HangUp { op: u64, participant: String },
    Acknowledge { op: u64 },
    /// Только для тестов: перевести операцию в неопределённое состояние без
    /// 30-секундного ожидания.
    #[cfg(test)]
    ForceReconcile { op: u64 },
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VinteoWhat {
    Check,
    Call,
    HangUp,
    Reconcile,
}

/// События исполнителя → GUI. `gen` — поколение подключения.
pub(crate) enum VinteoEvent {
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
pub(crate) struct VinteoHandle {
    tx: std::sync::mpsc::SyncSender<VinteoRequest>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl VinteoHandle {
    pub(crate) fn send(&self, req: VinteoRequest) -> Result<(), &'static str> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("исполнитель остановлен");
        }
        self.tx.try_send(req).map_err(|_| "исполнитель занят, команда не отправлена")
    }

    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(VinteoRequest::Stop);
    }

    pub(crate) fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }
}

impl Drop for VinteoHandle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

pub(crate) fn spawn<F>(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, once: bool, unresolved: Option<(u64, VinteoWhat)>, make_api: F, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle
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

#[cfg(test)]
pub(crate) fn start_with(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, api: Box<dyn VinteoApi>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle {
    spawn(gen, cfg, secret, false, None, move |_, _| Ok(api), ev, wake)
}

pub(crate) fn start(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, unresolved: Option<(u64, VinteoWhat)>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, false, unresolved, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

/// Разовая диагностическая проверка: один цикл (доступность, вход, параметры,
/// состояние) и остановка. Постоянный опрос не запускается.
pub(crate) fn start_diagnostic(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, true, None, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

/// Форма настроек в интерфейсе.
#[derive(Clone)]
pub(crate) struct VinteoForm {
    pub(crate) base_url: String,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) save_password: bool,
    pub(crate) insecure: bool,
    pub(crate) connection_timeout: String,
    pub(crate) request_timeout: String,
    pub(crate) poll_interval: String,
    pub(crate) protocol: String,
}

impl VinteoForm {
    fn from_cfg(cfg: &config::VinteoConfig) -> Self {
        Self {
            base_url: cfg.base_url.clone(),
            username: cfg.username.clone(),
            password: String::new(),
            save_password: cfg.save_password,
            insecure: cfg.insecure_skip_tls_verify,
            connection_timeout: format!("{}", cfg.connection_timeout),
            request_timeout: format!("{}", cfg.request_timeout),
            poll_interval: format!("{}", cfg.poll_interval),
            protocol: cfg.call_protocol.clone(),
        }
    }
}

/// GUI-состояние Vinteo: только черновик формы и визуальные поля.
/// Авторитетное состояние принадлежит `application::vinteo::VinteoService`;
/// `view` обновляется из `ApplicationSnapshot` и не является вторым
/// изменяемым источником истины.
pub(crate) struct VinteoState {
    pub(crate) form: VinteoForm,
    pub(crate) password_input: String,
    pub(crate) dial_edit: String,
    pub(crate) fav_edit: Option<(Option<Favorite>, String, String)>,
    /// Оператор закрыл компактный запрос пароля, не отменяя подключение.
    pub(crate) password_prompt_dismissed: bool,
    /// Локальное уведомление GUI; авторитетный статус приходит в snapshot.
    pub(crate) notice: String,
    view: crate::application::vinteo::VinteoSnapshot,
}

impl VinteoState {
    pub(crate) fn new() -> Self {
        Self::with_cfg(config::load())
    }

    fn with_cfg(cfg: config::VinteoConfig) -> Self {
        // Первичная проекция из того же файла, который загрузит VinteoService.
        // Runtime заменит её авторитетным snapshot; это не второй источник.
        let mut view = crate::application::vinteo::VinteoSnapshot::default();
        view.enabled = cfg.enabled;
        view.base_url = cfg.base_url.clone();
        view.username = cfg.username.clone();
        view.call_protocol = cfg.call_protocol.clone();
        view.favorites = cfg.favorites.clone();
        view.save_password = cfg.save_password;
        view.avail = if cfg.enabled {
            Availability::Unknown
        } else {
            Availability::Disabled
        };
        Self {
            form: VinteoForm::from_cfg(&cfg),
            password_input: String::new(),
            dial_edit: String::new(),
            fav_edit: None,
            password_prompt_dismissed: false,
            notice: String::new(),
            view,
        }
    }

    /// Обновить GUI-проекцию из авторитетного Application Runtime.
    pub(crate) fn apply_snapshot(&mut self, snap: &crate::application::vinteo::VinteoSnapshot) {
        if self.view.revision == snap.revision {
            return;
        }
        if !snap.password_prompt {
            self.password_prompt_dismissed = false;
        }
        if self.view.status != snap.status {
            self.notice.clear();
        }
        self.view = snap.clone();
    }
}

impl Default for VinteoState {
    fn default() -> Self {
        Self::with_cfg(VinteoConfig::default())
    }
}

impl std::ops::Deref for VinteoState {
    type Target = crate::application::vinteo::VinteoSnapshot;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl App {
    fn submit_vinteo(&mut self, command: crate::application::vinteo::VinteoCommand) -> bool {
        let reply = self
            .application
            .submit(crate::application::commands::AppCommand::Vinteo(command));
        let accepted = matches!(
            reply,
            crate::application::commands::CommandReply::Accepted { .. }
        );
        match &reply {
            crate::application::commands::CommandReply::Accepted { .. } => {}
            crate::application::commands::CommandReply::Rejected(error) => {
                self.vinteo.notice = format!("Vinteo: {}", error.message);
            }
            crate::application::commands::CommandReply::Pending { .. } => {
                self.vinteo.notice =
                    "Vinteo: команда принята, ожидается подтверждение runtime".into();
            }
            crate::application::commands::CommandReply::Cancelled { .. } => {
                self.vinteo.notice = "Vinteo: команда отменена shutdown".into();
            }
            other => {
                self.vinteo.notice = format!("Vinteo: неожиданный ответ {other:?}");
            }
        }
        // Runtime публикует snapshot до ответа на команду: обновляем проекцию,
        // чтобы следующий кадр и тестовые проверки видели результат применения.
        self.refresh_vinteo_view();
        accepted
    }

    fn refresh_vinteo_view(&mut self) -> crate::application::vinteo::VinteoSnapshot {
        let snap = self.application.snapshot().vinteo.clone();
        self.vinteo.apply_snapshot(&snap);
        snap
    }

    pub(crate) fn act_vinteo(&mut self, action: VinteoAction) {
        let command = match action {
            VinteoAction::Check => crate::application::vinteo::VinteoCommand::CheckOnce,
            VinteoAction::Call { address } => {
                crate::application::vinteo::VinteoCommand::Call { address }
            }
            VinteoAction::HangUp => crate::application::vinteo::VinteoCommand::HangUp,
            VinteoAction::Acknowledge => crate::application::vinteo::VinteoCommand::Acknowledge,
        };
        self.submit_vinteo(command);
    }

    /// Test-only: прогнать runtime tick и обновить проекцию. Production GUI
    /// читает snapshot из ApplicationRuntime и не вызывает Vinteo-sync.
    #[cfg(test)]
    pub(crate) fn poll_vinteo(&mut self, ctx: &egui::Context) {
        self.vinteo_test_tick();
        let snap = self.refresh_vinteo_view();
        if snap.call.active() && snap.call_fresh.is_fresh() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    /// Test-only: runtime уже владеет lifecycle worker'а.
    #[cfg(test)]
    pub(crate) fn vinteo_sync(&mut self, _ctx: &egui::Context) {
        self.vinteo_test_tick();
        self.refresh_vinteo_view();
    }

    pub(crate) fn vinteo_connect(&mut self, _ctx: &egui::Context) {
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::Connect);
    }

    pub(crate) fn vinteo_connect_with_password(&mut self, _ctx: &egui::Context) {
        let password = std::mem::take(&mut self.vinteo.password_input);
        if password.is_empty() {
            self.vinteo.notice = "Vinteo: пароль не введён".into();
            return;
        }
        if self.submit_vinteo(
            crate::application::vinteo::VinteoCommand::ConnectWithPassword(
                crate::application::vinteo::VinteoPassword::new(password),
            ),
        ) {
            self.vinteo.password_prompt_dismissed = false;
        }
    }

    pub(crate) fn vinteo_disconnect(&mut self) {
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::Disconnect);
    }

    pub(crate) fn vinteo_check_once(&mut self, _ctx: &egui::Context) {
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::CheckOnce);
    }

    pub(crate) fn vinteo_is_closing(&self) -> bool {
        self.application.snapshot().vinteo.closing
    }

    pub(crate) fn vinteo_stop(&mut self) {
        // Disconnect останавливает только локальное управление; физический
        // разговор на кодеке не завершается.
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::Disconnect);
    }

    pub(crate) fn vinteo_set_enabled(&mut self, enabled: bool, _ctx: &egui::Context) {
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::SetEnabled(enabled));
    }

    pub(crate) fn vinteo_fav_save(
        &mut self,
        original: Option<&Favorite>,
        fav: Favorite,
    ) -> Result<(), String> {
        if self.submit_vinteo(crate::application::vinteo::VinteoCommand::SaveFavorite {
            original: original.cloned(),
            favorite: fav,
        }) {
            Ok(())
        } else {
            Err(self.vinteo.notice.clone())
        }
    }

    pub(crate) fn vinteo_fav_remove(&mut self, target: &Favorite) -> Result<(), String> {
        if self.submit_vinteo(crate::application::vinteo::VinteoCommand::RemoveFavorite(
            target.clone(),
        )) {
            Ok(())
        } else {
            Err(self.vinteo.notice.clone())
        }
    }

    pub(crate) fn vinteo_has_password(&self) -> bool {
        self.application.snapshot().vinteo.has_password
    }

    /// Локальное уведомление имеет приоритет, пока snapshot не изменит статус.
    pub(crate) fn vinteo_status_text(&self) -> String {
        if !self.vinteo.notice.is_empty() {
            self.vinteo.notice.clone()
        } else if let Some(error) = &self.vinteo.error {
            format!("Vinteo: {}", error.text)
        } else {
            self.vinteo.status.clone()
        }
    }

    pub(crate) fn vinteo_clear_credentials(&mut self) -> Result<(), String> {
        if self.submit_vinteo(crate::application::vinteo::VinteoCommand::ClearCredentials) {
            Ok(())
        } else {
            Err(self.vinteo.notice.clone())
        }
    }

    pub(crate) fn vinteo_set_protocol(&mut self, protocol: CallProtocol) {
        self.submit_vinteo(crate::application::vinteo::VinteoCommand::SetProtocol(protocol));
    }

    pub(crate) fn vinteo_apply(&mut self, _ctx: &egui::Context) {
        let typed_password = (!self.vinteo.form.password.is_empty())
            .then(|| crate::application::vinteo::VinteoPassword::new(self.vinteo.form.password.clone()));
        let input = crate::application::vinteo::VinteoConfigInput {
            base_url: self.vinteo.form.base_url.clone(),
            username: self.vinteo.form.username.clone(),
            save_password: self.vinteo.form.save_password,
            insecure: self.vinteo.form.insecure,
            connection_timeout: self.vinteo.form.connection_timeout.clone(),
            request_timeout: self.vinteo.form.request_timeout.clone(),
            poll_interval: self.vinteo.form.poll_interval.clone(),
            protocol: self.vinteo.form.protocol.clone(),
            typed_password,
        };
        if self.submit_vinteo(crate::application::vinteo::VinteoCommand::ApplyConfig(input)) {
            self.vinteo.form.password.clear();
            self.vinteo.password_input.clear();
        }
    }

    pub(crate) fn vinteo_duration(&self) -> Option<String> {
        let (at, from_device) = self.vinteo.call_at?;
        let (elapsed, fresh) = if self.vinteo.call_fresh.is_fresh() {
            (at.elapsed(), true)
        } else {
            (
                self.vinteo.call_confirmed_at?.saturating_duration_since(at),
                false,
            )
        };
        let s = elapsed.as_secs();
        let text = if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
        } else {
            format!("{:02}:{:02}", s / 60, s % 60)
        };
        let text = if from_device {
            text
        } else {
            format!("примерно {text}")
        };
        Some(if fresh {
            text
        } else {
            format!("по последним данным {text}")
        })
    }
}

#[cfg(test)]
impl App {
    /// Выполнить подготовку/чтение авторитетного VinteoService в runtime-потоке.
    /// Тесты не получают второй изменяемый VinteoState.
    pub(crate) fn vinteo_test<T: Send + 'static>(
        &mut self,
        action: impl FnOnce(&mut crate::application::vinteo::VinteoService) -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let reply = self.application.submit(
            crate::application::commands::AppCommand::Vinteo(
                crate::application::vinteo::VinteoCommand::Test(Box::new(move |service| {
                    let _ = tx.send(action(service));
                })),
            ),
        );
        assert!(
            matches!(
                reply,
                crate::application::commands::CommandReply::Accepted { .. }
            ),
            "Vinteo test command rejected"
        );
        let result = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Vinteo test command result");
        self.refresh_vinteo_view();
        result
    }

    pub(crate) fn vinteo_test_tick(&mut self) {
        self.vinteo_test(|service| service.test_tick());
    }
}
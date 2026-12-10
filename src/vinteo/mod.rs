//! ВКС Vinteo: управление аппаратным кодеком через подтверждённый веб-протокол.
//! Подсистема отдельная: не связана с показом и WebSocket-протоколом Presentator.
//!
//! Протокол Vinteo ГТ2-1080 (ПО 2.9.7.1) реализован в `client.rs` по обезличенным
//! HAR-записям: вход, параметры, вызов, состояние, завершение. Эта сборка ещё не
//! проходила испытание на физическом кодеке — `hardware_tested == false`.
//!
//! Исполнитель и протокол находятся в `presentator-vinteo`. Здесь сохранены только
//! совместимые re-exports, desktop-пути и GUI-форма. Авторитетное состояние принадлежит
//! `application::vinteo::VinteoService`; Vinteo не трогает показ и Fleet state.

pub(crate) mod config;
pub(crate) mod credentials;
#[cfg(test)]
mod tests;

pub(crate) use presentator_vinteo::{client, models, protocol};
#[cfg(test)]
pub(crate) use presentator_vinteo::worker;
#[cfg(any(test, debug_assertions))]
pub(crate) use presentator_vinteo::mock;
#[cfg(debug_assertions)]
pub(crate) use presentator_vinteo::spawn;
pub(crate) use presentator_vinteo::{
    start, start_diagnostic, VinteoEvent, VinteoHandle, VinteoRequest, VinteoWhat,
};
#[cfg(test)]
pub(crate) use presentator_vinteo::start_with;
pub(crate) use config::VinteoConfig;

use super::*;
use models::{Availability, Favorite};
use protocol::CallProtocol;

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
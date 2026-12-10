//! Вкладка «ВКС»: ручное подключение к кодеку Vinteo, исходящий вызов и избранные.
//! Управление — локальное; к показу и серверу презентаций отношения не имеет.
//! Сеть к кодеку не создаётся до нажатия «Подключиться» и прекращается после
//! «Отключиться»; переключение вкладок подключение не меняет.

use crate::*;
use crate::ui::common::settings::section;
use vinteo::models::{AuthState, Availability, CallState, Favorite, Freshness};

trait VinteoColor {
    fn color(self) -> Color32;
}

impl VinteoColor for Availability {
    fn color(self) -> Color32 {
        match self {
            Availability::Disabled | Availability::Unknown => OFF,
            Availability::Connecting => GRAY,
            Availability::Online => GREEN,
            Availability::Offline => RED,
        }
    }
}

impl VinteoColor for AuthState {
    fn color(self) -> Color32 {
        match self {
            AuthState::Authenticated | AuthState::NotRequired => GREEN,
            AuthState::Authenticating | AuthState::Unknown => GRAY,
            AuthState::Expired => INSERT,
            AuthState::Failed => RED,
        }
    }
}

impl VinteoColor for CallState {
    fn color(self) -> Color32 {
        match self {
            CallState::Connected => GREEN,
            CallState::Dialing | CallState::Ringing | CallState::Incoming | CallState::Disconnecting => INSERT,
            CallState::Idle | CallState::Unknown => GRAY,
            CallState::Failed => RED,
        }
    }
}

/// Исторический результат разовой проверки: не выдаётся за действующую сессию.
pub(crate) fn diagnostic_status_text(ok: bool, auth: AuthState) -> &'static str {
    if ok {
        "Последняя проверка: авторизация успешна. Постоянное подключение отсутствует."
    } else if auth == AuthState::Failed {
        "Последняя проверка: ошибка авторизации. Постоянное подключение отсутствует."
    } else {
        "Последняя проверка: ошибка получения состояния. Постоянное подключение отсутствует."
    }
}
use vinteo::protocol::CallProtocol;
use vinteo::VinteoAction;

impl App {
    pub(crate) fn vinteo_panel(&mut self, ui: &mut egui::Ui) {
        ui_card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.label(RichText::new("Видеоконференцсвязь (Vinteo)").size(18.0).strong());

                if !self.vinteo.enabled {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Интеграция с кодеком выключена.\n\
                             Включите её в «Настройках» и укажите адрес веб-интерфейса кодека.",
                        )
                        .size(13.0)
                        .color(ui_muted()),
                    );
                    ui.add_space(8.0);
                    if btn(ui, "Открыть настройки", BLUE).clicked() {
                        self.ui.settings_page = 4;
                        self.ui.tab = Tab::Settings;
                    }
                    return;
                }

                self.vinteo_password_prompt(ui);
                self.vinteo_connection_card(ui);
                if ui.available_width() >= 880.0 {
                    ui.columns(2, |cols| {
                        section(&mut cols[0], "Исходящий вызов");
                        self.vinteo_call_card(&mut cols[0]);
                        section(&mut cols[1], "Избранные абоненты");
                        self.vinteo_favorites_card(&mut cols[1]);
                    });
                } else {
                    section(ui, "Исходящий вызов");
                    self.vinteo_call_card(ui);
                    section(ui, "Избранные абоненты");
                    self.vinteo_favorites_card(ui);
                }

                let status = self.vinteo_status_text();
                if !status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(status).size(12.5).color(ui_ink()));
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Управление идёт напрямую в локальную сеть; работа ВКС не зависит от связи с сервером презентаций.")
                        .size(11.5)
                        .color(ui_muted()),
                );
            });
        });
    }

    /// Компактный запрос пароля, если он не сохранён и отсутствует в памяти.
    fn vinteo_password_prompt(&mut self, ui: &mut egui::Ui) {
        if !self.vinteo.password_prompt || self.vinteo.password_prompt_dismissed {
            return;
        }
        ui.add_space(8.0);
        ui_card().show(ui, |ui| {
            ui.label(RichText::new("Пароль для подключения к Vinteo").strong().size(14.0));
            ui.label(RichText::new(format!("Кодек: {}", self.vinteo.base_url)).size(12.0).color(ui_muted()));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.vinteo.password_input).password(true).desired_width(220.0));
                if ui.add(cbutton("Подключиться", BLUE)).clicked() {
                    let ctx = ui.ctx().clone();
                    self.vinteo_connect_with_password(&ctx);
                }
                if ui.add(cbutton("Отмена", GRAY)).clicked() {
                    self.vinteo.password_prompt_dismissed = true;
                    self.vinteo.password_input.clear();
                }
            });
            ui.label(
                RichText::new(if self.vinteo.save_password {
                    "Пароль будет сохранён в защищённом виде (DPAPI)."
                } else {
                    "Пароль будет использован только в этом сеансе (сохранение выключено)."
                })
                .size(11.5)
                .color(ui_muted()),
            );
        });
    }

    /// Состояние подключения: не подключено / подключение / подключено / потеря связи.
    fn vinteo_connection_card(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Кодек:");
            ui.label(RichText::new(if self.vinteo.base_url.is_empty() { "адрес не задан" } else { &self.vinteo.base_url }).strong());
        });

        let connected = self.vinteo.connected();
        let active = self.vinteo.active();
        let closing = self.vinteo_is_closing();
        let diagnostic = self.vinteo.diagnostic;
        let lost = active && self.vinteo.call_fresh == Freshness::Stale;
        let auth_failed = self.vinteo.auth == AuthState::Failed;
        let (color, title) = if auth_failed {
            (RED, "Ошибка авторизации")
        } else if self.vinteo.requested && (active || closing) {
            if lost {
                (INSERT, "Связь с кодеком потеряна — восстановление подключения")
            } else if connected {
                (GREEN, "Подключено")
            } else {
                (GRAY, "Подключение к Vinteo…")
            }
        } else if diagnostic {
            (GRAY, "Разовая проверка…")
        } else if closing {
            (GRAY, "Отключение…")
        } else {
            (GRAY, "Не подключено")
        };
        ui.horizontal_wrapped(|ui| {
            indicator(ui, color, title);
        });

        // Доступность и авторизация — только после реальной проверки/подключения.
        if active || diagnostic || !self.vinteo.last_ok_text.is_empty() {
            ui.horizontal_wrapped(|ui| {
                indicator(ui, self.vinteo.avail.color(), &{
                    let mut t = format!("Доступность: {}", self.vinteo.avail.label());
                    if !self.vinteo.avail_note.is_empty() {
                        t.push_str(" (");
                        t.push_str(&self.vinteo.avail_note);
                        t.push(')');
                    }
                    t
                });
            });
        }
        // Действующая авторизованная сессия — только при активном подключении.
        // Результат разовой проверки показывается отдельно как исторический.
        if active || diagnostic {
            ui.horizontal_wrapped(|ui| {
                indicator(ui, self.vinteo.auth.color(), &{
                    let mut t = format!("Авторизация: {}", self.vinteo.auth.label());
                    if !self.vinteo.auth_note.is_empty() {
                        t.push_str(" (");
                        t.push_str(&self.vinteo.auth_note);
                        t.push(')');
                    }
                    t
                });
            });
        } else if !self.vinteo.requested && self.vinteo.last_check_ok.is_none() {
            ui.label(RichText::new("Авторизация не выполнялась").size(12.0).color(ui_muted()));
        }
        if (active || diagnostic) && !self.vinteo.auth_required {
            ui.label(RichText::new("Кодек не требует авторизации").size(11.5).color(ui_muted()));
        }
        if !self.vinteo.last_ok_text.is_empty() {
            ui.label(RichText::new(format!("Веб-интерфейс отвечал в {}", self.vinteo.last_ok_text)).size(11.5).color(ui_muted()));
        }
        if self.vinteo.confirmed {
            ui.label(
                RichText::new(if self.vinteo.hardware_tested {
                    "Совместимость подтверждена: Vinteo ГТ2-1080, ПО 2.9.7.1. Новая сборка ожидает повторной проверки."
                } else {
                    "Протокол Vinteo реализован; совместимость с оборудованием не подтверждена."
                })
                .size(11.5)
                .color(ui_muted()),
            );
        }
        if self.vinteo.call_fresh == Freshness::Fresh && !self.vinteo.call_ok_text.is_empty() {
            ui.label(RichText::new(format!("Состояние вызова подтверждено в {}", self.vinteo.call_ok_text)).size(11.5).color(ui_muted()));
        }
        if !self.vinteo.requested && !diagnostic {
            if let Some(ok) = self.vinteo.last_check_ok {
                let auth_ok = matches!(self.vinteo.auth, AuthState::Authenticated | AuthState::NotRequired);
                ui.label(RichText::new(diagnostic_status_text(ok, self.vinteo.auth)).size(12.0).color(if ok { GREEN } else { INSERT }));
                if !ok && !auth_ok && !self.vinteo.auth_note.is_empty() {
                    ui.label(RichText::new(format!("Причина: {}", self.vinteo.auth_note)).size(11.5).color(ui_muted()));
                }
                if !self.vinteo.last_check_text.is_empty() {
                    ui.label(RichText::new(format!("Данные получены: {}", self.vinteo.last_check_text)).size(11.5).color(ui_muted()));
                }
                if self.vinteo.call != CallState::Unknown {
                    ui.label(
                        RichText::new(format!("На момент проверки: {}", self.vinteo.call.label()))
                            .size(12.0)
                            .color(ui_muted()),
                    );
                    if let Some(d) = self.vinteo_duration() {
                        ui.label(RichText::new(format!("Длительность на момент проверки: {d}")).size(11.5).color(ui_muted()));
                    }
                }
            }
        }
        if lost && !self.vinteo.call_ok_text.is_empty() {
            ui.label(RichText::new(format!("Последние данные: {}", self.vinteo.call_ok_text)).size(11.5).color(ui_muted()));
        }

        let check = self.vinteo.can_check();
        ui.horizontal_wrapped(|ui| {
            if self.vinteo.requested || diagnostic {
                if btn(ui, "Отключиться", RED).clicked() {
                    self.vinteo_disconnect();
                }
            } else if closing {
                ui.add_enabled(false, cbutton("Отключение…", GRAY)).on_disabled_hover_text("Дождитесь завершения текущего запроса к кодеку");
            } else if ui.add(cbutton("Подключиться", BLUE)).clicked() {
                let ctx = ui.ctx().clone();
                self.vinteo_connect(&ctx);
                if self.vinteo.password_prompt {
                    self.vinteo.notice = "Vinteo: введите пароль для подключения".into();
                }
            }
            if btn(ui, "Настройки подключения", GRAY).clicked() {
                self.ui.settings_page = 4;
                self.ui.tab = Tab::Settings;
            }
            if !diagnostic {
                let mut r = ui
                    .add_enabled(check.is_ok(), cbutton("Проверить подключение", GRAY))
                    .on_hover_text("Разовая проверка: доступность, а при наличии пароля — вход и один снимок состояния. Постоянный опрос не запускается");
                if let Err(reason) = check {
                    r = r.on_disabled_hover_text(reason);
                }
                if r.clicked() {
                    let ctx = ui.ctx().clone();
                    self.vinteo_check_once(&ctx);
                }
            }
        });
        if auth_failed {
            ui.add_space(4.0);
            ui.label(RichText::new("Проверьте логин и пароль в настройках подключения, затем нажмите «Подключиться» ещё раз.").size(12.0).color(RED));
        }
        if !active && !diagnostic && !self.vinteo.call_note.is_empty() && self.vinteo.call == CallState::Unknown {
            ui.add_space(4.0);
            ui.label(RichText::new(self.vinteo.call_note.clone()).size(12.0).color(INSERT));
        }
    }

    /// Карточка вызова: адрес, «Вызвать», «Завершить», состояние и длительность.
    fn vinteo_call_card(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.label(RichText::new("Адрес абонента:").size(13.0));
        ui.add(
            egui::TextEdit::singleline(&mut self.vinteo.dial_edit)
                .hint_text("IP-адрес, SIP URI или номер — как их набирают на кодеке")
                .desired_width(ui.available_width().min(420.0)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Протокол:");
            let current = CallProtocol::from_config(&self.vinteo.call_protocol);
            let mut pick = current;
            for p in [CallProtocol::Auto, CallProtocol::H323, CallProtocol::Sip] {
                ui.radio_value(&mut pick, p, p.label());
            }
            if pick != current {
                self.vinteo_set_protocol(pick);
            }
        })
        .response
        .on_hover_text("Auto — как на кодеке; H.323 и SIP — явный выбор. Остальные режимы штатного интерфейса не выставляем без испытаний");
        ui.collapsing("Параметры вызова (с кодека)", |ui| match &self.vinteo.params {
            Some(p) => {
                ui.label(
                    RichText::new(format!(
                        "Битрейт: {} · Разрешение: {} · FPS: {} · Протокол по умолчанию: {}",
                        p.bandwidth, p.resolution, p.fps, p.default_protocol
                    ))
                    .size(12.0)
                    .color(ui_muted()),
                );
            }
            None => {
                ui.label(RichText::new("Ещё не получены: кодек отдаст их после подключения.").size(12.0).color(ui_muted()));
            }
        });
        ui.add_space(6.0);
        let can_call = self.vinteo.can_dial();
        let can_end = self.vinteo.can_hangup();
        ui.horizontal_wrapped(|ui| {
            let mut call_btn = ui.add_enabled(can_call.is_ok(), cbutton("Вызвать", GREEN));
            if let Err(reason) = can_call {
                call_btn = call_btn.on_disabled_hover_text(reason);
            }
            if call_btn.clicked() {
                let address = std::mem::take(&mut self.vinteo.dial_edit);
                self.act_vinteo(VinteoAction::Call { address });
            }
            let mut end_btn = ui.add_enabled(can_end.is_ok(), cbutton("Завершить", RED));
            if let Err(reason) = can_end {
                end_btn = end_btn.on_disabled_hover_text(reason);
            }
            if end_btn.clicked() {
                self.act_vinteo(VinteoAction::HangUp);
            }
            if self.vinteo.can_acknowledge() && btn(ui, "Подтвердить состояние", INSERT).clicked() {
                self.act_vinteo(VinteoAction::Acknowledge);
            }
        });
        if self.vinteo.pending.busy() {
            let mut text = format!(
                "Операция #{}: {}",
                self.vinteo.pending_id,
                self.vinteo.pending.label()
            );
            if let Some(at) = self.vinteo.pending_at {
                text.push_str(&format!(" · {:.1} с", at.elapsed().as_secs_f32()));
            }
            ui.label(RichText::new(text).size(12.0).color(INSERT));
        }
        ui.add_space(6.0);
        if !self.vinteo.call_fresh.is_fresh() && self.vinteo.call != CallState::Unknown {
            ui.label(RichText::new("Текущее состояние неизвестно").size(13.5).strong().color(INSERT));
            let mut last = format!("Последнее подтверждённое состояние: {}", self.vinteo.call.label());
            if !self.vinteo.call_peer.is_empty() {
                last.push_str(&format!(" — {}", self.vinteo.call_peer));
            }
            ui.label(RichText::new(last).size(12.5).color(ui_ink()));
            if !self.vinteo.call_ok_text.is_empty() {
                ui.label(RichText::new(format!("Данные получены: {}", self.vinteo.call_ok_text)).size(11.5).color(ui_muted()));
            }
        } else {
            let mut state_text = format!("Состояние: {}", self.vinteo.call.label());
            if !self.vinteo.call_peer.is_empty() {
                state_text.push_str(&format!(" — {}", self.vinteo.call_peer));
            }
            if !self.vinteo.call_protocol_state.is_empty() {
                state_text.push_str(&format!(" · {}", self.vinteo.call_protocol_state));
            }
            if self.vinteo.participants > 1 {
                state_text.push_str(&format!(" · участников: {}", self.vinteo.participants));
            }
            ui.label(RichText::new(state_text).size(13.5).strong().color(self.vinteo.call.color()));
        }
        if let Some(d) = self.vinteo_duration() {
            ui.label(RichText::new(format!("Длительность: {d}")).size(12.5).color(ui_ink()));
        }
        if !self.vinteo.call_participant.is_empty() && self.vinteo.call.active() {
            ui.label(
                RichText::new(format!("Участник: {}", self.vinteo.call_participant))
                    .size(11.5)
                    .color(ui_muted()),
            );
        }
        let note = self.vinteo.call_note.clone();
        if !note.is_empty() && self.vinteo.call != CallState::Unknown {
            ui.label(RichText::new(note).size(12.0).color(if self.vinteo.call == CallState::Failed { RED } else { ui_muted() }));
        }
    }

    /// Избранное: локальный список, быстрый вызов, добавление, правка, удаление.
    fn vinteo_favorites_card(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if self.vinteo.favorites.is_empty() && self.vinteo.fav_edit.is_none() {
            ui.label(RichText::new("Пока пусто — добавьте абонентов, чтобы вызывать их одной кнопкой.").size(12.0).color(ui_muted()));
        }
        let mut remove: Option<Favorite> = None;
        let mut edit: Option<Favorite> = None;
        let mut quick_call: Option<String> = None;
        let can_call = self.vinteo.can_dial();
        for fav in self.vinteo.favorites.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(fav.name.clone()).strong());
                ui.label(RichText::new(fav.address.clone()).size(12.0).color(ui_muted()));
                let mut call_btn = ui.add_enabled(can_call.is_ok(), cbutton("Вызвать", GREEN));
                if let Err(reason) = can_call.clone() {
                    call_btn = call_btn.on_disabled_hover_text(reason);
                }
                if call_btn.on_hover_text("Вызвать этого абонента").clicked() {
                    quick_call = Some(fav.address.clone());
                }
                if ui.add(cbutton("Изменить", GRAY)).clicked() {
                    edit = Some(fav.clone());
                }
                if ui.add(cbutton("Удалить", RED)).clicked() {
                    remove = Some(fav.clone());
                }
            });
        }
        if let Some(f) = edit {
            self.vinteo.fav_edit = Some((Some(f.clone()), f.name, f.address));
        }
        if let Some(f) = remove {
            if self.vinteo_fav_remove(&f).is_ok() {
                self.vinteo.fav_edit = None;
            }
        }
        if let Some(a) = quick_call {
            self.vinteo.dial_edit = a.clone();
            self.act_vinteo(VinteoAction::Call { address: a });
        }
        match self.vinteo.fav_edit.clone() {
            Some((original, name, address)) => {
                ui.add_space(6.0);
                let (mut name, mut address) = (name, address);
                let mut save = false;
                let mut cancel = false;
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut name).hint_text("Название").desired_width(180.0));
                    ui.add(egui::TextEdit::singleline(&mut address).hint_text("Адрес").desired_width(220.0));
                    if ui.add(cbutton("Сохранить", BLUE)).clicked() {
                        save = true;
                    }
                    if ui.add(cbutton("Отмена", GRAY)).clicked() {
                        cancel = true;
                    }
                });
                if save {
                    let (name, address) = (name.trim().to_string(), address.trim().to_string());
                    if !name.is_empty() && !address.is_empty() {
                        let fav = Favorite { name, address };
                        if self.vinteo_fav_save(original.as_ref(), fav).is_ok() {
                            self.vinteo.fav_edit = None;
                            self.vinteo.notice = "Vinteo: избранное сохранено".into();
                        }
                    } else {
                        self.vinteo.notice = "Vinteo: у абонента нужны и название, и адрес".into();
                    }
                } else if cancel {
                    self.vinteo.fav_edit = None;
                } else {
                    self.vinteo.fav_edit = Some((original, name, address));
                }
            }
            None => {
                if btn(ui, "Добавить абонента", BLUE).clicked() {
                    self.vinteo.fav_edit = Some((None, String::new(), String::new()));
                }
            }
        }
    }
}

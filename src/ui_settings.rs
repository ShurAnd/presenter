//! Вкладка «Настройки»: экран показа, запуск, управление, журнал. Всё, что не про сеть
//! (прежде лежало на вкладке «Сеть»).

use super::*;

impl App {
    pub(crate) fn settings_panel(&mut self, ui: &mut egui::Ui) {
        ui_card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let pages = ["Общие", "Экран показа", "Управление", "Горячие клавиши", "ВКС", "Журнал"];
            section_tabs(ui, &mut self.ui.settings_page, &pages);
            egui::ScrollArea::vertical().id_salt(("settings_scroll", self.ui.settings_page)).auto_shrink([false, false]).show(ui, |ui| {
                match self.ui.settings_page {
                    0 => {
                        if ui.checkbox(&mut self.cfg.dark, "Тёмная тема").changed() {
                            theme::configure(ui.ctx(), self.cfg.dark);
                            apply_titlebar(self.stage.main_hwnd, self.cfg.dark);
                            self.save_cfg();
                        }
                        section(ui, "Режим приложения");
                        let current = fleet::AppMode::parse(&self.cfg.app_mode).unwrap_or(fleet::AppMode::Controller);
                        let mut choice = current;
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut choice, fleet::AppMode::Controller, "Controller");
                            ui.radio_value(&mut choice, fleet::AppMode::Agent, "Agent");
                        });
                        if choice != current {
                            self.request_mode_switch(choice);
                        }
                        ui.label(
                            RichText::new(format!(
                                "Сейчас: {}. Переключение выполняется в этом же окне; при работающих подсистемах потребуется подтверждение. Controller — полный Presentator: презентации, ВКС, Fleet и агенты. Agent — облегчённый экран управляемого устройства.",
                                current.label()
                            ))
                            .size(11.5)
                            .color(ui_muted()),
                        );
                    }
                    1 => {
                        section(ui, "Экран показа");
                        ui.label(RichText::new("Монитор и «в окне» — для этого компьютера, когда он сервер; фон у клиента меняется на сервере.").size(11.5).color(GRAY));
                        // Монитор для показа — на сервере: основной или любой из подключённых.
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Монитор для показа:");
                            let monitors = display::list();
                            let current = monitors.iter().position(|m| m.device == self.cfg.monitor);
                            let shown = match current {
                                Some(i) => monitors[i].label(i + 1),
                                None if self.cfg.monitor.is_empty() => "основной".into(),
                                None => format!("{} — не подключён, показ на основном", self.cfg.monitor),
                            };
                            let mut pick: Option<String> = None;
                            egui::ComboBox::from_id_salt("monitor").selected_text(shown).width(330.0).show_ui(ui, |ui| {
                                if ui.selectable_label(self.cfg.monitor.is_empty(), "основной").clicked() {
                                    pick = Some(String::new());
                                }
                                for (i, m) in monitors.iter().enumerate() {
                                    if ui.selectable_label(current == Some(i), m.label(i + 1)).clicked() {
                                        pick = Some(m.device.clone());
                                    }
                                }
                            });
                            if let Some(d) = pick {
                                self.cfg.monitor = d;
                                self.save_cfg();
                            }
                        })
                        .response
                        .on_hover_text("На какой монитор сервера выводить фон, часы, PDF, видео и PowerPoint: основной или любой из подключённых");

                        // Фон экрана показа — у клиента меняется на сервере.
                        ui.add_space(4.0);
                        let current = self.view().background;
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Фон экрана показа:");
                            ui.label(RichText::new(if current.is_empty() { "стандартный" } else { current.as_str() }).strong());
                            self.background_menu(ui, &current);
                        })
                        .response
                        .on_hover_text("Картинка (PNG, JPG, BMP) или анимация (GIF, анимированные WebP и PNG). Копируется в папку настроек сервера; прежний выбранный фон заменяется");

                        ui.add_space(4.0);
                        ui.checkbox(&mut self.cfg.windowed, "Сцена и показ в окне, а не на весь экран (только для теста на одном компьютере)");

                        section(ui, "PDF — движок отрисовки");
                        ui.label("Движок PDF на этом компьютере.");
                        let state = self.view();
                        if let Some(engine) = state.pdf_engine.as_deref() {
                            let current_engine = render::PdfEngine::from_config(engine);
                            let mut choice = current_engine;
                            ui.horizontal_wrapped(|ui| {
                                ui.radio_value(&mut choice, render::PdfEngine::Pdfium, "PDFium (рекомендуется)");
                                ui.radio_value(&mut choice, render::PdfEngine::Hayro, "Hayro (совместимость)");
                            });
                            if choice != current_engine {
                                self.act(Cmd::SetPdfEngine { engine: choice.as_str().into() });
                            }
                        } else {
                            ui.label("Движок PDF ещё не определён.");
                        }
                        if let Some(error) = state.pdf_engine_error {
                            ui.label(RichText::new(format!("PDFium на этом компьютере недоступен: {error}")).color(RED));
                        }
                        if !state.message.is_empty() {
                            ui.label(&state.message);
                        }
                    }
                    2 => {
                        section(ui, "Управление");
                        let mut kb = self.cfg.keyboard;
                        if ui
                            .checkbox(&mut kb, "Клавиши в окне программы управляют показом (то же, что кнопка с клавиатурой вверху)")
                            .on_hover_text("Стрелки и PageUp/PageDown — слайды, пробел — следующий шаг или старт/пауза видео, цифры + Enter — переход к слайду")
                            .changed()
                        {
                            self.cfg.keyboard = kb;
                            self.ui.goto_buf.clear();
                            self.save_cfg();
                        }
                        let mut auto_operator = self.cfg.operator_auto_open;
                        if ui
                            .checkbox(
                                &mut auto_operator,
                                "Автоматически открывать отдельное окно оператора при запуске группы",
                            )
                            .on_hover_text(
                                "Окно оператора откроется после успешной отправки группового показа; закрытие окна не завершает показ",
                            )
                            .changed()
                        {
                            self.cfg.operator_auto_open = auto_operator;
                            self.save_cfg();
                        }
                    }
                    3 => {
                        for (action, description) in HELP[1].1 {
                            ui.strong(*action);
                            ui.label(*description);
                        }
                    }
                    4 => {
                        section(ui, "Видеоконференцсвязь (Vinteo)");
                        self.vinteo_settings(ui);
                    }
                    _ => {
                        section(ui, "Журнал событий");
                        let log = journal::path();
                        ui.label(RichText::new("Что открывали, ответы PowerPoint, ошибки, обрывы связи — если что-то не сработало, пришлите этот файл.").size(12.0).color(ui_muted()));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Открыть папку журнала").clicked() {
                                let _ = std::process::Command::new("explorer").arg(format!("/select,{}", log.display())).spawn();
                            }
                            ui.label(RichText::new(log.display().to_string()).size(11.5).color(GRAY));
                        });
                    }
                }
                ui.add_space(14.0);
                ui.label(RichText::new(format!("Presentator v{}", env!("CARGO_PKG_VERSION"))).size(11.5).color(GRAY));
            });
        });
    }
}

pub(crate) fn section_tabs(ui: &mut egui::Ui, selected: &mut usize, names: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        for (index, name) in names.iter().enumerate() {
            ui.selectable_value(selected, index, *name);
        }
    });
    ui.separator();
}

/// Заголовок раздела настроек (используется и вкладкой ВКС).
pub(crate) fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).strong().size(15.0).color(ui_ink()));
    ui.separator();
}

impl App {
    /// Настройки интеграции Vinteo: включение, адрес, учётные данные, TLS, тайминги.
    /// «Применить» сохраняет настройки (пароль — только в виде DPAPI-blob) и
    /// перезапускает исполнителя; «Проверить подключение» не начинает вызов.
    fn vinteo_settings(&mut self, ui: &mut egui::Ui) {
        let mut enabled = self.vinteo.cfg.enabled;
        let resp = ui
            .checkbox(&mut enabled, "Управлять кодеком Vinteo из этого окна")
            .on_hover_text("Кодек вызывается по локальной сети напрямую; на компьютере показа (--server) интеграция не создаёт фоновой нагрузки");
        if resp.changed() {
            let ctx = ui.ctx().clone();
            self.vinteo_set_enabled(enabled, &ctx);
        }
        ui.label(
            RichText::new("Настройки ВКС хранятся в отдельном файле vinteo_settings.json рядом с основными настройками; пароль — только в зашифрованном виде (DPAPI Windows).")
                .size(11.5)
                .color(ui_muted()),
        );
        if !enabled {
            return;
        }
        ui.add_space(4.0);
        // Поля формы: локальные копии, применяются кнопкой (и «ввести» не дёргает исполнитель).
        let mut form = self.vinteo.form.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label("Адрес веб-интерфейса:");
            ui.add(egui::TextEdit::singleline(&mut form.base_url).hint_text("например 192.168.10.50 или https://codec.local").desired_width(260.0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Логин:");
            ui.add(egui::TextEdit::singleline(&mut form.username).desired_width(160.0));
            ui.label("Пароль:");
            ui.add(egui::TextEdit::singleline(&mut form.password).password(true).desired_width(160.0));
            if form.password.is_empty() {
                let note = if self.vinteo.cfg.credential.is_some() {
                    "пароль сохранён"
                } else if self.vinteo_has_password() {
                    "пароль в сеансе, не сохранён"
                } else {
                    ""
                };
                ui.label(RichText::new(note).size(11.0).color(ui_muted()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut form.save_password, "Сохранять пароль (зашифрованным, только для этого пользователя Windows)");
            if self.vinteo_has_password() && ui.add(cbutton("Удалить сохранённый пароль", RED)).clicked() {
                // Явное удаление очищает и сохранённый blob, и пароль текущего сеанса.
                if self.vinteo_clear_credentials().is_ok() {
                    let ctx = ui.ctx().clone();
                    self.vinteo_stop();
                    self.vinteo_sync(&ctx);
                    self.vinteo.status = "Vinteo: сохранённый пароль удалён".into();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Тайм-ауты, с: подключение");
            ui.add(egui::TextEdit::singleline(&mut form.connection_timeout).desired_width(46.0));
            ui.label("запрос");
            ui.add(egui::TextEdit::singleline(&mut form.request_timeout).desired_width(46.0));
            ui.label("опрос состояния");
            ui.add(egui::TextEdit::singleline(&mut form.poll_interval).desired_width(46.0));
        });
        ui.checkbox(&mut form.insecure, "Не проверять сертификат HTTPS (только для теста)")
            .on_hover_text("Кодек с самоподписанным сертификатом: проверку можно отключить явно. Внутренний сертификат организации лучше установить в хранилище Windows — тогда проверка остаётся включённой");
        if form.insecure {
            ui.label(RichText::new("ВНИМАНИЕ: без проверки сертификата соединение уязвимо к подмене. Включайте только для теста в изолированной сети.").size(12.0).color(RED));
        }
        if form.base_url.trim().starts_with("http://") {
            ui.label(RichText::new("Адрес по HTTP: логин и пароль пойдут по сети незашифрованными — используйте HTTPS, если веб-интерфейс кодека его поддерживает.").size(12.0).color(INSERT));
        }
        let mut apply = false;
        let mut check = false;
        ui.horizontal(|ui| {
            apply = ui.add(cbutton("Применить", BLUE)).clicked();
            check = ui.add_enabled(self.vinteo.handle.is_some(), cbutton("Проверить подключение", GRAY)).clicked();
        });
        if apply {
            self.vinteo.form = form;
            let ctx = ui.ctx().clone();
            self.vinteo_apply(&ctx);
        } else {
            self.vinteo.form = form;
        }
        if check {
            self.act_vinteo(vinteo::VinteoAction::Check);
        }
        if !self.vinteo.status.is_empty() {
            ui.label(RichText::new(self.vinteo.status.clone()).size(12.0).color(ui_ink()));
        }
    }
}

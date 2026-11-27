//! Интерфейс подсистемы агентов: вкладка «Агенты» в Controller и компактное
//! окно Agent. Стиль — существующие карточки/кнопки Presentator; тяжёлых
//! анимаций и фоновых перерисовок нет.

use super::*;
use fleet::protocol::{FleetCommand, FLEET_PROTOCOL_VERSION, HEARTBEAT_SECS};
use fleet::registry::{AgentConnectionState, AgentRecord};
use fleet::{AgentEvent, AgentLinkState, FleetEvent};

impl App {
    // ------------------------------------------------------------ события

    pub(crate) fn fleet_poll(&mut self, ctx: &egui::Context) {
        self.fleet.controller.closing.retain(|h| !h.finished());
        self.fleet.agent.closing.retain(|h| !h.finished());
        if !self.fleet.controller.closing.is_empty() && self.fleet.controller.handle.is_none() {
            self.fleet.controller.status = "остановка сервера…".into();
        }
        if self.fleet.controller.closing.is_empty() && self.fleet.controller.status == "остановка сервера…" {
            self.fleet.controller.status = "сервер остановлен".into();
        }
        if self.fleet.agent.handle.as_ref().is_some_and(|h| h.finished()) {
            self.fleet.agent.handle = None;
        }
        let mut n = 0;
        while n < 128 {
            let ev = self.fleet.controller.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            n += 1;
            match ev {
                FleetEvent::ServerStarted { address } => {
                    self.fleet.controller.status = "сервер работает".into();
                    self.fleet.controller.address = address;
                }
                FleetEvent::ServerError { message } => {
                    self.fleet.controller.status = format!("ошибка: {message}");
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::ServerStopped => {
                    self.fleet.controller.status = "сервер остановлен".into();
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::AgentUpsert(rec) => self.fleet.registry.upsert(rec),
                FleetEvent::AgentActivity { agent_id, session_id, heartbeat } => {
                    if let Some(rec) = self.fleet.registry.agents().iter().find(|a| a.agent_id == agent_id).cloned() {
                        if rec.session_id == session_id {
                            let mut rec = rec;
                            rec.last_seen = Some(Instant::now());
                            if heartbeat {
                                rec.last_heartbeat = Some(Instant::now());
                            }
                            self.fleet.registry.upsert(rec);
                        }
                    }
                }
                FleetEvent::AgentOffline { agent_id, session_id, error } => {
                    self.fleet.registry.offline(&agent_id, session_id, &error);
                }
                FleetEvent::AgentRejected { agent_id, name, address, reason } => {
                    if let Some(rec) = self.fleet.registry.get(&agent_id).cloned() {
                        self.fleet.registry.set_error(&agent_id, rec.session_id, &reason);
                    } else {
                        let mut rec = AgentRecord::new(&agent_id, &name);
                        rec.address = address;
                        rec.state = if reason.contains("версия") {
                            AgentConnectionState::Incompatible
                        } else {
                            AgentConnectionState::Error
                        };
                        rec.last_error = reason;
                        self.fleet.registry.upsert(rec);
                    }
                }
                FleetEvent::CommandResult { command_id, agent_id, session_id, command, outcome, message, rtt_ms } => {
                    let text = if message.is_empty() {
                        format!("{}: {}", command.label(), outcome.label())
                    } else {
                        format!("{}: {} — {message}", command.label(), outcome.label())
                    };
                    self.fleet.controller.results.insert(agent_id.clone(), text.clone());
                    if let Some(mut rec) = self.fleet.registry.get(&agent_id).cloned() {
                        // Результат от прежней сессии не меняет новую запись.
                        if session_id == 0 || rec.session_id == session_id {
                            rec.last_result = text;
                            rec.last_command = Some(command_id);
                            rec.last_seen = Some(Instant::now());
                            if outcome == fleet::protocol::CommandOutcome::Ok {
                                rec.ping_ms = rtt_ms;
                            }
                            if outcome == fleet::protocol::CommandOutcome::Offline {
                                rec.state = AgentConnectionState::Offline;
                            }
                            self.fleet.registry.upsert(rec);
                        }
                    }
                }
            }
        }
        if self.fleet.controller.handle.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        let mut m = 0;
        while m < 64 {
            let ev = self.fleet.agent.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            m += 1;
            match ev {
                AgentEvent::State { state, note } => {
                    self.fleet.agent.state = state;
                    self.fleet.agent.note = note;
                    if state == AgentLinkState::Connected {
                        self.fleet.agent.last_activity = Some(Instant::now());
                    }
                }
                AgentEvent::Identify { name } => {
                    self.fleet.agent.identify_name = if name.trim().is_empty() { "Агент".into() } else { name };
                    self.fleet.agent.identify_until = Some(Instant::now() + Duration::from_secs(4));
                }
            }
        }
        if self.fleet.agent.identify_until.is_some_and(|t| Instant::now() >= t) {
            self.fleet.agent.identify_until = None;
        }
        if let Some(until) = self.fleet.agent.identify_until {
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()).min(Duration::from_secs(1)));
        }
        if self.fleet.agent.handle.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(crate) fn fleet_stop_all(&mut self) {
        if let Some(h) = self.fleet.controller.handle.take() {
            h.stop();
        }
        self.fleet.controller.rx = None;
        if let Some(h) = self.fleet.agent.handle.take() {
            h.stop();
        }
        self.fleet.agent.rx = None;
    }

    // ------------------------------------------------------------ Controller

    fn fleet_secret_plain(&mut self) -> Option<String> {
        if !self.fleet.controller.secret_plain.is_empty() {
            return Some(self.fleet.controller.secret_plain.clone());
        }
        let blob = self.fleet.controller.cfg.secret_blob.as_deref()?;
        match crate::vinteo::credentials::unprotect(blob) {
            Ok(s) => {
                self.fleet.controller.secret_plain = s.clone();
                Some(s)
            }
            Err(e) => {
                self.fleet.controller.status = format!("секрет не расшифрован: {e}");
                None
            }
        }
    }

    pub(crate) fn fleet_controller_start(&mut self, ctx: &egui::Context) {
        self.fleet.controller.closing.retain(|h| !h.finished());
        if self.fleet.controller.handle.is_some() {
            return;
        }
        if !self.fleet.controller.closing.is_empty() {
            self.fleet.controller.status = "дождитесь остановки предыдущего сервера".into();
            return;
        }
        if self.fleet.controller.port_ok().is_err() {
            self.fleet.controller.status = self.fleet.controller.port_ok().unwrap_err();
            return;
        }
        let secret = match self.fleet_secret_plain() {
            Some(s) => s,
            None => {
                let s = fleet::auth::generate_secret();
                match crate::vinteo::credentials::protect(&s) {
                    Ok(blob) => {
                        self.fleet.controller.cfg.secret_blob = Some(blob);
                        self.fleet.controller.secret_plain = s.clone();
                        s
                    }
                    Err(e) => {
                        self.fleet.controller.status = format!("секрет не сохранён: {e}");
                        return;
                    }
                }
            }
        };
        self.fleet.cfg.controller = self.fleet.controller.cfg.clone();
        if let Err(e) = self.fleet.save() {
            self.fleet.controller.status = format!("настройки не сохранены: {e}");
            return;
        }
        let (tx, rx) = channel();
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        self.fleet.registry.clear();
        self.fleet.controller.results.clear();
        self.fleet.controller.selected.clear();
        self.fleet.controller.handle =
            Some(fleet::controller::start(self.fleet.controller.cfg.clone(), secret, tx, wake));
        self.fleet.controller.rx = Some(rx);
        self.fleet.controller.status = "запуск сервера…".into();
        jlog!("[FleetController] Оператор запустил сервер");
    }

    pub(crate) fn fleet_controller_stop(&mut self) {
        if let Some(h) = self.fleet.controller.handle.take() {
            h.stop();
            self.fleet.controller.closing.push(h);
        }
        self.fleet.controller.rx = None;
        self.fleet.registry.clear();
        self.fleet.controller.status = "остановка сервера…".into();
        jlog!("[FleetController] Оператор остановил сервер");
    }

    pub(crate) fn fleet_send(&mut self, agents: Vec<String>, command: FleetCommand) {
        if agents.is_empty() {
            self.fleet.controller.status = "не выбрано ни одного агента".into();
            return;
        }
        let Some(h) = &self.fleet.controller.handle else {
            self.fleet.controller.status = "сервер не запущен".into();
            return;
        };
        for id in &agents {
            self.fleet.controller.results.insert(id.clone(), "отправлено…".into());
        }
        match h.send_command(agents, command) {
            Ok(()) => {}
            Err(e) => self.fleet.controller.status = format!("команда не отправлена: {e}"),
        }
    }

    fn selected_ids(&self) -> Vec<String> {
        self.fleet
            .registry
            .agents()
            .iter()
            .filter(|a| self.fleet.controller.selected.contains(&a.agent_id))
            .map(|a| a.agent_id.clone())
            .collect()
    }

    fn online_ids(&self) -> Vec<String> {
        self.fleet
            .registry
            .agents()
            .iter()
            .filter(|a| a.state == AgentConnectionState::Online)
            .map(|a| a.agent_id.clone())
            .collect()
    }

    pub(crate) fn fleet_controller_panel(&mut self, ui: &mut egui::Ui) {
        ui_card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.label(RichText::new("Агенты показа").size(18.0).strong());
                ui.label(
                    RichText::new("Лабораторный режим первого этапа: только доверенная локальная сеть, диагностические команды. Передача презентаций ещё не реализована.")
                        .size(11.5)
                        .color(ui_muted()),
                );
                ui.add_space(8.0);

                // Сервер.
                ui_card().show(ui, |ui| {
                    ui.label(RichText::new("Управляющий сервер").strong().size(14.0));
                    ui.horizontal_wrapped(|ui| {
                        indicator(
                            ui,
                            if self.fleet.controller.handle.is_some() { GREEN } else { GRAY },
                            &format!("Состояние: {}", self.fleet.controller.status),
                        );
                        if !self.fleet.controller.address.is_empty() && self.fleet.controller.handle.is_some() {
                            ui.label(RichText::new(format!("· {}", self.fleet.controller.address)).size(12.0).color(ui_muted()));
                        }
                        ui.label(RichText::new(format!("· агентов онлайн: {}", self.fleet.registry.online_count())).size(12.0).color(ui_muted()));
                    });
                    let running = self.fleet.controller.handle.is_some();
                    ui.add_enabled_ui(!running, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Интерфейс:");
                            ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.cfg.listen).hint_text("все интерфейсы").desired_width(130.0));
                            ui.label("Порт:");
                            ui.add(egui::DragValue::new(&mut self.fleet.controller.cfg.port).range(1..=65535).speed(1));
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        if running {
                            if btn(ui, "Остановить сервер", RED).clicked() {
                                self.fleet_controller_stop();
                            }
                        } else if ui.add(cbutton("Запустить сервер", BLUE)).clicked() {
                            let ctx = ui.ctx().clone();
                            self.fleet_controller_start(&ctx);
                        }
                        if ui.add(cbutton("Сгенерировать секрет", GRAY)).on_hover_text("Новый случайный секрет; сохраняется через DPAPI").clicked() {
                            let s = fleet::auth::generate_secret();
                            match crate::vinteo::credentials::protect(&s) {
                                Ok(blob) => {
                                    self.fleet.controller.cfg.secret_blob = Some(blob);
                                    self.fleet.controller.secret_plain = s;
                                    self.fleet.controller.status = "секрет создан — передайте его оператору агента".into();
                                    let _ = self.fleet.save();
                                }
                                Err(e) => self.fleet.controller.status = format!("секрет не сохранён: {e}"),
                            }
                        }
                        if self.fleet.controller.cfg.secret_blob.is_some() && ui.add(cbutton("Показать секрет", GRAY)).clicked() {
                            if self.fleet_secret_plain().is_none() {
                                self.fleet.controller.secret_plain.clear();
                            }
                        }
                    });
                    if !self.fleet.controller.secret_plain.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Секрет для агентов:");
                            ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.secret_plain).desired_width(330.0).font(egui::TextStyle::Monospace));
                            if ui.add(cbutton("Скрыть", GRAY)).clicked() {
                                self.fleet.controller.secret_plain.clear();
                            }
                        });
                    }
                    ui.label(
                        RichText::new("Секрет не передаётся по сети: агент подтверждает его знание через challenge-response HMAC-SHA256.")
                            .size(11.0)
                            .color(ui_muted()),
                    );
                });

                ui.add_space(10.0);
                ui.label(RichText::new("Список агентов").strong().size(15.0));
                if self.fleet.registry.agents().is_empty() {
                    ui.label(RichText::new("Пока никто не подключался. Запустите сервер и настройте агент на планшете.").size(12.0).color(ui_muted()));
                }
                let mut action: Option<(Vec<String>, FleetCommand)> = None;
                let mut toggle: Option<(String, bool)> = None;
                let records: Vec<AgentRecord> = self.fleet.registry.agents().to_vec();
                for rec in records {
                    ui.add_space(4.0);
                    ui_card().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut sel = self.fleet.controller.selected.contains(&rec.agent_id);
                            if ui.checkbox(&mut sel, "").changed() {
                                toggle = Some((rec.agent_id.clone(), sel));
                            }
                            ui.label(RichText::new(if rec.name.is_empty() { "Без имени" } else { &rec.name }).strong());
                            indicator(ui, state_color(rec.state), rec.state.label());
                            ui.label(RichText::new(format!("· {} · Presentator {}", rec.address, if rec.app_version.is_empty() { "?" } else { &rec.app_version })).size(11.5).color(ui_muted()));
                            ui.label(RichText::new(format!("· ID {}", rec.short_id())).size(11.0).color(ui_muted()));
                        });
                        ui.horizontal_wrapped(|ui| {
                            if let Some(seen) = rec.last_seen {
                                ui.label(RichText::new(format!("активность {} с назад", seen.elapsed().as_secs())).size(11.0).color(ui_muted()));
                            }
                            if let Some(ms) = rec.ping_ms {
                                ui.label(RichText::new(format!("· ответ {ms} мс")).size(11.0).color(ui_muted()));
                            }
                            if let Some(hb) = rec.last_heartbeat {
                                ui.label(RichText::new(format!("· heartbeat {} с назад", hb.elapsed().as_secs())).size(11.0).color(ui_muted()));
                            }
                            ui.label(RichText::new(format!("· протокол {FLEET_PROTOCOL_VERSION}")).size(11.0).color(ui_muted()));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Возможности: PowerPoint {}, PDF {}, видео {}, картинки {}, удалённый показ {}",
                                    capability_label(rec.capabilities.powerpoint),
                                    yn(rec.capabilities.pdf),
                                    yn(rec.capabilities.video),
                                    yn(rec.capabilities.image),
                                    if rec.capabilities.remote_show { "да" } else { "нет (этап 1)" }
                                ))
                                .size(11.0)
                                .color(ui_muted()),
                            );
                        });
                        if !rec.last_error.is_empty() {
                            ui.label(RichText::new(format!("Ошибка: {}", rec.last_error)).size(11.5).color(RED));
                        }
                        let enabled = rec.state == AgentConnectionState::Online;
                        ui.horizontal_wrapped(|ui| {
                            let mut ping = ui.add_enabled(enabled, cbutton("Проверить", GREEN));
                            if !enabled {
                                ping = ping.on_disabled_hover_text("агент офлайн");
                            }
                            if ping.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::Ping));
                            }
                            let mut ident = ui.add_enabled(enabled, cbutton("Идентифицировать", BLUE));
                            if !enabled {
                                ident = ident.on_disabled_hover_text("агент офлайн");
                            }
                            if ident.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::Identify));
                            }
                            let mut status = ui.add_enabled(enabled, cbutton("Запросить состояние", GRAY));
                            if !enabled {
                                status = status.on_disabled_hover_text("агент офлайн");
                            }
                            if status.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::RequestStatus));
                            }
                        });
                        if let Some(res) = self.fleet.controller.results.get(&rec.agent_id) {
                            ui.label(RichText::new(format!("Результат: {res}")).size(11.5).color(ui_ink()));
                        }
                    });
                }
                if let Some((id, sel)) = toggle {
                    if sel {
                        self.fleet.controller.selected.insert(id);
                    } else {
                        self.fleet.controller.selected.remove(&id);
                    }
                }
                if let Some((ids, cmd)) = action {
                    self.fleet_send(ids, cmd);
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Проверить всех", GREEN).clicked() {
                        let ids = self.online_ids();
                        self.fleet_send(ids, FleetCommand::Ping);
                    }
                    let selected = self.selected_ids();
                    if ui.add_enabled(!selected.is_empty(), cbutton("Проверить выбранных", GREEN)).clicked() {
                        self.fleet_send(selected, FleetCommand::Ping);
                    }
                    let selected = self.selected_ids();
                    if ui.add_enabled(!selected.is_empty(), cbutton("Идентифицировать выбранных", BLUE)).clicked() {
                        self.fleet_send(selected, FleetCommand::Identify);
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Heartbeat {HEARTBEAT_SECS} с, потеря — 15 с, тайм-аут команды 6 с. Реестр хранится только в памяти."
                    ))
                    .size(11.0)
                    .color(ui_muted()),
                );
            });
        });
    }

    // ------------------------------------------------------------ Agent

    fn agent_secret(&mut self) -> Option<String> {
        if !self.fleet.agent.secret_plain.is_empty() {
            return Some(self.fleet.agent.secret_plain.clone());
        }
        let blob = self.fleet.agent.cfg.secret_blob.as_deref()?;
        match crate::vinteo::credentials::unprotect(blob) {
            Ok(s) => Some(s),
            Err(e) => {
                self.fleet.agent.status = format!("секрет не расшифрован: {e}");
                None
            }
        }
    }

    pub(crate) fn fleet_agent_start(&mut self, ctx: &egui::Context) {
        self.fleet.agent.closing.retain(|h| !h.finished());
        if self.fleet.agent.handle.is_some() {
            return;
        }
        if !self.fleet.agent.closing.is_empty() {
            self.fleet.agent.status = "дождитесь остановки предыдущего подключения".into();
            return;
        }
        if self.fleet.agent.cfg.server.trim().is_empty() {
            self.fleet.agent.status = "укажите адрес управляющего сервера".into();
            return;
        }
        if self.fleet.agent.cfg.port == 0 {
            self.fleet.agent.status = "некорректный порт".into();
            return;
        }
        let secret = match self.agent_secret() {
            Some(s) => s,
            None => {
                self.fleet.agent.status = "введите секрет подключения".into();
                return;
            }
        };
        if self.fleet.agent.cfg.name.trim().is_empty() {
            self.fleet.agent.cfg.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Агент".into());
        }
        // Секрет на диск — только DPAPI-blob; открытый текст стираем.
        if !self.fleet.agent.secret_plain.is_empty() {
            match crate::vinteo::credentials::protect(&self.fleet.agent.secret_plain) {
                Ok(blob) => self.fleet.agent.cfg.secret_blob = Some(blob),
                Err(e) => {
                    self.fleet.agent.status = format!("секрет не сохранён: {e}");
                    return;
                }
            }
        }
        let _ = self.fleet.save();
        self.fleet.agent.secret_plain.clear();
        let (tx, rx) = channel();
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        self.fleet.agent.handle = Some(fleet::agent::start(self.fleet.agent.cfg.clone(), secret, tx, wake));
        self.fleet.agent.rx = Some(rx);
        self.fleet.agent.state = AgentLinkState::Connecting;
        self.fleet.agent.note = "подключение…".into();
        self.fleet.agent.status.clear();
        self.fleet.agent.last_activity = Some(Instant::now());
        jlog!("[FleetAgent] Оператор запросил подключение");
    }

    pub(crate) fn fleet_agent_stop(&mut self) {
        if let Some(h) = self.fleet.agent.handle.take() {
            h.stop();
            self.fleet.agent.closing.push(h);
        }
        self.fleet.agent.rx = None;
        self.fleet.agent.state = AgentLinkState::Disconnected;
        self.fleet.agent.note = "отключено".into();
        self.fleet.agent.identify_until = None;
        jlog!("[FleetAgent] Оператор отключился");
    }

    pub(crate) fn fleet_agent_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Presentator Agent").size(20.0).strong());
            ui.label(RichText::new(format!("версия {}", env!("CARGO_PKG_VERSION"))).size(11.5).color(ui_muted()));
            ui.add_space(10.0);
            let connected = self.fleet.agent.state == AgentLinkState::Connected;
            ui_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    indicator(ui, agent_state_color(self.fleet.agent.state), &self.fleet.agent.state_label());
                    if let Some(seen) = self.fleet.agent.last_activity {
                        ui.label(RichText::new(format!("· активность {} с назад", seen.elapsed().as_secs())).size(11.5).color(ui_muted()));
                    }
                });
                if !self.fleet.agent.note.is_empty() {
                    ui.label(RichText::new(&self.fleet.agent.note).size(12.0).color(ui_muted()));
                }
                ui.add_space(6.0);
                ui.add_enabled_ui(self.fleet.agent.handle.is_none(), |ui| {
                    egui::Grid::new("agent_cfg").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Имя:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.name).desired_width(260.0));
                        ui.end_row();
                        ui.label("Сервер:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.server).hint_text("192.0.2.100").desired_width(260.0));
                        ui.end_row();
                        ui.label("Порт:");
                        ui.add(egui::DragValue::new(&mut self.fleet.agent.cfg.port).range(1..=65535));
                        ui.end_row();
                        ui.label("Секрет:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.secret_plain).password(true).desired_width(260.0));
                        ui.end_row();
                    });
                    ui.label(
                        RichText::new("Секрет хранится только в защищённом виде (DPAPI); на сервере он не передаётся открытым текстом.")
                            .size(11.0)
                            .color(ui_muted()),
                    );
                    ui.checkbox(&mut self.fleet.agent.cfg.auto_reconnect, "Автоматически восстанавливать соединение");
                });
                ui.horizontal(|ui| {
                    if self.fleet.agent.handle.is_some() {
                        if btn(ui, "Отключиться", RED).clicked() {
                            self.fleet_agent_stop();
                        }
                    } else if ui.add(cbutton("Подключиться", BLUE)).clicked() {
                        let ctx = ui.ctx().clone();
                        self.fleet_agent_start(&ctx);
                    }
                    if self.fleet.agent.handle.is_none() && btn(ui, "Сохранить настройки", GRAY).clicked() {
                        if !self.fleet.agent.secret_plain.is_empty() {
                            match crate::vinteo::credentials::protect(&self.fleet.agent.secret_plain) {
                                Ok(blob) => self.fleet.agent.cfg.secret_blob = Some(blob),
                                Err(e) => self.fleet.agent.status = format!("секрет не сохранён: {e}"),
                            }
                        }
                        let _ = self.fleet.save();
                        self.fleet.agent.status = "настройки сохранены".into();
                    }
                });
                let _ = connected;
                if !self.fleet.agent.status.is_empty() {
                    ui.label(RichText::new(&self.fleet.agent.status).size(12.0).color(ui_ink()));
                }
                ui.label(RichText::new(format!("AgentId: {}", self.fleet.agent.cfg.agent_id)).size(10.5).color(ui_muted()));
                ui.label(
                    RichText::new("Этап 1: только подключение и диагностика. Показ презентаций на агенте появится позже.")
                        .size(11.0)
                        .color(ui_muted()),
                );
            });

            if let Some(until) = self.fleet.agent.identify_until {
                ui.add_space(24.0);
                let left = until.saturating_duration_since(Instant::now());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(format!("Идентификация устройства: {}", self.fleet.agent.identify_name))
                            .size(30.0)
                            .strong()
                            .color(BLUE),
                    );
                    ui.label(RichText::new(format!("уведомление скроется через {} с", left.as_secs() + 1)).size(12.0).color(ui_muted()));
                });
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        });
    }
}

impl fleet::ControllerUi {
    fn port_ok(&self) -> Result<(), String> {
        if self.cfg.port == 0 {
            return Err("некорректный порт".into());
        }
        Ok(())
    }
}

impl fleet::AgentUi {
    fn state_label(&self) -> String {
        match self.state {
            AgentLinkState::Disconnected => "не подключено".into(),
            AgentLinkState::Connecting => "подключение…".into(),
            AgentLinkState::Connected => "подключено".into(),
            AgentLinkState::Error => "ошибка".into(),
            AgentLinkState::Incompatible => "несовместимая версия".into(),
        }
    }
}

fn state_color(state: AgentConnectionState) -> egui::Color32 {
    match state {
        AgentConnectionState::Online => GREEN,
        AgentConnectionState::Offline => GRAY,
        AgentConnectionState::Incompatible | AgentConnectionState::Error => RED,
    }
}

fn agent_state_color(state: AgentLinkState) -> egui::Color32 {
    match state {
        AgentLinkState::Connected => GREEN,
        AgentLinkState::Connecting | AgentLinkState::Disconnected => GRAY,
        AgentLinkState::Error | AgentLinkState::Incompatible => RED,
    }
}

fn yn(v: bool) -> &'static str {
    if v { "да" } else { "нет" }
}

fn capability_label(c: fleet::protocol::Capability) -> &'static str {
    match c {
        fleet::protocol::Capability::Detected => "найден",
        fleet::protocol::Capability::Unavailable => "нет",
        fleet::protocol::Capability::Unknown => "неизвестно",
    }
}

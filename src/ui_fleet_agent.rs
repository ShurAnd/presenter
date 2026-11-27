//! Компактное приложение Agent: отдельный лёгкий eframe::App без рендера PDF,
//! PowerPoint, видео, плеера и Vinteo. Использует только `fleet::FleetState`.

use super::*;
use fleet::protocol::HEARTBEAT_SECS;
use fleet::{AgentEvent, AgentLinkState, FleetState};

pub(crate) struct AgentApp {
    fleet: FleetState,
}

impl AgentApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        set_dark(false);
        theme::configure(&cc.egui_ctx);
        let path = fleet::config::settings_path();
        let mut cfg = fleet::config::load_from(&path);
        if cfg.ensure_agent_id() {
            let _ = fleet::config::save_to(&path, &cfg);
        }
        Self { fleet: FleetState::new(cfg, Some(path)) }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.fleet.agent.closing.retain(|h| !h.finished());
        if self.fleet.agent.handle.as_ref().is_some_and(|h| h.finished()) {
            self.fleet.agent.handle = None;
        }
        let mut n = 0;
        while n < 64 {
            let ev = self.fleet.agent.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            n += 1;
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

    fn secret(&mut self) -> Option<String> {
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

    fn connect(&mut self, ctx: &egui::Context) {
        self.fleet.agent.closing.retain(|h| !h.finished());
        if self.fleet.agent.handle.is_some() || !self.fleet.agent.closing.is_empty() {
            return;
        }
        if self.fleet.agent.cfg.server.trim().is_empty() {
            self.fleet.agent.status = "укажите адрес управляющего сервера".into();
            return;
        }
        let secret = match self.secret() {
            Some(s) => s,
            None => {
                self.fleet.agent.status = "введите секрет подключения".into();
                return;
            }
        };
        if self.fleet.agent.cfg.name.trim().is_empty() {
            self.fleet.agent.cfg.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Агент".into());
        }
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

    fn disconnect(&mut self) {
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
}

impl eframe::App for AgentApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Presentator Agent").size(20.0).strong());
            ui.label(RichText::new(format!("версия {}", env!("CARGO_PKG_VERSION"))).size(11.5).color(ui_muted()));
            ui.add_space(10.0);
            let color = match self.fleet.agent.state {
                AgentLinkState::Connected => GREEN,
                AgentLinkState::Error | AgentLinkState::Incompatible => RED,
                _ => GRAY,
            };
            let state_label = match self.fleet.agent.state {
                AgentLinkState::Disconnected => "не подключено",
                AgentLinkState::Connecting => "подключение…",
                AgentLinkState::Connected => "подключено",
                AgentLinkState::Error => "ошибка",
                AgentLinkState::Incompatible => "несовместимая версия",
            };
            ui_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    indicator(ui, color, state_label);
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
                        RichText::new("Секрет хранится только в защищённом виде (DPAPI); на сервере открытым текстом не передаётся.")
                            .size(11.0)
                            .color(ui_muted()),
                    );
                    ui.checkbox(&mut self.fleet.agent.cfg.auto_reconnect, "Автоматически восстанавливать соединение");
                });
                ui.horizontal(|ui| {
                    if self.fleet.agent.handle.is_some() {
                        if btn(ui, "Отключиться", RED).clicked() {
                            self.disconnect();
                        }
                    } else if ui.add(cbutton("Подключиться", BLUE)).clicked() {
                        let ctx = ui.ctx().clone();
                        self.connect(&ctx);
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
                if !self.fleet.agent.status.is_empty() {
                    ui.label(RichText::new(&self.fleet.agent.status).size(12.0).color(ui_ink()));
                }
                ui.label(RichText::new(format!("AgentId: {}", self.fleet.agent.cfg.agent_id)).size(10.5).color(ui_muted()));
                ui.label(RichText::new(format!("Heartbeat {HEARTBEAT_SECS} с; этап 1 — только подключение и диагностика.")).size(11.0).color(ui_muted()));
            });
            if let Some(until) = self.fleet.agent.identify_until {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(format!("Идентификация устройства: {}", self.fleet.agent.identify_name))
                            .size(30.0)
                            .strong()
                            .color(BLUE),
                    );
                    ui.label(RichText::new(format!("скроется через {} с", until.saturating_duration_since(Instant::now()).as_secs() + 1)).size(12.0).color(ui_muted()));
                });
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.disconnect();
        jlog!("Выход из Presentator Agent");
    }
}

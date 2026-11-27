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
        self.fleet.controller.lab.poll();
        self.fleet_lab_accept_spawned();
        self.fleet.controller.closing.retain(|h| !h.finished());
        self.fleet.agent.closing.retain(|h| !h.finished());
        if !self.fleet.controller.closing.is_empty() && self.fleet.controller.handle.is_none() {
            self.fleet.controller.status = "остановка сервера…".into();
        }
        if self.fleet.controller.closing.is_empty() && self.fleet.controller.status == "остановка сервера…" {
            self.fleet.controller.status = "сервер остановлен".into();
        }
        let mut n = 0;
        let mut spawn_after_events = 0usize;
        while n < 128 {
            let ev = self.fleet.controller.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            n += 1;
            match ev {
                FleetEvent::ServerStarted { address } => {
                    self.fleet.controller.status = "сервер работает".into();
                    self.fleet.controller.address = address;
                    if self.fleet.controller.lab_pending_spawn > 0 {
                        spawn_after_events = std::mem::take(&mut self.fleet.controller.lab_pending_spawn);
                    }
                }
                FleetEvent::ServerError { message } => {
                    self.fleet.controller.status = format!("ошибка: {message}");
                    self.fleet.registry.mark_all_offline("сервер недоступен");
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::ServerStopped => {
                    self.fleet.controller.status = "сервер остановлен".into();
                    self.fleet.registry.mark_all_offline("сервер остановлен");
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::AgentUpsert(rec) => self.fleet.registry.upsert(rec),
                FleetEvent::AgentActivity { agent_id, session_id, heartbeat } => {
                    self.fleet.registry.apply_activity(&agent_id, session_id, heartbeat);
                }
                FleetEvent::AgentOffline { agent_id, session_id, error } => {
                    self.fleet.registry.offline(&agent_id, session_id, &error);
                    jlog!("[FleetController] REGISTRY_OFFLINE id={agent_id} session={session_id} reason={error}");
                }
                FleetEvent::AgentRejected { agent_id, name, address, reason, incompatible } => {
                    // Отказ второго подключения не меняет данные активной сессии
                    // и виден отдельно — в журнале и списке последних отказов.
                    self.fleet.registry.note_rejection(&agent_id, &name, &address, &reason, incompatible);
                    jlog!("[FleetController] Отклонено подключение {agent_id}: {reason}");
                }
                FleetEvent::CommandResult { command_id, agent_id, session_id, command, outcome, message, rtt_ms } => {
                    let text = if message.is_empty() {
                        format!("{}: {}", command.label(), outcome.label())
                    } else {
                        format!("{}: {} — {message}", command.label(), outcome.label())
                    };
                    // Результат прежней сессии не должен менять текущий статус,
                    // время активности и отображаемый результат новой команды.
                    let current = self.fleet.registry.get(&agent_id).map(|a| a.session_id);
                    let valid = session_id == 0 || current == Some(session_id);
                    if valid {
                        self.fleet.controller.results.insert(agent_id.clone(), text.clone());
                        if self.fleet.controller.results.len() > fleet::registry::MAX_KNOWN_AGENTS {
                            let known: std::collections::HashSet<String> =
                                self.fleet.registry.agents().iter().map(|a| a.agent_id.clone()).collect();
                            self.fleet.controller.results.retain(|id, _| known.contains(id));
                        }
                    }
                    self.fleet.registry.apply_result(&agent_id, session_id, command_id, &text, outcome, rtt_ms);
                }
            }
        }
        if spawn_after_events > 0 {
            self.fleet_lab_spawn(spawn_after_events);
        }
        // Авторитетная сверка: даже если ограниченная очередь событий потеряла
        // промежуточное событие, итоговый статус устройства берётся из снимка.
        let snap = self
            .fleet
            .controller
            .handle
            .as_ref()
            .map(|h| (h.snapshot(), h.finished()));
        if let Some((snap, finished)) = snap {
            self.fleet.registry.reconcile(snap.agents.into_values().collect());
            self.fleet.controller.results = snap.results;
            if snap.running {
                if self.fleet.controller.status != "сервер работает" {
                    jlog!("[FleetController] Состояние сервера восстановлено из снимка");
                }
                self.fleet.controller.status = "сервер работает".into();
                self.fleet.controller.address = snap.address;
            } else if !snap.server_error.is_empty() {
                self.fleet.controller.status = format!("ошибка: {}", snap.server_error);
            }
            if finished {
                self.fleet.controller.handle = None;
                self.fleet.controller.rx = None;
                if snap.server_error.is_empty() {
                    self.fleet.controller.status = "сервер остановлен".into();
                }
            }
        }
        if self.fleet.controller.handle.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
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
                AgentEvent::HeartbeatAck => {
                    // Подтверждение от сервера — доказательство, что удалённая
                    // сторона жива (в отличие от нашей отправки heartbeat).
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::Activity => {
                    self.fleet.agent.last_activity = Some(Instant::now());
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
        // Состояние Agent восстанавливается из снимка, даже если событие
        // потерялось в ограниченной очереди.
        if let Some((s, finished)) = self.fleet.agent.handle.as_ref().map(|h| (h.snapshot(), h.finished())) {
            self.fleet.agent.state = s.state;
            self.fleet.agent.note = s.note;
            self.fleet.agent.last_activity = s.last_activity;
            if let Some((name, until)) = s.identify {
                if until > Instant::now() {
                    self.fleet.agent.identify_name = name;
                    self.fleet.agent.identify_until = Some(until);
                }
            }
            if finished {
                self.fleet.agent.handle = None;
                self.fleet.agent.rx = None;
            }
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
        // Лабораторный профиль всегда слушает loopback, даже если в файле
        // осталось пустое значение от ранней сборки. Обычный Controller не
        // затрагивается.
        if profile::is_lab() && self.mode == fleet::AppMode::Controller {
            self.fleet.controller.cfg.listen = "127.0.0.1".into();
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
        if let Err(e) = self.fleet.save_section(fleet::config::FleetSection::Controller) {
            self.fleet.controller.status = format!("настройки не сохранены: {e}");
            return;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(fleet::controller::EVENT_QUEUE);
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

    // ------------------------------------------------------------ локальный стенд

    /// Адрес, по которому дочерние агенты реально достанут этот Controller.
    /// Для прослушивания всех интерфейсов используется loopback.
    fn fleet_lab_endpoint(&self) -> Result<(String, u16), String> {
        if self.fleet.controller.handle.is_none() {
            return Err("сначала запустите управляющий сервер".into());
        }
        if self.fleet.controller.address.is_empty() {
            return Err("сервер ещё не сообщил адрес прослушивания".into());
        }
        let address = self.fleet.controller.address.as_str();
        let (host, port) = if let Some(rest) = address.strip_prefix('[') {
            let (h, p) = rest.split_once("]:").ok_or_else(|| "некорректный адрес сервера".to_string())?;
            (h.trim_matches(['[', ']']).to_string(), p.parse::<u16>().map_err(|_| "некорректный порт".to_string())?)
        } else {
            let (h, p) = address.rsplit_once(':').ok_or_else(|| "некорректный адрес сервера".to_string())?;
            (h.to_string(), p.parse::<u16>().map_err(|_| "некорректный порт".to_string())?)
        };
        let host = match host.as_str() {
            "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
            other => other.to_string(),
        };
        // Убеждаемся, что локальный агент действительно сможет подключиться.
        use std::net::ToSocketAddrs;
        let target = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| format!("не удалось разобрать {host}:{port}: {e}"))?
            .next()
            .ok_or_else(|| format!("адрес {host}:{port} не разрешился"))?;
        std::net::TcpStream::connect_timeout(&target, std::time::Duration::from_millis(700))
            .map_err(|e| format!("Controller недоступен по {host}:{port}: {e}"))?;
        Ok((host, port))
    }

    pub(crate) fn fleet_lab_spawn(&mut self, count: usize) -> usize {
        self.fleet_lab_start((1..=count.min(10)).collect())
    }

    pub(crate) fn fleet_lab_add(&mut self) {
        if self.fleet.controller.lab_spawn_rx.is_some() {
            self.fleet.controller.status = "подготовка агентов уже идёт".into();
            return;
        }
        self.fleet.controller.lab.poll();
        let busy: Vec<String> = self
            .fleet
            .controller
            .lab
            .agents()
            .iter()
            .filter(|a| a.running())
            .map(|a| a.profile.clone())
            .chain(self.fleet.controller.lab_spawn_pending.iter().cloned())
            .collect();
        let index = (1..=10)
            .find(|i| !busy.contains(&crate::profile::lab_agent_profile_name(crate::profile::name(), *i)));
        match index {
            Some(i) => {
                self.fleet_lab_start(vec![i]);
            }
            None => self.fleet.controller.lab.last_error = "достигнут предел: 10 локальных агентов".into(),
        }
    }

    /// Подготовка профилей, DPAPI и запуск процессов — в фоновом потоке.
    /// GUI только отмечает pending-профили и принимает готовые процессы.
    fn fleet_lab_start(&mut self, indices: Vec<usize>) -> usize {
        self.fleet.controller.lab.poll();
        if self.fleet.controller.lab_spawn_rx.is_some() {
            self.fleet.controller.status = "подготовка агентов уже идёт".into();
            return 0;
        }
        let (server, port) = match self.fleet_lab_endpoint() {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.lab.last_error = e.clone();
                self.fleet.controller.status = e;
                return 0;
            }
        };
        let secret = match self.fleet_secret_plain() {
            Some(s) => s,
            None => {
                self.fleet.controller.lab.last_error = "секрет Controller недоступен".into();
                return 0;
            }
        };
        let mut requests = Vec::new();
        let mut running: std::collections::HashSet<String> = self
            .fleet
            .controller
            .lab
            .agents()
            .iter()
            .filter(|a| a.running())
            .map(|a| a.profile.clone())
            .collect();
        running.extend(self.fleet.controller.lab_spawn_pending.iter().cloned());
        for index in indices {
            let profile_name = crate::profile::lab_agent_profile_name(crate::profile::name(), index);
            if running.contains(&profile_name) {
                continue;
            }
            requests.push(fleet::lab::SpawnRequest {
                index,
                controller_profile: crate::profile::name().map(str::to_string),
                server: server.clone(),
                port,
                secret: secret.clone(),
                lab_disconnect_after: crate::profile::cli().lab_disconnect_after,
            });
        }
        if requests.is_empty() {
            self.fleet.controller.status = "нет свободных тестовых профилей".into();
            return 0;
        }
        for req in &requests {
            let profile_name = crate::profile::lab_agent_profile_name(crate::profile::name(), req.index);
            self.fleet.controller.lab_spawn_pending.insert(profile_name);
        }
        let cancel = self.fleet.controller.lab_spawn_cancel.clone();
        cancel.store(false, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let results = fleet::lab::spawn_many(requests, running, &cancel);
            let _ = tx.send(results);
        });
        let started = self.fleet.controller.lab_spawn_pending.len();
        self.fleet.controller.lab_spawn_rx = Some(rx);
        self.fleet.controller.lab.last_error.clear();
        self.fleet.controller.lab_count = self.fleet.controller.lab_count.max(started.min(10));
        self.fleet.controller.status = format!("подготовка тестовых агентов: {started}…");
        jlog!("[FleetLab] Фоновая подготовка {started} тестовых агентов");
        started
    }

    fn fleet_lab_accept_spawned(&mut self) {
        let results = self.fleet.controller.lab_spawn_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        let Some(results) = results else { return };
        self.fleet.controller.lab_spawn_rx = None;
        let closing_all = self.fleet.controller.lab_spawn_cancel.load(std::sync::atomic::Ordering::SeqCst);
        let mut adopted = 0;
        for result in results {
            self.fleet.controller.lab_spawn_pending.remove(&result.profile);
            match result.result {
                Ok(spawned) => {
                    let pid = spawned.pid;
                    let profile_name = spawned.prepared.profile.clone();
                    let name = spawned.prepared.name.clone();
                    self.fleet.controller.lab.adopt(spawned);
                    adopted += 1;
                    if closing_all {
                        self.fleet.controller.lab.close_pid(pid);
                    }
                    jlog!("[FleetLab] Стенд: запущен {name} ({profile_name})");
                }
                Err(e) => {
                    self.fleet.controller.lab.last_error = format!("агент {:02}: {e}", result.index);
                    jlog!("[FleetLab] Ошибка запуска: {e}");
                }
            }
        }
        self.fleet.controller.lab.poll();
        if !self.fleet.controller.lab.last_error.is_empty() {
            self.fleet.controller.status = format!("тестовый агент не запущен: {}", self.fleet.controller.lab.last_error);
        } else {
            self.fleet.controller.status = format!(
                "локальных агентов: {} (запущено сейчас: {adopted})",
                self.fleet.controller.lab.running_count()
            );
        }
    }

    pub(crate) fn fleet_lab_close_all(&mut self) {
        self.fleet.controller.lab_spawn_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.fleet.controller.lab.close_all();
        self.fleet.controller.status = "закрытие локальных тестовых агентов…".into();
        jlog!("[FleetLab] Все локальные тестовые агенты закрываются");
        jlog!("[FleetLab] FLEET_LAB_CLOSE_ALL");
    }

    fn fleet_lab_panel(&mut self, ui: &mut egui::Ui) {
        self.fleet.controller.lab.poll();
        egui::CollapsingHeader::new("Локальное тестирование")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Настоящие процессы Presentator Agent со своими профилями, AgentId, журналами и обычной HMAC-авторизацией. Секрет передаётся только через DPAPI-профиль.")
                        .size(11.0)
                        .color(ui_muted()),
                );
                let can_spawn = self.fleet.controller.handle.is_some() && self.fleet.controller.lab_spawn_rx.is_none();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Тестовых агентов:");
                    ui.add(egui::DragValue::new(&mut self.fleet.controller.lab_count).range(1..=10).speed(1));
                    let start = ui.add_enabled(can_spawn, cbutton("Запустить тестовых агентов", BLUE));
                    let start = if can_spawn { start } else { start.on_disabled_hover_text("сначала запустите сервер") };
                    let do_start = start.clicked();
                    let mut do_add = false;
                    let mut do_close = false;
                    if ui.add_enabled(can_spawn, cbutton("Добавить агента", GREEN)).clicked() {
                        do_add = true;
                    }
                    if ui.add_enabled(
                        !self.fleet.controller.lab.agents().is_empty() || !self.fleet.controller.lab_spawn_pending.is_empty(),
                        cbutton("Закрыть всех тестовых агентов", RED),
                    ).clicked() {
                        do_close = true;
                    }
                    if do_start {
                        let n = self.fleet.controller.lab_count;
                        self.fleet_lab_spawn(n);
                    }
                    if do_add {
                        self.fleet_lab_add();
                    }
                    if do_close {
                        self.fleet_lab_close_all();
                    }
                });
                if !self.fleet.controller.lab.last_error.is_empty() {
                    ui.label(RichText::new(&self.fleet.controller.lab.last_error).size(11.5).color(RED));
                }
                if !self.fleet.controller.lab_spawn_pending.is_empty() {
                    let names: Vec<String> = self.fleet.controller.lab_spawn_pending.iter().cloned().collect();
                    ui.label(
                        RichText::new(format!("Подготовка профилей: {}", names.join(", ")))
                            .size(11.0)
                            .color(ui_muted()),
                    );
                }
                type LabRow = (String, String, u32, String, String, bool, String, u64);
                let rows: Vec<LabRow> = self
                    .fleet
                    .controller
                    .lab
                    .agents()
                    .iter()
                    .map(|a| {
                        let link = self
                            .fleet
                            .registry
                            .get(&a.agent_id)
                            .map(|r| r.state.label().to_string())
                            .unwrap_or_else(|| "нет в реестре".into());
                        (
                            a.name.clone(),
                            a.profile.clone(),
                            a.pid,
                            a.agent_id.clone(),
                            link,
                            a.running(),
                            a.state_label(),
                            a.started_at.elapsed().as_secs(),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    ui.label(RichText::new("Локальные агенты не запущены.").size(11.5).color(ui_muted()));
                }
                let mut close_pid: Option<u32> = None;
                let mut open_dir: Option<PathBuf> = None;
                for (name, profile, pid, agent_id, link, running, state, uptime) in rows {
                    ui.horizontal_wrapped(|ui| {
                        indicator(ui, if running { GREEN } else { GRAY }, &state);
                        ui.label(RichText::new(&name).strong().size(12.5));
                        ui.label(RichText::new(format!("· {profile} · PID {pid} · {uptime} с")).size(11.0).color(ui_muted()));
                        let short_id: String = agent_id.chars().take(8).collect();
                        ui.label(RichText::new(format!("· AgentId {short_id}")).size(11.0).color(ui_muted()));
                        ui.label(RichText::new(format!("· сеть: {link}")).size(11.0).color(ui_muted()));
                        if running && state == "работает" && ui.add(cbutton("Закрыть агента", RED)).clicked() {
                            close_pid = Some(pid);
                        }
                        if ui.add(cbutton("Журнал", GRAY)).clicked() {
                            if let Ok(paths) = crate::profile::paths_for(&crate::profile::base_root(), &profile) {
                                open_dir = Some(paths.dir);
                            }
                        }
                    });
                }
                if let Some(pid) = close_pid {
                    self.fleet.controller.lab.close_pid(pid);
                }
                if let Some(dir) = open_dir {
                    fleet::lab::open_profile_folder(&dir);
                }
                ui.label(
                    RichText::new("Закрытие стенда не трогает Classic, Controller и чужие экземпляры. При остановке только сервера агенты остаются и переподключаются.")
                        .size(10.5)
                        .color(ui_muted()),
                );
            });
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
                        let gen = ui.add_enabled(
                            !running,
                            cbutton("Сгенерировать секрет", GRAY),
                        );
                        let gen = if running {
                            gen.on_disabled_hover_text("остановите сервер: работающий Controller использует прежний секрет")
                        } else {
                            gen.on_hover_text("Новый случайный секрет; сохраняется через DPAPI")
                        };
                        if gen.clicked() {
                            let s = fleet::auth::generate_secret();
                            match crate::vinteo::credentials::protect(&s) {
                                Ok(blob) => {
                                    self.fleet.controller.cfg.secret_blob = Some(blob);
                                    self.fleet.controller.secret_plain = s;
                                    self.fleet.controller.status = "секрет создан — передайте его оператору агента".into();
                                    let _ = self.fleet.save_section(fleet::config::FleetSection::Controller);
                                }
                                Err(e) => self.fleet.controller.status = format!("секрет не сохранён: {e}"),
                            }
                        }
                        if self.fleet.controller.cfg.secret_blob.is_some()
                            && ui.add(cbutton("Показать секрет", GRAY)).clicked()
                            && self.fleet_secret_plain().is_none()
                        {
                            self.fleet.controller.secret_plain.clear();
                        }
                    });
                    if !self.fleet.controller.secret_plain.is_empty() {
                        // Поле только для чтения: секрет нельзя случайно изменить
                        // в работающем Controller. Копирование — явное действие.
                        let mut shown = self.fleet.controller.secret_plain.clone();
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Секрет для агентов:");
                            ui.add(
                                egui::TextEdit::singleline(&mut shown)
                                    .desired_width(330.0)
                                    .font(egui::TextStyle::Monospace)
                                    .interactive(false),
                            );
                            if ui.add(cbutton("Копировать", GRAY)).clicked() {
                                ui.ctx().copy_text(self.fleet.controller.secret_plain.clone());
                                self.fleet.controller.status = "секрет скопирован в буфер обмена".into();
                            }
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

                ui.add_space(8.0);
                self.fleet_lab_panel(ui);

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
                            let unknown = |s: &str| if s.trim().is_empty() { "неизвестно".to_string() } else { s.to_string() };
                            ui.label(
                                RichText::new(format!(
                                    "Компьютер: {} · ОС: {} · {} · экран: {}",
                                    unknown(&rec.computer),
                                    unknown(&rec.os_version),
                                    unknown(&rec.arch),
                                    unknown(&rec.primary_screen)
                                ))
                                .size(11.0)
                                .color(ui_muted()),
                            );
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
                let recent: Vec<fleet::registry::Rejection> =
                    self.fleet.registry.rejections().iter().rev().take(5).cloned().collect();
                if !recent.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Последние отказы подключения").strong().size(12.5));
                    for r in recent {
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {} — {} с назад",
                                if r.name.is_empty() { &r.agent_id } else { &r.name },
                                r.address,
                                r.reason,
                                r.at.elapsed().as_secs()
                            ))
                            .size(11.0)
                            .color(RED),
                        );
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
        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
        self.fleet.agent.secret_plain.clear();
        let (tx, rx) = std::sync::mpsc::sync_channel(fleet::agent::AGENT_EVENT_QUEUE);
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
        jlog!("[FleetAgent] AGENT_MANUAL_DISCONNECT requested");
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
                        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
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

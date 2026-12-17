//! Сервер, клиент, независимое горячее резервирование и состояние серверов.

use super::*;

impl ReservePhase {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Disabled => "отключён",
            Self::Connecting => "подключение",
            Self::Syncing => "синхронизация файлов",
            Self::Ready => "готов",
            Self::Desync => "рассинхронизация",
            Self::Offline => "нет соединения",
            Self::Error => "ошибка",
        }
    }
}

impl App {
    pub(crate) fn port(&mut self) -> Option<u16> {
        match self.cfg.port.trim().parse::<u16>() {
            Ok(p) if p > 0 => Some(p),
            _ => {
                self.ui.net_status = "Неверный порт".into();
                None
            }
        }
    }

    pub(crate) fn toggle_server(&mut self, ctx: &egui::Context) {
        if self.net.server.take().is_some() {
            self.net.collector = None;
            self.net.local_health = None;
            self.net.server_online = false;
            self.net.clients = 0;
            self.ui.net_status = "Сервер остановлен".into();
            return;
        }
        let Some(port) = self.port() else { return };
        self.disconnect();
        self.save_cfg();
        self.ui.net_status = "Запуск сервера…".into();
        let ctx = ctx.clone();
        self.net.server = Some(net::start_server(
            port,
            self.cfg.password.clone(),
            self.work_dir.clone(),
            self.net.srv_tx.clone(),
            move || ctx.request_repaint(),
        ));
    }

    pub(crate) fn disconnect(&mut self) {
        self.net.lost = None;
        self.net.reconnect = None;
        self.net.switching = None;
        self.net.resume = None;
        self.stop_reserve();
        if self.net.client.take().is_some() {
            self.net.connected = false;
            self.net.remote = StateMsg::default();
            self.render.previews.clear();
        }
        // Сеанс оператора закончился: «Показать курсор» включалось на том сервере
        // и не должно остаться на этом окне, когда оно само станет сервером.
        self.reset_show_cursor();
    }

    /// Запустить сборщик показателей этого компьютера (на сервере).
    pub(crate) fn start_collector(&mut self) {
        let Some(server) = &self.net.server else { return };
        let publish = server.health_publisher();
        let (tx, ctx) = (self.bus.tx.clone(), self.ctx.clone());
        self.net.collector = Some(health::start(
            self.work_dir.clone(),
            self.net.ui_frames.clone(),
            self.ppt.host.lag_probe(),
            move |h| {
                publish(&h);
                let _ = tx.send(Out::Health(h));
            },
            move || ctx.request_repaint(),
        ));
    }

    /// Оценка состояния сервера: у клиента — показатели сервера и связь, на сервере — свои.
    pub(crate) fn health_rows(&self) -> (health::Level, Vec<health::Row>) {
        let rows = if self.net.connected {
            let silent = self.net.last_seen.filter(|_| self.net.remote_live).map(|t| t.elapsed());
            let mut h = self.net.remote_health.clone();
            if let (Some(h), Some(at)) = (h.as_mut(), self.net.health_at) {
                if at.elapsed() > Duration::from_secs(7) {
                    h.ui_ok = false;
                }
            }
            if self.net.remote_live { health::assess(h.as_ref(), self.net.rtt, silent) } else { Vec::new() }
        } else {
            health::assess(self.net.local_health.as_ref(), None, None)
        };
        (health::overall(&rows), rows)
    }

    /// Резервный сервер из списка, если он выбран и это не текущий основной.
    pub(crate) fn reserve_server(&self) -> Option<SavedServer> {
        let current = format!("{}:{}", self.cfg.ip.trim(), self.cfg.port.trim());
        self.cfg.servers.iter().find(|s| s.key() == self.cfg.reserve && s.key() != current).cloned()
    }

    fn set_reserve_status(&mut self, phase: ReservePhase, detail: impl Into<String>) {
        let detail = detail.into();
        if self.net.reserve.phase != phase || self.net.reserve.detail != detail {
            jlog!("Резерв: {}{}", phase.label(), if detail.is_empty() { String::new() } else { format!(" — {detail}") });
        }
        self.net.reserve.phase = phase;
        self.net.reserve.detail = detail;
    }

    fn stop_mirror(&mut self) {
        self.net.reserve.mirror = None;
        self.net.reserve.mirror_events = None;
        self.net.reserve.active_transfer = None;
    }

    pub(crate) fn stop_reserve(&mut self) {
        self.stop_mirror();
        self.net.reserve = ReserveNet::default();
    }

    fn start_reserve(&mut self, srv: SavedServer, ctx: &egui::Context) {
        let Some(port) = srv.port.trim().parse::<u16>().ok().filter(|p| *p > 0) else {
            self.set_reserve_status(ReservePhase::Error, "неверный порт резервного сервера");
            return;
        };
        let attempts = self.net.reserve.attempts.saturating_add(1);
        self.stop_reserve();
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let client = net::start_client_with_options(
            srv.ip.trim().to_string(),
            port,
            srv.password.clone(),
            tx,
            move || wake.request_repaint(),
            net::ClientOptions { decode_thumbnails: false, queue_capacity: Some(128) },
        );
        self.net.reserve.endpoint = Some(srv.clone());
        self.net.reserve.client = Some(client);
        self.net.reserve.events = Some(rx);
        self.net.reserve.attempts = attempts;
        self.set_reserve_status(ReservePhase::Connecting, format!("{} (попытка {attempts})", srv.label()));
    }

    /// Подключение и переподключение резерва не зависят от попыток основного клиента.
    pub(crate) fn ensure_reserve(&mut self, ctx: &egui::Context) {
        if self.net.switching.is_some() {
            return;
        }
        let wanted = if self.cfg.mirror && (self.net.connected || self.net.lost.is_some()) {
            self.reserve_server()
        } else {
            None
        };
        let Some(srv) = wanted else {
            if self.net.reserve.endpoint.is_some() || self.net.reserve.client.is_some() {
                self.stop_reserve();
            } else {
                self.net.reserve.phase = ReservePhase::Disabled;
                self.net.reserve.detail.clear();
            }
            return;
        };
        let changed = self.net.reserve.endpoint.as_ref().is_none_or(|old| {
            old.key() != srv.key() || old.password != srv.password
        });
        if changed {
            self.start_reserve(srv, ctx);
            return;
        }
        if self.net.reserve.client.is_some() || self.net.reserve.phase == ReservePhase::Error {
            return;
        }
        let now = Instant::now();
        if self.net.reserve.retry_at.is_some_and(|at| at > now) {
            ctx.request_repaint_after(self.net.reserve.retry_at.unwrap().saturating_duration_since(now));
            return;
        }
        self.start_reserve(srv, ctx);
    }

    pub(crate) fn poll_reserve(&mut self, ctx: &egui::Context) {
        loop {
            let event = self.net.reserve.events.as_ref().and_then(|rx| rx.try_recv().ok());
            let Some(event) = event else { break };
            match event {
                CliEvent::Connected => {
                    self.net.reserve.connected = true;
                    self.net.reserve.got_state = false;
                    self.net.reserve.remote = StateMsg::default();
                    self.net.reserve.retry_at = None;
                    self.net.reserve.accept_commands = false;
                    self.net.reserve.recovery_done = false;
                    self.net.reserve.recovery_open = None;
                    self.net.reserve.recovery_note.clear();
                    self.net.reserve.completed.clear();
                    self.net.reserve.failures.clear();
                    self.net.reserve.route_error = None;
                    self.net.reserve.mismatch_since = None;
                    self.set_reserve_status(ReservePhase::Syncing, "соединено, получение состояния");
                }
                CliEvent::Closed(reason) => {
                    self.net.reserve.client = None;
                    self.net.reserve.connected = false;
                    self.net.reserve.got_state = false;
                    self.net.reserve.remote = StateMsg::default();
                    self.net.reserve.accept_commands = false;
                    self.net.reserve.recovery_open = None;
                    self.net.reserve.completed.clear();
                    self.net.reserve.failures.clear();
                    self.stop_mirror();
                    if reason == "Неверный пароль" {
                        self.net.reserve.retry_at = None;
                        self.set_reserve_status(ReservePhase::Error, reason);
                    } else {
                        let attempt = self.net.reserve.attempts.max(1);
                        let delay = Duration::from_secs((1u64 << attempt.min(5)).clamp(2, 30));
                        self.net.reserve.retry_at = Some(Instant::now() + delay);
                        self.set_reserve_status(ReservePhase::Offline, format!("{reason}; повтор через {} с", delay.as_secs()));
                    }
                }
                CliEvent::State(state) => {
                    self.net.reserve.remote = state;
                    self.net.reserve.got_state = true;
                    self.net.reserve.sync_wait = None;
                    if self.net.reserve.phase != ReservePhase::Ready {
                        self.net.reserve.phase = ReservePhase::Syncing;
                    }
                }
                CliEvent::UploadErr { name, msg } => {
                    self.set_reserve_status(ReservePhase::Error, format!("передача «{name}»: {msg}"));
                }
                _ => {}
            }
        }
        self.poll_mirror(ctx);
    }

    fn poll_mirror(&mut self, _ctx: &egui::Context) {
        loop {
            let event = self.net.reserve.mirror_events.as_ref().and_then(|rx| rx.try_recv().ok());
            let Some(event) = event else { break };
            let id = match &event {
                net::MirrorEvent::Started { id }
                | net::MirrorEvent::Progress { id, .. }
                | net::MirrorEvent::Detail { id, .. }
                | net::MirrorEvent::Done { id }
                | net::MirrorEvent::Retry { id, .. }
                | net::MirrorEvent::Failed { id, .. } => *id,
            };
            let active = self.net.reserve.active_transfer.as_ref().filter(|r| r.id == id).cloned();
            let Some(request) = active else { continue };
            match event {
                net::MirrorEvent::Started { .. } => {
                    self.net.reserve.detail = format!("передача «{}»", request.name);
                }
                net::MirrorEvent::Progress { sent, total, .. } => {
                    let pct = sent.saturating_mul(100).checked_div(total).unwrap_or(100);
                    self.net.reserve.detail = format!("«{}»: {pct}%", request.name);
                }
                net::MirrorEvent::Detail { message, .. } => jlog!("Синхронизация резерва: {message}"),
                net::MirrorEvent::Retry { attempt, message, .. } => {
                    let text = format!("«{}»: {message}; повтор {} из 3", request.name, attempt + 1);
                    jlog!("Синхронизация резерва: {text}");
                    self.net.reserve.detail = text;
                }
                net::MirrorEvent::Done { .. } => {
                    let key = request.target.key();
                    self.net.reserve.completed.insert(key.clone());
                    self.net.reserve.failures.remove(&key);
                    self.net.reserve.active_transfer = None;
                    self.set_reserve_status(ReservePhase::Syncing, format!("«{}» передан, ожидание состояния", request.name));
                }
                net::MirrorEvent::Failed { message, .. } => {
                    let key = request.target.key();
                    let count = self.net.reserve.failures.get(&key).map_or(1, |(n, _)| n + 1);
                    self.net.reserve.failures.insert(key, (count, Instant::now() + Duration::from_secs(5 * count as u64)));
                    self.net.reserve.active_transfer = None;
                    self.net.reserve.accept_commands = false;
                    self.net.reserve.recovery_done = false;
                    self.net.reserve.route_error = Some(message.clone());
                    let text = format!("«{}»: {message}; цикл {count} из 3", request.name);
                    jlog!("Синхронизация резерва: {text}");
                    self.set_reserve_status(if count >= 3 { ReservePhase::Error } else { ReservePhase::Syncing }, text);
                }
            }
        }
    }

    /// Дублирование после отправки основному. Ответа резерва здесь не ждём.
    pub(crate) fn mirror_command(&mut self, cmd: &Cmd) {
        if !self.cfg.mirror || !self.net.connected || self.net.switching.is_some() {
            return;
        }
        if !self.net.reserve.connected || !self.net.reserve.got_state {
            return;
        }
        if standby::needs_aligned_state(cmd) && !self.net.reserve.accept_commands {
            self.net.reserve.route_error = Some(format!("команда {cmd:?} пропущена на резерве до восстановления соответствия показа"));
            self.net.reserve.recovery_done = false;
            self.set_reserve_status(ReservePhase::Desync, "показ ещё не синхронизирован; относительная команда не отправлялась");
            return;
        }
        match standby::route_command(cmd, &self.net.remote, &self.net.reserve.remote) {
            Ok(mirrored) => {
                let sent = self.net.reserve.client.as_ref().is_some_and(|c| c.send(CliReq::Cmd(mirrored)));
                if sent {
                    self.net.reserve.last_command = Some(Instant::now());
                } else {
                    self.net.reserve.accept_commands = false;
                    self.net.reserve.recovery_done = false;
                    self.net.reserve.route_error = Some("ограниченная очередь резерва переполнена или соединение закрыто".into());
                    self.set_reserve_status(ReservePhase::Desync, "очередь резерва переполнена; новые относительные команды приостановлены");
                }
            }
            Err(message) => {
                self.net.reserve.accept_commands = false;
                self.net.reserve.recovery_done = false;
                self.net.reserve.route_error = Some(message.clone());
                self.set_reserve_status(ReservePhase::Desync, message);
            }
        }
    }

    fn ensure_mirror(&mut self, ctx: &egui::Context) {
        if self.net.reserve.mirror.is_some() || self.net.switching.is_some() {
            return;
        }
        let (Some(port), Some(srv)) = (self.cfg.port.trim().parse::<u16>().ok(), self.net.reserve.endpoint.clone()) else { return };
        let Some(reserve_port) = srv.port.trim().parse::<u16>().ok() else { return };
        let primary = net::MirrorEndpoint { host: self.cfg.ip.trim().to_string(), port, password: self.cfg.password.clone() };
        let reserve = net::MirrorEndpoint { host: srv.ip.trim().to_string(), port: reserve_port, password: srv.password };
        let (tx, rx) = channel();
        let wake = ctx.clone();
        self.net.reserve.mirror = Some(net::start_mirror(primary, reserve, tx, move || wake.request_repaint()));
        self.net.reserve.mirror_events = Some(rx);
    }

    fn send_reserve_sync(&mut self, commands: Vec<Cmd>) -> bool {
        if commands.is_empty() {
            return true;
        }
        let mut ok = true;
        for cmd in commands {
            if !self.net.reserve.client.as_ref().is_some_and(|c| c.send(CliReq::Cmd(cmd))) {
                ok = false;
                break;
            }
        }
        self.net.reserve.sync_wait = Some(Instant::now() + Duration::from_secs(3));
        if !ok {
            self.net.reserve.accept_commands = false;
            self.net.reserve.recovery_done = false;
            self.net.reserve.route_error = Some("очередь команд синхронизации резерва переполнена".into());
            self.set_reserve_status(ReservePhase::Desync, "не все команды синхронизации поместились в ограниченную очередь");
        }
        ok
    }

    fn local_source(&self, sha256: &str) -> Option<PathBuf> {
        self.net.uploads.iter().rev().find(|u| u.sha256 == sha256 && u.path.is_file()).map(|u| u.path.clone())
    }

    /// Однонаправленная синхронизация: основной список → резервный.
    pub(crate) fn sync_reserve(&mut self, ctx: &egui::Context) {
        if self.net.switching.is_some() || !self.net.connected || !self.ui.got_state || !self.net.reserve.connected || !self.net.reserve.got_state {
            return;
        }
        self.ensure_mirror(ctx);
        let primary = self.net.remote.clone();
        let reserve = self.net.reserve.remote.clone();
        let now = Instant::now();
        let ours = env!("CARGO_PKG_VERSION");
        let hash_pending = primary.items.iter().any(|i| i.sha256.is_empty())
            || primary.audio.tracks.iter().any(|t| t.sha256.is_empty())
            || reserve.items.iter().any(|i| i.sha256.is_empty())
            || reserve.audio.tracks.iter().any(|t| t.sha256.is_empty())
            || (!primary.background.is_empty() && primary.background_sha256.is_empty())
            || (!reserve.background.is_empty() && reserve.background_sha256.is_empty());
        if hash_pending {
            let since = *self.net.reserve.hash_pending_since.get_or_insert(now);
            let unsupported = (primary.version != ours || reserve.version != ours) && (primary.items.iter().any(|i| i.sha256.is_empty()) || reserve.items.iter().any(|i| i.sha256.is_empty()));
            if unsupported || since.elapsed() > Duration::from_secs(15) {
                self.set_reserve_status(ReservePhase::Error, "не удалось получить SHA-256 всех материалов; обновите оба сервера и проверьте доступ к файлам");
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
                self.set_reserve_status(ReservePhase::Syncing, "вычисление SHA-256 материалов");
            }
            return;
        }
        self.net.reserve.hash_pending_since = None;

        let item_map = standby::item_mapping(&primary, &reserve);
        let audio_map = standby::audio_mapping(&primary, &reserve);
        let mut valid = HashSet::new();
        for item in &primary.items {
            valid.insert(net::DownloadTarget::Item { id: item.id, sha256: item.sha256.clone() }.key());
        }
        for track in &primary.audio.tracks {
            valid.insert(net::DownloadTarget::Audio { id: track.id, sha256: track.sha256.clone() }.key());
        }
        if !primary.background_sha256.is_empty() {
            valid.insert(net::DownloadTarget::Background { sha256: primary.background_sha256.clone() }.key());
        }
        self.net.reserve.completed.retain(|key| valid.contains(key));
        self.net.reserve.failures.retain(|key, _| valid.contains(key));
        if self.net.reserve.active_transfer.as_ref().is_some_and(|r| !valid.contains(&r.target.key())) {
            self.stop_mirror();
        }
        if let Some(active) = &self.net.reserve.active_transfer {
            self.set_reserve_status(ReservePhase::Syncing, format!("передача «{}»", active.name));
            return;
        }

        let mut candidates: Vec<(net::DownloadTarget, String)> = Vec::new();
        for (item, mapped) in primary.items.iter().zip(&item_map) {
            if mapped.is_none() {
                candidates.push((net::DownloadTarget::Item { id: item.id, sha256: item.sha256.clone() }, item.name.clone()));
            }
        }
        for (track, mapped) in primary.audio.tracks.iter().zip(&audio_map) {
            if mapped.is_none() {
                candidates.push((net::DownloadTarget::Audio { id: track.id, sha256: track.sha256.clone() }, track.name.clone()));
            }
        }
        if !primary.background_sha256.is_empty() && primary.background_sha256 != reserve.background_sha256 {
            candidates.push((net::DownloadTarget::Background { sha256: primary.background_sha256.clone() }, primary.background.clone()));
        }
        let mut terminal_error = None;
        let mut delayed = false;
        let mut started = false;
        for (target, name) in candidates {
            let key = target.key();
            if self.net.reserve.completed.contains(&key) {
                delayed = true;
                continue;
            }
            if let Some((count, retry)) = self.net.reserve.failures.get(&key) {
                if *count >= 3 {
                    terminal_error = Some(format!("«{name}»: передача не удалась после трёх циклов"));
                    continue;
                }
                if *retry > now {
                    delayed = true;
                    ctx.request_repaint_after(retry.saturating_duration_since(now));
                    continue;
                }
            }
            let request = net::MirrorRequest {
                id: self.net.reserve.next_request,
                sha256: target.sha256().to_string(),
                local: self.local_source(target.sha256()),
                target,
                name,
            };
            self.net.reserve.next_request += 1;
            if let Some(mirror) = &self.net.reserve.mirror {
                if mirror.send(request.clone()) {
                    self.net.reserve.active_transfer = Some(request.clone());
                    self.set_reserve_status(ReservePhase::Syncing, format!("передача «{}»", request.name));
                    started = true;
                    break;
                }
            }
            terminal_error = Some("очередь файлов резерва недоступна".into());
            break;
        }
        if started {
            return;
        }
        if !candidates_empty(&primary, &reserve, &item_map, &audio_map) {
            if delayed {
                self.set_reserve_status(ReservePhase::Syncing, "ожидание подтверждения или пауза перед повтором");
            }
            if let Some(error) = terminal_error {
                self.set_reserve_status(ReservePhase::Error, error);
            }
            return;
        }

        if let Some(wait) = self.net.reserve.sync_wait {
            if wait > now {
                ctx.request_repaint_after(wait.saturating_duration_since(now));
                return;
            }
            self.net.reserve.sync_wait = None;
        }

        let desired_items = standby::mapped_ids(&item_map).unwrap_or_default();
        let desired_audio = standby::mapped_ids(&audio_map).unwrap_or_default();
        let extra_items = standby::extra_ids(&reserve.items, &item_map, |i| i.id);
        let extra_audio = standby::extra_ids(&reserve.audio.tracks, &audio_map, |t| t.id);
        if !extra_items.is_empty() || !extra_audio.is_empty() {
            let commands = extra_items.into_iter().map(|id| Cmd::Remove { id })
                .chain(extra_audio.into_iter().map(|id| Cmd::AudioRemove { id })).collect();
            self.send_reserve_sync(commands);
            return;
        }
        let current_items: Vec<u64> = reserve.items.iter().map(|i| i.id).collect();
        let current_audio: Vec<u64> = reserve.audio.tracks.iter().map(|t| t.id).collect();
        if current_items != desired_items {
            if let Some(commands) = standby::reorder_commands(&current_items, &desired_items, false) {
                self.send_reserve_sync(commands);
                return;
            }
        }
        if current_audio != desired_audio {
            if let Some(commands) = standby::reorder_commands(&current_audio, &desired_audio, true) {
                self.send_reserve_sync(commands);
                return;
            }
        }

        let mut settings = Vec::new();
        for (item, rid) in primary.items.iter().zip(&desired_items) {
            if reserve.items.iter().find(|r| r.id == *rid).is_some_and(|r| r.repeat != item.repeat) {
                settings.push(Cmd::VideoRepeat { id: *rid, on: item.repeat });
            }
        }
        if primary.audio.list != reserve.audio.list || primary.audio.repeat != reserve.audio.repeat {
            settings.push(Cmd::AudioMode { list: primary.audio.list, repeat: primary.audio.repeat });
        }
        if primary.audio.volume != reserve.audio.volume {
            settings.push(Cmd::AudioVolume { volume: primary.audio.volume });
        }
        if primary.cursor != reserve.cursor {
            settings.push(Cmd::Cursor { on: primary.cursor });
        }
        if primary.timer.countdown != reserve.timer.countdown || primary.timer.total != reserve.timer.total {
            settings.push(Cmd::TimerSet { countdown: primary.timer.countdown, secs: primary.timer.total });
        }
        if primary.background_sha256.is_empty() && !reserve.background_sha256.is_empty() {
            settings.push(Cmd::BackgroundReset);
        }
        if let (Some(engine), Some(reserve_engine)) = (&primary.pdf_engine, &reserve.pdf_engine) {
            if engine != reserve_engine {
                settings.push(Cmd::SetPdfEngine { engine: engine.clone() });
            }
        }
        if !settings.is_empty() {
            self.send_reserve_sync(settings);
            return;
        }

        if let Some((pid, rid)) = self.net.reserve.recovery_open {
            if primary.active != Some(pid) {
                self.net.reserve.recovery_open = None;
                self.net.reserve.recovery_done = true;
                self.net.reserve.accept_commands = true;
            } else if reserve.active == Some(rid) {
                self.net.reserve.recovery_open = None;
                let cmd = recovery_position(&primary, &reserve);
                self.net.reserve.recovery_done = true;
                self.net.reserve.accept_commands = true;
                if let Some(cmd) = cmd {
                    if let Some(note) = recovery_limit(&primary, &cmd) {
                        self.net.reserve.recovery_note = note;
                    }
                    self.send_reserve_sync(vec![cmd]);
                    return;
                }
            } else {
                self.net.reserve.recovery_open = None;
                self.net.reserve.recovery_done = true;
                self.net.reserve.route_error = Some("резерв не подтвердил восстановление текущего материала".into());
            }
        }
        if !self.net.reserve.recovery_done {
            match primary.active {
                None => {
                    self.net.reserve.recovery_done = true;
                    self.net.reserve.accept_commands = true;
                    let mut restore = Vec::new();
                    if reserve.active.is_some() {
                        restore.push(Cmd::Close);
                    }
                    if primary.screen != reserve.screen {
                        restore.push(match primary.screen {
                            Screen::Background => Cmd::Background,
                            Screen::Clock => Cmd::Clock,
                            Screen::Timer => Cmd::Timer,
                        });
                    }
                    if !restore.is_empty() {
                        self.send_reserve_sync(restore);
                        return;
                    }
                }
                Some(pid) => {
                    let Some(rid) = standby::map_item_id(&primary, &reserve, pid) else {
                        self.set_reserve_status(ReservePhase::Desync, "текущий материал отсутствует на резерве");
                        return;
                    };
                    let ready = reserve.items.iter().find(|i| i.id == rid).is_some_and(|i| i.ready);
                    if !ready {
                        self.set_reserve_status(ReservePhase::Syncing, "текущий материал на резерве ещё обрабатывается");
                        return;
                    }
                    if reserve.active != Some(rid) {
                        let open = Cmd::Open { id: rid };
                        if let Some(note) = recovery_limit(&primary, &open) {
                            self.net.reserve.recovery_note = note;
                        }
                        if self.send_reserve_sync(vec![open]) {
                            self.net.reserve.recovery_open = Some((pid, rid));
                            self.net.reserve.accept_commands = false;
                        }
                        return;
                    }
                    self.net.reserve.recovery_done = true;
                    self.net.reserve.accept_commands = true;
                    if let Some(cmd) = recovery_position(&primary, &reserve) {
                        if let Some(note) = recovery_limit(&primary, &cmd) {
                            self.net.reserve.recovery_note = note;
                        }
                        self.send_reserve_sync(vec![cmd]);
                        return;
                    }
                }
            }
        }

        if let Some(reason) = standby::state_divergence(&primary, &reserve) {
            let since = *self.net.reserve.mismatch_since.get_or_insert(now);
            let recent_command = self.net.reserve.last_command.is_some_and(|at| at.elapsed() < Duration::from_secs(3));
            if since.elapsed() < Duration::from_secs(3) || recent_command {
                ctx.request_repaint_after(Duration::from_millis(250));
                self.set_reserve_status(ReservePhase::Syncing, format!("ожидание резерва: {reason}"));
            } else {
                self.set_reserve_status(ReservePhase::Desync, reason);
            }
        } else {
            self.net.reserve.route_error = None;
            self.net.reserve.mismatch_since = None;
            let (done, total) = standby::synchronized_count(&primary, &reserve);
            let mut detail = format!("материалов: {done} из {total}");
            if !self.net.reserve.recovery_note.is_empty() {
                detail += &format!("; {}", self.net.reserve.recovery_note);
            }
            self.set_reserve_status(ReservePhase::Ready, detail);
        }
    }

    /// Переключение на резерв. При горячем резерве показ заново не открывается:
    /// создаётся обычное основное управляющее подключение, а старое резервное затем удаляется.
    pub(crate) fn switch_to_reserve(&mut self) {
        let Some(srv) = self.reserve_server() else { return };
        let hot = self.cfg.mirror && self.net.reserve.connected && self.net.reserve.got_state;
        let synced = hot && self.net.reserve.phase == ReservePhase::Ready;
        let old_primary = SavedServer { name: self.cfg.name.clone(), ip: self.cfg.ip.clone(), port: self.cfg.port.clone(), password: self.cfg.password.clone() };
        self.net.resume = if hot {
            None
        } else {
            self.session.last_show.clone().map(|(name, page)| Resume { name, page, opened: None, since: Instant::now() })
        };
        self.net.switching = Some(ReserveSwitch { old_primary, hot, synced });
        self.net.lost = None;
        self.net.reconnect = None;
        self.net.client = None;
        self.net.connected = false;
        self.net.remote = StateMsg::default();
        (self.ui.got_state, self.ui.version_hidden) = (false, false);
        self.render.previews.clear();
        self.stop_mirror();
        self.reset_show_cursor();
        self.ui.status = if hot && synced {
            format!("Переключение на синхронизированный резерв {} без повторного открытия показа…", srv.label())
        } else if hot {
            format!("Резерв {} рассинхронизирован: показ не будет восстанавливаться автоматически", srv.label())
        } else {
            format!("Переключение на резервный сервер {}…", srv.label())
        };
        (self.cfg.ip, self.cfg.port, self.cfg.password, self.cfg.name) = (srv.ip, srv.port, srv.password, srv.name);
        let ctx = self.ctx.clone();
        self.toggle_client(&ctx);
    }

    /// Старое восстановление используется только когда горячее резервное соединение не работало.
    pub(crate) fn continue_resume(&mut self) {
        let Some(r) = &mut self.net.resume else { return };
        if r.since.elapsed() > Duration::from_secs(20) {
            self.ui.status = format!("На резервном сервере не удалось открыть «{}»", r.name);
            self.net.resume = None;
            return;
        }
        match r.opened {
            None => {
                let Some(it) = self.net.remote.items.iter().find(|i| i.name == r.name) else { return };
                if !it.ready {
                    return;
                }
                let id = it.id;
                r.opened = Some(id);
                self.act(Cmd::Open { id });
            }
            Some(id) if self.net.remote.active == Some(id) => {
                let (page, name) = (r.page, r.name.clone());
                self.net.resume = None;
                if page > 0 && self.net.remote.video.is_none() {
                    self.act(Cmd::GoTo { page });
                }
                self.ui.status = format!("На резервном сервере открыт «{name}», слайд {}", page + 1);
            }
            Some(_) => {}
        }
    }

    pub(crate) fn note_local_upload(&mut self, path: &Path) {
        if !self.cfg.mirror {
            return;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if self.net.uploads.len() >= 64 {
            self.net.uploads.remove(0);
        }
        self.net.uploads.push(LocalUpload { name, path: path.to_path_buf(), sha256: String::new() });
    }

    pub(crate) fn note_uploaded(&mut self, name: &str, sha256: &str) {
        if let Some(upload) = self.net.uploads.iter_mut().find(|u| u.name == name && u.sha256.is_empty()) {
            upload.sha256 = sha256.to_string();
        }
    }

    /// Сетевой сервер может отдать только файл, который в этот момент зарегистрирован
    /// в списке и имеет ожидаемый SHA-256. Произвольные пути по запросу не читаются.
    pub(crate) fn registered_download(&self, target: &net::DownloadTarget) -> Result<net::DownloadFile, String> {
        if self.net.server.is_none() {
            return Err("сервер остановлен".into());
        }
        let (name, path, actual) = match target {
            net::DownloadTarget::Item { id, .. } => {
                let item = self.session.items.iter().find(|i| i.id == *id).ok_or_else(|| "материал уже удалён".to_string())?;
                (item.name.clone(), item.src.clone(), item.sha256.clone())
            }
            net::DownloadTarget::Audio { id, .. } => {
                let track = self.player.engine.tracks.iter().find(|t| t.id == *id).ok_or_else(|| "аудиофайл уже удалён".to_string())?;
                (track.name.clone(), track.src.clone(), track.sha256.clone())
            }
            net::DownloadTarget::Background { .. } => {
                let path = background::chosen().filter(|_| !self.cfg.background.is_empty()).ok_or_else(|| "пользовательский фон не выбран".to_string())?;
                (self.cfg.background.clone(), path, self.stage.background_sha256.clone())
            }
        };
        if actual.is_empty() {
            return Err("SHA-256 файла ещё вычисляется".into());
        }
        if actual != target.sha256() {
            return Err("материал изменился или запрошенный ID ему не соответствует".into());
        }
        if !path.is_file() {
            return Err("зарегистрированный файл недоступен".into());
        }
        Ok(net::DownloadFile { name, path, sha256: actual })
    }

    pub(crate) fn merge_servers_from_disk(&mut self) {
        let disk: Option<Config> = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok());
        merge_servers(&mut self.cfg.servers, disk.map(|c| c.servers).unwrap_or_default(), &self.session.forgotten);
    }

    pub(crate) fn remember_server(&mut self) {
        let srv = SavedServer {
            name: self.cfg.name.trim().to_string(),
            ip: self.cfg.ip.trim().to_string(),
            port: self.cfg.port.trim().to_string(),
            password: self.cfg.password.clone(),
        };
        let key = srv.key();
        self.session.forgotten.remove(&key);
        self.cfg.servers.retain(|s| s.key() != key);
        self.cfg.servers.insert(0, srv);
        self.cfg.servers.truncate(MAX_SERVERS);
        self.save_cfg();
    }

    pub(crate) fn save_reserve(&mut self, srv: SavedServer) {
        let srv = SavedServer { name: srv.name.trim().to_string(), ip: srv.ip.trim().to_string(), port: srv.port.trim().to_string(), password: srv.password };
        let key = srv.key();
        self.session.forgotten.remove(&key);
        upsert_server(&mut self.cfg.servers, srv);
        self.cfg.reserve = key;
        self.save_cfg();
    }

    pub(crate) fn toggle_client(&mut self, ctx: &egui::Context) {
        if self.net.client.is_some() {
            self.disconnect();
            self.ui.net_status = "Отключено".into();
            return;
        }
        let Some(port) = self.port() else { return };
        if self.net.server.is_some() {
            self.ui.net_status = "Сначала остановите сервер в этом окне".into();
            return;
        }
        self.save_cfg();
        self.ui.net_status = "Подключение…".into();
        let ctx = ctx.clone();
        self.net.client = Some(net::start_client(
            self.cfg.ip.trim().to_string(),
            port,
            self.cfg.password.clone(),
            self.net.cli_tx.clone(),
            move || ctx.request_repaint(),
        ));
    }
}

fn candidates_empty(primary: &StateMsg, reserve: &StateMsg, item_map: &[Option<u64>], audio_map: &[Option<u64>]) -> bool {
    item_map.iter().all(Option::is_some)
        && audio_map.iter().all(Option::is_some)
        && (primary.background_sha256.is_empty() || primary.background_sha256 == reserve.background_sha256)
}

fn recovery_position(primary: &StateMsg, reserve: &StateMsg) -> Option<Cmd> {
    match (&primary.video, &reserve.video) {
        (None, None) if primary.page != reserve.page => Some(Cmd::GoTo { page: primary.page }),
        (Some(p), Some(r)) if p.state != r.state => {
            use VideoState::*;
            let can_toggle = matches!((p.state, r.state), (Playing, Armed | Paused) | (Paused, Playing));
            can_toggle.then_some(Cmd::Play)
        }
        _ => None,
    }
}


fn recovery_limit(primary: &StateMsg, cmd: &Cmd) -> Option<String> {
    let item = primary.active.and_then(|id| primary.items.iter().find(|i| i.id == id));
    if primary.video.is_some() && matches!(cmd, Cmd::Open { .. } | Cmd::Play) {
        return Some("видео восстановлено без точной исходной позиции".into());
    }
    if item.is_some_and(|i| i.kind == "PPTX") && matches!(cmd, Cmd::Open { .. } | Cmd::GoTo { .. }) {
        return Some("слайд восстановлен, точная фаза анимаций PowerPoint не восстанавливается".into());
    }
    None
}

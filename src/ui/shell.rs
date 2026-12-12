use crate::*;

/// Результат проверки барьера: подтверждённое завершение, ожидание или предел.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShutdownStatus {
    Pending,
    Completed,
    TimedOut(Vec<&'static str>),
}

/// Что делать при смене режима: таймаут не разрешает создавать новый runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SwitchAction {
    Wait,
    Proceed,
}

pub(crate) fn switch_action(status: &ShutdownStatus) -> SwitchAction {
    match status {
        ShutdownStatus::Completed => SwitchAction::Proceed,
        ShutdownStatus::Pending | ShutdownStatus::TimedOut(_) => SwitchAction::Wait,
    }
}

/// Что делать при закрытии окна: после таймаута приложение можно безопасно закрыть
/// (новый runtime не создаётся).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CloseAction {
    Wait,
    Close,
}

pub(crate) fn close_action(status: &ShutdownStatus) -> CloseAction {
    match status {
        ShutdownStatus::Pending => CloseAction::Wait,
        ShutdownStatus::Completed | ShutdownStatus::TimedOut(_) => CloseAction::Close,
    }
}

/// Что делать с запросом закрытия окна. Пока барьер работает, каждый повторный
/// запрос отменяется, но новый барьер не создаётся.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CloseStep {
    Ignore,
    CancelOnly,
    CancelAndBegin,
}

pub(crate) fn close_step(allow_close: bool, close_requested: bool, closing: bool) -> CloseStep {
    if allow_close || !close_requested {
        CloseStep::Ignore
    } else if closing {
        CloseStep::CancelOnly
    } else {
        CloseStep::CancelAndBegin
    }
}

/// Ожидание фактического завершения подсистем без блокировки GUI.
/// Сигналы (флаги/каналы) приходят из потоков, которые уже попросили остановиться.
enum ShutdownItem {
    Flag(Arc<AtomicBool>),
    /// Поток/COM-мост шлёт `()` только при штатном завершении; разрыв канала — не успех.
    Done(Receiver<()>),
    /// Не удалось даже запустить поток завершения: подтверждения не будет.
    Broken,
}

struct ShutdownPending {
    name: &'static str,
    started: Instant,
    warned: bool,
    item: ShutdownItem,
}

pub(crate) struct ShutdownBarrier {
    pub(crate) started: Instant,
    timeout: Duration,
    pending: Vec<ShutdownPending>,
    finished: bool,
    timeout_reported: bool,
}

impl ShutdownBarrier {
    pub(crate) fn new() -> Self {
        Self::new_with_timeout(SHUTDOWN_TIMEOUT)
    }

    pub(crate) fn new_with_timeout(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
            pending: Vec::new(),
            finished: false,
            timeout_reported: false,
        }
    }

    pub(crate) fn add_flag(&mut self, name: &'static str, flag: Arc<AtomicBool>) {
        self.pending.push(ShutdownPending { name, started: Instant::now(), warned: false, item: ShutdownItem::Flag(flag) });
    }

    pub(crate) fn add_done(&mut self, name: &'static str, done: Receiver<()>) {
        self.pending.push(ShutdownPending { name, started: Instant::now(), warned: false, item: ShutdownItem::Done(done) });
    }

    /// Выполнить блокирующее завершение в отдельном потоке и ждать его сигнал.
    /// Ошибка запуска потока не считается завершением: подсистема остаётся в списке.
    pub(crate) fn add_thread<F>(&mut self, name: &'static str, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let (tx, rx) = channel();
        let started = Instant::now();
        let spawned = std::thread::Builder::new()
            .name(format!("shutdown-{name}").to_lowercase())
            .spawn(move || {
                f();
                let _ = tx.send(());
            });
        match spawned {
            Ok(_) => self.pending.push(ShutdownPending { name, started, warned: false, item: ShutdownItem::Done(rx) }),
            Err(e) => {
                jlog!("[Shutdown] {name} spawn_failed: {e}");
                self.pending.push(ShutdownPending { name, started, warned: true, item: ShutdownItem::Broken });
            }
        }
    }

    /// Проверить состояние. Таймаут сообщается один раз; ожидание можно продолжить,
    /// и позже подсистемы могут подтвердить завершение (`Completed`).
    pub(crate) fn poll(&mut self) -> ShutdownStatus {
        if self.finished {
            return ShutdownStatus::Completed;
        }
        let mut still = Vec::new();
        for mut p in self.pending.drain(..) {
            let done = match &p.item {
                ShutdownItem::Flag(f) => f.load(Ordering::SeqCst),
                ShutdownItem::Done(rx) => match rx.try_recv() {
                    Ok(()) => true,
                    Err(std::sync::mpsc::TryRecvError::Empty) => false,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        // Канал закрылся без подтверждения: поток упал/не отправил сигнал.
                        if !p.warned {
                            p.warned = true;
                            jlog!("[Shutdown] {} channel_closed_without_ack", p.name);
                        }
                        false
                    }
                },
                ShutdownItem::Broken => false,
            };
            if done {
                jlog!("[Shutdown] {} elapsed={}ms", p.name, p.started.elapsed().as_millis());
            } else {
                still.push(p);
            }
        }
        self.pending = still;
        if self.pending.is_empty() {
            self.finished = true;
            jlog!("[Shutdown] Total elapsed={}ms", self.started.elapsed().as_millis());
            return ShutdownStatus::Completed;
        }
        if self.started.elapsed() >= self.timeout && !self.timeout_reported {
            self.timeout_reported = true;
            let names: Vec<&'static str> = self.pending.iter().map(|p| p.name).collect();
            jlog!(
                "[Shutdown] Timeout elapsed={}ms pending={}",
                self.started.elapsed().as_millis(),
                names.join(",")
            );
            return ShutdownStatus::TimedOut(names);
        }
        ShutdownStatus::Pending
    }
}

/// Общая оболочка одного процесса: внутри неё живёт либо полный Controller,
/// либо облегчённый Agent. Смена режима не запускает второй EXE.
enum Runtime {
    Controller(Box<App>),
    Agent(Box<ui_fleet_agent::AgentApp>),
}

struct SwitchPhase {
    target: fleet::AppMode,
    started: Instant,
    barrier: Option<ShutdownBarrier>,
    /// Подсистемы, не подтвердившие завершение после общего предела.
    pending: Vec<&'static str>,
}

pub(crate) struct AppShell {
    runtime: Runtime,
    main_hwnd: isize,
    pending_switch: Option<fleet::AppMode>,
    switching: Option<SwitchPhase>,
    /// Идёт штатное завершение перед закрытием окна.
    closing: Option<ShutdownBarrier>,
    /// Окно уже можно закрывать (не перехватываем close_requested снова).
    allow_close: bool,
}

impl Runtime {
    fn mode(&self) -> fleet::AppMode {
        match self {
            Runtime::Controller(_) => fleet::AppMode::Controller,
            Runtime::Agent(_) => fleet::AppMode::Agent,
        }
    }

    fn requested_switch(&mut self) -> Option<fleet::AppMode> {
        match self {
            Runtime::Controller(app) => app.switch_to.take(),
            Runtime::Agent(app) => app.switch_to.take(),
        }
    }

    fn needs_confirmation(&self) -> bool {
        match self {
            Runtime::Controller(app) => app.mode_switch_needs_confirmation(),
            Runtime::Agent(app) => app.mode_switch_needs_confirmation(),
        }
    }

    fn shutdown(&mut self) {
        match self {
            Runtime::Controller(app) => app.shutdown_controller(),
            Runtime::Agent(app) => app.shutdown_agent(),
        }
    }

    /// Идемпотентная очистка временных снимков после подтверждённого барьера.
    /// Вызывается перед заменой runtime; при timeout cleanup останется
    /// отложенной до следующего запуска.
    fn finish_shutdown_cleanup(&mut self) {
        if let Runtime::Controller(app) = self {
            app.preview_cleanup_all_snapshots();
            app.preview_temp_finish();
        }
    }

    /// Начать неблокирующее завершение текущего runtime.
    fn begin_shutdown(&mut self) -> ShutdownBarrier {
        match self {
            Runtime::Controller(app) => app.begin_shutdown_controller(),
            Runtime::Agent(app) => {
                let mut barrier = ShutdownBarrier::new();
                let shutdown = app.begin_shutdown_agent();
                for flag in shutdown.flags {
                    barrier.add_flag("FleetAgent", flag);
                }
                if let Some(done) = shutdown.show_done {
                    barrier.add_done("AgentShow", done);
                }
                barrier
            }
        }
    }
}

impl eframe::App for Runtime {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self {
            Runtime::Controller(app) => eframe::App::update(app.as_mut(), ctx, frame),
            Runtime::Agent(app) => eframe::App::update(app.as_mut(), ctx, frame),
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.shutdown();
        let _ = gl;
    }
}

impl AppShell {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, mode: fleet::AppMode) -> Self {
        let runtime = match mode {
            fleet::AppMode::Controller => Runtime::Controller(Box::new(App::new(cc))),
            fleet::AppMode::Agent => Runtime::Agent(Box::new(ui_fleet_agent::AgentApp::new(cc))),
        };
        Self { runtime, main_hwnd: main_hwnd(cc), pending_switch: None, switching: None, closing: None, allow_close: false }
    }

    fn create_runtime(&mut self, ctx: &egui::Context, target: fleet::AppMode) {
        let t = Instant::now();
        self.runtime = match target {
            fleet::AppMode::Controller => Runtime::Controller(Box::new(App::new_with_ctx(
                ctx,
                self.main_hwnd,
                fleet::AppMode::Controller,
                false,
            ))),
            fleet::AppMode::Agent => Runtime::Agent(Box::new(
                ui_fleet_agent::AgentApp::new_with_ctx(ctx, false, self.main_hwnd),
            )),
        };
        let elapsed = t.elapsed().as_millis();
        match target {
            fleet::AppMode::Controller => jlog!("[ModeSwitch] CreateController elapsed={elapsed}ms"),
            fleet::AppMode::Agent => jlog!("[ModeSwitch] CreateAgent elapsed={elapsed}ms"),
        }
    }

    fn status_overlay(ctx: &egui::Context, text: &str) {
        egui::Area::new("mode_switch_status".into())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(text).size(14.0).strong());
            });
    }

    fn switch_confirmation_text(current: fleet::AppMode) -> &'static str {
        match current {
            fleet::AppMode::Controller => {
                "Переключение в Agent остановит Fleet-сервер, лабораторные агенты, локальный показ и управление Vinteo в этом окне. Индивидуальное доверие и приглашения сохранятся. Продолжить?"
            }
            fleet::AppMode::Agent => {
                "Переключение в Controller отключит этого Agent от управляющего сервера и остановит автоматическое переподключение. Продолжить?"
            }
        }
    }
}

impl eframe::App for AppShell {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.allow_close {
            return;
        }

        // Крестик: не закрываем окно сразу, а сначала штатно освобождаем ресурсы.
        // Окно остаётся отзывчивым и показывает «Завершение работы…».
        match close_step(self.allow_close, ctx.input(|i| i.viewport().close_requested()), self.closing.is_some()) {
            CloseStep::Ignore => {}
            CloseStep::CancelOnly => {
                // Повторный крестик во время барьера: отменяем закрытие,
                // но новый барьер не создаём.
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
            }
            CloseStep::CancelAndBegin => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
                if let Some(mut phase) = self.switching.take() {
                    // Переключение уже вышло за предел: новый runtime не создаём,
                    // приложение можно безопасно закрыть, зафиксировав причину.
                    if !phase.pending.is_empty() {
                        jlog!(
                            "[Shutdown] Закрытие без подтверждения: {}",
                            phase.pending.join(",")
                        );
                        self.allow_close = true;
                        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                        return;
                    }
                    let barrier = phase.barrier.take().unwrap_or_else(|| self.runtime.begin_shutdown());
                    jlog!("[Shutdown] Закрытие окна: начато");
                    self.closing = Some(barrier);
                } else {
                    self.pending_switch = None;
                    jlog!("[Shutdown] Закрытие окна: начато");
                    self.closing = Some(self.runtime.begin_shutdown());
                }
            }
        }
        if let Some(barrier) = &mut self.closing {
            let status = barrier.poll();
            match close_action(&status) {
                CloseAction::Close => {
                    if let ShutdownStatus::TimedOut(pending) = &status {
                        // Новый runtime уже не создаётся: безопасно завершаем приложение.
                        jlog!("[Shutdown] Закрытие без подтверждения: {}", pending.join(","));
                    }
                    Self::status_overlay(ctx, "Завершение работы…");
                    self.allow_close = true;
                    self.closing = None;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
                CloseAction::Wait => {
                    Self::status_overlay(ctx, "Завершение работы…");
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            return;
        }

        if let Some(target) = self.pending_switch {
            let mut confirm = false;
            let mut cancel = false;
            let text = Self::switch_confirmation_text(self.runtime.mode());
            egui::Window::new("Смена режима")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(text);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(cbutton("Переключить", BLUE)).clicked() {
                            confirm = true;
                        }
                        if ui.add(cbutton("Отмена", GRAY)).clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.pending_switch = None;
                self.switching = Some(SwitchPhase { target, started: Instant::now(), barrier: None, pending: Vec::new() });
                ctx.request_repaint();
            } else if cancel {
                self.pending_switch = None;
            }
            return;
        }

        // Переключение режима: сначала завершаем старый runtime, затем создаём новый.
        // Повторное переключение в это время недоступно. При таймауте новый runtime
        // не создаётся: ждём дальше и показываем незавершённые подсистемы.
        if self.switching.is_some() {
            let mut phase = self.switching.take().unwrap();
            if phase.barrier.is_none() {
                jlog!("[ModeSwitch] {} начато", phase.target.as_str());
                phase.barrier = Some(self.runtime.begin_shutdown());
            }
            let status = phase.barrier.as_mut().map(|b| b.poll()).unwrap_or(ShutdownStatus::Pending);
            if let ShutdownStatus::TimedOut(pending) = &status {
                jlog!(
                    "[ModeSwitch] {} ожидает завершения: {}",
                    phase.target.as_str(),
                    pending.join(",")
                );
                phase.pending = pending.clone();
            }
            match switch_action(&status) {
                SwitchAction::Proceed => {
                    let from = self.runtime.mode();
                    // Барьер подтвердил остановку worker/COM — только теперь
                    // можно удалить временную область текущего экземпляра.
                    self.runtime.finish_shutdown_cleanup();
                    self.create_runtime(ctx, phase.target);
                    let total = phase.started.elapsed().as_millis();
                    if let Err(error) = persist_app_mode(phase.target) {
                        jlog!("[ModeSwitch] Не удалось сохранить режим: {error}");
                    }
                    let title = match phase.target {
                        fleet::AppMode::Controller => format!("Presentator v{}", env!("CARGO_PKG_VERSION")),
                        fleet::AppMode::Agent => agent_window_title(),
                    };
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Title(title));
                    let name = match (from, phase.target) {
                        (fleet::AppMode::Controller, fleet::AppMode::Agent) => "ControllerToAgent",
                        (fleet::AppMode::Agent, fleet::AppMode::Controller) => "AgentToController",
                        _ => "SameMode",
                    };
                    jlog!("[ModeSwitch] {name} total={total}ms");
                    jlog!("[App] Режим переключён: {}", phase.target.as_str());
                    ctx.request_repaint();
                }
                SwitchAction::Wait => {
                    if phase.pending.is_empty() {
                        Self::status_overlay(ctx, "Переключение режима…");
                    } else {
                        let text = format!("Ожидание завершения: {}", phase.pending.join(", "));
                        Self::status_overlay(ctx, &text);
                    }
                    self.switching = Some(phase);
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            return;
        }

        self.runtime.update(ctx, frame);
        if let Some(target) = self.runtime.requested_switch() {
            if target == self.runtime.mode() {
                return;
            }
            if self.runtime.needs_confirmation() {
                self.pending_switch = Some(target);
            } else {
                self.switching = Some(SwitchPhase { target, started: Instant::now(), barrier: None, pending: Vec::new() });
            }
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.runtime.on_exit(gl);
    }
}

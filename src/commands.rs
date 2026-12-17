//! Команды и события: единая точка управления (`act` / `apply`), разбор событий потоков (`poll`),
//! список файлов (добавление, сохранение, восстановление), превью и увеличение слайда.

use super::*;

impl App {
    pub(crate) fn local_state(&self) -> StateMsg {
        StateMsg {
            items: self
                .session
                .items
                .iter()
                .map(|i| ItemInfo {
                    id: i.id,
                    name: i.name.clone(),
                    kind: i.kind.clone(),
                    pages: i.pages,
                    ready: matches!(i.status, Status::Ready),
                    status: match &i.status {
                        Status::Preparing => "обработка…".into(),
                        Status::Ready => String::new(),
                        Status::Error(e) => format!("ошибка: {e}"),
                    },
                    repeat: i.repeat,
                    linked: i.linked.clone(),
                    sha256: i.sha256.clone(),
                })
                .collect(),
            active: self.session.show.as_ref().map(|s| s.id),
            page: self.session.show.as_ref().map_or(0, |s| s.page),
            pages: self.session.show.as_ref().map_or(0, |s| s.pages),
            message: self.ui.status.clone(),
            video: self.session.show.as_ref().and_then(Show::video).map(|v| VideoInfo { state: v.state, pos: v.pos as u32, dur: v.dur as u32 }),
            screen: self.stage.screen,
            timer: self.stage.timer.info(),
            audio: self.player.engine.info(),
            background: self.cfg.background.clone(),
            background_sha256: self.stage.background_sha256.clone(),
            zoom: self.session.show.as_ref().map_or(1.0, |s| s.zoom),
            view: self.slide_view(),
            media: self.slide_media(),
            ppt_focus: self.ppt.focus.clone(),
            pdf_engine: Some(self.render.engine.engine().as_str().into()),
            pdf_engine_error: self.render.engine.pdfium_error().map(str::to_owned),
            version: env!("CARGO_PKG_VERSION").into(),
            cursor: self.stage.show_cursor,
        }
    }

    fn change_pdf_engine(&mut self, engine: &str) {
        let choice = match engine {
            "pdfium" => render::PdfEngine::Pdfium,
            "hayro" => render::PdfEngine::Hayro,
            _ => {
                self.ui.status = format!("Неизвестный PDF-движок: {engine}");
                return;
            }
        };
        match self.render.engine.set_engine(choice) {
            Ok(()) => {
                self.cfg.pdf_engine = choice.as_str().into();
                self.save_cfg();
                // Новое содержимое должно рендериться выбранным движком; старые
                // картинки и статусы неудачи больше не соответствуют PDF.
                self.render.textures.clear();
                self.render.failed.clear();
                self.render.last_tex = None;
                self.render.render_error = None;
                let pdf_ids: std::collections::HashSet<u64> = self.session.items.iter()
                    .filter(|it| it.kind == "PDF").map(|it| it.id).collect();
                self.render.previews.retain(|(id, _), _| !pdf_ids.contains(id));
                self.render.thumb_jpg.retain(|(id, _), _| !pdf_ids.contains(id));
                self.render.thumb_busy.retain(|(id, _)| !pdf_ids.contains(id));
                self.render.thumb_failed.retain(|(id, _)| !pdf_ids.contains(id));
                self.ui.status = format!("PDF-движок переключён: {}", choice.label());
            }
            Err(e) => self.ui.status = e,
        }
    }

    /// Видимая часть текущего слайда (доли страницы).
    pub(crate) fn slide_view(&self) -> [f32; 4] {
        match &self.session.show {
            Some(s) => render::viewport(self.stage.aspect, self.stage.px, s.zoom, s.center),
            None => [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// Увеличение и сдвиг — только у того, что рисуем сами: PDF и картинки.
    pub(crate) fn zoomable(&self) -> bool {
        self.session.show.as_ref().is_some_and(|s| match &s.kind {
            ShowKind::Pdf(_) | ShowKind::Image(_) => true,
            ShowKind::Ppt(p) => p.phase == PptPhase::Shown,
            ShowKind::Video(_) => false,
        })
    }

    /// Видео и звук на текущем слайде PowerPoint (список от моста — только если он про этот слайд).
    pub(crate) fn slide_media(&self) -> Vec<MediaInfo> {
        match self.session.show.as_ref().map(|s| (s.page, &s.kind)) {
            Some((page, ShowKind::Ppt(p))) if p.media.0 == page + 1 => p
                .media
                .1
                .iter()
                .map(|m| MediaInfo { id: m.id, name: m.name.clone(), video: m.video, state: m.state, pos: m.pos, dur: m.dur, rect: m.rect })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// То, что показывает интерфейс: список сервера, если мы подключены клиентом, иначе свой.
    pub(crate) fn view(&self) -> StateMsg {
        if self.net.connected { self.net.remote.clone() } else { self.local_state() }
    }

    /// Единая точка управления: клиент отправляет команду на сервер, иначе выполняем у себя.
    pub(crate) fn act(&mut self, cmd: Cmd) {
        if self.net.connected {
            if let Some(c) = &self.net.client {
                // Основной маршрут остаётся первым и прежним; резерв его не подтверждает.
                c.send(CliReq::Cmd(cmd.clone()));
            }
            self.mirror_command(&cmd);
        } else {
            self.apply(cmd);
        }
    }

    /// «Показать курсор» — настройка одного сеанса роли: смена роли (конец сеанса
    /// оператора, запуск сервера) сбрасывает её, как и перезапуск программы.
    /// Иначе включённый раньше флаг останется на весь сеанс и курсор будет виден
    /// на показе окна, ставшего сервером (в операторе галка управляет чужим
    /// сервером, а локальный флаг переживает смену роли).
    pub(crate) fn reset_show_cursor(&mut self) {
        self.stage.show_cursor = false;
        self.ppt.host.set_cursor(false);
        video::set_cursor(false);
    }

    pub(crate) fn apply(&mut self, cmd: Cmd) {
        // В журнал — все команды, кроме ползунков (громкость, перемотка, сдвиг увеличенного слайда).
        if !matches!(cmd, Cmd::AudioVolume { .. } | Cmd::AudioSeek { .. } | Cmd::Pan { .. }) {
            jlog!("Команда: {cmd:?}");
        }
        self.session.dirty = true;
        match cmd {
            Cmd::Open { id } => {
                let Some(it) = self.session.items.iter().find(|i| i.id == id) else { return };
                if !matches!(it.status, Status::Ready) {
                    return;
                }
                let (pages, pdf, src, name, is_video, slides, repeat) =
                    (it.pages, it.pdf.clone(), it.src.clone(), it.name.clone(), it.kind == "ВИДЕО", it.slides.clone(), it.repeat);
                let is_image = it.kind == KIND_IMAGE;
                jlog!("Открыть «{}» ({}, {} стр.)", it.name, it.kind, it.pages);
                if !it.linked.is_empty() {
                    let warn = format!("В «{}» видео по ссылке на файлы, которых нет на этом компьютере — на экране их не будет: {}", it.name, it.linked.join(", "));
                    jlog!("{warn}");
                }
                let linked_warn = (!it.linked.is_empty()).then(|| format!("Внимание: в «{}» {} — их не будет на экране", it.name, linked_text(&it.linked)));
                // Прежний показ закрываем: на экране остаётся сцена с фоном,
                // новый показ появится на ней, только когда будет готов.
                self.close_show();
                self.stage.visible = true;
                self.stage.screen = Screen::Background;
                self.session.show_gen += 1;
                let gen = self.session.show_gen;
                let kind = match pdf {
                    Some(pdf) => ShowKind::Pdf(pdf),
                    // Картинка грузится в отдельном потоке; пока не готова — виден фон.
                    None if is_image => {
                        let ctx = self.ctx.clone();
                        let max_side = self.ctx.input(|i| i.max_texture_side) as u32;
                        render::load_image(id, gen, src.clone(), max_side, self.bus.tx.clone(), move || ctx.request_repaint());
                        ShowKind::Image(None)
                    }
                    // Видео сразу загружается за фоном и ждёт пробела или «Старт».
                    None if is_video => {
                        let (tx, ctx) = (self.bus.tx.clone(), self.ctx.clone());
                        let rect = if self.cfg.windowed { None } else { display::target(&self.cfg.monitor).map(|m| m.rect) };
                        let player = video::Video::start(&src, self.cfg.windowed, rect, repeat, move |ev| {
                            let _ = tx.send(Out::Video { gen, ev });
                            ctx.request_repaint();
                        });
                        ShowKind::Video(VideoShow { player, state: VideoState::Loading, pos: 0.0, dur: 0.0 })
                    }
                    None => {
                        let (tx, c) = (self.bus.tx.clone(), self.ctx.clone());
                        ppt::install_esc_hook(move || {
                            let _ = tx.send(Out::ShowEsc);
                            c.request_repaint();
                        });
                        // Прежний показ мост закрывает сам, перед открытием нового — в том же PowerPoint.
                        // PowerPoint получает монитор, на который реально пойдёт показ: выбранный, а если его
                        // отключили — основной. Монитор не выбран — его собственную настройку не трогаем.
                        let monitor = if self.cfg.monitor.is_empty() || self.cfg.windowed {
                            String::new()
                        } else {
                            display::target(&self.cfg.monitor).map(|m| m.device).unwrap_or_default()
                        };
                        if let Err(e) = self.ppt.host.open(gen, &src, self.cfg.windowed, &monitor, slides.as_deref(), THUMB_W) {
                            self.ui.status = format!("PowerPoint: {e}");
                            return;
                        }
                        self.ui.status = format!("Открытие в PowerPoint: «{name}»…");
                        ShowKind::Ppt(PptShow { phase: PptPhase::Loading, hwnd: 0, zoom_img: None, zoom_busy: None, zoom_up: false, media: (0, Vec::new()) })
                    }
                };
                self.session.show = Some(Show { id, page: 0, pages, kind, gen: self.session.show_gen, opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5) });
                // При переходе с PPTX окно PowerPoint может остаться поверх сцены.
                // Новая PDF-сцена должна повторно запросить фокус у своего viewport,
                // даже если окно сцены уже существовало до переключения.
                if self.session.show.as_ref().is_some_and(|s| matches!(&s.kind, ShowKind::Pdf(_))) {
                    self.stage.sent = None;
                    self.ppt.focus = PptFocus::Unknown;
                    self.ppt.focus_candidate = None;
                    self.ppt.focus_restore_deadline = None;
                }
                if let Some(w) = linked_warn {
                    self.ui.status = w;
                }
            }
            // Видео: стрелки перематывают на 10 с, Home — в начало.
            Cmd::Next | Cmd::Prev | Cmd::GoTo { .. } if self.session.show.as_ref().is_some_and(|s| s.video().is_some()) => {
                let v = &self.session.show.as_ref().and_then(Show::video).unwrap().player;
                match cmd {
                    Cmd::Next => v.seek(10.0),
                    Cmd::Prev => v.seek(-10.0),
                    Cmd::GoTo { page: 0 } => v.seek_to(0.0),
                    _ => {}
                }
            }
            Cmd::Play => match self.session.show.as_mut().map(|s| &mut s.kind) {
                Some(ShowKind::Video(v)) => match v.state {
                    VideoState::Armed => {
                        v.player.play();
                        v.state = VideoState::Playing;
                    }
                    VideoState::Playing | VideoState::Paused => {
                        v.player.toggle();
                        v.state = if v.state == VideoState::Playing { VideoState::Paused } else { VideoState::Playing };
                    }
                    VideoState::Loading => {}
                },
                // У презентаций пробел — следующий шаг, как в PowerPoint.
                _ => self.apply(Cmd::Next),
            },
            Cmd::Next | Cmd::Prev if self.session.show.as_ref().is_some_and(Show::is_ppt) => {
                // Увеличенный слайд — неподвижная картинка; листаем уже живое слайд-шоу.
                if let Some(s) = self.session.show.as_mut().filter(|s| s.zoom > 1.0) {
                    (s.zoom, s.center) = (1.0, (0.5, 0.5));
                }
                if matches!(cmd, Cmd::Next) {
                    self.ppt.host.next();
                } else {
                    self.ppt.host.prev();
                }
            }
            Cmd::Next => self.go(|s| (s.page + 1).min(s.pages.saturating_sub(1))),
            Cmd::Prev => self.go(|s| s.page.saturating_sub(1)),
            Cmd::Background | Cmd::Clock | Cmd::Timer => {
                self.close_show();
                self.stage.visible = true;
                self.stage.screen = match cmd {
                    Cmd::Clock => Screen::Clock,
                    Cmd::Timer => Screen::Timer,
                    _ => Screen::Background,
                };
            }
            c @ (Cmd::AudioPlay { .. }
            | Cmd::AudioInsert { .. }
            | Cmd::AudioEndInsert
            | Cmd::AudioToggle
            | Cmd::AudioStop
            | Cmd::AudioNext
            | Cmd::AudioPrev
            | Cmd::AudioSeek { .. }
            | Cmd::AudioMode { .. }
            | Cmd::AudioVolume { .. }
            | Cmd::AudioRemove { .. }
            | Cmd::AudioMove { .. }
            | Cmd::AudioClear) => {
                let mode = matches!(c, Cmd::AudioMode { .. } | Cmd::AudioVolume { .. });
                for f in self.player.engine.apply(c) {
                    if f.starts_with(&self.work_dir) {
                        let _ = std::fs::remove_file(f);
                    }
                }
                // Режим и громкость плеера запоминаются (записываются при смене режима и при выходе).
                if mode {
                    let changed = (self.cfg.audio_list, self.cfg.audio_repeat) != (self.player.engine.list, self.player.engine.repeat);
                    (self.cfg.audio_list, self.cfg.audio_repeat, self.cfg.audio_volume) = (self.player.engine.list, self.player.engine.repeat, self.player.engine.volume);
                    if changed {
                        self.save_cfg();
                    }
                }
            }
            Cmd::BackgroundReset => {
                background::reset();
                self.cfg.background.clear();
                self.stage.background_sha256.clear();
                self.stage.bg_hash_gen += 1;
                self.save_cfg();
                self.stage.bg_checked = false; // сцена перечитает фон
                self.ui.status = "Фон: стандартный".into();
            }
            Cmd::TimerSet { countdown, secs } => self.stage.timer.set(countdown, secs),
            Cmd::TimerRun { run } => self.stage.timer.run(run),
            Cmd::TimerReset => self.stage.timer.reset(),
            Cmd::GoTo { page } => self.go(|s| page.min(s.pages.saturating_sub(1))),
            Cmd::Close => self.close_show(),
            Cmd::Remove { id } => {
                if self.session.show.as_ref().is_some_and(|s| s.id == id) {
                    self.close_show();
                }
                if let Some(pos) = self.session.items.iter().position(|i| i.id == id) {
                    let it = self.session.items.remove(pos);
                    self.delete_files(&it);
                }
            }
            Cmd::Zoom { step } if self.zoomable() => {
                let view = self.slide_view();
                if let Some(s) = &mut self.session.show {
                    let i = ZOOMS.iter().position(|&z| z >= s.zoom - 0.01).unwrap_or(0) as i32;
                    let next = if step == 0 { 0 } else { (i + step.signum()).clamp(0, ZOOMS.len() as i32 - 1) };
                    // Увеличиваем вокруг того, что сейчас в центре экрана.
                    s.center = ((view[0] + view[2]) / 2.0, (view[1] + view[3]) / 2.0);
                    s.zoom = ZOOMS[next as usize];
                    if s.zoom <= 1.0 {
                        s.center = (0.5, 0.5);
                    }
                }
                self.clamp_center();
            }
            Cmd::Pan { dx, dy } if self.zoomable() => {
                let v = self.slide_view();
                if let Some(s) = &mut self.session.show {
                    // На треть видимой части — соседний кусок частично остаётся на экране, не теряешься.
                    s.center.0 += dx.signum() as f32 * (v[2] - v[0]) / 3.0;
                    s.center.1 += dy.signum() as f32 * (v[3] - v[1]) / 3.0;
                }
                self.clamp_center();
            }
            Cmd::Zoom { .. } | Cmd::Pan { .. } => {}
            Cmd::Cursor { on } => {
                self.stage.show_cursor = on;
                self.ppt.host.set_cursor(on);
                video::set_cursor(on);
            }
            Cmd::SetPdfEngine { engine } => self.change_pdf_engine(&engine),
            Cmd::RestoreFocus => {
                self.apply(if self.show_uses_stage_focus() { Cmd::RestoreStageFocus } else { Cmd::RestorePptFocus });
            }
            Cmd::RestorePptFocus => {
                // Работает только в режиме обычного показа: при увеличении сцена
                // намеренно перекрывает PowerPoint, поэтому восстанавливать нечего.
                let hwnd = self.session.show.as_ref().and_then(|s| match &s.kind {
                    ShowKind::Ppt(p) if p.phase == PptPhase::Shown && s.zoom <= 1.0 && p.hwnd != 0 => Some(p.hwnd),
                    _ => None,
                });
                if let Some(hwnd) = hwnd {
                    let window = match &self.ppt.focus {
                        PptFocus::Lost { window } | PptFocus::RestoreFailed { window } => window.clone(),
                        _ => "другое окно".into(),
                    };
                    self.ppt.focus = PptFocus::Restoring { window };
                    self.ppt.focus_restore_deadline = Some(Instant::now() + Duration::from_secs(2));
                    self.ppt.focus_candidate = None;
                    self.ppt.focus_polled = Instant::now() - Duration::from_secs(1);
                    // Ни Close, ни Open, ни GoTo: только активация существующего окна.
                    ppt::request_focus(hwnd);
                    self.ppt.host.activate();
                    jlog!("Оператор запросил восстановление фокуса PowerPoint");
                } else {
                    self.ui.status = "Фокус недоступен: слайд-шоу PowerPoint не готово или увеличено".into();
                }
            }
            Cmd::RestoreStageFocus => {
                let stage_active = self.show_uses_stage_focus();
                if stage_active {
                    self.ppt.focus = PptFocus::Restoring { window: "окно показа".into() };
                    self.ppt.focus_restore_deadline = Some(Instant::now() + Duration::from_secs(2));
                    self.stage.sent = None;
                    self.ppt.focus_candidate = None;
                    self.ppt.focus_polled = Instant::now() - Duration::from_secs(1);
                    ppt::request_focus(ppt::own_stage_window());
                    if let Some(video) = self.session.show.as_ref().and_then(Show::video) {
                        video.player.raise();
                    }
                } else {
                    self.ui.status = "Фокус окна показа недоступен".into();
                }
            }
            Cmd::PptMedia { id, action } => {
                if self.session.show.as_ref().is_some_and(Show::is_ppt) {
                    let a = match action {
                        MediaAction::Play => "play",
                        MediaAction::Pause => "pause",
                        MediaAction::Stop => "stop",
                    };
                    self.ppt.host.media(a, id);
                }
            }
            Cmd::VideoRepeat { id, on } => {
                if let Some(it) = self.session.items.iter_mut().find(|i| i.id == id) {
                    it.repeat = on;
                }
                // Видео уже открыто — повтор меняется сразу, без перезапуска.
                if let Some(ShowKind::Video(v)) = self.session.show.as_ref().filter(|s| s.id == id).map(|s| &s.kind) {
                    v.player.set_repeat(on);
                }
            }
            Cmd::Move { id, up } => {
                if let Some(pos) = self.session.items.iter().position(|i| i.id == id) {
                    if up && pos > 0 {
                        self.session.items.swap(pos, pos - 1);
                    } else if !up && pos + 1 < self.session.items.len() {
                        self.session.items.swap(pos, pos + 1);
                    }
                }
            }
            Cmd::Clear => {
                self.close_show();
                for it in std::mem::take(&mut self.session.items) {
                    self.delete_files(&it);
                }
            }
        }
    }

    pub(crate) fn go(&mut self, f: impl Fn(&Show) -> usize) {
        if let Some(s) = &mut self.session.show {
            let p = f(s);
            match &s.kind {
                // Позицию PowerPoint сообщит сам — в нём шаг может быть анимацией, а не слайдом.
                ShowKind::Ppt(_) => {
                    if p == s.page + 1 {
                        self.ppt.host.next();
                    } else if p + 1 == s.page {
                        self.ppt.host.prev();
                    } else if p != s.page {
                        self.ppt.host.goto(p + 1);
                    }
                }
                ShowKind::Pdf(_) => {
                    if p != s.page {
                        s.page = p;
                        // Новый слайд — снова целиком.
                        (s.zoom, s.center) = (1.0, (0.5, 0.5));
                        let id = s.id;
                        self.trim_pages(id, p);
                    }
                }
                ShowKind::Video(_) | ShowKind::Image(_) => {}
            }
        }
    }

    /// Закрывает показ; сцена (если она есть) остаётся и показывает фон.
    pub(crate) fn close_show(&mut self) {
        if self.session.show.take().is_some_and(|s| s.is_ppt()) {
            // Сцена лежит прямо под слайд-шоу, поэтому при его закрытии сразу виден фон.
            self.ppt.host.close();
            // Окно слайд-шоу исчезло — сцена должна заново забрать фокус.
            self.stage.sent = None;
            self.ctx.request_repaint();
        }
        self.ui.goto_buf.clear();
        self.render.thumb_failed.clear();
        self.reset_pages(true);
    }

    /// Вывод слайд-шоу на экран — по шагам, чтобы запуск не был виден, плюс сторож зависаний.
    pub(crate) fn tick_ppt(&mut self, ctx: &egui::Context) {
        let Some(show) = &mut self.session.show else { return };
        let ShowKind::Ppt(ps) = &mut show.kind else { return };
        match ps.phase {
            PptPhase::Loading => {
                if show.opened.elapsed() >= PPT_TIMEOUT {
                    // PowerPoint не отвечает (завис, висит его диалог) — перезапускаем мост.
                    self.ppt.host.restart();
                    self.ui.status = "PowerPoint не отвечает — он перезапущен, откройте презентацию ещё раз".into();
                    self.close_show();
                    self.session.dirty = true;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
            }
            PptPhase::Ready(t) => {
                if t.elapsed() >= PPT_SETTLE && show.opened.elapsed() >= SWITCH_BG {
                    ps.phase = PptPhase::Lowered(Instant::now()); // сцена опустится в stage_window
                }
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            PptPhase::Lowered(t) => {
                if t.elapsed() >= PPT_LOWER {
                    let target = if self.cfg.windowed { None } else { display::target(&self.cfg.monitor).map(|m| m.rect) };
                    self.ppt.host.reveal(ps.hwnd, target);
                    ps.phase = PptPhase::Shown;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            }
            PptPhase::Shown => {}
        }
        self.tick_ppt_zoom();
    }

    /// Клавиатурная цель для PDF, картинок и видео — сцена (окно видео само не активируется).
    fn show_uses_stage_focus(&self) -> bool {
        self.session.show.as_ref().is_some_and(|show| match &show.kind {
            ShowKind::Ppt(_) => show.ppt_zoom_on(),
            ShowKind::Pdf(_) | ShowKind::Image(_) | ShowKind::Video(_) => true,
        })
    }

    /// Опрос настоящего переднего окна Windows на компьютере показа — для всех форматов.
    pub(crate) fn tick_ppt_focus(&mut self, ctx: &egui::Context) {
        if self.net.connected { return; }
        if self.session.show.is_none() {
            self.ppt.focus_candidate = None;
            self.ppt.focus_restore_deadline = None;
            self.update_ppt_focus(PptFocus::Unknown);
            return;
        }
        let now = Instant::now();
        let interval = Duration::from_millis(if self.ppt.focus_restore_deadline.is_some() { 200 } else { 500 });
        let elapsed = now.saturating_duration_since(self.ppt.focus_polled);
        if elapsed < interval {
            ctx.request_repaint_after(interval - elapsed);
            return;
        }
        self.ppt.focus_polled = now;
        let stage_target = self.show_uses_stage_focus();
        let hwnd = if stage_target {
            ppt::own_stage_window()
        } else {
            self.session.show.as_ref().and_then(|show| match &show.kind {
                ShowKind::Ppt(p) if p.phase == PptPhase::Shown => Some(p.hwnd),
                _ => None,
            }).unwrap_or(0)
        };
        let probe = ppt::probe_focus(hwnd);
        self.handle_focus_probe(probe, now, hwnd, stage_target);
        ctx.request_repaint_after(interval);
    }

    fn handle_focus_probe(&mut self, probe: ppt::FocusProbe, now: Instant, hwnd: isize, stage_target: bool) {
        if matches!(&probe, ppt::FocusProbe::Focused) {
            self.ppt.focus_candidate = None;
            self.ppt.focus_restore_deadline = None;
            self.update_ppt_focus(PptFocus::Ok);
        } else if let Some(deadline) = self.ppt.focus_restore_deadline {
            if now >= deadline {
                self.ppt.focus_restore_deadline = None;
                let window = match &self.ppt.focus {
                    PptFocus::Restoring { window } => window.clone(),
                    _ => "другое окно".into(),
                };
                self.update_ppt_focus(PptFocus::RestoreFailed { window });
            } else {
                // Пока PowerPoint запускается, активацию могут отвергать — повторяем в коротком
                // окне проверки, не расходуя единственный щелчок оператора.
                ppt::request_focus(hwnd);
                if stage_target {
                    if let Some(video) = self.session.show.as_ref().and_then(Show::video) {
                        video.player.raise();
                    }
                } else {
                    self.ppt.host.activate();
                }
            }
        } else {
            match probe {
                ppt::FocusProbe::Away { hwnd: front, title } => {
                    if self.ppt.focus_candidate == Some(front) {
                        // Не сбрасываем неудачную попытку, пока окно не вернуло фокус.
                        if !matches!(&self.ppt.focus, PptFocus::RestoreFailed { .. }) {
                            self.update_ppt_focus(PptFocus::Lost { window: title });
                        }
                    } else {
                        self.ppt.focus_candidate = Some(front);
                    }
                }
                ppt::FocusProbe::Unknown => {
                    self.ppt.focus_candidate = None;
                    self.update_ppt_focus(PptFocus::Unknown);
                }
                ppt::FocusProbe::Focused => {}
            }
        }
    }

    fn update_ppt_focus(&mut self, state: PptFocus) {
        if self.ppt.focus != state {
            match &state {
                PptFocus::Lost { window } => jlog!("Окно показа потеряло фокус: {window}"),
                PptFocus::RestoreFailed { .. } => jlog!("Не удалось восстановить фокус окна показа"),
                PptFocus::Ok if matches!(&self.ppt.focus, PptFocus::Lost { .. } | PptFocus::Restoring { .. } | PptFocus::RestoreFailed { .. }) => {
                    jlog!("Фокус окна показа восстановлен");
                }
                _ => {}
            }
            self.ppt.focus = state;
            self.session.dirty = true;
        }
    }

    /// Файл крупной картинки слайда (с нуля) — в папке слайдов этой презентации.
    pub(crate) fn ppt_zoom_file(&self, page: usize) -> Option<PathBuf> {
        let s = self.session.show.as_ref()?;
        let dir = self.session.items.iter().find(|i| i.id == s.id)?.slides.clone()?;
        Some(dir.join(format!("zoom_{}.jpg", page + 1)))
    }

    /// Увеличение PowerPoint: нужна крупная картинка слайда — с диска (если уже сохранена) или
    /// заказать мосту. Вернули весь слайд — слайд-шоу снова наверх (сцена под ним, как при открытии).
    pub(crate) fn tick_ppt_zoom(&mut self) {
        let want = self.session.show.as_ref().filter(|s| s.zoom > 1.0).map(|s| s.page);
        let file = want.and_then(|p| self.ppt_zoom_file(p));
        let width = (self.stage.px.0 * 3.0).clamp(1920.0, 7680.0) as u32;
        let (out, ctx) = (self.bus.tx.clone(), self.ctx.clone());
        let Some(show) = &mut self.session.show else { return };
        let gen = show.gen;
        let on = show.ppt_zoom_on();
        let ShowKind::Ppt(p) = &mut show.kind else { return };
        if let (Some(page), Some(file)) = (want, file) {
            let have = p.zoom_img.as_ref().is_some_and(|(pg, _)| *pg == page);
            if !have && p.zoom_busy != Some(page) && p.phase == PptPhase::Shown {
                p.zoom_busy = Some(page);
                if file.is_file() {
                    render::load_ppt_zoom(gen, page, file, out, move || ctx.request_repaint());
                } else {
                    self.ppt.host.export_zoom(page + 1, width, &file);
                }
            }
        }
        // Увеличение сняли — сцена опускается и слайд-шоу выходит наверх (как при открытии показа).
        // Пока это происходит, сцена показывает тот же слайд целиком — фон не мелькает.
        if p.zoom_up && !on && p.phase == PptPhase::Shown {
            p.phase = PptPhase::Lowered(Instant::now());
        }
        p.zoom_up = on;
    }

    /// Сделать картинку фоном сцены (на сервере и в автономном режиме).
    pub(crate) fn set_background(&mut self, path: &Path, name: &str) {
        self.set_background_hashed(path, name, None);
    }

    pub(crate) fn set_background_hashed(&mut self, path: &Path, name: &str, sha256: Option<String>) {
        match background::set(path) {
            Ok(()) => {
                self.cfg.background = name.to_string();
                self.save_cfg();
                self.stage.bg_checked = false; // сцена перечитает фон
                self.stage.background_sha256 = sha256.unwrap_or_default();
                self.stage.bg_hash_gen += 1;
                if self.stage.background_sha256.is_empty() {
                    if let Some(chosen) = background::chosen() {
                        let (out, ctx, gen) = (self.bus.tx.clone(), self.ctx.clone(), self.stage.bg_hash_gen);
                        std::thread::spawn(move || {
                            let result = net::sha256_file_blocking(&chosen);
                            let _ = out.send(Out::BackgroundHash { gen, result });
                            ctx.request_repaint();
                        });
                    }
                }
                self.ui.status = format!("Фон: «{name}»");
            }
            Err(e) => self.ui.status = format!("Не удалось сменить фон: {e}"),
        }
        self.session.dirty = true;
    }

    /// «Выбрать фон…»: у клиента картинка уходит на сервер (и на резерв), иначе — фон этого компьютера.
    pub(crate) fn pick_background(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Картинка или анимация (GIF, WebP, APNG)", &background::EXTS).pick_file() else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if self.net.connected {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !background::EXTS.contains(&ext.as_str()) {
                self.ui.status = format!("Формат .{ext} не подходит для фона (нужен PNG, JPG, BMP, GIF или WebP)");
                return;
            }
            self.note_local_upload(&path);
            if let Some(c) = &self.net.client {
                c.send(CliReq::UploadBackground(path.clone()));
            }
            self.ui.status = format!("Фон «{name}» отправляется на сервер…");
        } else {
            self.set_background(&path, &name);
        }
    }

    /// Превью: держим миниатюры рядом с текущим слайдом; на сервере — готовим миниатюры PPTX
    /// (из сохранённых картинок слайдов) и рассылаем клиентам предыдущую, текущую и следующую.
    /// Миниатюры PDF заказываются вместе со страницами в `stage_window`.
    pub(crate) fn tick_previews(&mut self, view: &StateMsg) {
        let cur = view.active.filter(|_| view.video.is_none()).map(|id| (id, view.page));
        let near = |k: &(u64, usize)| cur.is_some_and(|(id, p)| k.0 == id && thumb_near(k.1, p));
        self.render.previews.retain(|k, _| near(k));
        self.render.thumb_jpg.retain(|k, _| near(k));
        if self.net.connected {
            return;
        }
        let ppt = self.session.show.as_ref().filter(|s| s.is_ppt()).and_then(|s| {
            let dir = self.session.items.iter().find(|i| i.id == s.id)?.slides.clone()?;
            Some((s.id, s.page, s.pages, dir))
        });
        if let Some((id, page, pages, dir)) = ppt {
            // Текущий, следующий, предыдущий — в порядке важности.
            for k in [Some((id, page)), Some((id, page + 1)), page.checked_sub(1).map(|p| (id, p))].into_iter().flatten() {
                if k.1 < pages && !self.render.previews.contains_key(&k) && !self.render.thumb_busy.contains(&k) && !self.render.thumb_failed.contains(&k) {
                    // Картинки ещё нет — мост сохранит её и сообщит (`PptEvent::Slide`), тогда и прочитаем.
                    let file = dir.join(format!("{}.jpg", k.1 + 1));
                    if file.is_file() {
                        self.render.thumb_busy.insert(k);
                        let ctx = self.ctx.clone();
                        render::load_thumb(id, k.1, file, self.bus.tx.clone(), move || ctx.request_repaint());
                    }
                }
            }
        }
        if let Some(srv) = &self.net.server {
            let set = cur.map_or(Vec::new(), |(id, page)| {
                [page.checked_sub(1), Some(page), Some(page + 1)].into_iter().flatten().filter_map(|p| self.render.thumb_jpg.get(&(id, p)).map(|j| (id, p, j.clone()))).collect()
            });
            srv.publish_thumbs(set);
        }
    }

    /// Держим в памяти только страницы рядом с текущей: PREFETCH_AHEAD вперёд и пару назад.
    /// Центр видимой части — не дальше, чем позволяет край слайда (иначе сдвиг «копился» бы за краем).
    pub(crate) fn clamp_center(&mut self) {
        let v = self.slide_view();
        if let Some(s) = &mut self.session.show {
            s.center = ((v[0] + v[2]) / 2.0, (v[1] + v[3]) / 2.0);
        }
    }

    pub(crate) fn trim_pages(&mut self, id: u64, cur: usize) {
        self.render.textures.retain(|k, _| k.id == id && k.page + 2 >= cur && k.page <= cur + PREFETCH_AHEAD);
    }

    pub(crate) fn reset_pages(&mut self, drop_last: bool) {
        self.render.engine.cancel();
        self.render.textures.clear();
        self.render.failed.clear();
        self.render.render_error = None;
        if drop_last {
            self.render.last_tex = None;
        }
    }

    /// Список хранит только сервер, и у каждого порта свой файл: копии программы на одном
    /// компьютере (клиенты, второй сервер) работают из той же папки и не должны мешать друг другу.
    pub(crate) fn list_path(&self) -> PathBuf {
        self.work_dir.join(format!("list_{}.json", self.cfg.port.trim()))
    }

    /// Список плеера — рядом, в своём файле.
    pub(crate) fn audio_path(&self) -> PathBuf {
        self.work_dir.join(format!("audio_{}.json", self.cfg.port.trim()))
    }

    /// Сохранить список (порядок, имена, файлы) — он переживает перезапуск программы и сбой.
    pub(crate) fn save_list(&mut self) {
        if !self.net.server_online {
            return;
        }
        let list: Vec<SavedItem> = self.session.items.iter().map(|i| SavedItem { name: i.name.clone(), src: i.src.clone(), repeat: i.repeat }).collect();
        let audio: Vec<SavedItem> = self.player.engine.tracks.iter().map(|t| SavedItem { name: t.name.clone(), src: t.src.clone(), repeat: false }).collect();
        let (list_path, audio_path) = (self.list_path(), self.audio_path());
        for (list, path, saved) in [(list, list_path, &mut self.session.saved_list), (audio, audio_path, &mut self.player.saved_audio)] {
            let Ok(text) = serde_json::to_string_pretty(&list) else { continue };
            if text == *saved {
                continue;
            }
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Err(e) = std::fs::create_dir_all(&self.work_dir) {
                jlog!("Не удалось создать папку списка: {e}");
                self.ui.status = format!("Не удалось сохранить список ({name}): {e}");
                continue;
            }
            // Через временный файл: при сбое посреди записи старый список останется целым.
            let tmp = path.with_extension("json.tmp");
            match std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &path)) {
                Ok(()) => *saved = text,
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    jlog!("Не удалось сохранить список {name}: {e}");
                    self.ui.status = format!("Не удалось сохранить список ({name}): {e}. Проверьте свободное место на диске.");
                }
            }
        }
    }

    /// Восстановить список при запуске сервера. Файлы, которых больше нет, пропускаются; файлы
    /// в рабочей папке, на которые не ссылается ни один список (недокачанные при сбое), удаляются.
    pub(crate) fn load_list(&mut self, ctx: &egui::Context) {
        // list.json — файл первой сборки с сохранением списка (до раздельных файлов по портам).
        let list: Vec<SavedItem> = match std::fs::read_to_string(self.list_path())
            .or_else(|_| std::fs::read_to_string(self.work_dir.join("list.json")))
        {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(v) => v,
                Err(e) => {
                    jlog!("Список не прочитан: {e} — файлы в рабочей папке не удаляем");
                    self.ui.status = "Список не прочитан (повреждён) — файлы не удалялись.".into();
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let audio: Vec<SavedItem> = match std::fs::read_to_string(self.audio_path()) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                jlog!("Список плеера не прочитан: {e} — файлы в рабочей папке не удаляем");
                self.ui.status = "Список плеера не прочитан (повреждён) — файлы не удалялись.".into();
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        let is_list = |name: &str| name.starts_with("list_") || name.starts_with("list.json") || name.starts_with("audio_");
        let mut keep: HashSet<PathBuf> = HashSet::new();
        let mut corrupt = false;
        if let Ok(dir) = std::fs::read_dir(&self.work_dir) {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if is_list(&name) && name.ends_with(".json") {
                    // Повреждённый файл списка — не повод удалять чужие файлы: уборку отменяем.
                    match std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str::<Vec<SavedItem>>(&s).ok()) {
                        Some(other) => keep.extend(other.into_iter().map(|i| i.src)),
                        None => {
                            corrupt = true;
                            jlog!("Файл списка {name} не прочитан — уборка файлов отменена");
                        }
                    }
                }
            }
        }
        if corrupt {
            if !self.ui.status.contains("повреждён") {
                self.ui.status = "Один из файлов списка повреждён — файлы в рабочей папке не удалялись.".into();
            }
        } else {
            if let Ok(dir) = std::fs::read_dir(&self.work_dir) {
                for e in dir.flatten() {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    if p.is_file() && !is_list(&name) && !keep.contains(&p) {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
            // Картинки слайдов файлов, которых нет ни в одном списке, тоже не нужны.
            let used: HashSet<PathBuf> = keep.iter().map(|p| self.slides_dir(p)).collect();
            if let Ok(dir) = std::fs::read_dir(self.work_dir.join(SLIDES_DIR)) {
                for e in dir.flatten() {
                    if !used.contains(&e.path()) {
                        let _ = std::fs::remove_dir_all(e.path());
                    }
                }
            }
        }
        let mut missing = 0;
        for it in list.into_iter().chain(audio) {
            if it.src.is_file() {
                let before = self.session.items.len();
                self.add_local(it.src, Some(it.name), ctx);
                if self.session.items.len() > before {
                    if let Some(last) = self.session.items.last_mut() {
                        last.repeat = it.repeat;
                    }
                }
            } else {
                missing += 1;
            }
        }
        if !self.session.items.is_empty() || !self.player.engine.tracks.is_empty() {
            self.ui.status = format!("Список восстановлен (файлов: {}", self.session.items.len() + self.player.engine.tracks.len());
            if missing > 0 {
                self.ui.status += &format!(", не найдено: {missing}");
            }
            self.ui.status += ")";
        }
    }

    /// Удаляем только то, что сами создали в рабочей папке (загруженное и сконвертированное).
    pub(crate) fn delete_files(&self, it: &Item) {
        for p in [Some(&it.src), it.pdf.as_ref()].into_iter().flatten() {
            if p.starts_with(&self.work_dir) {
                let _ = std::fs::remove_file(p);
            }
        }
        // Картинки слайдов — если этот же файл не остался в списке ещё раз.
        if let Some(dir) = &it.slides {
            if !self.session.items.iter().any(|i| i.slides.as_ref() == Some(dir)) {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    /// Папка для слайдов PPTX в картинках: своя для каждого файла (по пути, размеру и времени
    /// изменения). Картинки переживают перезапуск — PowerPoint второй раз их не делает.
    pub(crate) fn slides_dir(&self, src: &Path) -> PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        if let Ok(m) = std::fs::metadata(src) {
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
        self.work_dir.join(SLIDES_DIR).join(format!("{:016x}", h.finish()))
    }

    pub(crate) fn add_local(&mut self, path: PathBuf, name: Option<String>, ctx: &egui::Context) {
        self.add_local_hashed(path, name, None, ctx);
    }

    pub(crate) fn add_local_hashed(&mut self, path: PathBuf, name: Option<String>, sha256: Option<String>, ctx: &egui::Context) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        // Звук — в плеер, а не в список презентаций.
        if AUDIO_EXTS.contains(&ext.as_str()) {
            let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            let id = self.player.engine.add(path.clone(), name);
            if let Some(hash) = sha256 {
                self.player.engine.set_hash(id, hash);
            } else {
                self.hash_file(id, true, path, ctx);
            }
            self.session.dirty = true;
            return;
        }
        let kind = match ext.as_str() {
            "pdf" => "PDF",
            e if background::EXTS.contains(&e) => KIND_IMAGE,
            "pptx" | "ppt" | "ppsx" | "pps" => "PPTX",
            e if VIDEO_EXTS.contains(&e) => "ВИДЕО",
            _ => {
                self.ui.status = format!("Формат .{ext} не поддерживается (нужен PDF, PPTX, картинка, видео или музыка)");
                return;
            }
        };
        let id = self.session.next_id;
        self.session.next_id += 1;
        let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let slides = (kind == "PPTX").then(|| self.slides_dir(&path));
        let hash = sha256.unwrap_or_default();
        let need_hash = hash.is_empty();
        self.session.items.push(Item { id, name, kind: kind.into(), src: path.clone(), pdf: None, pages: 0, status: Status::Preparing, slides, repeat: false, sha256: hash, linked: Vec::new() });
        if need_hash {
            self.hash_file(id, false, path.clone(), ctx);
        }
        if kind == "PPTX" {
            // PowerPoint запускаем заранее (скрыто) — к показу он уже будет готов.
            self.ppt.host.prewarm();
        }
        let ctx = ctx.clone();
        self.render.engine.prepare(id, path, self.bus.tx.clone(), move || ctx.request_repaint());
        self.session.dirty = true;
    }

    fn hash_file(&self, id: u64, audio: bool, path: PathBuf, ctx: &egui::Context) {
        let (out, ctx) = (self.bus.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = net::sha256_file_blocking(&path);
            let _ = out.send(Out::FileHash { id, audio, result });
            ctx.request_repaint();
        });
    }

    /// Добавление файлов: клиент отправляет их на сервер, иначе добавляем к себе.
    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        for p in paths {
            if self.net.connected {
                // Основной отправляется сразу; резервный планировщик получит хеш и
                // использует этот оригинал либо потоково скачает файл с основного.
                self.note_local_upload(&p);
                if let Some(c) = &self.net.client {
                    c.send(CliReq::Upload(p.clone()));
                }
            } else {
                self.add_local(p, None, ctx);
            }
        }
    }

    // ------------------------------------------------------------ события

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(out) = self.bus.rx.try_recv() {
            match out {
                Out::Prepared { id, result, linked } => {
                    if let Some(it) = self.session.items.iter_mut().find(|i| i.id == id) {
                        match result {
                            Ok((pdf, pages)) => {
                                it.pdf = pdf;
                                it.pages = pages;
                                it.status = Status::Ready;
                            }
                            Err(e) => {
                                jlog!("Файл «{}» не подготовлен: {e}", it.name);
                                it.status = Status::Error(e);
                            }
                        }
                        // Видео по ссылке — предупредить сразу, при загрузке, а не на мероприятии.
                        if !linked.is_empty() {
                            jlog!("В «{}» видео по ссылке, файлов нет: {}", it.name, linked.join(", "));
                            self.ui.status = format!("Внимание: в «{}» {} — их не будет на экране. Вставьте видео в саму презентацию", it.name, linked_text(&linked));
                        }
                        it.linked = linked;
                        self.session.dirty = true;
                    }
                }
                Out::FileHash { id, audio, result } => match result {
                    Ok(hash) => {
                        if audio {
                            self.player.engine.set_hash(id, hash);
                        } else if let Some(item) = self.session.items.iter_mut().find(|i| i.id == id) {
                            item.sha256 = hash;
                        }
                        self.session.dirty = true;
                    }
                    Err(e) => jlog!("Не удалось вычислить SHA-256 материала ID {id}: {e}"),
                },
                Out::BackgroundHash { gen, result } if gen == self.stage.bg_hash_gen => match result {
                    Ok(hash) => {
                        self.stage.background_sha256 = hash;
                        self.session.dirty = true;
                    }
                    Err(e) => jlog!("Не удалось вычислить SHA-256 фона: {e}"),
                },
                Out::BackgroundHash { .. } => {}
                Out::Ppt { gen, ev } => {
                    if self.session.show.as_ref().is_some_and(|s| s.gen == gen) {
                        // Позиция без изменений и сохранённые слайды рассылки не требуют.
                        self.session.dirty |= !matches!(ev, ppt::PptEvent::Pos(..) | ppt::PptEvent::Slide(_));
                        match ev {
                            ppt::PptEvent::Ready(total, hwnd) => {
                                jlog!("PowerPoint: показ готов, слайдов {total}");
                                self.ui.status.clear();
                                if let Some(s) = &mut self.session.show {
                                    s.pages = total.max(1);
                                    if let ShowKind::Ppt(p) = &mut s.kind {
                                        p.phase = PptPhase::Ready(Instant::now());
                                        p.hwnd = hwnd;
                                    }
                                }
                            }
                            ppt::PptEvent::Pos(cur, total) => {
                                if let Some(s) = &mut self.session.show {
                                    let (page, pages) = (cur.saturating_sub(1), total.max(1));
                                    self.session.dirty |= (s.page, s.pages) != (page, pages);
                                    if page != s.page {
                                        (s.zoom, s.center) = (1.0, (0.5, 0.5));
                                    }
                                    (s.page, s.pages) = (page, pages);
                                }
                            }
                            // Мост сохранил слайд картинкой — превью может его прочитать.
                            ppt::PptEvent::Slide(n) => {
                                if let Some(s) = &self.session.show {
                                    self.render.thumb_failed.remove(&(s.id, n.saturating_sub(1)));
                                }
                            }
                            // Крупная картинка слайда сохранена — читаем её.
                            ppt::PptEvent::Zoom(n) => {
                                if let Some(path) = self.ppt_zoom_file(n.saturating_sub(1)) {
                                    let c = ctx.clone();
                                    render::load_ppt_zoom(gen, n.saturating_sub(1), path, self.bus.tx.clone(), move || c.request_repaint());
                                }
                            }
                            ppt::PptEvent::Media(slide, list) => {
                                if let Some(ShowKind::Ppt(p)) = self.session.show.as_mut().map(|s| &mut s.kind) {
                                    p.media = (slide, list);
                                }
                                self.session.dirty = true;
                            }
                            ppt::PptEvent::ZoomFailed(e) => {
                                if let Some(ShowKind::Ppt(p)) = self.session.show.as_mut().map(|s| &mut s.kind) {
                                    p.zoom_busy = None;
                                }
                                self.ui.status = format!("PowerPoint: не удалось увеличить слайд: {e}");
                            }
                            ppt::PptEvent::Ended => {
                                jlog!("PowerPoint: показ закончился (закрыт в PowerPoint)");
                                self.close_show();
                            }
                            ppt::PptEvent::Error(e) => {
                                self.close_show();
                                self.ui.status = format!("PowerPoint: {e}");
                            }
                        }
                    }
                }
                Out::PptZoom { gen, page, image } => {
                    if let Some(s) = self.session.show.as_mut().filter(|s| s.gen == gen) {
                        if let ShowKind::Ppt(p) = &mut s.kind {
                            p.zoom_busy = None;
                            match image {
                                Ok(img) => p.zoom_img = Some((page, ctx.load_texture("ppt_zoom", img, egui::TextureOptions::LINEAR))),
                                Err(e) => self.ui.status = format!("PowerPoint: не удалось прочитать увеличенный слайд: {e}"),
                            }
                            self.session.dirty = true;
                        }
                    }
                }
                Out::ShowEsc => self.esc_press(),
                Out::Image { gen, result } => {
                    if let Some(s) = self.session.show.as_mut().filter(|s| s.gen == gen) {
                        match result {
                            Ok(frames) if !frames.is_empty() => s.kind = ShowKind::Image(Some(background::Background::new(ctx, frames))),
                            Ok(_) => {}
                            Err(e) => self.ui.status = format!("Картинка: {e}"),
                        }
                    }
                }
                Out::Background { gen, result } => {
                    if gen == self.stage.bg_gen {
                        match result {
                            Ok(frames) if !frames.is_empty() => self.stage.bg = Some(background::Background::new(ctx, frames)),
                            Ok(_) => {}
                            Err(e) => self.ui.status = format!("Фон: {e}"),
                        }
                    }
                }
                Out::Audio(ev) => {
                    self.session.dirty |= self.player.engine.on_event(ev);
                    if let Some(m) = self.player.engine.message.take() {
                        self.ui.status = m;
                        self.session.dirty = true;
                    }
                }
                Out::Health(h) => self.net.local_health = Some(h),
                Out::Video { gen, ev } => {
                    let Some(s) = self.session.show.as_mut().filter(|s| s.gen == gen) else { continue };
                    let ShowKind::Video(v) = &mut s.kind else { continue };
                    match ev {
                        video::VideoEvent::Ready(dur) => {
                            v.state = VideoState::Armed;
                            v.dur = dur;
                            self.session.dirty = true;
                        }
                        video::VideoEvent::Pos { pos, dur, playing } => {
                            let state = match v.state {
                                VideoState::Loading | VideoState::Armed => v.state,
                                _ if playing => VideoState::Playing,
                                _ => VideoState::Paused,
                            };
                            // Рассылаем клиентам только смену секунды или состояния.
                            if pos as u32 != v.pos as u32 || state != v.state || dur as u32 != v.dur as u32 {
                                self.session.dirty = true;
                            }
                            (v.pos, v.dur, v.state) = (pos, dur, state);
                        }
                        // Доиграло — на экране фон, а видео остаётся загруженным, в начале:
                        // пробел или «Старт» запускают его снова сразу. Закрыть — «Закрыть показ».
                        video::VideoEvent::Ended => {
                            (v.state, v.pos) = (VideoState::Armed, 0.0);
                            self.ui.status = "Видео доиграло — снова готово к запуску (пробел или «Старт»)".into();
                            self.session.dirty = true;
                        }
                        video::VideoEvent::Error(e) => {
                            self.close_show();
                            self.ui.status = format!("Видео: {e}");
                            self.session.dirty = true;
                        }
                    }
                }
                Out::Page { key, image } => {
                    let cur = self.session.show.as_ref().filter(|s| s.id == key.id).map(|s| s.page);
                    // Страница, до которой уже не долистать в пределах кеша, не нужна.
                    if let Some(cur) = cur.filter(|&c| key.page + 2 >= c && key.page <= c + PREFETCH_AHEAD) {
                        let tex = ctx.load_texture(format!("p{}_{}", key.id, key.page), image, egui::TextureOptions::LINEAR);
                        self.render.textures.insert(key, tex);
                        self.trim_pages(key.id, cur);
                    }
                }
                Out::PageErr { key, msg } => {
                    self.render.failed.insert(key);
                    if self.session.show.as_ref().is_some_and(|s| s.id == key.id && s.page == key.page) {
                        self.render.render_error = Some(msg);
                    }
                }
                Out::Thumb { id, page, image, jpg } => {
                    self.render.thumb_busy.remove(&(id, page));
                    // Пока миниатюра готовилась, могли перелистнуть — ненужную не держим.
                    if self.session.show.as_ref().is_some_and(|s| s.id == id && thumb_near(page, s.page)) {
                        let tex = ctx.load_texture(format!("t{id}_{page}"), image, egui::TextureOptions::LINEAR);
                        self.render.previews.insert((id, page), tex);
                        self.render.thumb_jpg.insert((id, page), Arc::new(jpg));
                    }
                }
                Out::ThumbErr { id, page } => {
                    self.render.thumb_busy.remove(&(id, page));
                    self.render.thumb_failed.insert((id, page));
                }
            }
        }

        while let Ok(ev) = self.net.srv_rx.try_recv() {
            match ev {
                SrvEvent::Started => {
                    self.net.server_online = true;
                    // Окно стало сервером: «Показать курсор» мог остаться включённым
                    // с другого сеанса этого окна — сбрасываем, как при запуске программы.
                    self.reset_show_cursor();
                    // Сервер восстанавливает свой список (если в окне ещё ничего нет).
                    if self.session.items.is_empty() && self.player.engine.tracks.is_empty() {
                        self.load_list(ctx);
                    }
                    if !self.cfg.background.is_empty() && self.stage.background_sha256.is_empty() {
                        if let Some(path) = background::chosen() {
                            self.stage.bg_hash_gen += 1;
                            let (out, ctx_hash, gen) = (self.bus.tx.clone(), ctx.clone(), self.stage.bg_hash_gen);
                            std::thread::spawn(move || {
                                let result = net::sha256_file_blocking(&path);
                                let _ = out.send(Out::BackgroundHash { gen, result });
                                ctx_hash.request_repaint();
                            });
                        }
                    }
                    // Файлы из `--add` — после восстановления списка (иначе он не восстановился бы).
                    let add = std::mem::take(&mut self.session.pending_add);
                    self.add_files(add, ctx);
                    self.session.dirty = true;
                    self.start_collector();
                    self.stage.visible = true; // на мониторе показа сервера сразу выводим фон
                    self.ui.net_status = format!("Сервер запущен на порту {}", self.cfg.port);
                    self.session.dirty = true;
                }
                SrvEvent::Failed(e) => {
                    self.net.server = None;
                    self.net.server_online = false;
                    self.ui.net_status = format!("Не удалось запустить сервер: {e}");
                }
                SrvEvent::Clients(n) => {
                    jlog!("Клиентов подключено: {n}");
                    self.net.clients = n;
                }
                SrvEvent::Hello { version } => {
                    let ours = env!("CARGO_PKG_VERSION");
                    jlog!("Подключился клиент, версия {}", if version.is_empty() { "старая (без номера)" } else { &version });
                    if version != ours {
                        let v = if version.is_empty() { "старой версии".to_string() } else { format!("версии {version}") };
                        self.ui.status = format!("Подключился клиент {v}, здесь {ours} — обновите программу, иначе часть кнопок не работает");
                    }
                }
                SrvEvent::Cmd(cmd) => {
                    if self.net.server.is_some() {
                        self.apply(cmd);
                    }
                }
                SrvEvent::Background { name, path, sha256 } => {
                    if self.net.server.is_some() {
                        self.set_background_hashed(&path, &name, Some(sha256));
                    }
                    let _ = std::fs::remove_file(&path); // копия уже в папке настроек
                }
                SrvEvent::File { name, path, sha256 } => {
                    if self.net.server.is_some() {
                        self.ui.status = format!("Получен файл: {name}");
                        self.add_local_hashed(path, Some(name), Some(sha256), ctx);
                    }
                }
                SrvEvent::Download { target, reply } => {
                    let _ = reply.send(self.registered_download(&target));
                }
            }
        }

        while let Ok(ev) = self.net.cli_rx.try_recv() {
            match ev {
                CliEvent::Rtt(ms) => {
                    self.net.rtt = Some(ms);
                    self.net.remote_live = true;
                    self.net.last_seen = Some(Instant::now());
                }
                CliEvent::Health(h) => {
                    self.net.remote_health = Some(h);
                    self.net.remote_live = true;
                    self.net.last_seen = Some(Instant::now());
                    self.net.health_at = self.net.last_seen;
                }
                CliEvent::Connected => {
                    (self.net.remote_health, self.net.rtt, self.net.remote_live, self.net.health_at, self.net.lost) = (None, None, false, None, None);
                    self.net.reconnect = None;
                    // Файлы из `--add` — на сервер (и на резерв).
                    let add = std::mem::take(&mut self.session.pending_add);
                    if !add.is_empty() {
                        self.net.connected = true;
                        self.add_files(add, ctx);
                    }
                    self.net.last_seen = Some(Instant::now());
                    self.net.connected = true;
                    self.close_show();
                    self.render.previews.clear(); // номера элементов у сервера свои
                    self.ui.net_status = format!("Подключено к {}:{}", self.cfg.ip, self.cfg.port);
                    self.ui.status.clear();
                    self.remember_server();
                    if let Some(switch) = self.net.switching.take() {
                        self.stop_reserve();
                        upsert_server(&mut self.cfg.servers, switch.old_primary.clone());
                        self.cfg.reserve = switch.old_primary.key();
                        self.save_cfg();
                        if switch.hot {
                            self.net.resume = None;
                            self.ui.status = if switch.synced {
                                "Переключение завершено: текущий показ на резерве не открывался заново".into()
                            } else {
                                "Управление переключено на резерв. Он был рассинхронизирован — проверьте показ вручную".into()
                            };
                        }
                    } else {
                        self.net.reserve.recovery_done = false;
                        self.net.reserve.recovery_open = None;
                        self.net.reserve.accept_commands = false;
                        self.net.reserve.route_error = None;
                    }
                }
                CliEvent::Closed(reason) => {
                    // Обрыв не по нашей команде (пустая причина — мы отключились сами) — тревога
                    // и автопереподключение. Неудачная попытка — следующая через RECONNECT_EVERY.
                    let retrying = self.net.reconnect.is_some();
                    if (self.net.connected || retrying) && !reason.is_empty() {
                        if self.net.connected {
                            self.net.lost = Some(reason.clone());
                        }
                        let attempt = self.net.reconnect.map_or(0, |(n, _)| n);
                        self.net.reconnect = (attempt < RECONNECT_TRIES && reason != "Неверный пароль").then(|| (attempt, Instant::now() + RECONNECT_EVERY));
                    }
                    (self.net.remote_health, self.net.rtt, self.net.remote_live, self.net.last_seen, self.net.health_at) = (None, None, false, None, None);
                    self.net.connected = false;
                    self.net.client = None;
                    self.net.remote = StateMsg::default();
                    self.render.previews.clear();
                    (self.ui.got_state, self.ui.version_hidden) = (false, false);
                    self.ui.net_status = if reason.is_empty() { "Отключено".into() } else { reason };
                }
                CliEvent::State(s) => {
                    self.net.last_seen = Some(Instant::now());
                    self.stage.remote_at = Instant::now();
                    if s.message != self.net.remote.message {
                        self.ui.status = s.message.clone();
                    }
                    if !self.ui.got_state {
                        self.ui.got_state = true;
                        let ours = env!("CARGO_PKG_VERSION");
                        if s.version != ours {
                            jlog!("Версия сервера {} не совпадает с этой ({ours})", if s.version.is_empty() { "старая (без номера)" } else { &s.version });
                        }
                    }
                    if self.net.remote.pdf_engine != s.pdf_engine {
                        self.render.previews.clear();
                    }
                    self.net.last_remote = s.clone();
                    self.net.remote = s;
                    self.session.last_show = self.net.remote.active.and_then(|id| self.net.remote.items.iter().find(|i| i.id == id)).map(|it| (it.name.clone(), self.net.remote.page));
                    self.continue_resume();
                }
                CliEvent::Progress { name, sent, total } => {
                    // Пока идёт передача файла, пинги ждут своей очереди — это не молчание сервера.
                    self.net.last_seen = Some(Instant::now());
                    let pct = if total > 0 { sent * 100 / total } else { 100 };
                    self.ui.status = format!("Отправка «{name}»: {pct}%");
                }
                CliEvent::UploadOk { name, sha256 } => {
                    self.note_uploaded(&name, &sha256);
                    self.ui.status = format!("Файл «{name}» передан на сервер");
                }
                CliEvent::UploadErr { name, msg } => self.ui.status = format!("Не удалось передать «{name}»: {msg}"),
                CliEvent::Thumb { id, page, image } => {
                    if self.net.connected && self.net.remote.active == Some(id) {
                        let tex = ctx.load_texture(format!("t{id}_{page}"), image, egui::TextureOptions::LINEAR);
                        self.render.previews.insert((id, page), tex);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ сеть
}

/// «2 видео по ссылке на файлы, которых нет на сервере (ролик.mp4 (слайд 3), …)».
pub(crate) fn linked_text(linked: &[String]) -> String {
    format!("{} видео по ссылке на файлы, которых нет на этом компьютере ({})", linked.len(), linked.join(", "))
}

#[cfg(test)]
#[path = "commands_flow_tests.rs"]
pub(crate) mod flow_tests;

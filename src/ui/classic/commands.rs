//! Команды и события: единая точка управления (`act` / `apply`), разбор событий потоков (`poll`),
//! список файлов (добавление, сохранение, восстановление), превью и увеличение слайда.

use crate::*;
use crate::application::commands::AppCommand;

/// Тип материала по нейтральному описанию `StateMsg`, включая удалённый
/// сервер. Основной источник — вид элемента, имя с расширением — запасной.
fn item_material_kind(item: &ItemInfo) -> Option<material::MaterialKind> {
    match item.kind.as_str() {
        "PPTX" => Some(material::MaterialKind::PowerPoint),
        "PDF" => Some(material::MaterialKind::Pdf),
        KIND_IMAGE => Some(material::MaterialKind::Image),
        "видео" => Some(material::MaterialKind::Video),
        _ => material::MaterialKind::from_name(&item.name)
    }
}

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
                })
                .collect(),
            active: self.session.show.as_ref().map(|s| s.id),
            page: self.session.show.as_ref().map_or(0, |s| s.page),
            pages: self.session.show.as_ref().map_or(0, |s| s.pages),
            message: self.ui.status.clone(),
            video: self.session.show.as_ref().and_then(Show::video).map(|v| VideoInfo { state: v.state, pos: v.pos as u32, dur: v.dur as u32 }),
            screen: self.stage.screen,
            timer: self.stage.timer.info(),
            audio: self.application.snapshot().audio.info.clone(),
            background: self.cfg.background.clone(),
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

    /// Доступность ◀/▶ для локального превью (главное окно и отдельное окно
    /// оператора). Native PowerPoint учитывает только достоверный шаг
    /// текущего слайда и поколения; устаревшие или неизвестные ClickIndex/
    /// ClickCount не считаются нулевыми. PDF и Raster сохраняют обычные
    /// границы страниц, изображению и видео стрелки не нужны.
    pub(crate) fn preview_navigation_availability(
        &self,
        view: &StateMsg
    ) -> material::NavigationAvailability {
        let Some(id) = view.active else {
            return material::NavigationAvailability::default();
        };
        let Some(item) = view.items.iter().find(|item| item.id == id) else {
            return material::NavigationAvailability::default();
        };
        let kind = item_material_kind(item);
        let slide = u32::try_from(view.page.saturating_add(1)).unwrap_or(u32::MAX);
        let total = u32::try_from(view.pages).ok().filter(|pages| *pages > 0);
        let step = match kind {
            Some(material::MaterialKind::PowerPoint) => {
                match self
                    .session
                    .show
                    .as_ref()
                    .filter(|_| !self.net.connected)
                    .filter(|show| show.id == id)
                {
                    Some(show) if matches!(show.kind, ShowKind::Ppt(_)) => {
                        match self.ppt.click {
                            Some(click)
                                if click.gen == show.gen
                                    && usize::try_from(click.slide).ok()
                                        == Some(view.page.saturating_add(1)) =>
                            {
                                match click.index {
                                    Some(index) => material::NavStep::At {
                                        index,
                                        count: click.count
                                    },
                                    None => material::NavStep::Unknown
                                }
                            }
                            _ => material::NavStep::Unknown
                        }
                    }
                    // Состояние удалённого сервера: локальный COM к нему
                    // не относится, шаг неизвестен.
                    _ => material::NavStep::Unknown
                }
            }
            _ => material::NavStep::Unsupported
        };
        material::navigation_availability(kind, slide, total, step)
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
        if self.fleet_group_takes_input() {
            match cmd {
                Cmd::Next => {
                    self.show_next();
                    return;
                }
                Cmd::Prev => {
                    self.show_prev();
                    return;
                }
                Cmd::GoTo { page } => {
                    if page == usize::MAX {
                        self.show_go_to_last();
                    } else if let Some(number) = u32::try_from(page).ok().and_then(|page| page.checked_add(1)) {
                        self.show_go_to(number);
                    } else {
                        self.ui.status = "Номер слайда вне допустимого диапазона".into();
                    }
                    return;
                }
                Cmd::Close => {
                    self.fleet_close_presentations();
                    return;
                }
                _ => {}
            }
        }
        if self.net.connected {
            if let Some(c) = &self.net.client {
                c.send(CliReq::Cmd(cmd));
            }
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
                let (pages, pdf, src, is_video, repeat) =
                    (it.pages, it.pdf.clone(), it.src.clone(), it.kind == "ВИДЕО", it.repeat);
                let is_image = it.kind == KIND_IMAGE;
                jlog!("Открыть «{}» ({}, {} стр.)", it.name, it.kind, it.pages);
                if !it.linked.is_empty() {
                    let warn = format!("В «{}» видео по ссылке на файлы, которых нет на этом компьютере — на экране их не будет: {}", it.name, it.linked.join(", "));
                    jlog!("{warn}");
                }
                let linked_warn = (!it.linked.is_empty()).then(|| format!("Внимание: в «{}» {} — их не будет на экране", it.name, linked_text(&it.linked)));
                // Classic — самостоятельный локальный показ. Операторский
                // runtime не должен делить с ним COM-документ и окно.
                let _ = self.application.submit(
                    crate::application::commands::AppCommand::Playback(
                        crate::application::playback::PlaybackCommand::CloseCurrent {
                            reason: "classic_open".into(),
                        },
                    ),
                );
                // Режим локального PowerPoint определяется до создания сцены:
                // оконному показу полноэкранный фон не нужен.
                let windowed_ppt = pdf.is_none()
                    && !is_image
                    && !is_video
                    && self.local_ppt_windowed();
                // Прежний показ закрываем: для обычного показа на экране
                // остаётся сцена с фоном, новый показ появится на ней.
                if !self.close_show() {
                    // Открытие начнётся после подтверждённого освобождения
                    // старого встроенного PowerPoint. Если Closing завис в
                    // неизвестном состоянии, явный Open запускает ограниченное
                    // восстановление вместо бесконечного отказа.
                    self.ppt.pending_open = Some(id);
                    self.request_ppt_runtime_recovery(false);
                    return;
                }
                // Предпросмотр миниатюр привязываем к открываемому материалу
                // до запуска показа, чтобы кэш успел подготовиться.
                if !is_video && !is_image {
                    self.preview_select_intent(Some(id));
                }
                self.stage.esc_at = None;
                if windowed_ppt {
                    self.stage.visible = false;
                    self.stage.sent = None;
                    self.stage.bg_shown = false;
                    self.ctx.send_viewport_cmd_to(
                        egui::ViewportId::from_hash_of("stage"),
                        egui::ViewportCommand::Visible(false),
                    );
                } else {
                    self.stage.visible = true;
                    self.scene_set_local(Screen::Background);
                }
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
                        ShowKind::Video(VideoShow {
                            player,
                            hwnd: None,
                            state: VideoState::Loading,
                            phase: crate::fleet::protocol::VideoPhase::Preparing,
                            pos: 0.0,
                            dur: 0.0,
                            muted_desired: false,
                            muted_confirmed: None,
                            mute_error: None,
                            playback_error: None,
                        })
                    }
                    None => {
                        // Сам PowerPoint запускает координатор PptPhase: только после
                        // подтверждённой готовности фона и главного окна.
                        ShowKind::Ppt(PptShow {
                            phase: PptPhase::PreparingBackground,
                            hwnd: 0,
                            zoom_img: None,
                            zoom_busy: None,
                            zoom_up: false,
                            media: (0, Vec::new()),
                        })
                    }
                };
                self.session.show = Some(Show { id, page: 0, pages, kind, gen: self.session.show_gen, opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5) });
                if self.show.active().is_none() {
                    self.queue_material_command(
                        crate::application::material_runtime::MaterialCommand::SetActiveMaterial {
                            id: Some(id),
                        },
                    );
                }
                // При переходе с PPTX окно PowerPoint может остаться поверх сцены.
                // Новая PDF-сцена должна повторно запросить фокус у своего viewport,
                // даже если окно сцены уже существовало до переключения.
                if self.session.show.as_ref().is_some_and(|s| matches!(&s.kind, ShowKind::Pdf(_))) {
                    self.stage.sent = None;
                    self.ppt.focus = PptFocus::Unknown;
                    self.ppt.focus_candidate = None;
                    self.ppt.focus_restore_deadline = None;
                    self.ppt.focus_stable_since = None;
                }
                // Новый показ PowerPoint начинает запуск с чистого состояния фокуса:
                // старые сроки восстановления не должны активировать новое окно.
                if self.session.show.as_ref().is_some_and(Show::is_ppt) {
                    self.ppt.focus = PptFocus::Unknown;
                    self.ppt.focus_candidate = None;
                    self.ppt.focus_restore_deadline = None;
                    self.ppt.focus_stable_since = None;
                    self.ppt.activation_in_flight = None;
                    self.ppt.auto_attempts = 0;
                    self.ppt.lost_since = None;
                    self.ppt.focus_ok_since = None;
                    self.ppt.auto_defer = None;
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
                let screen = match cmd {
                    Cmd::Clock => Screen::Clock,
                    Cmd::Timer => Screen::Timer,
                    _ => Screen::Background,
                };
                self.scene_set_local(screen);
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
                use crate::application::audio::AudioCommand;
                let command = match &c {
                    Cmd::AudioPlay { id } => AudioCommand::Play { id: *id },
                    Cmd::AudioInsert { id } => AudioCommand::Insert { id: *id },
                    Cmd::AudioEndInsert => AudioCommand::EndInsert,
                    Cmd::AudioToggle => AudioCommand::Toggle,
                    Cmd::AudioStop => AudioCommand::Stop,
                    Cmd::AudioNext => AudioCommand::Next,
                    Cmd::AudioPrev => AudioCommand::Prev,
                    Cmd::AudioSeek { secs } => AudioCommand::Seek { secs: *secs },
                    Cmd::AudioMode { list, repeat } => AudioCommand::SetMode {
                        list: *list,
                        repeat: *repeat,
                    },
                    Cmd::AudioVolume { volume } => AudioCommand::SetVolume {
                        volume: (*volume).min(100),
                    },
                    Cmd::AudioRemove { id } => AudioCommand::Remove { id: *id },
                    Cmd::AudioMove { id, up } => AudioCommand::Move {
                        id: *id,
                        up: *up,
                    },
                    Cmd::AudioClear => AudioCommand::Clear,
                    _ => return,
                };
                let mode = matches!(&c, Cmd::AudioMode { .. } | Cmd::AudioVolume { .. });
                match self.application.submit(
                    crate::application::commands::AppCommand::Audio(command),
                ) {
                    crate::application::commands::CommandReply::Accepted { .. } => {}
                    crate::application::commands::CommandReply::Rejected(error) => {
                        self.ui.status = error.message;
                    }
                    other => self.ui.status = format!("Аудио: {other:?}"),
                }
                // Режим и громкость запоминаются; авторитетное состояние
                // списка находится в Application Runtime.
                if mode {
                    match c {
                        Cmd::AudioMode { list, repeat } => {
                            (self.cfg.audio_list, self.cfg.audio_repeat) = (list, repeat);
                        }
                        Cmd::AudioVolume { volume } => {
                            self.cfg.audio_volume = volume.min(100);
                        }
                        _ => {}
                    }
                    self.save_cfg();
                }
            }
            Cmd::BackgroundReset => {
                background::reset();
                self.cfg.background.clear();
                self.save_cfg();
                self.stage.bg_checked = false; // сцена перечитает фон
                self.ui.status = "Фон: стандартный".into();
            }
            Cmd::TimerSet { countdown, secs } => {
                self.scene_timer_set(countdown, secs);
            }
            Cmd::TimerRun { run } => {
                self.scene_timer_run(run);
            }
            Cmd::TimerReset => {
                self.scene_timer_reset();
            }
            Cmd::GoTo { page } => self.go(|s| page.min(s.pages.saturating_sub(1))),
            Cmd::Close => {
                self.close_show();
            }
            Cmd::Remove { id } => {
                if self.session.show.as_ref().is_some_and(|s| s.id == id)
                    && !self.close_show()
                {
                    return;
                }
                let Some(item) = self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == id)
                    .cloned()
                else {
                    return;
                };
                let identity = self
                    .material_identity
                    .get(id, &item.src)
                    .map(|identity| identity.sha256);
                if !self.apply_material_command(
                    crate::application::material_runtime::MaterialCommand::RemoveMaterial { id },
                ) {
                    return;
                }
                let raster = self.application.snapshot().raster.clone();
                if raster.prepare_item == Some(id) || raster.item_id == Some(id) {
                    let _ = self.application.submit(
                        crate::application::commands::AppCommand::Raster(
                            crate::application::raster::RasterCommand::Cancel,
                        ),
                    );
                }
                self.raster.remove_item(
                    id,
                    &mut self.preview,
                    Some(&self.application),
                );
                self.thumbnail_prep_remove_item(id, identity.as_deref());
                self.delete_files(&item);
            }
            Cmd::Zoom { step } if self.zoomable() && self.ppt.closing.is_none() => {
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
            Cmd::Pan { dx, dy } if self.zoomable() && self.ppt.closing.is_none() => {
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
            Cmd::RestoreFocus
                if self.ppt.closing.is_none() =>
            {
                self.apply(if self.show_uses_stage_focus() { Cmd::RestoreStageFocus } else { Cmd::RestorePptFocus });
            }
            Cmd::RestorePptFocus
                if self.ppt.closing.is_none() =>
            {
                self.restore_ppt_focus(false)
            }
            Cmd::RestoreFocus | Cmd::RestorePptFocus => {}
            Cmd::RestoreStageFocus if self.ppt.closing.is_none() => {
                let stage_active = self.show_uses_stage_focus();
                if stage_active {
                    self.ppt.focus = PptFocus::Restoring { window: "окно показа".into() };
                    self.ppt.focus_restore_deadline = Some(Instant::now() + Duration::from_secs(2));
                    self.ppt.focus_stable_since = None;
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
            Cmd::RestoreStageFocus => {}
            Cmd::PptMedia { id, action } => {
                if self.ppt.closing.is_none()
                    && self.session.show.as_ref().is_some_and(Show::is_ppt)
                {
                    let a = match action {
                        MediaAction::Play => "play",
                        MediaAction::Pause => "pause",
                        MediaAction::Resume => "resume",
                        MediaAction::Stop => "stop",
                        MediaAction::Restart => "restart",
                    };
                    self.ppt.host.media(a, id);
                }
            }
            Cmd::VideoRepeat { id, on } => {
                if self.apply_material_command(
                    crate::application::material_runtime::MaterialCommand::SetRepeat {
                        id,
                        repeat: on,
                    },
                ) {
                    // Видео уже открыто — повтор меняется сразу, без перезапуска.
                    if let Some(ShowKind::Video(v)) = self
                        .session
                        .show
                        .as_ref()
                        .filter(|s| s.id == id)
                        .map(|s| &s.kind)
                    {
                        v.player.set_repeat(on);
                    }
                }
            }
            Cmd::Move { id, up } => {
                self.apply_material_command(
                    crate::application::material_runtime::MaterialCommand::MoveMaterial { id, up },
                );
            }
            Cmd::Clear => {
                if !self.close_show() {
                    return;
                }
                let items: Vec<Item> = self.session.items.clone();
                let identities: Vec<(u64, Option<String>)> = items
                    .iter()
                    .map(|item| {
                        (
                            item.id,
                            self.material_identity
                                .get(item.id, &item.src)
                                .map(|identity| identity.sha256),
                        )
                    })
                    .collect();
                if !self.apply_material_command(
                    crate::application::material_runtime::MaterialCommand::ClearMaterials,
                ) {
                    return;
                }
                for item in items {
                    self.raster.remove_item(
                        item.id,
                        &mut self.preview,
                        Some(&self.application),
                    );
                    self.delete_files(&item);
                }
                for (id, sha) in identities {
                    self.thumbnail_prep_remove_item(id, sha.as_deref());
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

    /// Закрывает показ. Возвращает false, если новый материал нельзя начинать:
    /// прежний локальный PowerPoint ещё не подтвердил освобождение.
    pub(crate) fn close_show(&mut self) -> bool {
        if self.ppt.closing.is_some() {
            // Повторный Close идемпотентен, но новый материал начинать нельзя
            // до подтверждённого освобождения старого runtime.
            self.ui.status = "PowerPoint закрывается".into();
            return false;
        }
        self.finalize_show_close();
        true
    }

    /// Завершить подтверждённое закрытие локального PowerPoint и выполнить
    /// отложенный Open. Не содержит host/detach-механизмов.
    pub(crate) fn finish_ppt_close(&mut self, gen: u64) -> bool {
        if self
            .ppt
            .closing
            .as_ref()
            .is_none_or(|closing| closing.gen != gen)
        {
            return false;
        }
        self.ppt.closing = None;
        self.ppt.closed_gens.insert(gen);
        self.finalize_show_close();
        if let Some(id) = self.ppt.pending_open.take() {
            if !self
                .show
                .active()
                .is_some_and(|active| active.closing)
            {
                self.apply(Cmd::Open { id });
            }
        }
        true
    }

    /// Ограниченный запрос восстановления застрявшего Closing. Вызывается
    /// явным Open/«Восстановить показ», а не бесконечным таймером.
    pub(crate) fn request_ppt_runtime_recovery(&mut self, force: bool) -> bool {
        let Some(closing) = self.ppt.closing.as_ref() else {
            return false;
        };
        let now = Instant::now();
        if !force
            && closing
                .recovery_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(2))
        {
            return false;
        }
        let gen = closing.gen;
        let Some(path) = closing.path.clone() else {
            self.ui.status =
                "PowerPoint: не удалось восстановить закрытие — неизвестен путь документа".into();
            return false;
        };
        if let Some(closing) = self.ppt.closing.as_mut() {
            closing.recovery_at = Some(now);
        }
        match self.ppt.host.recover_generation(gen, &path) {
            Ok(()) => {
                self.ui.status =
                    "PowerPoint оператора: запрошено безопасное восстановление после ошибки закрытия"
                        .into();
                crate::jlog!(
                    "[PptRuntime] RECOVERY_REQUESTED gen={gen} file={}",
                    path.display()
                );
                true
            }
            Err(error) => {
                self.ui.status = format!("PowerPoint: восстановление недоступно: {error}");
                crate::jlog!("[PptRuntime] RECOVERY_REJECTED gen={gen} reason={error}");
                false
            }
        }
    }

    /// Ограниченный повтор COM Close. Не трогает геометрию/фокус; после
    /// исчерпания попыток состояние остаётся Closing.
    pub(crate) fn ppt_close_tick(&mut self, now: Instant) {
        let Some((gen, retry_at, attempts, started)) = self
            .ppt
            .closing
            .as_ref()
            .map(|closing| {
                (
                    closing.gen,
                    closing.retry_at,
                    closing.attempts,
                    closing.started,
                )
            })
        else {
            return;
        };
        if self.session.show.as_ref().is_none_or(|show| show.gen != gen) {
            self.ppt.closing = None;
            return;
        }
        if retry_at.is_none_or(|retry_at| now >= retry_at) {
            if attempts < 3 {
                if let Some(closing) = self.ppt.closing.as_mut() {
                    closing.attempts = closing.attempts.saturating_add(1);
                    closing.retry_at = None;
                }
                self.ppt.host.close_generation(gen);
                crate::jlog!("[PptRuntime] CLOSE_COM_SENT gen={gen} retry={}", attempts + 1);
            } else if retry_at.is_none() {
                if let Some(closing) = self.ppt.closing.as_mut() {
                    closing.retry_at = Some(now + Duration::from_secs(30));
                }
                self.ui.status =
                    "PowerPoint не подтвердил закрытие; ожидается освобождение".into();
                crate::jlog!(
                    "[PptRuntime] CLEANUP_FAILED gen={gen} elapsed={}ms reason=close_not_confirmed",
                    started.elapsed().as_millis()
                );
            }
        }
    }

    /// Завершение уже освобождённого показа: прежняя логика close_show без detach.
    fn finalize_show_close(&mut self) {
        if let Some(s) = self.session.show.take() {
            if s.is_ppt() {
                // Сцена лежит прямо под слайд-шоу, поэтому при его закрытии сразу виден фон.
                self.ppt.host.close_generation(s.gen);
                // Незавершённая активация относилась к закрытому показу: признак занятости
                // снимаем, новый показ получит своё поколение и свой request_id.
                self.ppt.activation_in_flight = None;
                // Показа больше нет: горячая клавиша Esc не должна считать его своим.
                ppt::set_show_hwnd(0);
                // Окно слайд-шоу исчезло — сцена должна заново забрать фокус.
                self.stage.sent = None;
                self.ctx.request_repaint();
            } else if matches!(s.kind, ShowKind::Video(_)) {
                // Независимое локальное видео удерживаем до Closed: пока HWND
                // жив, сцена остаётся под ним.
                let ShowKind::Video(v) = s.kind else { unreachable!() };
                let already_closed = v.phase == crate::fleet::protocol::VideoPhase::Closed;
                v.player.close();
                self.local_video_closing.push((s.gen, v.hwnd, v.player));
                if already_closed {
                    self.local_video_closed(s.gen);
                }
            }
            self.ppt.goto_in_flight = None;
            self.ppt.pos = None;
            self.ppt.click = None;
            if self.show.active().is_none() {
                self.queue_material_command(
                    crate::application::material_runtime::MaterialCommand::SetActiveMaterial {
                        id: None,
                    },
                );
            }
        }
        self.ui.goto_buf.clear();
        self.render.thumb_failed.clear();
        self.stage.esc_at = None;
        self.stage.esc_held = false;
        self.ppt.auto_attempts = 0;
        self.ppt.lost_since = None;
        self.ppt.focus_ok_since = None;
        self.ppt.auto_defer = None;
        self.reset_pages(true);
    }

    /// Единственный координатор запуска PowerPoint: один этап за тик, следующий
    /// разрешается только после подтверждения предыдущего. Все переходы привязаны
    /// к generation показа, чтобы запоздавшие события старого показа ничего не меняли.
    pub(crate) fn tick_ppt(&mut self, ctx: &egui::Context) {
        let Some((gen, opened, phase, id, hwnd)) = self.session.show.as_ref().and_then(|s| match &s.kind {
            ShowKind::Ppt(p) => Some((s.gen, s.opened, p.phase, s.id, p.hwnd)),
            _ => None,
        }) else { return };
        let now = Instant::now();
        let input = LaunchInput {
            now,
            opened,
            background_ready: self.ppt_background_ready(opened),
            minimize_needed: self.ppt_minimize_needed(),
            main_minimized: ppt::main_window_minimized(self.stage.main_hwnd),
            slideshow_ready: ppt::slideshow_window_valid(hwnd),
            focus_ok: matches!(ppt::probe_focus(hwnd, false), ppt::FocusProbe::Focused),
            background_hold_ok: opened.elapsed() >= SWITCH_BG,
        };
        match launch_step(phase, input) {
            LaunchStep::Wait(ms) => ctx.request_repaint_after(Duration::from_millis(ms)),
            LaunchStep::Idle => {}
            LaunchStep::RequestMinimize => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(true));
                self.stage.main_minimized = true;
                jlog!(
                    "[PptLaunch] gen={gen} BackgroundReady elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                jlog!(
                    "[PptLaunch] gen={gen} MainWindowMinimizeRequested elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                self.set_ppt_phase(gen, PptPhase::WaitingMainWindow(Instant::now()));
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            LaunchStep::StartPowerPoint => {
                if matches!(phase, PptPhase::PreparingBackground) {
                    jlog!(
                        "[PptLaunch] gen={gen} BackgroundReady elapsed={}ms",
                        opened.elapsed().as_millis()
                    );
                } else {
                    jlog!(
                        "[PptLaunch] gen={gen} MainWindowMinimized confirmed={} elapsed={}ms",
                        input.main_minimized,
                        opened.elapsed().as_millis()
                    );
                }
                self.start_ppt_launch(ctx, gen, id, opened);
            }
            LaunchStep::PositionSlideshow => {
                if hwnd == 0 {
                    self.ppt_fail(gen, "WaitingSlideshow", "нет HWND окна показа");
                    return;
                }
                let target = if self.local_ppt_windowed() { None } else { display::target(&self.cfg.monitor).map(|m| m.rect) };
                if let Some(rect) = target {
                    display::fit_hwnd(hwnd, rect, 0);
                }
                // Оконный/Native показ не скрывается: только опускается за
                // сцену до подтверждённого Reveal.
                ppt::hide_slideshow(hwnd);
                ppt::set_show_hwnd(hwnd);
                jlog!(
                    "[PptLaunch] gen={gen} SlideshowReady hwnd={hwnd:#x} elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                jlog!(
                    "[PptLaunch] gen={gen} PositionReady hwnd={hwnd:#x} elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                self.set_ppt_phase(gen, PptPhase::Revealing(Instant::now()));
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            LaunchStep::Reveal => {
                let target = if self.local_ppt_windowed() { None } else { display::target(&self.cfg.monitor).map(|m| m.rect) };
                // Финальный порядок окон — один раз, без активации клавиатуры.
                if let Err(error) = self.ppt.host.reveal_windows(gen, hwnd, target) {
                    let since = match phase {
                        PptPhase::Revealing(since) | PptPhase::RestoreReveal(since) => Some(since),
                        _ => None,
                    };
                    if let Some(delay) = since.and_then(|since| reveal_retry_delay(since.elapsed())) {
                        // Временно невидимое окно не считаем потерянным:
                        // ограниченная серия повторов, затем обычная ошибка.
                        jlog!(
                            "[PptLaunch] gen={gen} RevealRetry hwnd={hwnd:#x} reason={error}"
                        );
                        ctx.request_repaint_after(delay);
                        return;
                    }
                    self.ppt_fail(gen, "Reveal", &format!("окно показа не подтверждено: {error}"));
                    return;
                }
                jlog!(
                    "[PptLaunch] gen={gen} Revealed hwnd={hwnd:#x} elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                // Дальше — только подтверждаемая COM-активация; Win32 до ответа нельзя.
                let stage = if matches!(phase, PptPhase::RestoreReveal(_)) { "restore" } else { "launch" };
                if !self.request_com_activation(gen, opened, stage) {
                    // COM занят предыдущей операцией: не ждём и не запускаем Win32.
                    // Показ уже выведен на экран; остаётся честное состояние фокуса.
                    self.set_ppt_phase(gen, PptPhase::Shown);
                    self.update_ppt_focus(PptFocus::RestoreFailed {
                        window: "PowerPoint: предыдущая активация ещё выполняется".into(),
                    });
                    jlog!(
                        "[PptLaunch] gen={gen} Shown elapsed={}ms focus_unconfirmed=true com_busy=true",
                        opened.elapsed().as_millis()
                    );
                }
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            LaunchStep::ComActivationTimeout => {
                let (request_id, since) = match phase {
                    PptPhase::WaitingComActivation { request_id, since } => (request_id, since),
                    _ => (0, now),
                };
                // Вызов COM технически не отменяем и Win32 параллельно не запускаем.
                jlog!(
                    "[PptLaunch] gen={gen} ComActivationTimeout request={request_id} waited={}ms still_running=true",
                    since.elapsed().as_millis()
                );
                if self.ppt.auto_attempts > 0 {
                    jlog!("[Focus] AutoRestoreFailed gen={gen} reason=com_timeout");
                }
                self.update_ppt_focus(PptFocus::RestoreFailed {
                    window: "PowerPoint: COM-активация не завершилась".into(),
                });
                self.set_ppt_phase(gen, PptPhase::Shown);
                jlog!(
                    "[PptLaunch] gen={gen} Shown elapsed={}ms focus_unconfirmed=true",
                    opened.elapsed().as_millis()
                );
            }
            LaunchStep::ActivateFocus => {
                // Повторные попытки — только здесь, в координаторе.
                ppt::request_focus(hwnd);
                let since = match phase {
                    PptPhase::ActivatingFocus { since, .. } => since,
                    _ => now,
                };
                self.set_ppt_phase(gen, PptPhase::ActivatingFocus { since, next: now + FOCUS_RETRY });
                ctx.request_repaint_after(FOCUS_RETRY);
            }
            LaunchStep::ConfirmFocus => {
                self.update_ppt_focus(PptFocus::Ok);
                self.set_ppt_phase(gen, PptPhase::Shown);
                self.ui.status.clear();
                jlog!(
                    "[PptLaunch] gen={gen} KeyboardReady hwnd={hwnd:#x} {}",
                    ppt::focus_diagnostics(hwnd)
                );
                jlog!(
                    "[PptLaunch] gen={gen} FocusConfirmed elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                jlog!(
                    "[PptLaunch] gen={gen} Shown elapsed={}ms",
                    opened.elapsed().as_millis()
                );
            }
            LaunchStep::Fail(reason) => {
                // hwnd уже был подтверждён на этапе WaitingSlideshow; если окно
                // закроется, мост пришлёт Ended и показ вернётся на фон.
                if matches!(phase, PptPhase::ActivatingFocus { .. }) && hwnd != 0 {
                    // Показ уже виден: не выбрасываем оператора на фон из-за того,
                    // что Windows не подтвердила клавиатурную цель. Честно показываем
                    // состояние и оставляем кнопку «Фокус».
                    jlog!(
                        "[PptLaunch] gen={gen} FocusFailed hwnd={hwnd:#x} reason={reason} {}",
                        ppt::focus_diagnostics(hwnd)
                    );
                    if self.ppt.auto_attempts > 0 {
                        jlog!("[Focus] AutoRestoreFailed gen={gen} reason=focus_unconfirmed");
                    }
                    let window = match &self.ppt.focus {
                        PptFocus::Lost { window } | PptFocus::RestoreFailed { window } => window.clone(),
                        _ => "PowerPoint".into(),
                    };
                    self.update_ppt_focus(PptFocus::RestoreFailed { window });
                    self.set_ppt_phase(gen, PptPhase::Shown);
                    jlog!(
                        "[PptLaunch] gen={gen} Shown elapsed={}ms focus_unconfirmed=true",
                        opened.elapsed().as_millis()
                    );
                } else {
                    self.ppt_fail(gen, phase.label(), reason);
                }
            }
        }
        self.tick_ppt_zoom();
    }

    /// Фон действительно готов: окно сцены существует, видимо, кадр отрисован
    /// и (если задан фон) картинка фона уже на экране. Встроенному PowerPoint
    /// фоновая сцена не нужна и не должна блокировать запуск.
    fn ppt_background_ready(&self, opened: Instant) -> bool {
        if !crate::local_ppt_background_required(self.local_ppt_runtime_windowed()) {
            return true;
        }
        if !self.stage.visible || self.stage.sent.is_none() || !ppt::stage_window_ready() {
            return false;
        }
        if self.cfg.background.trim().is_empty() {
            return true;
        }
        // Фон не загрузился (нет файла) — не держим показ бесконечно.
        self.stage.bg_shown || (self.stage.bg.is_none() && opened.elapsed() >= Duration::from_millis(900))
    }

    /// Сворачивать главное окно нужно только если оно на мониторе показа.
    fn ppt_minimize_needed(&self) -> bool {
        self.stage.visible
            && !self.net.connected
            && !self.local_ppt_runtime_windowed()
            && display::target(&self.cfg.monitor)
                .is_some_and(|m| display::window_on(self.stage.main_hwnd, m.rect))
    }

    /// Переход разрешён, только если показ всё ещё тот же (generation совпал).
    fn set_ppt_phase(&mut self, gen: u64, phase: PptPhase) {
        if let Some(s) = self.session.show.as_mut().filter(|s| s.gen == gen) {
            if let ShowKind::Ppt(p) = &mut s.kind {
                p.phase = phase;
            }
        }
    }

    fn next_activate_request(&mut self) -> u64 {
        self.ppt.activate_seq = self.ppt.activate_seq.wrapping_add(1).max(1);
        self.ppt.activate_seq
    }

    /// Один подтверждаемый COM-запрос активации. До `ActivateCompleted` координатор
    /// не запускает Win32-активацию и не отправляет второй запрос. Возвращает `false`,
    /// если COM занят предыдущей операцией (тогда ничего не отправлено и не запущено).
    fn request_com_activation(&mut self, gen: u64, opened: Instant, stage: &str) -> bool {
        if let Some(in_flight) = self.ppt.activation_in_flight {
            jlog!(
                "[PptLaunch] gen={gen} ActivationBusy request={in_flight} stage={stage}"
            );
            return false;
        }
        let request_id = self.next_activate_request();
        match self.ppt.host.activate(gen, request_id) {
            Ok(()) => {
                self.ppt.activation_in_flight = Some(request_id);
                jlog!(
                    "[PptLaunch] gen={gen} ComActivationRequested request={request_id} stage={stage} elapsed={}ms",
                    opened.elapsed().as_millis()
                );
                self.set_ppt_phase(
                    gen,
                    PptPhase::WaitingComActivation { request_id, since: Instant::now() },
                );
                true
            }
            Err(e) => {
                // Запрос даже не поставлен в очередь: COM-вызова нет, Win32 безопасен.
                self.ppt.activation_in_flight = None;
                jlog!(
                    "[PptLaunch] gen={gen} ComActivationFailed request={request_id} stage={stage} reason={e}"
                );
                let now = Instant::now();
                self.set_ppt_phase(gen, PptPhase::ActivatingFocus { since: now, next: now });
                jlog!(
                    "[PptLaunch] gen={gen} Win32ActivationRequested request={request_id} fallback=true"
                );
                true
            }
        }
    }

    /// Ручное или автоматическое восстановление фокуса PowerPoint — одна и та же
    /// подтверждаемая последовательность. При занятом COM ничего не отправляем
    /// и Win32 не запускаем.
    fn restore_ppt_focus(&mut self, auto: bool) {
        if let Some(request_id) = self.ppt.activation_in_flight {
            if auto {
                self.log_auto_defer("com_busy");
            } else {
                jlog!("[PptLaunch] ActivationBusy request={request_id} manual=true");
                self.ui.status = "PowerPoint ещё выполняет предыдущую операцию активации".into();
            }
            return;
        }
        let info = self.session.show.as_ref().and_then(|s| match &s.kind {
            ShowKind::Ppt(p) if p.phase == PptPhase::Shown && s.zoom <= 1.0 && p.hwnd != 0 => Some((s.gen, s.opened)),
            _ => None,
        });
        let Some((gen, opened)) = info else {
            if auto {
                self.log_auto_defer("not_shown");
            } else {
                let busy = self.session.show.as_ref().is_some_and(|s| {
                    matches!(&s.kind, ShowKind::Ppt(p) if matches!(p.phase, PptPhase::WaitingComActivation { .. } | PptPhase::ActivatingFocus { .. }))
                });
                self.ui.status = if busy {
                    "Активация PowerPoint уже выполняется".into()
                } else {
                    "Фокус недоступен: слайд-шоу PowerPoint не готово или увеличено".into()
                };
            }
            return;
        };
        let window = match &self.ppt.focus {
            PptFocus::Lost { window } | PptFocus::RestoreFailed { window } => window.clone(),
            _ => "другое окно".into(),
        };
        self.ppt.focus = PptFocus::Restoring { window };
        self.ppt.focus_stable_since = None;
        self.ppt.focus_candidate = None;
        self.ppt.focus_polled = Instant::now();
        if !auto {
            jlog!("Оператор запросил восстановление фокуса PowerPoint");
        }
        if !self.request_com_activation(gen, opened, if auto { "auto" } else { "manual" }) {
            self.update_ppt_focus(PptFocus::RestoreFailed {
                window: "PowerPoint: предыдущая активация ещё выполняется".into(),
            });
            if auto {
                self.log_auto_defer("com_busy");
            }
        }
    }

    /// Полноэкранный показ в состоянии, когда автоматическое восстановление уместно.
    pub(crate) fn show_auto_focus_eligible(&self) -> bool {
        if self.ppt.closing.is_some()
            || self.local_ppt_runtime_windowed()
            || !self.stage.visible
            || !self.stage.auto_focus_allowed()
        {
            return false;
        }
        let Some(s) = &self.session.show else { return false };
        match &s.kind {
            ShowKind::Ppt(p) => p.phase == PptPhase::Shown && s.zoom <= 1.0,
            ShowKind::Pdf(_) | ShowKind::Image(_) => s.zoom <= 1.0,
            ShowKind::Video(v) => matches!(v.state, VideoState::Armed | VideoState::Playing | VideoState::Paused) && s.zoom <= 1.0,
        }
    }

    /// Не повторять одну и ту же причину отсрочки на каждом опросе.
    fn log_auto_defer(&mut self, reason: &'static str) {
        if self.ppt.auto_defer != Some(reason) {
            self.ppt.auto_defer = Some(reason);
            let gen = self.session.show.as_ref().map_or(0, |s| s.gen);
            jlog!("[Focus] AutoRestoreDeferred gen={gen} reason={reason}");
        }
    }

    /// Полноэкранный показ потерял фокус — одна ограниченная попытка восстановления.
    fn maybe_auto_restore(&mut self, now: Instant, title: &str) {
        #[cfg(test)]
        let own = self.ppt.auto_foreground_override.unwrap_or_else(ppt::foreground_is_own_process);
        #[cfg(not(test))]
        let own = ppt::foreground_is_own_process();
        self.maybe_auto_restore_with(now, title, own);
    }

    fn maybe_auto_restore_with(&mut self, _now: Instant, title: &str, own_foreground: bool) {
        let gen = self.session.show.as_ref().map_or(0, |s| s.gen);
        let decision = auto_focus_decision(AutoFocusContext {
            windowed: self.local_ppt_windowed(),
            eligible: self.show_auto_focus_eligible(),
            com_busy: self.ppt.activation_in_flight.is_some(),
            restoring: self.ppt.focus_restore_deadline.is_some()
                || matches!(self.ppt.focus, PptFocus::Restoring { .. }),
            own_foreground,
            attempts: self.ppt.auto_attempts,
        });
        match decision {
            AutoFocusDecision::Deferred(reason) => self.log_auto_defer(reason),
            AutoFocusDecision::Failed => {
                if !matches!(self.ppt.focus, PptFocus::RestoreFailed { .. }) {
                    jlog!("[Focus] AutoRestoreFailed gen={gen} reason=attempts");
                    self.update_ppt_focus(PptFocus::RestoreFailed { window: title.to_string() });
                }
            }
            AutoFocusDecision::Request => {
                self.ppt.auto_defer = None;
                self.ppt.auto_attempts = self.ppt.auto_attempts.saturating_add(1);
                jlog!(
                    "[Focus] AutoRestoreRequested gen={gen} attempt={} mode=fullscreen",
                    self.ppt.auto_attempts
                );
                if self.show_uses_stage_focus() {
                    self.apply(Cmd::RestoreStageFocus);
                } else {
                    self.restore_ppt_focus(true);
                }
            }
        }
    }

    /// Этап 3: открыть файл в уже подготовленном COM-мосте.
    fn start_ppt_launch(&mut self, ctx: &egui::Context, gen: u64, id: u64, opened: Instant) {
        // Сначала уступаем COM локальному показу: документ предпросмотра
        // закрывается до Open, чтобы не мешать слайд-шоу.
        self.preview_pause_for_local_show(ctx);
        // Сворачивание главного окна не должно спрятать и фон.
        if !self.local_ppt_windowed() && !self.ppt_background_ready(opened) {
            self.ppt_fail(gen, "WaitingMainWindow", "фоновая сцена пропала");
            return;
        }
        let item = self.session.items.iter().find(|i| i.id == id);
        let Some(path) = item.map(|i| i.src.clone()) else {
            self.ppt_fail(gen, "PreparingPowerPoint", "файл больше не найден в списке");
            return;
        };
        let slides = item.and_then(|i| i.slides.clone());
        let name = item.map(|i| i.name.clone()).unwrap_or_default();
        let windowed = self.local_ppt_windowed();
        self.thumbnail_prep_pause_ppt_for_main_show();
        let monitor = if self.cfg.monitor.is_empty() || windowed {
            String::new()
        } else {
            display::target(&self.cfg.monitor).map(|m| m.device).unwrap_or_default()
        };
        match self.ppt.host.open(gen, &path, windowed, &monitor, slides.as_deref(), THUMB_W) {
            Ok(()) => {
                self.ppt.opened_gens.insert(gen);
                self.ui.status = format!("Открытие в PowerPoint: «{name}»…");
                jlog!(
                    "[PptLaunch] gen={gen} ComReady elapsed={}ms file={} monitor={monitor}",
                    opened.elapsed().as_millis(),
                    path.display()
                );
                self.set_ppt_phase(gen, PptPhase::PreparingPowerPoint);
            }
            Err(e) => self.ppt_fail(gen, "PreparingPowerPoint", &e),
        }
    }

    /// Ошибка этапа: вернуться на фон и объяснить причину.
    fn ppt_fail(&mut self, gen: u64, stage: &str, reason: &str) {
        jlog!("[PptLaunch] gen={gen} Failed stage={stage} reason={reason}");
        if self.session.show.as_ref().is_none_or(|s| s.gen != gen) {
            return;
        }
        let opened = self.session.show.as_ref().map(|s| s.opened);
        if let Some(opened) = opened {
            jlog!(
                "[PptLaunch] gen={gen} Failed elapsed={}ms",
                opened.elapsed().as_millis()
            );
        }
        if stage == "PreparingPowerPoint" && reason.contains("не отвечает") {
            self.ppt.host.restart();
            self.ui.status = "PowerPoint не отвечает — он перезапущен, откройте презентацию ещё раз".into();
        } else {
            self.ui.status = format!("PowerPoint: {reason}. Остаёмся на фоне.");
        }
        self.close_show();
        self.session.dirty = true;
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
        if self.ppt.closing.is_some() {
            self.ppt.focus_candidate = None;
            self.ppt.focus_restore_deadline = None;
            self.ppt.focus_stable_since = None;
            self.ppt.lost_since = None;
            self.ppt.focus_ok_since = None;
            self.ppt.auto_attempts = 0;
            self.ppt.auto_defer = None;
            return;
        }
        if self.session.show.is_none() {
            self.ppt.focus_candidate = None;
            self.ppt.focus_restore_deadline = None;
            self.ppt.focus_stable_since = None;
            self.ppt.lost_since = None;
            self.ppt.focus_ok_since = None;
            self.ppt.auto_attempts = 0;
            self.ppt.auto_defer = None;
            self.update_ppt_focus(PptFocus::Unknown);
            return;
        }
        // Пока координатор ведёт подтверждаемую активацию, фоновый опрос не
        // вмешивается: иначе он мог бы запустить конкурирующую Win32-активацию.
        let activating = self.session.show.as_ref().is_some_and(|s| {
            matches!(&s.kind, ShowKind::Ppt(p) if matches!(p.phase, PptPhase::WaitingComActivation { .. } | PptPhase::ActivatingFocus { .. }))
        });
        if activating {
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }
        let now = Instant::now();
        let interval = Duration::from_millis(if self.ppt.focus_restore_deadline.is_some() || self.ppt.focus_candidate.is_some() { 200 } else { 500 });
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
        let probe = ppt::probe_focus(hwnd, stage_target);
        self.handle_focus_probe(probe, now, hwnd, stage_target);
        ctx.request_repaint_after(interval);
    }

    fn handle_focus_probe(&mut self, probe: ppt::FocusProbe, now: Instant, hwnd: isize, stage_target: bool) {
        if matches!(&probe, ppt::FocusProbe::Focused) {
            self.ppt.focus_candidate = None;
            self.ppt.lost_since = None;
            self.ppt.auto_defer = None;
            let ok_since = *self.ppt.focus_ok_since.get_or_insert(now);
            if now.saturating_duration_since(ok_since) >= FOCUS_OK_RESET {
                self.ppt.auto_attempts = 0;
            }
            if self.ppt.focus_restore_deadline.is_some() {
                // Не считаем первый успешный замер окончательным: сцена может
                // запоздало вернуть себе фокус. Нужна короткая стабильность.
                let since = *self.ppt.focus_stable_since.get_or_insert(now);
                if now.saturating_duration_since(since) < Duration::from_millis(300) {
                    return;
                }
            }
            self.ppt.focus_stable_since = None;
            self.ppt.focus_restore_deadline = None;
            self.update_ppt_focus(PptFocus::Ok);
        } else if let Some(deadline) = self.ppt.focus_restore_deadline {
            self.ppt.focus_ok_since = None;
            self.ppt.focus_stable_since = None;
            if now >= deadline {
                self.ppt.focus_restore_deadline = None;
                let window = match &self.ppt.focus {
                    PptFocus::Restoring { window } => window.clone(),
                    _ => "другое окно".into(),
                };
                if self.ppt.auto_attempts > 0 {
                    let gen = self.session.show.as_ref().map_or(0, |s| s.gen);
                    jlog!("[Focus] AutoRestoreFailed gen={gen} reason=timeout");
                }
                self.update_ppt_focus(PptFocus::RestoreFailed { window });
            } else if stage_target {
                // Повторные Win32-попытки — только для сцены/видео. PowerPoint
                // восстанавливает координатор PptLaunch с подтверждением COM.
                ppt::request_focus(hwnd);
                if let Some(video) = self.session.show.as_ref().and_then(Show::video) {
                    video.player.raise();
                }
            }
        } else {
            self.ppt.focus_ok_since = None;
            match probe {
                ppt::FocusProbe::Away { hwnd: front, title } => {
                    if self.ppt.focus_candidate == Some(front) {
                        // Потеря подтверждается только спустя короткий интервал:
                        // случайное переключение окон не запускает активацию.
                        let since = *self.ppt.lost_since.get_or_insert(now);
                        if now.saturating_duration_since(since) < FOCUS_LOST_CONFIRM {
                            return;
                        }
                        // Не сбрасываем неудачную попытку, пока окно не вернуло фокус.
                        if !matches!(self.ppt.focus, PptFocus::Lost { .. } | PptFocus::RestoreFailed { .. }) {
                            self.update_ppt_focus(PptFocus::Lost { window: title.clone() });
                        }
                        if !matches!(self.ppt.focus, PptFocus::RestoreFailed { .. }) {
                            self.maybe_auto_restore(now, &title);
                        }
                    } else {
                        self.ppt.focus_candidate = Some(front);
                        self.ppt.lost_since = Some(now);
                    }
                }
                ppt::FocusProbe::Unknown => {
                    self.ppt.focus_candidate = None;
                    self.ppt.lost_since = None;
                    self.update_ppt_focus(PptFocus::Unknown);
                }
                ppt::FocusProbe::Focused => {}
            }
        }
    }

    fn update_ppt_focus(&mut self, state: PptFocus) {
        if self.ppt.focus != state {
            match &state {
                PptFocus::Lost { window } => {
                    jlog!("Окно показа потеряло фокус: {window}");
                    let gen = self.session.show.as_ref().map_or(0, |s| s.gen);
                    let mode = if self.local_ppt_windowed() { "windowed" } else { "fullscreen" };
                    jlog!("[Focus] Lost gen={gen} mode={mode}");
                }
                PptFocus::RestoreFailed { .. } => jlog!("Не удалось восстановить фокус окна показа"),
                PptFocus::Ok if matches!(&self.ppt.focus, PptFocus::Lost { .. } | PptFocus::Restoring { .. } | PptFocus::RestoreFailed { .. }) => {
                    jlog!("Фокус окна показа восстановлен");
                    if self.ppt.auto_attempts > 0 {
                        let gen = self.session.show.as_ref().map_or(0, |s| s.gen);
                        jlog!("[Focus] AutoRestoreCompleted gen={gen} result=ok");
                    }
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
            p.phase = PptPhase::RestoreReveal(Instant::now());
        }
        p.zoom_up = on;
    }

    /// Сделать картинку фоном сцены (на сервере и в автономном режиме).
    pub(crate) fn set_background(&mut self, path: &Path, name: &str) {
        match background::set(path) {
            Ok(()) => {
                self.cfg.background = name.to_string();
                self.save_cfg();
                self.stage.bg_checked = false; // сцена перечитает фон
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
            if let Some(c) = &self.net.client {
                c.send(CliReq::UploadBackground(path.clone()));
            }
            if let Some(m) = self.mirror_uploader() {
                m.send_background(path);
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
    #[cfg(test)]
    pub(crate) fn save_list(&mut self) {
        self.save_list_legacy();
    }

    #[cfg(not(test))]
    pub(crate) fn save_list(&mut self) {
        // Материалы сохраняет application runtime (autosave/ShutdownBarrier);
        // GUI сохраняет только прежний аудиоплеер.
        self.save_audio_list();
    }

    #[cfg(test)]
    fn save_list_legacy(&mut self) {
        let list: Vec<SavedItem> = self
            .session
            .items
            .iter()
            .map(|item| SavedItem {
                name: item.name.clone(),
                src: item.src.clone(),
                repeat: item.repeat,
            })
            .collect();
        let path = self.list_path();
        if let Ok(text) = serde_json::to_string_pretty(&list) {
            if std::fs::create_dir_all(&self.work_dir).is_ok() {
                let tmp = path.with_extension("json.tmp");
                if std::fs::write(&tmp, text)
                    .and_then(|_| std::fs::rename(&tmp, &path))
                    .is_err()
                {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
        self.save_audio_list();
    }

    fn save_audio_list(&mut self) {
        let snapshot = self.application.snapshot();
        let audio: Vec<SavedItem> = snapshot
            .audio
            .tracks
            .iter()
            .map(|track| SavedItem {
                name: track.name.clone(),
                src: track.src.clone(),
                repeat: false,
            })
            .collect();
        let Ok(text) = serde_json::to_string_pretty(&audio) else { return };
        if text == self.player.saved_audio {
            return;
        }
        let path = self.audio_path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Err(error) = std::fs::create_dir_all(&self.work_dir) {
            self.ui.status = format!("Не удалось сохранить список ({name}): {error}");
            return;
        }
        let tmp = path.with_extension("json.tmp");
        match std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &path)) {
            Ok(()) => self.player.saved_audio = text,
            Err(error) => {
                let _ = std::fs::remove_file(&tmp);
                self.ui.status = format!(
                    "Не удалось сохранить список ({name}): {error}. Проверьте свободное место на диске."
                );
            }
        }
    }

    /// Восстановить список при запуске сервера.
    ///
    /// Материалы читает application runtime; GUI восстанавливает только прежний
    /// аудиоплеер. Ничего в рабочей папке не удаляется.
    #[cfg(not(test))]
    pub(crate) fn load_list(&mut self, _ctx: &egui::Context) {
        self.load_audio_list();
        let reply = self
            .application
            .submit(AppCommand::Event(
                crate::application::material_runtime::EventCommand::Load {
                    path: self.list_path(),
                    fallback: Some(self.work_dir.join("list.json")),
                    slides_root: self.work_dir.join(SLIDES_DIR),
                },
            ));
        match reply {
            crate::application::commands::CommandReply::Accepted { .. } => {
                self.refresh_material_snapshot_from_runtime();
                if !self.material_snapshot.materials.is_empty() {
                    self.thumbnail_list_restored();
                }
                self.ui.status = format!(
                    "Список восстановлен (материалов: {})",
                    self.material_snapshot.len()
                );
            }
            crate::application::commands::CommandReply::Pending { .. } => {
                self.ui.status =
                    "Список материалов восстанавливается application runtime".into();
            }
            crate::application::commands::CommandReply::Rejected(error) => {
                self.ui.status =
                    format!("Список не прочитан; рабочее состояние сохранено: {}", error.message);
            }
            crate::application::commands::CommandReply::Cancelled { .. } => {
                self.ui.status = "Загрузка списка отменена shutdown".into();
            }
            other => {
                self.ui.status = format!("Загрузка списка: неожиданный ответ {other:?}");
            }
        }
    }

    fn load_audio_list(&mut self) {
        let path = self.audio_path();
        let audio: Vec<SavedItem> = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(audio) => audio,
                Err(error) => {
                    jlog!("Не удалось прочитать аудиосписок: {error}");
                    self.ui.status = "Аудиосписок не прочитан (повреждён).".into();
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let mut missing = 0usize;
        let mut tracks = Vec::new();
        for item in audio {
            if item.src.is_file() {
                tracks.push((item.src, item.name));
            } else {
                missing += 1;
            }
        }
        if !tracks.is_empty() {
            match self.application.submit(
                crate::application::commands::AppCommand::Audio(
                    crate::application::audio::AudioCommand::AddMany { tracks },
                ),
            ) {
                crate::application::commands::CommandReply::Accepted { .. } => {}
                crate::application::commands::CommandReply::Rejected(error) => {
                    self.ui.status = error.message;
                }
                other => self.ui.status = format!("Аудиосписок: {other:?}"),
            }
        }
        if missing > 0 {
            self.ui.status = format!("Аудиосписок: не найдено файлов: {missing}");
        }
    }

    #[cfg(test)]
    pub(crate) fn load_list(&mut self, ctx: &egui::Context) {
        self.load_list_legacy(ctx);
    }

    #[cfg(test)]
    fn load_list_legacy(&mut self, ctx: &egui::Context) {
        // list.json — файл первой сборки с сохранением списка (до раздельных файлов по портам).
        let mut list_restored = false;
        let list: Vec<SavedItem> = match std::fs::read_to_string(self.list_path())
            .or_else(|_| std::fs::read_to_string(self.work_dir.join("list.json")))
        {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(v) => {
                    list_restored = true;
                    v
                }
                Err(e) => {
                    jlog!("Список не прочитан: {e}");
                    self.ui.status = "Список не прочитан (повреждён).".into();
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let audio: Vec<SavedItem> = match std::fs::read_to_string(self.audio_path()) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                jlog!("Список плеера не прочитан: {e}");
                self.ui.status = "Список плеера не прочитан (повреждён).".into();
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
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
        let audio_tracks = self.application.snapshot().audio.tracks.len();
        if !self.session.items.is_empty() || audio_tracks != 0 {
            self.ui.status = format!(
                "Список восстановлен (файлов: {})",
                self.session.items.len() + audio_tracks
            );
            if missing > 0 {
                self.ui.status += &format!(", не найдено: {missing}");
            }
            self.ui.status += ")";
        }
        if list_restored {
            self.thumbnail_list_restored();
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
    #[cfg(test)]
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

    fn add_audio_track(&mut self, path: PathBuf, name: Option<String>) {
        let name = name.unwrap_or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        });
        match self.application.submit(
            crate::application::commands::AppCommand::Audio(
                crate::application::audio::AudioCommand::Add { src: path, name },
            ),
        ) {
            crate::application::commands::CommandReply::Accepted { .. } => {}
            crate::application::commands::CommandReply::Rejected(error) => {
                self.ui.status = error.message;
            }
            other => self.ui.status = format!("Аудио: {other:?}"),
        }
        self.session.dirty = true;
    }

    #[cfg(test)]
    pub(crate) fn add_local(&mut self, path: PathBuf, name: Option<String>, ctx: &egui::Context) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        // Звук — в плеер, а не в список презентаций.
        if AUDIO_EXTS.contains(&ext.as_str()) {
            let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            self.player.engine.add(path, name);
            self.session.dirty = true;
            return;
        }
        let kind = match material::MaterialKind::from_extension(&ext) {
            Some(material::MaterialKind::Pdf) => "PDF",
            Some(material::MaterialKind::Image) => KIND_IMAGE,
            Some(material::MaterialKind::PowerPoint) => "PPTX",
            Some(material::MaterialKind::Video) => "ВИДЕО",
            Some(material::MaterialKind::Audio) | None => {
                self.ui.status = format!("Формат .{ext} не поддерживается (нужен PDF, PPTX, картинка, видео или музыка)");
                return;
            }
        };
        let id = self.session.next_id;
        self.session.next_id += 1;
        let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let slides = (kind == "PPTX").then(|| self.slides_dir(&path));
        self.session.items.push(Item { id, name, kind: kind.into(), src: path.clone(), pdf: None, pages: 0, status: Status::Preparing, slides, repeat: false, linked: Vec::new() });
        if kind == "PPTX" {
            // PowerPoint запускаем заранее (скрыто) — к показу он уже будет готов.
            self.ppt.host.prewarm();
        }
        let ctx = ctx.clone();
        self.render.engine.prepare(id, path, self.bus.tx.clone(), move || ctx.request_repaint());
        self.session.dirty = true;
    }

    /// Добавление файлов: музыка идёт в существующий аудиоплеер, остальные
    /// материалы — прикладной команде списка.
    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>, _ctx: &egui::Context) {
        let mut materials = Vec::new();
        let mut audio = Vec::new();
        for path in paths {
            if self.net.connected {
                if let Some(client) = &self.net.client {
                    client.send(CliReq::Upload(path.clone()));
                }
                // Тот же файл — и на резервный сервер, чтобы на нём было всё для переключения.
                if let Some(mirror) = self.mirror_uploader() {
                    mirror.send(path);
                }
                continue;
            }
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if AUDIO_EXTS.contains(&extension.as_str()) {
                audio.push(path);
            } else {
                materials.push(crate::application::materials::NewMaterial {
                    path,
                    name: None,
                });
            }
        }
        for path in audio {
            self.add_audio_track(path, None);
        }
        if !materials.is_empty() {
            self.apply_material_command(
                crate::application::material_runtime::MaterialCommand::AddMaterials {
                    materials,
                    slides_root: self.work_dir.join(SLIDES_DIR),
                },
            );
        }
    }

    /// Отправить прикладную команду материалов и обновить read-only проекцию
    /// без ожидания следующего кадра. Список остаётся собственностью runtime.
    pub(crate) fn apply_material_command(
        &mut self,
        command: crate::application::material_runtime::MaterialCommand,
    ) -> bool {
        match self.application.submit(AppCommand::Material(command)) {
            crate::application::commands::CommandReply::Accepted { .. }
            | crate::application::commands::CommandReply::ShowAccepted { .. } => {
                self.refresh_material_snapshot_from_runtime();
                true
            }
            crate::application::commands::CommandReply::Pending { .. } => {
                self.ui.status =
                    "Команда материалов принята runtime; состояние обновится после подтверждения"
                        .into();
                false
            }
            crate::application::commands::CommandReply::Cancelled { .. } => {
                self.ui.status = "Команда материалов отменена shutdown".into();
                false
            }
            crate::application::commands::CommandReply::Rejected(error) => {
                self.ui.status = error.message;
                false
            }
            other => {
                self.ui.status = format!("Команда материалов: неожиданный ответ {other:?}");
                false
            }
        }
    }

    // ------------------------------------------------------------ события

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(out) = self.bus.rx.try_recv() {
            match out {
                Out::Prepared { id, result, linked } => {
                    if let Some((material_id, generation)) =
                        self.material_prep_workers.remove(&id)
                    {
                        if !linked.is_empty() {
                            jlog!(
                                "[Materials] prepared material={material_id} linked={}",
                                linked.join(", ")
                            );
                        }
                        self.queue_material_command(
                            crate::application::material_runtime::MaterialCommand::PreparationFinished {
                                id: material_id,
                                generation,
                                result,
                                linked,
                            },
                        );
                    } else {
                        // До перевода production-маршрута на MaterialService
                        // тесты могли запускать render.engine.prepare напрямую.
                        #[cfg(test)]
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
                            if !linked.is_empty() {
                                jlog!("В «{}» видео по ссылке, файлов нет: {}", it.name, linked.join(", "));
                                self.ui.status = format!("Внимание: в «{}» {} — их не будет на экране. Вставьте видео в саму презентацию", it.name, linked_text(&linked));
                            }
                            it.linked = linked;
                            self.session.dirty = true;
                        }
                        #[cfg(not(test))]
                        crate::jlog!("[Materials] orphan_preparation_result token={id}");
                    }
                }
                Out::Ppt { gen, ev } => {
                    // Предварительная подготовка миниатюр использует тот же
                    // COM worker и имеет собственный generation. Её события не
                    // должны попадать в предпросмотр/операторский runtime.
                    if self.thumbnail_prep_on_ppt(gen, &ev) {
                        continue;
                    }
                    // FIX №6.4: операторский PowerPoint использует тот же
                    // COM-мост, но имеет собственное поколение и состояние.
                    if self.operator_runtime_on_ppt_event(gen, &ev) {
                        continue;
                    }
                    // Предпросмотр использует тот же COM-мост, но не показ:
                    // его события не должны менять состояние show_gen.
                    if matches!(
                        &ev,
                        ppt::PptEvent::PreviewOpened { .. }
                            | ppt::PptEvent::PreviewExported { .. }
                            | ppt::PptEvent::PreviewClosed { .. }
                    ) {
                        self.preview_on_ppt(gen, ev);
                        continue;
                    }
                    let current_show = self.session.show.as_ref().is_some_and(|s| s.gen == gen);
                    if !current_show {
                        // Подтверждения закрытого/заменённого показа не должны
                        // двигать новое поколение, но проверяемое закрытие и
                        // результат GotoCompleted относятся к своему show_id.
                        match ev {
                            ppt::PptEvent::Telemetry { .. } => {}
                            ppt::PptEvent::Closed => {
                                self.ppt.closed_gens.insert(gen);
                                if self.ppt.goto_in_flight.is_some_and(|(flight_gen, _)| flight_gen == gen) {
                                    self.ppt.goto_in_flight = None;
                                }
                            }
                            ppt::PptEvent::GotoCompleted { request_id, result: _ } => {
                                if self.ppt.goto_in_flight == Some((gen, request_id)) {
                                    self.ppt.goto_in_flight = None;
                                }
                            }
                            ppt::PptEvent::CloseFailed(error) => {
                                jlog!("[PptLaunch] gen={gen} CloseFailed reason={error}");
                            }
                            ppt::PptEvent::ActivateCompleted { request_id, .. } => {
                                jlog!(
                                    "[PptLaunch] gen={gen} StaleActivationIgnored request={request_id} reason=generation"
                                );
                            }
                            _ => {}
                        }
                        continue;
                    }
                    {
                        // Позиция без изменений и сохранённые слайды рассылки не требуют.
                        self.session.dirty |= !matches!(
                            ev,
                            ppt::PptEvent::Telemetry { .. }
                                | ppt::PptEvent::Pos(..)
                                | ppt::PptEvent::Click { .. }
                                | ppt::PptEvent::Slide(_)
                                | ppt::PptEvent::ActivateCompleted { .. }
                                | ppt::PptEvent::VisibilityConfirmed { .. }
                                | ppt::PptEvent::GotoCompleted { .. }
                                | ppt::PptEvent::NextCompleted { .. }
                                | ppt::PptEvent::NativeActionCompleted { .. }
                                | ppt::PptEvent::AnimationMetadata { .. }
                        );
                        match ev {
                            ppt::PptEvent::Telemetry { .. } => {}
                            ppt::PptEvent::WindowChanged { old, hwnd } => {
                                if let Some(ShowKind::Ppt(p)) =
                                    self.session.show.as_mut().map(|show| &mut show.kind)
                                {
                                    p.hwnd = hwnd;
                                }
                                ppt::set_show_hwnd(hwnd);
                                self.stage.sent = None;
                                self.ctx.request_repaint();
                                jlog!(
                                    "[PptRuntime] PPT_HWND_REPLACED gen={gen} old_hwnd={old:#x} hwnd={hwnd:#x} runtime=local"
                                );
                            }
                            ppt::PptEvent::Ready(total, hwnd) => {
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    jlog!("[PptRuntime] REATTACH_BLOCKED gen={gen} event=Ready hwnd={hwnd:#x}");
                                    continue;
                                }
                                jlog!(
                                    "PowerPoint: показ готов, слайдов {total}, slideshow HWND={hwnd}, {}",
                                    ppt::focus_diagnostics(hwnd)
                                );
                                let elapsed = self
                                    .session
                                    .show
                                    .as_ref()
                                    .filter(|show| show.gen == gen)
                                    .map_or(0, |show| show.opened.elapsed().as_millis());
                                jlog!(
                                    "[PptRuntime] PPT_WINDOW_DETECTED gen={gen} hwnd={hwnd:#x} elapsed={elapsed}ms"
                                );
                                self.ui.status.clear();
                                // Горячая клавиша Esc привязывается к текущему слайд-шоу:
                                // полноэкранному (screenClass) и оконному (PPTFrameClass).
                                ppt::set_show_hwnd(hwnd);
                                if let Some(s) = &mut self.session.show {
                                    s.pages = total.max(1);
                                    if let ShowKind::Ppt(p) = &mut s.kind {
                                        p.phase = PptPhase::WaitingSlideshow(Instant::now());
                                        p.hwnd = hwnd;
                                    }
                                }
                                // Сырой кадр slideshow не должен мелькать раньше
                                // фона; Native/оконный показ только опускаем.
                                ppt::hide_slideshow(hwnd);
                                jlog!(
                                    "[PptLaunch] gen={gen} SlideshowCreated hwnd={hwnd:#x}"
                                );
                            }
                            ppt::PptEvent::Pos(cur, total) => {
                                self.ppt.pos = Some((
                                    gen,
                                    u32::try_from(cur).unwrap_or(u32::MAX),
                                    u32::try_from(total).unwrap_or(u32::MAX),
                                ));
                                if let Some(s) = &mut self.session.show {
                                    let (page, pages) = (cur.saturating_sub(1), total.max(1));
                                    self.session.dirty |= (s.page, s.pages) != (page, pages);
                                    if page != s.page {
                                        (s.zoom, s.center) = (1.0, (0.5, 0.5));
                                    }
                                    (s.page, s.pages) = (page, pages);
                                }
                                // Между Pos нового слайда и его Click нельзя
                                // показывать шаг предыдущего слайда.
                                let current = self
                                    .session
                                    .show
                                    .as_ref()
                                    .map(|show| show.page.saturating_add(1));
                                if self.ppt.click.is_some_and(|click| {
                                    click.gen != gen
                                        || usize::try_from(click.slide).ok() != current
                                }) {
                                    self.ppt.click = None;
                                }
                            }
                            ppt::PptEvent::Click {
                                slide,
                                click_index,
                                click_count
                            } => {
                                // Шаг относится только к актуальному слайду
                                // текущего поколения. Запоздавшее событие
                                // предыдущего слайда не должно менять кнопки.
                                let current = self
                                    .session
                                    .show
                                    .as_ref()
                                    .map(|show| show.page.saturating_add(1));
                                if let Ok(slide) = u32::try_from(slide) {
                                    if current == Some(slide as usize) {
                                        self.ppt.click = Some(PptClickState {
                                            gen,
                                            slide,
                                            index: click_index,
                                            count: click_count
                                        });
                                    }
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
                            ppt::PptEvent::MediaError(slide, error) => {
                                if let Some(ShowKind::Ppt(p)) = self.session.show.as_mut().map(|s| &mut s.kind) {
                                    // Ошибка перечисления не выдаётся за отсутствие медиа.
                                    p.media = (slide, Vec::new());
                                }
                                self.ui.status = format!("PowerPoint: список медиа недоступен: {error}");
                                self.session.dirty = true;
                            }
                            ppt::PptEvent::MediaCompleted { request_id, result } => {
                                if let Err(error) = result {
                                    self.ui.status = format!(
                                        "PowerPoint: команда медиа {request_id} не выполнена: {error}"
                                    );
                                }
                            }
                            ppt::PptEvent::ZoomFailed(e) => {
                                if let Some(ShowKind::Ppt(p)) = self.session.show.as_mut().map(|s| &mut s.kind) {
                                    p.zoom_busy = None;
                                }
                                self.ui.status = format!("PowerPoint: не удалось увеличить слайд: {e}");
                            }
                            ppt::PptEvent::VisibilityConfirmed { .. } => {}
                            ppt::PptEvent::ActivateCompleted { request_id, result } => {
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    self.ppt.activation_in_flight = None;
                                    jlog!("[PptRuntime] REATTACH_BLOCKED gen={gen} event=ActivateCompleted request={request_id}");
                                    continue;
                                }
                                let in_flight = self.ppt.activation_in_flight;
                                let pending = match self.session.show.as_ref().map(|s| &s.kind) {
                                    Some(ShowKind::Ppt(p)) => match p.phase {
                                        PptPhase::WaitingComActivation { request_id: pending, since } => Some((pending, since)),
                                        _ => None,
                                    },
                                    _ => None,
                                };
                                match pending {
                                    Some((pending, since)) if pending == request_id => {
                                        // Фактическое завершение: признак занятости свободен.
                                        self.ppt.activation_in_flight = None;
                                        let waited = since.elapsed().as_millis();
                                        match result {
                                            Ok(()) => {
                                                jlog!(
                                                    "[PptLaunch] gen={gen} ComActivationCompleted request={request_id} result=ok wait={waited}ms"
                                                );
                                                let now = Instant::now();
                                                self.set_ppt_phase(gen, PptPhase::ActivatingFocus { since: now, next: now });
                                                jlog!(
                                                    "[PptLaunch] gen={gen} Win32ActivationRequested request={request_id}"
                                                );
                                            }
                                            Err(e) => {
                                                jlog!(
                                                    "[PptLaunch] gen={gen} ComActivationFailed request={request_id} result=err reason={e} wait={waited}ms"
                                                );
                                                // Вызов завершился ошибкой — Win32 fallback безопасен.
                                                let now = Instant::now();
                                                self.set_ppt_phase(gen, PptPhase::ActivatingFocus { since: now, next: now });
                                                jlog!(
                                                    "[PptLaunch] gen={gen} Win32ActivationRequested request={request_id} fallback=true"
                                                );
                                            }
                                        }
                                    }
                                    _ if in_flight == Some(request_id) => {
                                        // Таймаут уже перевёл показ в Shown, но COM-вызов
                                        // завершился позже: освобождаем занятость, не активируем.
                                        self.ppt.activation_in_flight = None;
                                        let outcome = match &result {
                                            Ok(()) => "ok".to_string(),
                                            Err(e) => format!("err reason={e}"),
                                        };
                                        jlog!(
                                            "[PptLaunch] gen={gen} ComActivationCompleted request={request_id} late=true result={outcome} released=true"
                                        );
                                    }
                                    _ => {
                                        let phase = self.session.show.as_ref().map_or("none", |s| match &s.kind {
                                            ShowKind::Ppt(p) => p.phase.label(),
                                            _ => "other",
                                        });
                                        jlog!(
                                            "[PptLaunch] gen={gen} StaleActivationIgnored request={request_id} phase={phase}"
                                        );
                                    }
                                }
                            }
                            ppt::PptEvent::GotoCompleted { request_id, result: _ } => {
                                if self.ppt.goto_in_flight == Some((gen, request_id)) {
                                    self.ppt.goto_in_flight = None;
                                }
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    jlog!("[PptRuntime] REATTACH_BLOCKED gen={gen} event=GotoCompleted request={request_id}");
                                    continue;
                                }
                            }
                            ppt::PptEvent::NextCompleted { request_id, .. } => {
                                jlog!(
                                    "[PptRuntime] PPT_NAV_NEXT_STALE gen={gen} request={request_id} reason=no_operator_runtime"
                                );
                            }
                            ppt::PptEvent::NativeActionCompleted { request_id, action, .. } => {
                                jlog!(
                                    "[PptRuntime] NATIVE_NAV_ACTION_STALE gen={gen} request={request_id} action={action:?} reason=no_operator_runtime"
                                );
                            }
                            ppt::PptEvent::AnimationMetadata {
                                request_id,
                                slide,
                                result,
                            } => {
                                self.operator_runtime_on_animation_metadata(
                                    gen, request_id, slide, result,
                                );
                            }
                            ppt::PptEvent::Closed => {
                                jlog!("[PptLaunch] gen={gen} CloseCompleted");
                                self.ppt.closed_gens.insert(gen);
                                if self.ppt.goto_in_flight.is_some_and(|(flight_gen, _)| flight_gen == gen) {
                                    self.ppt.goto_in_flight = None;
                                }
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    crate::jlog!("[PptRuntime] CLOSE_CONFIRMED gen={gen}");
                                    self.finish_ppt_close(gen);
                                } else {
                                    self.finalize_show_close();
                                }
                            }
                            ppt::PptEvent::CloseFailed(e) => {
                                // Закрытие не подтверждено: не выдаём его за успех.
                                jlog!("[PptLaunch] gen={gen} CloseFailed reason={e}");
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    if let Some(closing) = self.ppt.closing.as_mut() {
                                        closing.retry_at =
                                            Some(Instant::now() + Duration::from_millis(750));
                                    }
                                    self.ui.status = "PowerPoint оператора: закрытие не подтверждено, повтор".into();
                                    crate::jlog!("[PptRuntime] CLEANUP_FAILED gen={gen} reason={e}");
                                } else {
                                    self.ui.status = format!("PowerPoint: закрытие не подтверждено: {e}");
                                }
                            }
                            ppt::PptEvent::Ended => {
                                jlog!("PowerPoint: показ закончился (закрыт в PowerPoint)");
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    self.finish_ppt_close(gen);
                                } else {
                                    self.close_show();
                                }
                            }
                            ppt::PptEvent::Error(e) => {
                                // Общая ошибка COM не доказывает освобождение
                                // ни текущего, ни прежнего документа. Закрытие
                                // подтверждается только Closed/CloseFailed+повтор.
                                jlog!("[PptLaunch] gen={gen} ComError reason={e}");
                                if self.ppt.closing.as_ref().is_some_and(|closing| closing.gen == gen) {
                                    self.ui.status =
                                        "PowerPoint оператора: ошибка закрытия, ожидается освобождение"
                                            .into();
                                } else {
                                    self.close_show();
                                    self.ui.status = format!("PowerPoint: {e}");
                                }
                            }
                            ppt::PptEvent::PreviewOpened { .. }
                            | ppt::PptEvent::PreviewExported { .. }
                            | ppt::PptEvent::PreviewClosed { .. }
                            | ppt::PptEvent::NativeTriggerCompleted { .. } => {
                                // Обработаны до фильтра текущего показа.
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
                Out::ShowEsc => {
                    jlog!("[Esc] глобальный обработчик -> esc_press");
                    self.esc_press();
                }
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
                #[cfg(test)]
                Out::Audio(ev) => {
                    self.session.dirty |= self.player.engine.on_event(ev);
                    if let Some(m) = self.player.engine.message.take() {
                        self.ui.status = m;
                        self.session.dirty = true;
                    }
                }
                #[cfg(not(test))]
                Out::Audio(_) => {
                    // Аудиособытия принимает Application Runtime.
                }
                Out::Health(h) => self.net.local_health = Some(h),
                Out::Video { gen, ev } => {
                    // FIX №6.4: независимый операторский видеоплеер.
                    if self.operator_runtime_on_video_event(gen, &ev) {
                        continue;
                    }
                    let Some(s) = self.session.show.as_mut().filter(|s| s.gen == gen) else {
                        if matches!(ev, video::VideoEvent::Closed) {
                            self.local_video_closed(gen);
                        }
                        continue;
                    };
                    let ShowKind::Video(v) = &mut s.kind else { continue };
                    use crate::fleet::protocol::VideoPhase;
                    match ev {
                        video::VideoEvent::Window(hwnd) => {
                            v.hwnd = (hwnd != 0).then_some(hwnd);
                        }
                        video::VideoEvent::Ready(dur) => {
                            v.state = VideoState::Armed;
                            v.phase = VideoPhase::Ready;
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
                            v.phase = if playing {
                                VideoPhase::Playing
                            } else if matches!(v.phase, VideoPhase::Playing | VideoPhase::Paused) {
                                VideoPhase::Paused
                            } else {
                                v.phase
                            };
                        }
                        // После Ended окно остаётся над фоном и готово к немедленному
                        // повторному запуску, пока оператор явно не закроет показ.
                        video::VideoEvent::Ended => {
                            (v.state, v.pos, v.phase) = (VideoState::Armed, 0.0, VideoPhase::Ended);
                            self.ui.status = "Видео доиграло — снова готово к запуску (пробел или «Старт»)".into();
                            self.session.dirty = true;
                        }
                        video::VideoEvent::Stopped => {
                            (v.state, v.pos, v.phase) = (VideoState::Armed, 0.0, VideoPhase::Stopped);
                            self.session.dirty = true;
                        }
                        video::VideoEvent::Mute { desired, confirmed, error } => {
                            v.muted_desired = desired;
                            v.muted_confirmed = confirmed;
                            v.mute_error = error;
                            self.session.dirty = true;
                        }
                        video::VideoEvent::KeySpace | video::VideoEvent::KeySeek(_) => {}
                        video::VideoEvent::Closed => {
                            v.hwnd = None;
                            v.phase = VideoPhase::Closed;
                            self.session.dirty = true;
                        }
                        video::VideoEvent::Error(e) => {
                            v.phase = VideoPhase::Failed;
                            v.playback_error = Some(e.clone());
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
                Out::PreviewDecoded { generation, request_id, key, result } => {
                    let result = result.and_then(crate::ui::common::image::into_color_image);
                    self.preview
                        .on_decode(generation, request_id, ctx, &key, result);
                }
                Out::PreviewRasterVerified {
                    generation,
                    request_id,
                    key,
                    result,
                } => {
                    self.preview
                        .on_raster_verified(generation, request_id, &key, result);
                }
                Out::PdfPreviewClosed { .. } | Out::PdfSize { .. } => {}
                Out::PreviewSnapshot { request_id, source, snapshot, result } => {
                    self.preview_handle_snapshot(request_id, source, snapshot, result);
                }
                Out::PptxAnalyzed { request, sha256, result } => {
                    self.pptx_analysis_handle(request, sha256, result);
                }
                Out::PreviewWorkerDown { reason } => {
                    self.pptx_analysis_worker_down(&reason);
                    self.preview_worker_unavailable(&reason);
                }
                Out::PreviewHash { request_id, path, result } => {
                    let tracked = self.material_hash_requests.remove(&request_id);
                    let hashed = self
                        .material_identity
                        .on_hash(request_id, &path, result);
                    if let Some(item_id) = hashed {
                        if let Some((material_id, generation)) = tracked {
                            if let Some(identity) =
                                self.material_identity.get(item_id, &path)
                            {
                                self.queue_material_command(
                                    crate::application::material_runtime::MaterialCommand::IdentityReady {
                                        id: material_id,
                                        generation,
                                        sha256: identity.sha256,
                                        size: identity.size,
                                    },
                                );
                            }
                        }
                        if self.thumb_prep.pending_operator_open == Some(item_id) {
                            self.thumb_prep.pending_operator_open = None;
                            self.operator_runtime_open_standalone(item_id);
                        }
                        self.thumbnail_prep_sync_queue();
                    } else if let Some((material_id, generation)) = tracked {
                        self.queue_material_command(
                            crate::application::material_runtime::MaterialCommand::IdentityFailed {
                                id: material_id,
                                generation,
                            },
                        );
                    }
                    self.flush_pending_material_hashes();
                }
            }
        }

        while let Ok(ev) = self.net.mirror_rx.try_recv() {
            match ev {
                CliEvent::UploadOk(name) => self.ui.status = format!("Файл «{name}» передан и на резервный сервер"),
                CliEvent::UploadErr { name, msg } => self.ui.status = format!("Резервный сервер: не удалось передать «{name}»: {msg}"),
                _ => {}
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
                    if self.session.items.is_empty()
                        && self.application.snapshot().audio.tracks.is_empty()
                    {
                        self.load_list(ctx);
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
                SrvEvent::Background { name, path } => {
                    if self.net.server.is_some() {
                        self.set_background(&path, &name);
                    }
                    let _ = std::fs::remove_file(&path); // копия уже в папке настроек
                }
                SrvEvent::File { name, path } => {
                    if self.net.server.is_some() {
                        self.ui.status = format!("Получен файл: {name}");
                        self.apply_material_command(
                            crate::application::material_runtime::MaterialCommand::AddMaterials {
                                materials: vec![crate::application::materials::NewMaterial {
                                    path,
                                    name: Some(name),
                                }],
                                slides_root: self.work_dir.join(SLIDES_DIR),
                            },
                        );
                    }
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
                    self.ui.got_state = false;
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
                CliEvent::UploadOk(name) => self.ui.status = format!("Файл «{name}» передан на сервер"),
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
pub(crate) mod flow_tests;

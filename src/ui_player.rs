//! Вкладка «Плеер».

use super::*;

impl App {
    /// Вкладка «Плеер»: режим и громкость, список треков, позиция и кнопки.
    pub(crate) fn player_panel(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let a = view.audio.clone();
        let sync_view = self.fleet.controller.sync.as_ref().map(|h| h.snapshot());
        // Режим и громкость.
        ui.horizontal(|ui| {
            if ui.selectable_label(!a.list, "Один трек").on_hover_text("Сыграть трек и остановиться").clicked() && a.list {
                self.act(Cmd::AudioMode { list: false, repeat: a.repeat });
            }
            if ui.selectable_label(a.list, "По списку").on_hover_text("После трека — следующий; после последнего — снова первый").clicked() && !a.list {
                self.act(Cmd::AudioMode { list: true, repeat: a.repeat });
            }

        });
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Добавить", BLUE).clicked() {
                self.add_dialog(&ui.ctx().clone());
            }
            let selected = self.player.selected.filter(|id| a.tracks.iter().any(|track| track.id == *id));
            for (up, label) in [(true, "Вверх"), (false, "Вниз")] {
                if ui.add_enabled(selected.is_some(), cbutton(label, GRAY)).clicked() {
                    if let Some(id) = selected { self.act(Cmd::AudioMove { id, up }); }
                }
            }
            if ui.add_enabled(!a.tracks.is_empty(), cbutton("Очистить", RED)).clicked() {
                self.ui.confirm = Some((format!("Очистить список плеера ({} шт.)?", a.tracks.len()), "Очистить", Cmd::AudioClear));
            }
        });
        ui.add_space(4.0);
        // Позиция и кнопки — внизу, список занимает остальное.
        egui::TopBottomPanel::bottom("player_controls").frame(egui::Frame::new().fill(ui_nav()).inner_margin(egui::Margin::symmetric(10, 6))).show_inside(ui, |ui| self.player_controls(ui, &a));
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0_f32, ui_line()))
            .corner_radius(8.0)
            .inner_margin(6.0)
            .fill(ui_surface())
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if a.tracks.is_empty() {
                    ui.centered_and_justified(|ui| {
                        let t = "Добавьте музыку или звуковую отбивку\nНажмите «Добавить» или перетащите аудиофайлы сюда.";
                        ui.label(RichText::new(t).color(GRAY).size(14.0));
                    });
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (n, t) in a.tracks.iter().enumerate() {
                        let is_cur = a.current == Some(t.id) && a.state != AudioState::Stopped;
                        let is_ins = a.insert == Some(t.id);
                        let is_sel = self.player.selected == Some(t.id);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
                        let bg = if is_cur || is_ins {
                            ui_live()
                        } else if is_sel {
                            ui_selected()
                        } else if resp.hovered() {
                            ui_surface_alt()
                        } else {
                            ui_surface()
                        };
                        let p = ui.painter();
                        p.rect_filled(rect, 8.0, bg);
                        p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0_f32, ui_line()));
                        let mark = if is_cur || is_ins { "▶ " } else { "" };
                        let info = if is_ins {
                            Some((format!("вставка {}", audio_time(a.insert_pos, a.insert_dur)), INSERT))
                        } else if is_cur {
                            Some(match a.state {
                                AudioState::Playing if a.insert.is_some() => (format!("ждёт вставку · {}", audio_time(a.pos, a.dur)), BLUE),
                                AudioState::Playing => (format!("играет {}", audio_time(a.pos, a.dur)), GREEN),
                                AudioState::Paused if a.insert.is_some() => (format!("ждёт вставку · {}", audio_time(a.pos, a.dur)), BLUE),
                                AudioState::Paused => (format!("пауза {}", audio_time(a.pos, a.dur)), BLUE),
                                _ => ("затихает…".to_string(), GRAY),
                            })
                        } else {
                            None
                        };
                        let info = info.or_else(|| {
                            let st = sync_view
                                .as_ref()
                                .and_then(|s| s.files.get(&format!("a:{}", t.id)))
                                .filter(|s| s.total > 0 || s.local_error)?;
                            Some(if st.local_error {
                                ("ошибка источника".to_string(), RED)
                            } else if st.failed > 0 {
                                (format!("ошибка {}/{}", st.ready, st.total), RED)
                            } else if st.active {
                                (format!("{}/{} · {}%", st.ready, st.total, st.percent), ui_accent())
                            } else if st.hashing {
                                ("подготовка".to_string(), GRAY)
                            } else {
                                (format!("{}/{}", st.ready, st.total), GRAY)
                            })
                        });
                        let status_width = if info.is_some() { (rect.width() * 0.38).min(260.0) } else { 0.0 };
                        let title_rect = egui::Rect::from_min_max(
                            rect.left_top() + egui::vec2(8.0, 0.0),
                            egui::pos2(rect.right() - status_width - 18.0, rect.bottom()));
                        row_label(p, title_rect, &format!("{mark}{}. {}", n + 1, t.name), 14.0, ui_ink(), false);
                        if let Some((text, color)) = info {
                            let status_rect = egui::Rect::from_min_max(
                                egui::pos2(rect.right() - status_width - 8.0, rect.top()),
                                rect.right_bottom() - egui::vec2(8.0, 0.0));
                            row_label(p, status_rect, &text, 12.0, color, true);
                        }
                        let resp = resp.on_hover_text(&t.name);
                        if resp.clicked() {
                            self.player.selected = Some(t.id);
                        }
                        if resp.double_clicked() {
                            self.player.selected = Some(t.id);
                            self.act(Cmd::AudioPlay { id: t.id });
                        }
                    }
                });
            });
    }

    /// Позиция (с перемоткой) и кнопки плеера.
    pub(crate) fn player_controls(&mut self, ui: &mut egui::Ui, a: &AudioInfo) {
        let sel = self.player.selected.filter(|id| a.tracks.iter().any(|t| t.id == *id));
        let ins = a.insert.is_some();
        // Позиция того, что звучит: вставки, если она идёт, иначе музыки.
        let (pos, dur, name) = if ins { (a.insert_pos, a.insert_dur, a.insert) } else { (a.pos, a.dur, a.current) };
        let active = if ins { a.insert_state != AudioState::Stopped } else { a.state != AudioState::Stopped };
        let name = name.and_then(|id| a.tracks.iter().find(|t| t.id == id)).map(|t| t.name.as_str()).filter(|_| active);
        ui.horizontal(|ui| {
            let title = match name {
                Some(n) if ins => format!("Вставка: {n}"),
                Some(n) => n.to_string(),
                None => "Ничего не играет".into(),
            };
            ui.add(egui::Label::new(RichText::new(title).strong().color(if ins { INSERT } else { ui_ink() })).truncate());
        });
        ui.horizontal(|ui| {
            let t = |s: u32| format!("{:02}:{:02}", s / 60, s % 60);
            ui.label(t(self.player.seek.map_or(pos, |v| v as u32)));
            ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(60.0);
            let mut v = self.player.seek.unwrap_or(pos as f32);
            let r = ui.add_enabled(active && dur > 0, egui::Slider::new(&mut v, 0.0..=dur.max(1) as f32).show_value(false));
            if r.dragged() {
                self.player.seek = Some(v);
            }
            if r.drag_stopped() || r.clicked() {
                self.player.seek = None;
                self.act(Cmd::AudioSeek { secs: v as u32 });
            }
            ui.label(t(dur));
        });
        ui.horizontal_wrapped(|ui| {
                let mut v = a.volume as f32;
                ui.spacing_mut().slider_width = 130.0;
                if ui.add(egui::Slider::new(&mut v, 0.0..=100.0).show_value(false)).on_hover_text(format!("{} %", a.volume)).changed() {
                    self.act(Cmd::AudioVolume { volume: v.round() as u8 });
                }
                ui.label(format!("Громкость {} %", a.volume));
            });
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!a.tracks.is_empty(), cbutton("◀ Пред.", GRAY)).clicked() {
                self.act(Cmd::AudioPrev);
            }
            let (label, color, cmd) = match (ins, if ins { a.insert_state } else { a.state }) {
                (_, AudioState::Playing) => ("Пауза", BLUE, Cmd::AudioToggle),
                (_, AudioState::Paused) => ("▶ Продолжить", GREEN, Cmd::AudioToggle),
                _ => match sel.or(a.current).or(a.tracks.first().map(|t| t.id)) {
                    Some(id) => ("▶ Старт", GREEN, Cmd::AudioPlay { id }),
                    None => ("▶ Старт", GREEN, Cmd::AudioToggle),
                },
            };
            if ui.add_enabled(!a.tracks.is_empty(), cbutton(label, color)).on_hover_text("Двойной щелчок по треку — играть его").clicked() {
                self.act(cmd);
            }
            let playing = a.state != AudioState::Stopped || ins;
            let stopping = a.state == AudioState::Stopping || a.insert_state == AudioState::Stopping;
            let tip = if stopping { "Остановить сразу" } else { "Остановить с плавным затуханием (повторное нажатие — сразу)" };
            if ui.add_enabled(playing, cbutton("■ Стоп", RED)).on_hover_text(tip).clicked() {
                self.act(Cmd::AudioStop);
            }
            if ui.add_enabled(!a.tracks.is_empty(), cbutton("След. ▶", GRAY)).clicked() {
                self.act(Cmd::AudioNext);
            }
            ui.add_space(10.0);
            // «Повтор» — переключатель: включён (синий) — текущий трек по кругу при любом режиме.
            let (fill, tip) = if a.repeat {
                (BLUE, "Повтор включён: текущий трек играет по кругу. Нажмите, чтобы выключить")
            } else {
                (GRAY, "Повтор выключен. Нажмите — текущий трек будет играть по кругу (и в режиме «По списку»)")
            };
            if btn(ui, "Повтор", fill).on_hover_text(tip).clicked() {
                self.act(Cmd::AudioMode { list: a.list, repeat: !a.repeat });
            }
            // «Вставкой»: пока вставка звучит — та же кнопка обрывает её, и музыка продолжается.
            if ins {
                if btn(ui, "■ Стоп вставки", INSERT).on_hover_text("Оборвать вставку — музыка продолжится с того же места").clicked() {
                    self.act(Cmd::AudioEndInsert);
                }
            } else if ui
                .add_enabled(sel.is_some(), cbutton("Вставкой", INSERT))
                .on_hover_text("Сыграть выбранный трек один раз (фанфары): музыка встанет на паузу и после него продолжится с того же места. Повторное нажатие — оборвать вставку")
                .clicked()
            {
                self.act(Cmd::AudioInsert { id: sel.unwrap() });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(sel.is_some(), cbutton("Удалить", GRAY)).clicked() {
                    if let Some(id) = self.player.selected {
                        let name = a.tracks.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default();
                        self.ui.confirm = Some((format!("Удалить «{name}» из плеера?"), "Удалить", Cmd::AudioRemove { id }));
                    }
                }
            });
        });
        // Пока звучит — обновлять позицию (сервер присылает её раз в секунду).
        if active {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

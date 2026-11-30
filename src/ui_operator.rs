//! Рабочее место технического оператора (этап 5.2.2).
//!
//! Окно — отдельный immediate viewport того же `App`: команды, сеть, COM и
//! предпросмотр остаются в одном Controller. `ShowCoordinator` остаётся
//! единственным источником целевого слайда, участников и синхронизации.

use super::*;
use crate::fleet::protocol::{PresentationFocus, PresentationPhase};
use crate::fleet::registry::AgentConnectionState;
use crate::preview::PreviewState;
use crate::show_coordinator::{SlideSyncState, LOCAL_TARGET};

const OPERATOR_VIEWPORT: &str = "operator-window";

pub(crate) struct OperatorState {
    pub(crate) open: bool,
    pub(crate) selected_material: Option<u64>,
    participants_open: bool,
    materials_open: bool,
    devices_open: bool,
    goto_buf: String,
    timer: OperatorTimer,
    scroll_target: Option<u32>,
    last_target: Option<u32>,
    last_result: Option<String>,
}

impl Default for OperatorState {
    fn default() -> Self {
        Self {
            open: false,
            selected_material: None,
            participants_open: true,
            materials_open: true,
            devices_open: false,
            goto_buf: String::new(),
            timer: OperatorTimer::default(),
            scroll_target: None,
            last_target: None,
            last_result: None,
        }
    }
}

#[derive(Default)]
struct OperatorTimer {
    group_id: Option<u64>,
    started_at: Option<Instant>,
    frozen: Option<Duration>,
    material: String,
}

impl OperatorTimer {
    fn tick(&mut self, show: &show_coordinator::ShowCoordinator, now: Instant) {
        match show.active() {
            Some(active) => {
                if self.group_id != Some(active.group_id) {
                    self.group_id = Some(active.group_id);
                    self.started_at = None;
                    self.frozen = None;
                    self.material = active.material.name.clone();
                }
                if self.started_at.is_none() {
                    self.started_at = show.started_at();
                }
            }
            None => {
                if let Some(started) = self.started_at.take() {
                    self.frozen = Some(now.saturating_duration_since(started));
                }
                self.group_id = None;
            }
        }
    }

    fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.started_at
            .map(|started| now.saturating_duration_since(started))
            .or(self.frozen)
    }

    fn running(&self) -> bool {
        self.started_at.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OperatorNav {
    First,
    Prev,
    Next,
    Last,
}

fn operator_key_nav(
    events: &[egui::Event],
    wants_keyboard_input: bool,
    closing: bool,
    target: u32,
    total: Option<u32>,
) -> Option<OperatorNav> {
    if wants_keyboard_input || closing {
        return None;
    }
    let pressed = |key: egui::Key| {
        events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key { key: actual, pressed: true, repeat: false, .. } if *actual == key
            )
        })
    };
    if pressed(egui::Key::ArrowLeft) || pressed(egui::Key::PageUp) {
        (target > 1).then_some(OperatorNav::Prev)
    } else if pressed(egui::Key::ArrowRight)
        || pressed(egui::Key::PageDown)
        || pressed(egui::Key::Space)
    {
        total.is_none_or(|total| target < total).then_some(OperatorNav::Next)
    } else if pressed(egui::Key::Home) {
        (target > 1).then_some(OperatorNav::First)
    } else if pressed(egui::Key::End) {
        total.filter(|total| target < *total).map(|_| OperatorNav::Last)
    } else {
        None
    }
}

fn visible_thumbnail_indices(
    min_x: f32,
    max_x: f32,
    cell_w: f32,
    gap: f32,
    total: usize,
) -> (usize, usize) {
    if total == 0 || cell_w <= 0.0 {
        return (0, 0);
    }
    let step = (cell_w + gap).max(1.0);
    let first = ((min_x / step).floor() as usize).min(total);
    let last = (((max_x / step).ceil() as usize) + 1).min(total);
    (first, last)
}

fn fmt_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn phase_label(phase: PresentationPhase) -> &'static str {
    match phase {
        PresentationPhase::Idle => "нет показа",
        PresentationPhase::Preparing => "подготовка",
        PresentationPhase::Starting => "запуск",
        PresentationPhase::Shown => "показ",
        PresentationPhase::Closing => "закрытие",
        PresentationPhase::Failed => "ошибка",
    }
}

fn sync_color(state: SlideSyncState) -> Color32 {
    match state {
        SlideSyncState::Synchronized => GREEN,
        SlideSyncState::Pending | SlideSyncState::OutOfSync => {
            Color32::from_rgb(0xd8, 0xa0, 0x2a)
        }
        // Offline и неподтверждённое состояние — серые, цвет всегда дополнен
        // текстовой подписью.
        SlideSyncState::Unknown | SlideSyncState::Offline | SlideSyncState::Unsupported => GRAY,
    }
}

fn sync_label(state: SlideSyncState) -> &'static str {
    match state {
        SlideSyncState::Synchronized => "синхронизировано",
        SlideSyncState::OutOfSync => "рассинхронизация",
        SlideSyncState::Pending => "переход",
        SlideSyncState::Unknown => "нет подтверждения",
        SlideSyncState::Offline => "offline",
        SlideSyncState::Unsupported => "без синхронизации",
    }
}

#[derive(Clone)]
struct ParticipantView {
    name: String,
    phase: PresentationPhase,
    actual: Option<u32>,
    sync: SlideSyncState,
    focus: PresentationFocus,
    error: Option<String>,
    retired: bool,
}

#[derive(Clone)]
struct GroupView {
    material: String,
    target: u32,
    total: Option<u32>,
    closing: bool,
    participants: Vec<ParticipantView>,
    retired: Vec<ParticipantView>,
    synced: Option<(usize, usize)>,
}

#[derive(Clone, Default)]
struct MaterialReadiness {
    ready: usize,
    total: usize,
    reasons: Vec<String>,
}

impl App {
    pub(crate) fn operator_open(&mut self) {
        self.operator.open = true;
        // Повторное открытие показывает текущую цель, а не начало ленты.
        if let Some(target) = self.show_control.active().map(|active| active.target_slide) {
            self.operator.scroll_target = Some(target);
            self.operator.last_target = Some(target);
        }
    }

    pub(crate) fn operator_auto_open_after_start(&mut self, started: bool) {
        if started && self.cfg.operator_auto_open {
            self.operator_open();
        }
    }

    /// Обновлять таймер независимо от того, открыто ли окно.
    pub(crate) fn operator_tick(&mut self, now: Instant) {
        self.operator.timer.tick(&self.show_control, now);
        let target = self.show_control.active().map(|active| active.target_slide);
        if target != self.operator.last_target {
            self.operator.last_target = target;
            self.operator.scroll_target = target;
        }
        if self
            .operator
            .selected_material
            .is_some_and(|id| !self.session.items.iter().any(|item| item.id == id && item.kind == "PPTX"))
        {
            self.operator.selected_material = None;
        }
    }

    fn operator_group_view(&self) -> Option<GroupView> {
        let active = self.show_control.active()?;
        let mut participants = Vec::new();
        for participant in active.participants.values() {
            let name = if participant.agent_id == LOCAL_TARGET {
                "Этот компьютер".into()
            } else {
                self.fleet
                    .registry
                    .get(&participant.agent_id)
                    .map(|record| record.name.clone())
                    .unwrap_or_else(|| participant.agent_id.clone())
            };
            let error = participant
                .pending
                .as_ref()
                .and_then(|pending| pending.error.clone())
                .or_else(|| participant.error.clone());
            participants.push(ParticipantView {
                name,
                phase: participant.phase,
                actual: participant.current_slide,
                sync: participant.state(active.target_slide),
                focus: participant.focus,
                error,
                retired: false,
            });
        }
        let retired = self
            .show_control
            .retired()
            .map(|retired| {
                let p = &retired.participant;
                let name = if p.agent_id == LOCAL_TARGET {
                    "Этот компьютер".into()
                } else {
                    self.fleet
                        .registry
                        .get(&p.agent_id)
                        .map(|record| record.name.clone())
                        .unwrap_or_else(|| p.agent_id.clone())
                };
                ParticipantView {
                    name,
                    phase: p.phase,
                    actual: p.current_slide,
                    sync: p.state(active.target_slide),
                    focus: p.focus,
                    error: p
                        .pending
                        .as_ref()
                        .and_then(|pending| pending.error.clone())
                        .or_else(|| p.error.clone()),
                    retired: true,
                }
            })
            .collect();
        Some(GroupView {
            material: active.material.name.clone(),
            target: active.target_slide,
            total: active.total_slides,
            closing: active.closing,
            participants,
            retired,
            synced: self.show_control.sync_summary(),
        })
    }

    pub(crate) fn operator_window(&mut self, ctx: &egui::Context) {
        if self.mode != fleet::AppMode::Controller {
            self.operator.open = false;
        }
        if !self.operator.open {
            crate::ppt::set_operator_focus(false);
            return;
        }
        // Окно подстраивается под монитор в точках: при 1280×720 и масштабе
        // Windows 125–150 % минимальный размер ещё помещается на экран.
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1600.0, 900.0));
        let size = egui::vec2(
            (monitor.x * 0.92).clamp(900.0, 1800.0),
            (monitor.y * 0.90).clamp(500.0, 1000.0),
        );
        let builder = egui::ViewportBuilder::default()
            .with_title("Presentator — режим оператора")
            .with_icon(app_icon())
            .with_inner_size(size)
            .with_min_inner_size(egui::vec2(900.0, 500.0))
            .with_resizable(true)
            // Обычное окно: не TopMost, чтобы не перекрывать локальный показ.
            .with_window_level(egui::WindowLevel::Normal);
        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(OPERATOR_VIEWPORT),
            builder,
            |ctx, _| {
                crate::ppt::set_operator_focus(
                    ctx.input(|i| i.viewport().focused.unwrap_or(false)),
                );
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                    return;
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                self.operator_ui(ctx, &mut close);
                ctx.request_repaint_after(Duration::from_millis(250));
            },
        );
        if close {
            self.operator.open = false;
            crate::ppt::set_operator_focus(false);
            ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of(OPERATOR_VIEWPORT),
                egui::ViewportCommand::Close,
            );
        }
    }

    fn operator_ui(&mut self, ctx: &egui::Context, close_window: &mut bool) {
        let group = self.operator_group_view();
        let now = Instant::now();
        let timer = self
            .operator
            .timer
            .elapsed(now)
            .map(fmt_duration)
            .unwrap_or_else(|| "00:00:00".into());
        let timer_running = self.operator.timer.running();
        let material_name = group
            .as_ref()
            .map(|group| group.material.clone())
            .unwrap_or_else(|| self.operator.timer.material.clone());

        egui::TopBottomPanel::top("operator_header")
            .frame(egui::Frame::new().fill(ui_surface()).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let title = if material_name.is_empty() {
                            "Режим оператора".to_string()
                        } else {
                            material_name.clone()
                        };
                        ui.label(RichText::new(title).size(18.0).strong().color(ui_ink()));
                        let subtitle = match &group {
                            Some(group) if group.closing => "Завершение показа".to_string(),
                            Some(group) => format!("Целевой слайд {} / {}", group.target, group.total.map_or_else(|| "?".into(), |t| t.to_string())),
                            None if self.operator.timer.frozen.is_some() => "Показ завершён".into(),
                            None => "Показ не запущен".into(),
                        };
                        ui.label(RichText::new(subtitle).size(11.0).color(ui_muted()));
                    });
                    ui.add_space(18.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&timer).monospace().size(24.0).color(if timer_running { ui_live() } else { ui_muted() }));
                        let caption = if self.operator.timer.frozen.is_some() && !timer_running {
                            "Продолжительность группы (завершена)"
                        } else {
                            "Продолжительность группы"
                        };
                        ui.label(RichText::new(caption).size(10.0).color(ui_muted()));
                    });
                });
                // Кнопки отдельной строкой: при 1366×768 и масштабе 150 %
                // заголовок и таймер не перекрываются действиями.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(cbutton("Закрыть", GRAY)).clicked() {
                            *close_window = true;
                        }
                        let can_close = group.is_some();
                        let close_label = if group.as_ref().is_some_and(|group| group.closing) {
                            "Повторить закрытие"
                        } else {
                            "Завершить показ"
                        };
                        if ui
                            .add_enabled(can_close, cbutton(close_label, RED))
                            .on_hover_text(
                                "Закрыть групповой показ; окно оператора останется открытым",
                            )
                            .clicked()
                        {
                            self.fleet_close_presentations();
                        }
                        let can_sync = group.as_ref().is_some_and(|group| !group.closing);
                        if ui
                            .add_enabled(can_sync, cbutton("Синхронизировать", BLUE))
                            .clicked()
                        {
                            self.show_synchronize();
                        }
                        if let Some((synced, total)) = group.as_ref().and_then(|group| group.synced) {
                            ui.label(
                                RichText::new(format!("Синхронизировано {synced} из {total}"))
                                    .size(12.0)
                                    .color(if synced == total { GREEN } else { INSERT }),
                            );
                        }
                    });
                });
                if !self.ui.status.trim().is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.ui.status).size(10.5).color(ui_muted()),
                        )
                        .truncate(),
                    );
                }
            });

        egui::SidePanel::right("operator_side")
            .resizable(true)
            .default_width(340.0)
            .width_range(280.0..=560.0)
            .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(10, 8)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("operator_side_scroll").show(ui, |ui| {
                    self.operator_next_preview(ui, group.as_ref());
                    ui.separator();
                    self.operator_participants(ui, group.as_ref());
                    ui.separator();
                    self.operator_devices(ui);
                    ui.separator();
                    self.operator_materials(ui);
                });
            });

        egui::TopBottomPanel::bottom("operator_thumbs")
            .frame(egui::Frame::new().fill(ui_surface()).inner_margin(egui::Margin::symmetric(10, 6)))
            .exact_height(136.0)
            .show(ctx, |ui| self.operator_thumbnails(ui, group.as_ref()));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(12, 8)))
            .show(ctx, |ui| self.operator_current(ui, group.as_ref()));
    }

    fn operator_current(&mut self, ui: &mut egui::Ui, group: Option<&GroupView>) {
        let Some(group) = group else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new("Групповой показ не запущен.\nВыберите материал справа и запустите его на устройствах.")
                        .size(18.0)
                        .color(ui_muted()),
                );
            });
            return;
        };
        let target = group.target;
        let total = group.total;
        let mut nav = None;
        ui.horizontal_wrapped(|ui| {
            let enabled = !group.closing;
            if ui.add_enabled(enabled && target > 1, cbutton("Первый", GRAY)).clicked() {
                nav = Some(1);
            }
            if ui.add_enabled(enabled && target > 1, cbutton("Назад", BLUE)).clicked() {
                nav = Some(target.saturating_sub(1).max(1));
            }
            if ui.add_enabled(enabled && total.is_none_or(|total| target < total), cbutton("Вперёд", BLUE)).clicked() {
                nav = Some(target.saturating_add(1));
            }
            if ui.add_enabled(enabled && total.is_some_and(|total| target < total), cbutton("Последний", GRAY)).clicked() {
                if let Some(total) = total {
                    nav = Some(total);
                }
            }
            ui.label(RichText::new(format!("Слайд {target} / {}", total.map_or_else(|| "?".into(), |t| t.to_string()))).size(13.0));
            ui.add_space(12.0);
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.operator.goto_buf)
                    .hint_text("№ слайда")
                    .desired_width(70.0),
            );
            if (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || ui.add_enabled(!self.operator.goto_buf.trim().is_empty(), cbutton("Перейти", GRAY)).clicked()
            {
                if let Ok(number) = self.operator.goto_buf.trim().parse::<u32>() {
                    nav = Some(number);
                }
                self.operator.goto_buf.clear();
                response.surrender_focus();
            }
        });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Статический предпросмотр по SHA-256 · не захват экрана Agent")
                    .size(10.0)
                    .color(ui_muted()),
            );
            if let Some(error) = self
                .preview_material_error
                .as_deref()
                .or_else(|| self.preview.close_error())
                .or_else(|| self.preview.unavailable_reason())
            {
                ui.label(RichText::new(format!("· {error}")).size(10.0).color(RED));
                if ui.add(cbutton("Повторить подготовку", GRAY)).clicked() {
                    self.preview.retry_failed();
                    self.preview_retry_material();
                }
            }
        });
        if let Some(number) = nav {
            self.show_go_to(number);
        }
        self.operator_handle_keys_idle(ui.ctx(), group);
        ui.add_space(4.0);
        let frame = ui.available_rect_before_wrap();
        let (rect, _) = ui.allocate_exact_size(frame.size(), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, ui_surface_alt());
        let key = self.preview.current_key();
        let texture = key
            .as_ref()
            .and_then(|key| self.preview.texture(key))
            .map(|texture| (texture.id(), texture.size_vec2()));
        // Состояние читаем после texture(): вытесненная текстура могла
        // перейти в Queued и загрузиться из дискового кэша.
        let state = key
            .as_ref()
            .map(|key| self.preview.state(key))
            .unwrap_or(PreviewState::NotRequested);
        let material_error = self
            .preview_material_error
            .clone()
            .or_else(|| self.preview.last_error().map(str::to_owned))
            .or_else(|| self.preview.unavailable_reason().map(str::to_owned));
        if let Some((id, size)) = texture {
            let k = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
            let image_rect = egui::Rect::from_center_size(rect.center(), size * k);
            painter.image(
                id,
                image_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            painter.rect_stroke(image_rect, 3.0, egui::Stroke::new(1.0_f32, ui_line()), egui::StrokeKind::Outside);
        } else {
            let text = match &state {
                PreviewState::Failed(error) | PreviewState::Unavailable(error) => error.as_str(),
                PreviewState::Ready => "Загрузка изображения из дискового кэша…",
                _ if material_error.is_some() => "Предпросмотр недоступен",
                PreviewState::NotRequested => "Предпросмотр ещё не подготовлен",
                _ => "Подготовка изображения…",
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(15.0),
                GRAY,
            );
        }
    }

    fn operator_next_preview(&mut self, ui: &mut egui::Ui, _group: Option<&GroupView>) {
        ui.label(RichText::new("Следующий слайд").size(12.0).strong().color(ui_muted()));
        let frame = egui::vec2(ui.available_width(), (ui.available_width() * 9.0 / 16.0).min(210.0));
        let (rect, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, ui_surface_alt());
        let key = self.preview.next_key();
        if let Some(key) = key.clone() {
            let texture = self.preview.texture(&key).map(|texture| (texture.id(), texture.size_vec2()));
            if let Some((id, size)) = texture {
                let k = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
                let image_rect = egui::Rect::from_center_size(rect.center(), size * k);
                ui.painter().image(
                    id,
                    image_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(image_rect, 3.0, egui::Stroke::new(1.0_f32, ui_line()), egui::StrokeKind::Outside);
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Подготовка…",
                    egui::FontId::proportional(12.0),
                    GRAY,
                );
            }
        } else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Нет следующего слайда",
                egui::FontId::proportional(12.0),
                GRAY,
            );
        }
        if let Some(key) = key {
            let state = self.preview.state(&key);
            ui.label(RichText::new(state.label()).size(10.0).color(if state == PreviewState::Ready { GREEN } else { ui_muted() }));
        }
        if let Some(error) = self
            .preview
            .last_error()
            .or_else(|| self.preview.close_error())
            .or(self.preview_material_error.as_deref())
        {
            ui.label(RichText::new(error).size(10.0).color(RED));
            if ui.add(cbutton("Повторить подготовку", GRAY)).clicked() {
                self.preview.retry_failed();
                self.preview_retry_material();
            }
        }
        if self.preview.unavailable_reason().is_some() {
            ui.label(RichText::new("Предпросмотр недоступен; удалённое управление работает").size(10.0).color(INSERT));
        }
        if self.preview.close_error().is_some()
            && ui.add(cbutton("Повторить закрытие предпросмотра", GRAY)).clicked()
        {
            self.preview.retry_close();
        }
    }

    fn operator_participants(&mut self, ui: &mut egui::Ui, group: Option<&GroupView>) {
        let open = self.operator.participants_open;
        let header = format!(
            "Участники{}",
            group.map(|group| format!(" · {}", group.participants.len())).unwrap_or_default()
        );
        let response = egui::CollapsingHeader::new(RichText::new(header).size(13.0))
            .open(Some(open))
            .show(ui, |ui| {
                let Some(group) = group else {
                    ui.label(RichText::new("Групповой показ не запущен").size(11.0).color(ui_muted()));
                    return;
                };
                ui.label(
                    RichText::new(format!(
                        "Синхронизировано {} из {}",
                        group.synced.map_or(0, |(s, _)| s),
                        group.synced.map_or(0, |(_, t)| t)
                    ))
                    .size(11.0)
                    .color(if group.synced.is_some_and(|(s, t)| s == t) { GREEN } else { INSERT }),
                );
                egui::ScrollArea::vertical()
                    .id_salt("operator_participants_scroll")
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for participant in &group.participants {
                            self.operator_participant_row(ui, participant);
                        }
                        if !group.retired.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Прежние показы, ожидают закрытия").size(11.0).color(INSERT));
                            for participant in &group.retired {
                                self.operator_participant_row(ui, participant);
                            }
                        }
                    });
            });
        self.operator.participants_open = !response.fully_closed();
    }

    fn operator_participant_row(&self, ui: &mut egui::Ui, participant: &ParticipantView) {
        // Синхронизация слайда и клавиатурный фокус — разные состояния.
        // Ошибка фокуса не перекрашивает зелёную синхронизацию в красный.
        let sync_state_color = sync_color(participant.sync);
        let phase_color = if participant.phase == PresentationPhase::Failed {
            RED
        } else {
            sync_state_color
        };
        let focus_error = participant
            .error
            .as_deref()
            .is_some_and(|error| error.contains("фокус") || error.contains("активац"));
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, phase_color);
            ui.vertical(|ui| {
                ui.label(RichText::new(&participant.name).size(11.0).color(ui_ink()));
                let actual = participant
                    .actual
                    .map_or_else(|| "позиция ?".into(), |slide| format!("слайд {slide}"));
                ui.label(
                    RichText::new(format!(
                        "{}{} · {}",
                        if participant.retired { "прежний · " } else { "" },
                        phase_label(participant.phase),
                        actual
                    ))
                    .size(9.5)
                    .color(ui_muted()),
                );
                ui.label(RichText::new(sync_label(participant.sync)).size(9.5).color(sync_state_color));
                if participant.focus == PresentationFocus::Unconfirmed && !focus_error {
                    ui.label(
                        RichText::new("клавиатурный фокус не подтверждён")
                            .size(9.0)
                            .color(INSERT),
                    );
                }
                if let Some(error) = &participant.error {
                    let error_color = if participant.focus == PresentationFocus::Unconfirmed
                        && focus_error
                    {
                        INSERT
                    } else {
                        RED
                    };
                    ui.label(RichText::new(error).size(9.0).color(error_color));
                }
            });
        });
    }

    fn operator_devices(&mut self, ui: &mut egui::Ui) {
        let open = self.operator.devices_open;
        let response = egui::CollapsingHeader::new(RichText::new("Устройства для следующего запуска").size(13.0))
            .open(Some(open))
            .show(ui, |ui| {
                let mut local = self.show_control.local_selected();
                if ui.checkbox(&mut local, "Этот компьютер").changed() {
                    self.show_control.set_local_selected(local);
                }
                let records: Vec<(String, String, bool)> = self
                    .fleet
                    .registry
                    .agents()
                    .iter()
                    .map(|record| {
                        (
                            record.agent_id.clone(),
                            record.name.clone(),
                            self.show_control.selected_targets().contains(&record.agent_id),
                        )
                    })
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt("operator_devices_scroll")
                    .max_height(180.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (id, name, mut selected) in records {
                            if ui.checkbox(&mut selected, name).changed() {
                                self.show_control.set_target_selected(&id, selected);
                            }
                        }
                    });
            });
        self.operator.devices_open = !response.fully_closed();
    }

    fn operator_materials(&mut self, ui: &mut egui::Ui) {
        let open = self.operator.materials_open;
        let response = egui::CollapsingHeader::new(RichText::new("Материалы").size(13.0))
            .open(Some(open))
            .show(ui, |ui| {
                let items: Vec<(u64, String, usize)> = self
                    .session
                    .items
                    .iter()
                    .filter(|item| item.kind == "PPTX")
                    .map(|item| (item.id, item.name.clone(), item.pages))
                    .collect();
                if items.is_empty() {
                    ui.label(RichText::new("Нет PowerPoint-презентаций").size(11.0).color(ui_muted()));
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("operator_materials_scroll")
                    .max_height(190.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (id, name, pages) in items {
                            let selected = self.operator.selected_material == Some(id);
                            if ui.selectable_label(selected, format!("{name} · {pages} сл.")).clicked() {
                                self.operator.selected_material = Some(id);
                                self.operator.last_result = None;
                            }
                        }
                    });
                let selected = self.operator.selected_material;
                if let Some(id) = selected {
                    let readiness = self.operator_material_readiness(id);
                    let text = match &readiness {
                        Some(readiness) if readiness.total == 0 => {
                            "Устройства для следующего запуска не выбраны".to_string()
                        }
                        Some(readiness) => format!(
                            "Готов на {} из {} выбранных устройств",
                            readiness.ready, readiness.total
                        ),
                        None => "Готовность не определена (Fleet-сервер не запущен)".into(),
                    };
                    ui.label(RichText::new(text).size(10.0).color(ui_muted()));
                    if let Some(readiness) = &readiness {
                        for reason in readiness.reasons.iter().take(4) {
                            ui.label(RichText::new(reason).size(9.5).color(INSERT));
                        }
                        if readiness.reasons.len() > 4 {
                            ui.label(
                                RichText::new(format!(
                                    "…ещё {} причин пропуска",
                                    readiness.reasons.len() - 4
                                ))
                                .size(9.5)
                                .color(ui_muted()),
                            );
                        }
                    }
                    if ui.add(cbutton("Запустить выбранный материал", GREEN)).clicked() {
                        self.fleet_start_presentation(id);
                        self.operator.last_result = Some(self.ui.status.clone());
                    }
                    if let Some(result) = &self.operator.last_result {
                        ui.label(RichText::new(result).size(9.5).color(ui_muted()));
                    }
                } else {
                    ui.label(RichText::new("Выберите материал, затем запустите его явно").size(10.0).color(ui_muted()));
                }
                if let Some((name, elapsed)) = self
                    .operator
                    .timer
                    .frozen
                    .map(|elapsed| (self.operator.timer.material.clone(), elapsed))
                {
                    ui.separator();
                    ui.label(RichText::new(format!("Завершённый показ: {name} · {}", fmt_duration(elapsed))).size(10.0).color(ui_muted()));
                }
            });
        self.operator.materials_open = !response.fully_closed();
    }

    fn operator_material_readiness(&self, id: u64) -> Option<MaterialReadiness> {
        if !self.session.items.iter().any(|item| item.id == id && item.kind == "PPTX") {
            return None;
        }
        let mut result = MaterialReadiness::default();
        if self.show_control.local_selected() {
            result.total += 1;
            result.ready += 1;
        }
        if self.show_control.selected_targets().is_empty() {
            return Some(result);
        }
        let sync = self.fleet.controller.sync.as_ref()?;
        let snapshot = sync.snapshot();
        let material = snapshot.materials.get(&format!("i:{id}"))?;
        for agent_id in self.show_control.selected_targets() {
            result.total += 1;
            let Some(record) = self.fleet.registry.get(agent_id) else {
                result
                    .reasons
                    .push(format!("{agent_id}: устройство не зарегистрировано"));
                continue;
            };
            if record.state != AgentConnectionState::Online {
                result.reasons.push(format!("{}: офлайн", record.name));
                continue;
            }
            if !record.capabilities.remote_show {
                result
                    .reasons
                    .push(format!("{}: удалённый показ не поддерживается", record.name));
                continue;
            }
            if record.capabilities.powerpoint == fleet::protocol::Capability::Unavailable {
                result.reasons.push(format!("{}: PowerPoint недоступен", record.name));
                continue;
            }
            match material.agents.get(agent_id) {
                Some(status) if status.ready => result.ready += 1,
                Some(status) => result.reasons.push(format!(
                    "{}: {}",
                    record.name,
                    status
                        .error
                        .as_deref()
                        .unwrap_or("материал ещё не готов")
                )),
                None => result
                    .reasons
                    .push(format!("{}: материал ещё не подготовлен", record.name)),
            }
        }
        Some(result)
    }

    fn operator_thumbnails(&mut self, ui: &mut egui::Ui, group: Option<&GroupView>) {
        let Some(group) = group else {
            ui.label(RichText::new("Лента миниатюр появится после запуска группы").size(11.0).color(ui_muted()));
            return;
        };
        let total = group.total.unwrap_or(0);
        if total == 0 {
            ui.label(RichText::new("Количество слайдов ещё не подтверждено").size(11.0).color(ui_muted()));
            return;
        }
        let target = group.target;
        let cell_w = 132.0;
        let gap = 8.0;
        let height = 94.0;
        let content_w = total as f32 * cell_w + (total.saturating_sub(1)) as f32 * gap;
        let available = ui.available_width();
        let scroll_offset = self.operator.scroll_target.take().map(|slide| {
            ((slide.saturating_sub(1)) as f32 * (cell_w + gap) - (available - cell_w) / 2.0)
                .max(0.0)
        });
        let mut clicked = None;
        let preview = &mut self.preview;
        let mut area = egui::ScrollArea::horizontal()
            .id_salt("operator_thumb_strip")
            .auto_shrink([false, true]);
        if let Some(offset) = scroll_offset {
            area = area.horizontal_scroll_offset(offset);
        }
        area.show_viewport(ui, |ui, viewport| {
            let (content_rect, _) = ui.allocate_exact_size(
                egui::vec2(content_w, height),
                egui::Sense::hover(),
            );
            let (first, last) = visible_thumbnail_indices(
                viewport.min.x,
                viewport.max.x,
                cell_w,
                gap,
                total as usize,
            );
            if last > first {
                preview.set_thumbnail_range((first + 1) as u32, last.min(total as usize) as u32);
            }
            for index in first..last {
                let slide = index as u32 + 1;
                let rect = egui::Rect::from_min_size(
                    content_rect.min + egui::vec2(index as f32 * (cell_w + gap), 0.0),
                    egui::vec2(cell_w, height),
                );
                let response = ui.interact(rect, ui.id().with(("operator_thumb", index)), egui::Sense::click());
                let image_rect = egui::Rect::from_min_size(rect.min, egui::vec2(cell_w, 74.0));
                let painter = ui.painter();
                painter.rect_filled(image_rect, 3.0, ui_bg());
                let key = preview.thumbnail_key(slide);
                let state = key.as_ref().map(|key| preview.state(key));
                let texture = key
                    .as_ref()
                    .and_then(|key| preview.texture(key))
                    .map(|texture| (texture.id(), texture.size_vec2()));
                if let Some((id, size)) = texture {
                    let k = (image_rect.width() / size.x.max(1.0)).min(image_rect.height() / size.y.max(1.0));
                    let image = egui::Rect::from_center_size(image_rect.center(), size * k);
                    painter.image(
                        id,
                        image,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    painter.rect_stroke(image, 2.0, egui::Stroke::new(1.0_f32, ui_line()), egui::StrokeKind::Outside);
                } else {
                    let text = state.as_ref().map_or("—", |state| state.label());
                    painter.text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(9.0),
                        GRAY,
                    );
                }
                if slide == target {
                    painter.rect_stroke(image_rect, 3.0, egui::Stroke::new(3.0_f32, GREEN), egui::StrokeKind::Outside);
                } else if response.hovered() {
                    painter.rect_stroke(image_rect, 3.0, egui::Stroke::new(1.0_f32, ui_accent()), egui::StrokeKind::Outside);
                }
                let state_color = state.as_ref().map_or(GRAY, |state| match state {
                    PreviewState::Ready => GREEN,
                    PreviewState::Failed(_) | PreviewState::Unavailable(_) => RED,
                    _ => INSERT,
                });
                painter.circle_filled(
                    egui::pos2(rect.left() + 7.0, rect.top() + 7.0),
                    3.0,
                    state_color,
                );
                painter.text(
                    egui::pos2(rect.center().x, rect.bottom() - 8.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{slide}"),
                    egui::FontId::proportional(10.0),
                    if slide == target { GREEN } else { ui_muted() },
                );
                if response.clicked() {
                    clicked = Some(slide);
                }
            }
        });
        if let Some(slide) = clicked {
            self.show_go_to(slide);
        }
    }

    fn operator_handle_keys_idle(&mut self, ctx: &egui::Context, group: &GroupView) {
        // Ввод номера слайда и любой другой клавиатурный фокус полностью
        // подавляют навигационные горячие клавиши.
        if group.closing || ctx.wants_keyboard_input() {
            return;
        }
        let action = ctx.input(|i| {
            operator_key_nav(&i.events, false, group.closing, group.target, group.total)
        });
        if action.is_some() {
            // Одно событие — одна логическая операция и один переход. Заодно
            // клавиши не прокручивают ленту или панели под курсором.
            ctx.input_mut(|i| {
                for key in [
                    egui::Key::ArrowLeft,
                    egui::Key::ArrowRight,
                    egui::Key::PageUp,
                    egui::Key::PageDown,
                    egui::Key::Space,
                    egui::Key::Home,
                    egui::Key::End,
                ] {
                    i.consume_key(egui::Modifiers::NONE, key);
                }
            });
        }
        match action {
            Some(OperatorNav::Prev) => self.show_prev(),
            Some(OperatorNav::Next) => self.show_next(),
            Some(OperatorNav::First) => self.show_go_to(1),
            Some(OperatorNav::Last) => self.show_go_to_last(),
            None => {}
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::protocol::{
        FileMeta, PresentationFocus, PresentationPhase, PresentationStatus,
    };
    use crate::show_coordinator::ParticipantSeed;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER_SHA: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    const NAME: &str = "deck.pptx";

    fn app() -> App {
        crate::commands::flow_tests::test_app()
    }

    fn meta(sha: &str) -> FileMeta {
        FileMeta {
            sha256: sha.into(),
            size: 1,
            name: NAME.into(),
        }
    }

    fn start_group(app: &mut App, agents: &[&str]) -> Vec<(String, u64)> {
        let seeds: Vec<ParticipantSeed> = agents
            .iter()
            .enumerate()
            .map(|(index, agent)| ParticipantSeed {
                agent_id: (*agent).into(),
                session_id: 1,
                show_id: 100 + index as u64,
                slide_sync: true,
            })
            .collect();
        let handles = seeds
            .iter()
            .map(|seed| (seed.agent_id.clone(), seed.show_id))
            .collect();
        let _ = app.show_control.start(7, meta(SHA), seeds);
        handles
    }

    #[allow(clippy::too_many_arguments)]
    fn send_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        phase: PresentationPhase,
        slide: Option<u32>,
        total: Option<u32>,
        now: Instant,
    ) {
        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: show,
            phase,
            file: (phase != PresentationPhase::Idle).then(|| meta(SHA)),
            error: None,
            focus: PresentationFocus::NotApplicable,
            confirmed: true,
            current_slide: slide,
            total_slides: total,
            state_seq: seq,
        };
        app.show_control.on_status(agent, &status, now);
    }

    fn shown(app: &mut App, handles: &[(String, u64)], slide: u32, total: u32, now: Instant) {
        for (agent, show) in handles {
            send_status(
                app,
                agent,
                *show,
                1,
                PresentationPhase::Shown,
                Some(slide),
                Some(total),
                now,
            );
        }
    }

    fn key_event(key: egui::Key, repeat: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn operator_single_window_and_reopen_preserve_group() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.show_go_to(4);
        app.operator_open();
        assert!(app.operator.open, "первое открытие");
        app.operator_open();
        assert!(app.operator.open, "повторный вызов не создаёт второе окно");
        assert_eq!(app.operator_group_view().unwrap().target, 4);

        app.operator.open = false;
        assert!(
            app.show_control.active().is_some(),
            "закрытие окна не завершает группу"
        );
        app.operator_open();
        let view = app.operator_group_view().unwrap();
        assert_eq!(view.target, 4, "повторное открытие восстанавливает цель");
        assert_eq!(app.operator.scroll_target, Some(4));
    }

    #[test]
    fn auto_open_setting_controls_window() {
        let mut app = app();
        assert!(app.cfg.operator_auto_open, "по умолчанию включено");
        app.operator_auto_open_after_start(true);
        assert!(app.operator.open);
        app.operator.open = false;
        app.cfg.operator_auto_open = false;
        app.operator_auto_open_after_start(true);
        assert!(!app.operator.open, "выключенная настройка не открывает окно");
        app.operator_auto_open_after_start(false);
        assert!(!app.operator.open);
    }

    #[test]
    fn navigation_goes_through_show_coordinator() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());

        app.show_next();
        assert_eq!(app.show_control.active().unwrap().target_slide, 2);
        app.show_prev();
        assert_eq!(app.show_control.active().unwrap().target_slide, 1);
        app.show_go_to(7);
        assert_eq!(app.show_control.active().unwrap().target_slide, 7);
        app.show_go_to_last();
        assert_eq!(app.show_control.active().unwrap().target_slide, 10);
        app.show_next();
        assert_eq!(
            app.show_control.active().unwrap().target_slide,
            10,
            "за последним слайдом цель не меняется"
        );
        app.show_go_to(0);
        assert_eq!(
            app.show_control.active().unwrap().target_slide,
            10,
            "нулевой номер отклоняется"
        );
    }

    #[test]
    fn hotkeys_home_end_and_bounds() {
        let left = [key_event(egui::Key::ArrowLeft, false)];
        let home = [key_event(egui::Key::Home, false)];
        let end = [key_event(egui::Key::End, false)];
        let right = [key_event(egui::Key::ArrowRight, false)];
        let repeated = [key_event(egui::Key::ArrowRight, true)];

        assert_eq!(
            operator_key_nav(&left, false, false, 1, Some(5)),
            None,
            "первый слайд — граница"
        );
        assert_eq!(
            operator_key_nav(&home, false, false, 3, Some(5)),
            Some(OperatorNav::First)
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 3, Some(5)),
            Some(OperatorNav::Last)
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 5, Some(5)),
            None,
            "последний слайд — граница"
        );
        assert_eq!(
            operator_key_nav(&right, false, false, 5, Some(5)),
            None,
            "вперёд за последним слайдом запрещено"
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 5, None),
            None,
            "End без общего числа слайдов не выдумывает номер"
        );
        assert_eq!(
            operator_key_nav(&repeated, false, false, 1, Some(5)),
            None,
            "автоповтор не создаёт второе действие"
        );
    }

    #[test]
    fn hotkeys_are_suppressed_while_typing() {
        let right = [key_event(egui::Key::ArrowRight, false)];
        assert_eq!(operator_key_nav(&right, true, false, 1, Some(5)), None);
        assert_eq!(
            operator_key_nav(&right, false, true, 1, Some(5)),
            None,
            "закрывающаяся группа не принимает навигацию"
        );
    }

    #[test]
    fn thumbnails_are_virtualized_and_scroll_does_not_change_target() {
        let (first, last) = visible_thumbnail_indices(0.0, 1400.0, 132.0, 8.0, 100);
        assert_eq!(first, 0);
        assert!(last > 0 && last < 20, "в кадре только видимые элементы: {last}");
        let (first, last) = visible_thumbnail_indices(7000.0, 8400.0, 132.0, 8.0, 100);
        assert!(first > 40 && last < 70, "дальняя прокрутка: {first}..{last}");
        assert!(last <= 100);

        let mut engine = crate::preview::PreviewEngine::new(
            crate::preview::PreviewCache::open_with_limits(
                std::env::temp_dir().join(format!(
                    "operator_virtual_{}_{}",
                    std::process::id(),
                    Instant::now().elapsed().as_nanos()
                )),
                1024 * 1024,
                32,
            )
            .unwrap(),
        );
        engine.select_material(SHA, NAME, std::env::temp_dir().join("deck.pptx"));
        engine.set_target(10);
        engine.set_thumbnail_range(50, 60);
        assert_eq!(engine.thumbnail_range(), Some((50, 60)));
        assert_eq!(engine.target_slide(), Some(10), "прокрутка не меняет цель");
    }

    #[test]
    fn material_a_b_a_uses_distinct_keys_and_returns_to_a() {
        let mut app = app();
        let path_a = std::env::temp_dir().join("operator-a.pptx");
        let path_b = std::env::temp_dir().join("operator-b.pptx");
        app.preview.select_material(SHA, "a.pptx", &path_a);
        app.preview.set_target(5);
        let key_a = app.preview.current_key().unwrap();
        app.preview.select_material(OTHER_SHA, "b.pptx", &path_b);
        assert_eq!(app.preview.target_slide(), Some(1), "новый материал начинается с 1");
        let key_b = app.preview.current_key().unwrap();
        assert_ne!(key_a, key_b);
        app.preview.select_material(SHA, "a.pptx", &path_a);
        assert_eq!(app.preview.material().unwrap().sha256, SHA);
        assert_eq!(app.preview.target_slide(), Some(1));
    }

    #[test]
    fn timer_starts_on_first_shown_and_resets_for_new_group() {
        let t0 = Instant::now();
        let mut show = show_coordinator::ShowCoordinator::default();
        let seeds = vec![ParticipantSeed {
            agent_id: "agent-a".into(),
            session_id: 1,
            show_id: 11,
            slide_sync: true,
        }];
        let _ = show.start(1, meta(SHA), seeds);
        let mut timer = OperatorTimer::default();
        timer.tick(&show, t0);
        assert!(!timer.running(), "до подтверждения Shown таймер ждёт");

        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: 11,
            phase: PresentationPhase::Shown,
            file: Some(meta(SHA)),
            error: None,
            focus: PresentationFocus::NotApplicable,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(10),
            state_seq: 1,
        };
        show.on_status("agent-a", &status, t0);
        timer.tick(&show, t0 + Duration::from_secs(5));
        assert_eq!(timer.elapsed(t0 + Duration::from_secs(5)), Some(Duration::from_secs(5)));

        let seeds = vec![ParticipantSeed {
            agent_id: "agent-b".into(),
            session_id: 2,
            show_id: 22,
            slide_sync: true,
        }];
        let _ = show.start(2, meta(SHA), seeds);
        timer.tick(&show, t0 + Duration::from_secs(20));
        assert!(!timer.running(), "новая группа начинает отсчёт заново");
        assert_eq!(timer.elapsed(t0 + Duration::from_secs(20)), None);
    }

    #[test]
    fn timer_survives_operator_window_reopen() {
        let mut app = app();
        let t0 = Instant::now();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, t0);
        app.operator_tick(t0 + Duration::from_secs(4));
        assert_eq!(app.operator.timer.elapsed(t0 + Duration::from_secs(4)), Some(Duration::from_secs(4)));
        app.operator.open = false;
        app.operator.open = true;
        app.operator_tick(t0 + Duration::from_secs(6));
        assert_eq!(app.operator.timer.elapsed(t0 + Duration::from_secs(6)), Some(Duration::from_secs(6)));
    }

    #[test]
    fn offline_and_out_of_sync_participants_are_explicit() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        shown(&mut app, &handles, 3, 10, Instant::now());

        let view = app.operator_group_view().unwrap();
        assert_eq!(view.target, 1);
        assert!(view
            .participants
            .iter()
            .all(|participant| participant.sync == SlideSyncState::OutOfSync));
        assert_eq!(view.synced, Some((0, 2)));

        app.show_control.revoke_sessions();
        let view = app.operator_group_view().unwrap();
        assert!(view
            .participants
            .iter()
            .all(|participant| participant.sync == SlideSyncState::Offline));
        assert_eq!(sync_color(SlideSyncState::Offline), GRAY);
        assert_eq!(sync_color(SlideSyncState::Unknown), GRAY);
        assert_eq!(sync_color(SlideSyncState::OutOfSync), Color32::from_rgb(0xd8, 0xa0, 0x2a));
    }

    #[test]
    fn focus_warning_does_not_break_slide_synchronization() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: handles[0].1,
            phase: PresentationPhase::Shown,
            file: Some(meta(SHA)),
            error: Some("Показ виден, но клавиатурный фокус не подтверждён".into()),
            focus: PresentationFocus::Unconfirmed,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(10),
            state_seq: 1,
        };
        app.show_control
            .on_status("agent-a", &status, Instant::now());
        let view = app.operator_group_view().unwrap();
        let participant = &view.participants[0];
        assert_eq!(participant.sync, SlideSyncState::Synchronized);
        assert_eq!(participant.focus, PresentationFocus::Unconfirmed);
        assert_eq!(view.synced, Some((1, 1)));
    }

    #[test]
    fn manual_sync_uses_existing_group_operation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 3, 10, Instant::now());
        let agent = app
            .show_control
            .active()
            .unwrap()
            .participants
            .get("agent-a")
            .unwrap();
        assert_eq!(agent.current_slide, Some(3));
        assert!(agent.pending.is_none());

        app.show_synchronize();
        let agent = app
            .show_control
            .active()
            .unwrap()
            .participants
            .get("agent-a")
            .unwrap();
        assert!(
            agent.pending.is_some(),
            "ручная синхронизация ставит существующий групповой переход"
        );
        assert_eq!(app.show_control.active().unwrap().target_slide, 1);
    }

    #[test]
    fn open_error_of_one_participant_is_shown() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        app.show_control.on_open_error(
            "agent-a",
            1,
            handles[0].1,
            "PowerPoint недоступен".into(),
        );
        let view = app.operator_group_view().unwrap();
        let participant = &view.participants[0];
        assert_eq!(participant.phase, PresentationPhase::Failed);
        assert_eq!(participant.error.as_deref(), Some("PowerPoint недоступен"));
    }

    #[test]
    fn close_with_partial_success_keeps_window_open() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        let now = Instant::now();
        shown(&mut app, &handles, 1, 10, now);
        app.operator.open = true;
        app.fleet_close_presentations();
        assert!(app.operator_group_view().unwrap().closing);

        send_status(
            &mut app,
            "agent-a",
            handles[0].1,
            2,
            PresentationPhase::Idle,
            None,
            None,
            now,
        );
        assert!(
            app.operator_group_view().is_some(),
            "группа ждёт подтверждения второго Agent"
        );
        send_status(
            &mut app,
            "agent-b",
            handles[1].1,
            2,
            PresentationPhase::Idle,
            None,
            None,
            now,
        );
        assert!(app.operator_group_view().is_none());
        assert!(app.operator.open, "окно оператора остаётся открытым");
    }

    #[test]
    fn independent_local_material_survives_operator_close_and_group_close() {
        let mut app = app();
        app.session.items.push(Item {
            id: 1,
            name: "local.pdf".into(),
            kind: "PDF".into(),
            src: std::env::temp_dir().join("local.pdf"),
            pdf: Some(std::env::temp_dir().join("local.pdf")),
            pages: 3,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.apply(Cmd::Open { id: 1 });
        let local_gen = app.session.show.as_ref().unwrap().gen;
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.operator_open();
        app.operator.open = false;
        assert_eq!(app.session.show.as_ref().map(|show| show.gen), Some(local_gen));

        app.fleet_close_presentations();
        assert_eq!(
            app.session.show.as_ref().map(|show| show.gen),
            Some(local_gen),
            "закрытие группы не закрывает независимый локальный материал"
        );
    }

    #[test]
    fn preview_unavailable_does_not_block_remote_navigation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.preview_worker_unavailable("тестовая недоступность");
        assert!(app.preview_material_error.is_some());
        app.show_next();
        assert_eq!(app.show_control.active().unwrap().target_slide, 2);
    }

    #[test]
    fn thumbnail_click_selects_slide_through_coordinator() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let ctx = app.ctx.clone();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0));
        let mut close = false;
        let first = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let _ = ctx.run(first, |ctx| app.operator_ui(ctx, &mut close));
        let pos = egui::pos2(356.0, 680.0);
        let press = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(press, |ctx| app.operator_ui(ctx, &mut close));
        let release = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(release, |ctx| app.operator_ui(ctx, &mut close));
        assert_eq!(
            app.show_control.active().unwrap().target_slide,
            3,
            "клик по третьей миниатюре создаёт групповой переход"
        );
    }

    #[test]
    fn long_thumbnail_strip_renders_only_visible_items() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 100, Instant::now());
        app.preview.select_material(SHA, NAME, std::env::temp_dir().join("operator-long.pptx"));
        app.preview.set_target(50);
        app.operator.last_target = Some(50);
        app.operator.scroll_target = Some(50);
        let ctx = app.ctx.clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1366.0, 768.0),
            )),
            ..Default::default()
        };
        let mut close = false;
        let _ = ctx.run(input, |ctx| app.operator_ui(ctx, &mut close));
        let range = app.preview.thumbnail_range().unwrap();
        assert!(
            range.1 < 100,
            "в очередь попали только видимые миниатюры, а не все 100: {range:?}"
        );
        assert!(range.0 <= 50 && range.1 >= 50);
    }

    #[test]
    fn controller_shutdown_with_operator_open_is_idempotent() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.operator.open = true;
        let mut barrier = app.begin_shutdown_controller();
        assert!(app.shutdown_begun);
        assert!(app.operator.open, "закрытие Controller не трогает окно оператора");
        let mut again = app.begin_shutdown_controller();
        assert_eq!(again.poll(), ShutdownStatus::Completed);
        let deadline = Instant::now() + Duration::from_secs(2);
        while barrier.poll() != ShutdownStatus::Completed && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(barrier.poll(), ShutdownStatus::Completed);
    }
}

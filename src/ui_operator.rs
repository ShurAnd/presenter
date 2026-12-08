//! Рабочее место технического оператора (этап 5.2.2).
//!
//! Окно — отдельный immediate viewport того же `App`: команды, сеть, COM и
//! предпросмотр остаются в одном Controller. `ShowCoordinator` остаётся
//! единственным источником целевого слайда, участников и синхронизации.

use super::*;
use crate::fleet::offline;
use crate::fleet::protocol::{
    PresentationFocus, PresentationPhase, VideoControl, VideoPhase, VideoStatus,
};
use crate::fleet::registry::AgentConnectionState;
use crate::preview::PreviewState;
use crate::show_coordinator::{SlideSyncState, LOCAL_TARGET};

const OPERATOR_VIEWPORT: &str = "operator-window";
pub(crate) const OPERATOR_WINDOW_TITLE: &str = "Presentator — режим оператора";

/// Восстановить нормальную геометрию отдельного окна оператора. Координаты и
/// размеры — в точках egui. Если сохранённый монитор отсутствует, окно
/// возвращается в центр основного; размеры ограничиваются доступной областью.
pub(crate) fn operator_window_geometry(
    saved: Option<[f32; 4]>,
    monitors: &[[f32; 4]],
) -> (egui::Pos2, egui::Vec2) {
    let primary = monitors.first().copied().unwrap_or([0.0, 0.0, 1920.0, 1080.0]);
    let default_size = |monitor: [f32; 4]| {
        egui::vec2(
            (monitor[2] * 0.92).clamp(640.0, 1800.0).min(monitor[2].max(320.0)),
            (monitor[3] * 0.90).clamp(430.0, 1000.0).min(monitor[3].max(240.0)),
        )
    };
    let centered = |monitor: [f32; 4], size: egui::Vec2| {
        egui::pos2(
            monitor[0] + ((monitor[2] - size.x) * 0.5).max(0.0),
            monitor[1] + ((monitor[3] - size.y) * 0.5).max(0.0),
        )
    };
    let Some([x, y, w, h]) = saved.filter(|rect| {
        rect.iter().all(|value| value.is_finite()) && rect[2] >= 200.0 && rect[3] >= 150.0
    }) else {
        let size = default_size(primary);
        return (centered(primary, size), size);
    };
    let center = (x + w * 0.5, y + h * 0.5);
    let Some(monitor) = monitors.iter().copied().find(|monitor| {
        center.0 >= monitor[0]
            && center.0 < monitor[0] + monitor[2]
            && center.1 >= monitor[1]
            && center.1 < monitor[1] + monitor[3]
    }) else {
        let size = default_size(primary);
        return (centered(primary, size), size);
    };
    let max_w = monitor[2].max(320.0);
    let max_h = monitor[3].max(240.0);
    let size = egui::vec2(
        w.clamp(640.0_f32.min(max_w), max_w),
        h.clamp(430.0_f32.min(max_h), max_h),
    );
    let pos = egui::pos2(
        x.clamp(monitor[0], monitor[0] + (max_w - size.x).max(0.0)),
        y.clamp(monitor[1], monitor[1] + (max_h - size.y).max(0.0)),
    );
    (pos, size)
}

/// FIX №6.5.2: критические органы управления Controller имеют постоянные
/// размеры и порядок. Состояние меняет только enabled/подпись внутри слота.
pub(crate) const CONTROLLER_CONTROL_HEIGHT: f32 = 26.0;
pub(crate) const CONTROLLER_CONTROL_GAP: f32 = 5.0;
pub(crate) const CONTROLLER_TIMER_WIDTH: f32 = 92.0;
pub(crate) const CONTROLLER_COUNTER_WIDTH: f32 = 92.0;

pub(crate) struct ControllerControlSpec {
    pub(crate) label: &'static str,
    pub(crate) width: f32,
}

/// Постоянная модель первой строки. Тесты проверяют её независимо от
/// состояния показа; сама отрисовка использует эти же слоты.
pub(crate) const CONTROLLER_PRIMARY_CONTROLS: [ControllerControlSpec; 7] = [
    ControllerControlSpec { label: "Запустить", width: 92.0 },
    ControllerControlSpec { label: "Закрыть показ", width: 124.0 },
    ControllerControlSpec { label: "Фон", width: 56.0 },
    ControllerControlSpec { label: "Часы", width: 60.0 },
    ControllerControlSpec { label: "Таймер", width: 70.0 },
    ControllerControlSpec { label: "Восстановить показ", width: 140.0 },
    ControllerControlSpec { label: "Синхронизировать", width: 146.0 },
];

fn fixed_control(
    ui: &mut egui::Ui,
    label: &str,
    color: Color32,
    width: f32,
    enabled: bool,
) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                [width, CONTROLLER_CONTROL_HEIGHT],
                cbutton(label, color),
            )
        })
        .inner;
    if response.clicked() {
        // Нажатие кнопки не должно оставлять клавиатурный фокус на ней:
        // следующая Left/Right обязана управлять показом.
        ui.memory_mut(|memory| memory.surrender_focus(response.id));
    }
    response
}

/// Доступность стрелок не зависит от того, успел ли PowerPoint сообщить
/// total: для самостоятельного PPTX/PDF навигация допустима сразу.
fn operator_navigation_allowed(
    group_kind: Option<crate::material::MaterialKind>,
    group_closing: bool,
    total: u32,
    standalone_kind: Option<crate::material::MaterialKind>,
) -> bool {
    if group_kind.is_some() {
        group_kind.is_some_and(crate::material::MaterialKind::supports_navigation)
            && !group_closing
    } else {
        standalone_kind.is_some_and(crate::material::MaterialKind::supports_navigation)
            || total > 0
    }
}

fn fixed_control_slot(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, CONTROLLER_CONTROL_HEIGHT),
        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| add(ui),
    );
}

fn offline_size_text(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} ГиБ", value / GIB)
    } else if value >= MIB {
        format!("{:.1} МиБ", value / MIB)
    } else if value >= KIB {
        format!("{:.0} КиБ", value / KIB)
    } else {
        format!("{bytes} Б")
    }
}

#[derive(Clone, Debug)]
struct VideoSeekPending {
    target: f64,
    from: f64,
    sha256: String,
    since: Instant,
}

const VIDEO_SEEK_CONFIRM_TIMEOUT: Duration =
    crate::show_coordinator::VIDEO_SEEK_CONFIRM_TIMEOUT;

pub(crate) struct OperatorState {
    pub(crate) open: bool,    pub(crate) material_details: Option<u64>,
    agent_search: String,
    problems_only: bool,
    device_details: Option<String>,
    compact_page: usize,
    workspace_left_open: bool,
    workspace_right_open: bool,
    pub(crate) local_controls_open: bool,
    goto_buf: String,
    goto_error: Option<String>,
    timer: OperatorTimer,
    scroll_target: Option<u32>,
    last_target: Option<u32>,
    /// Позиция задаётся один раз при открытии, чтобы окно не уезжало за
    /// нижний край экрана; затем пользователь может двигать его сам.
    positioned: bool,
    /// Последняя нормальная геометрия окна оператора (точки egui).
    last_geometry: Option<[f32; 4]>,
    geometry_dirty: bool,
    /// Ползунок групповой перемотки видео: значение, пока идёт drag.
    video_seek_value: Option<f64>,
    video_seek_active: bool,
    video_seek_pending: Option<VideoSeekPending>,
    titlebar_dark: Option<bool>,
}

impl Default for OperatorState {
    fn default() -> Self {
        Self {
            open: false,
            material_details: None,
            agent_search: String::new(),
            problems_only: false,
            device_details: None,
            compact_page: 1,
            workspace_left_open: true,
            workspace_right_open: true,
            local_controls_open: false,
            goto_buf: String::new(),
            goto_error: None,
            timer: OperatorTimer::default(),
            scroll_target: None,
            last_target: None,
            positioned: false,
            last_geometry: None,
            geometry_dirty: false,
            video_seek_value: None,
            video_seek_active: false,
            video_seek_pending: None,
            titlebar_dark: None,
        }
    }
}

#[derive(Default)]
struct OperatorTimer {
    group_id: Option<u64>,
    started_at: Option<Instant>,
    /// Время до перезапуска Controller; не зависит от загрузки компьютера.
    offset: Duration,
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
                    self.offset = show.timer_offset();
                    self.frozen = None;
                    self.material = active.material.name.clone();
                }
                if self.started_at.is_none() {
                    self.started_at = show.started_at();
                }
            }
            None => {
                if let Some(started) = self.started_at.take() {
                    self.frozen = Some(now.saturating_duration_since(started) + self.offset);
                }
                self.group_id = None;
            }
        }
    }

    fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.started_at
            .map(|started| now.saturating_duration_since(started) + self.offset)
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
    if pressed(egui::Key::PageUp) {
        (target > 1).then_some(OperatorNav::Prev)
    } else if pressed(egui::Key::PageDown)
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

fn visible_thumbnail_rows(
    min_y: f32,
    max_y: f32,
    cell_h: f32,
    gap: f32,
    total: usize,
) -> (usize, usize) {
    if total == 0 || cell_h <= 0.0 {
        return (0, 0);
    }
    let step = (cell_h + gap).max(1.0);
    let first = ((min_y.max(0.0) / step).floor() as usize).min(total);
    let last = (((max_y.max(0.0) / step).ceil() as usize) + 1).min(total);
    (first, last)
}

fn thumbnail_key_matches(
    ready: bool,
    key: Option<&crate::preview::PreviewKey>,
    expected_sha: Option<&str>,
) -> bool {
    ready
        && key.is_some_and(|key| {
            expected_sha.is_none_or(|sha| {
                sha.is_empty() || key.sha256.eq_ignore_ascii_case(sha)
            })
        })
}

fn operator_thumb_cell(available_width: f32) -> (f32, f32, f32) {
    let cell_w = available_width.clamp(132.0, 190.0);
    let image_h = (cell_w * 9.0 / 16.0).max(72.0);
    (cell_w, image_h, image_h + 18.0)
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

/// Минимальная ширина рабочей области, при которой материалы, показ и
/// устройства видны одновременно. Меньше — компактные вкладки.
pub(crate) const OPERATOR_WIDE_MIN_WIDTH: f32 = 960.0;

/// Вписать изображение в прямоугольник с сохранением пропорций.
fn fit_rect(outer: egui::Rect, image: egui::Vec2) -> egui::Rect {
    let k = (outer.width() / image.x.max(1.0))
        .min(outer.height() / image.y.max(1.0))
        .max(0.0);
    egui::Rect::from_center_size(outer.center(), image * k)
}

/// Контрастный цвет таймера: `ui_live()` — фоновая заливка, а не цвет текста.
fn timer_color(running: bool) -> Color32 {
    if running {
        ui_ink()
    } else {
        ui_muted()
    }
}

/// Постоянная техническая строка не показывается, но важные ошибки и
/// предупреждения остаются видимыми оператору.
fn status_is_critical(status: &str) -> bool {
    let lower = status.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    [
        "ошиб",
        "не удалось",
        "недоступ",
        "не отвеч",
        "отклон",
        "занят",
        "тайм-аут",
        "не подтвержд",
        "провал",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn position_word(kind: Option<crate::material::MaterialKind>) -> &'static str {
    kind.map_or("слайд", crate::material::MaterialKind::position_label)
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

fn toggle_details(details: &mut Option<String>, id: &str) {
    *details = if details.as_deref() == Some(id) { None } else { Some(id.to_owned()) };
}

fn participant_problem(p: &ParticipantView) -> bool {
    p.video.as_ref().is_some_and(|v| v.state == VideoPhase::Failed || v.mute_error.is_some())
        || p.error.is_some() || p.transition_error.is_some() || p.transfer_error.is_some()
        || !p.online || p.locally_closed || p.phase == PresentationPhase::Failed
        || p.focus == PresentationFocus::Unconfirmed
        || matches!(p.sync, SlideSyncState::OutOfSync | SlideSyncState::RecoveryFailed | SlideSyncState::Offline)
        || p.restore.as_ref().is_some_and(|r| matches!(r.outcome,
            show_coordinator::RestoreOutcome::Impossible | show_coordinator::RestoreOutcome::Unconfirmed | show_coordinator::RestoreOutcome::Unavailable))
}

fn participant_lamps(p: &ParticipantView, group: Option<&GroupView>) -> Vec<(dashboard::Lamp, Color32, String)> {
    use dashboard::Lamp;
    let live = p.online && !p.locally_closed && p.phase == PresentationPhase::Shown;
    let phase_color = match p.phase {
        PresentationPhase::Shown if live => ok_text_color(),
        PresentationPhase::Failed => RED,
        PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Closing if p.online => ui_accent(),
        _ => ui_muted(),
    };
    let mut lamps = vec![(Lamp::Show, phase_color, phase_label(p.phase).into())];
    if p.chairman { lamps.insert(0, (Lamp::Chair, ui_accent(), "Председатель".into())); }
    if p.transfer_active { lamps.push((Lamp::Transfer, ui_accent(), format!("Передача {}%",p.transfer_percent))); }
    let focus_label = match p.focus {
        PresentationFocus::Confirmed => "подтверждён", PresentationFocus::Unconfirmed => "не подтверждён",
        PresentationFocus::Unknown => "неизвестен", PresentationFocus::NotApplicable => "неприменим",
    };
    let focus_color = match p.focus {
        PresentationFocus::Confirmed if live => ok_text_color(),
        PresentationFocus::Unconfirmed => warn_text_color(),
        _ => ui_muted(),
    };
    lamps.push((Lamp::Focus, focus_color, format!("Фокус: {focus_label}")));
    if group.is_some_and(|g| g.kind.is_some_and(material::MaterialKind::supports_navigation)) {
        lamps.push((Lamp::Sync, if live { sync_color(p.sync) } else { ui_muted() },sync_label(p.sync).into()));
    }
    if let Some(target) = group.and_then(|g| g.target_click).filter(|_| p.animation_sync && p.actual_mode == Some(material::DisplayMode::Native)) {
        let color = match p.click_index {
            Some(click) if live && click == target && p.sync == SlideSyncState::Synchronized => ok_text_color(),
            Some(_) if live => warn_text_color(),
            _ => ui_muted(),
        };
        lamps.push((Lamp::Steps,color,format!("Шаг: {}, цель {target}",p.click_index.map_or_else(|| "?".into(), |n| n.to_string()))));
    }
    if let Some(video) = &p.video {
        let color = if video.mute_error.is_some() { RED } else if p.video_muted_pending.is_some() { ui_accent() } else if live && video.muted_confirmed.is_some() { ok_text_color() } else { ui_muted() };
        let label = match video.muted_confirmed { Some(true) => "Звук выключен", Some(false) => "Звук включён", None => "Звук не подтверждён" };
        lamps.push((Lamp::Sound,color,label.into()));
    }
    if let Some(restore) = &p.restore { lamps.push((Lamp::Restore,restore_color(restore.outcome),restore.detail.clone())); }
    lamps
}

fn display_mode_label(mode: crate::material::DisplayMode) -> &'static str {
    match mode {
        crate::material::DisplayMode::Native => "PPTX",
        crate::material::DisplayMode::Raster => "Картинки",
    }
}

/// Зелёный текст статуса: в тёмной теме светлее, чтобы читаться на фоне панели.
fn ok_text_color() -> Color32 {
    theme::tone(Color32::from_rgb(21, 109, 67), Color32::from_rgb(111, 217, 138))
}

/// Жёлтый/оранжевый текст предупреждения: в тёмной теме светлее.
pub(crate) fn warn_text_color() -> Color32 {
    theme::tone(Color32::from_rgb(131, 83, 8), Color32::from_rgb(255, 196, 92))
}

fn sync_color(state: SlideSyncState) -> Color32 {
    match state {
        SlideSyncState::Synchronized => ok_text_color(),
        SlideSyncState::Pending | SlideSyncState::Recovering => ui_accent(),
        SlideSyncState::OutOfSync | SlideSyncState::WaitingMaterial => warn_text_color(),
        SlideSyncState::RecoveryFailed => RED,
        // Offline и неподтверждённое состояние — серые, цвет всегда дополнен
        // текстовой подписью.
        SlideSyncState::Unknown | SlideSyncState::Offline | SlideSyncState::Unsupported => GRAY,
    }
}

/// Небольшая корона председателя, нарисованная средствами темы. Отдельный
/// Unicode-символ не используется: проверка интерфейса запрещает такие значки.
fn chairman_crown(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 11.0), egui::Sense::hover());
    let color = ui_accent();
    let painter = ui.painter();
    let left = rect.left();
    let right = rect.right();
    let top = rect.top();
    let bottom = rect.bottom();
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(left, bottom - 4.0), egui::pos2(right, bottom)),
        1.0,
        color,
    );
    for (center, half) in [
        (left + 2.5, 2.5),
        ((left + right) * 0.5, 3.0),
        (right - 2.5, 2.5),
    ] {
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(center - half, bottom - 3.0),
                egui::pos2(center, top),
                egui::pos2(center + half, bottom - 3.0),
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
}

fn chairman_phase_label(phase: crate::show_coordinator::ChairmanTransferPhase) -> &'static str {
    use crate::show_coordinator::ChairmanTransferPhase;
    match phase {
        ChairmanTransferPhase::Preparing => "переключение режимов",
        ChairmanTransferPhase::AwaitingPosition => "ожидание позиции",
        ChairmanTransferPhase::AwaitingAuthority => "подтверждение полномочий",
        ChairmanTransferPhase::Failed => "ошибка назначения",
    }
}

fn sync_label(state: SlideSyncState) -> &'static str {
    match state {
        SlideSyncState::Synchronized => "синхронизирован",
        SlideSyncState::OutOfSync => "рассинхронизация",
        SlideSyncState::Pending => "переход",
        SlideSyncState::Unknown => "нет подтверждения",
        SlideSyncState::Offline => "нет связи",
        SlideSyncState::Unsupported => "без синхронизации",
        SlideSyncState::Recovering => "восстановление",
        SlideSyncState::WaitingMaterial => "ожидание материала",
        SlideSyncState::RecoveryFailed => "ошибка восстановления",
    }
}

fn restore_label(outcome: crate::show_coordinator::RestoreOutcome) -> &'static str {
    use crate::show_coordinator::RestoreOutcome;
    match outcome {
        RestoreOutcome::AlreadyHealthy => "Показ уже исправен",
        RestoreOutcome::Restored => "Показ восстановлен",
        RestoreOutcome::InProgress => "Восстановление выполняется",
        RestoreOutcome::Unavailable => "Устройство недоступно",
        RestoreOutcome::Impossible => "Восстановление невозможно",
        RestoreOutcome::Unconfirmed => "Результат не подтверждён"
    }
}

fn restore_color(outcome: crate::show_coordinator::RestoreOutcome) -> Color32 {
    use crate::show_coordinator::RestoreOutcome;
    match outcome {
        RestoreOutcome::AlreadyHealthy | RestoreOutcome::Restored => ok_text_color(),
        RestoreOutcome::InProgress => BLUE,
        RestoreOutcome::Unavailable | RestoreOutcome::Unconfirmed => warn_text_color(),
        RestoreOutcome::Impossible => RED
    }
}

fn restore_summary(participants: &[ParticipantView]) -> Option<String> {
    use crate::show_coordinator::RestoreOutcome;
    let results: Vec<_> = participants.iter().filter_map(|participant| participant.restore.as_ref()).collect();
    if results.is_empty() {
        return None;
    }
    let count = |outcome| results.iter().filter(|result| result.outcome == outcome).count();
    let mut parts = Vec::new();
    for (outcome, label) in [
        (RestoreOutcome::AlreadyHealthy, "уже исправны"),
        (RestoreOutcome::Restored, "восстановлены"),
        (RestoreOutcome::InProgress, "выполняется"),
        (RestoreOutcome::Unavailable, "недоступны"),
        (RestoreOutcome::Impossible, "невозможно"),
        (RestoreOutcome::Unconfirmed, "не подтверждены")
    ] {
        let count = count(outcome);
        if count > 0 {
            parts.push(format!("{label}: {count}"));
        }
    }
    let failed = count(RestoreOutcome::Unavailable) + count(RestoreOutcome::Impossible) + count(RestoreOutcome::Unconfirmed);
    let succeeded = count(RestoreOutcome::AlreadyHealthy) + count(RestoreOutcome::Restored);
    let prefix = if failed > 0 && succeeded > 0 {
        "Частичный результат восстановления"
    } else if count(RestoreOutcome::InProgress) > 0 {
        "Восстановление показа"
    } else {
        "Результат восстановления"
    };
    Some(format!("{prefix} — {}", parts.join(" · ")))
}

#[derive(Clone)]
struct ParticipantView {
    agent_id: String,
    name: String,
    phase: PresentationPhase,
    desired_mode: crate::material::DisplayMode,
    actual_mode: Option<crate::material::DisplayMode>,
    transition_phase: Option<crate::show_coordinator::DisplayTransitionPhase>,
    transition_error: Option<String>,
    actual_material: Option<String>,
    actual: Option<crate::material::ShowPosition>,
    total: Option<u32>,
    click_index: Option<i32>,
    click_count: Option<i32>,
    animation_sync: bool,
    embedded_media: bool,
    media: Option<Vec<crate::fleet::protocol::MediaObjectStatus>>,
    sync: SlideSyncState,
    focus: PresentationFocus,
    locally_closed: bool,
    restore: Option<crate::show_coordinator::RestoreResult>,
    chairman: bool,
    chairman_capable: bool,
    video_chairman_capable: bool,
    video_seek_capable: bool,
    chairman_candidate: bool,
    error: Option<String>,
    retired: bool,
    online: bool,
    video: Option<VideoStatus>,
    video_desired_muted: bool,
    video_muted_pending: Option<bool>,
    transfer_ready: bool,
    transfer_error: Option<String>,
    transfer_active: bool,
    transfer_percent: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct VideoCounts {
    total: usize,
    online: usize,
    ready: usize,
    playing: usize,
    paused: usize,
    stopped: usize,
    ended: usize,
    preparing: usize,
    failed: usize,
    errors: usize,
    desired_muted: usize,
    confirmed_muted: usize,
    mute_pending: usize,
}

#[derive(Clone)]
struct ChairmanTransferView {
    candidate_name: String,
    phase: crate::show_coordinator::ChairmanTransferPhase,
}

#[derive(Clone)]
struct GroupView {
    group_id: u64,
    material: String,
    sha256: String,
    kind: Option<crate::material::MaterialKind>,
    target: u32,
    total: Option<u32>,
    target_click: Option<i32>,
    click_count: Option<i32>,
    restore_click: Option<i32>,
    /// Медиа текущего слайда: None — список недоступен.
    media: Option<Vec<crate::fleet::protocol::MediaObjectStatus>>,
    closing: bool,
    participants: Vec<ParticipantView>,
    retired: Vec<ParticipantView>,
    synced: Option<(usize, usize)>,
    chairman_name: Option<String>,
    transfer: Option<ChairmanTransferView>,
    video: Option<VideoCounts>,
    video_seek: Option<crate::show_coordinator::VideoSeekView>,
}

fn video_participant_state(participant: &ParticipantView) -> Option<VideoPhase> {
    participant
        .video
        .as_ref()
        .map(|video| video.state)
        .or_else(|| (participant.phase == PresentationPhase::Preparing).then_some(VideoPhase::Preparing))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoRoute {
    LocalOperator,
    Fleet,
}

fn video_route(group_active: bool, standalone: bool, has_operator_video: bool) -> VideoRoute {
    if !group_active && standalone && has_operator_video {
        VideoRoute::LocalOperator
    } else {
        VideoRoute::Fleet
    }
}

fn video_seek_phase_allowed(phase: VideoPhase) -> bool {
    matches!(
        phase,
        VideoPhase::Ready
            | VideoPhase::Playing
            | VideoPhase::Paused
            | VideoPhase::Stopped
            | VideoPhase::Ended
    )
}

fn video_seek_target(position: f64, delta: f64, duration: f64) -> Option<f64> {
    if !position.is_finite()
        || !delta.is_finite()
        || !duration.is_finite()
        || duration <= 0.0
        || position < 0.0
    {
        return None;
    }
    Some((position + delta).clamp(0.0, duration))
}

/// 6.6.4: перемотка, достигающая конца, выполняется существующей командой Stop,
/// а не Seek в длительность файла.
fn video_seek_reaches_end(target: f64, duration: f64) -> bool {
    target.is_finite()
        && duration.is_finite()
        && duration > 0.0
        && target >= duration
}

fn video_seek_confirmed(
    target: f64,
    from: f64,
    actual: f64,
    elapsed: Duration,
    duration: f64,
) -> bool {
    if !target.is_finite()
        || !from.is_finite()
        || !actual.is_finite()
        || !duration.is_finite()
        || duration <= 0.0
    {
        return false;
    }
    // Старая телеметрия ровно на исходной позиции не подтверждает новый Seek.
    if (target - from).abs() > 0.05 && (actual - from).abs() <= 0.05 {
        return false;
    }
    // Допуск фиксированный и не растёт со временем: иначе обычное
    // воспроизведение рано или поздно «подтверждало» бы невыполненный Seek.
    // Параметр elapsed сохранён для совместимости сигнатуры и диагностики.
    let _ = elapsed;
    let target = target.clamp(0.0, duration);
    (actual - target).abs() <= crate::show_coordinator::VIDEO_SEEK_POSITION_TOLERANCE
}

fn video_space_control(phase: VideoPhase) -> Option<VideoControl> {
    match phase {
        VideoPhase::Preparing
        | VideoPhase::Ready
        | VideoPhase::Stopped
        | VideoPhase::Ended => Some(VideoControl::Start),
        VideoPhase::Playing => Some(VideoControl::Pause),
        VideoPhase::Paused => Some(VideoControl::Resume),
        VideoPhase::Closing | VideoPhase::Closed | VideoPhase::Failed => None,
    }
}

fn video_control_label(control: VideoControl) -> &'static str {
    match control {
        VideoControl::Start => "Start",
        VideoControl::Pause => "Pause",
        VideoControl::Resume => "Resume",
        VideoControl::Stop => "Stop",
        VideoControl::Restart => "Restart",
        VideoControl::SetMuted(true) => "Mute",
        VideoControl::SetMuted(false) => "Unmute",
        VideoControl::Seek(_) => "Seek",
    }
}

fn video_phase_label(state: VideoPhase) -> &'static str {
    match state {
        VideoPhase::Preparing => "Подготовка",
        VideoPhase::Ready => "Готово к запуску",
        VideoPhase::Playing => "Воспроизведение",
        VideoPhase::Paused => "Пауза",
        VideoPhase::Stopped => "Остановлено",
        VideoPhase::Ended => "Видео завершено",
        VideoPhase::Closing => "Закрытие",
        VideoPhase::Closed => "Закрыто",
        VideoPhase::Failed => "Ошибка",
    }
}

fn video_phase_color(state: Option<VideoPhase>) -> Color32 {
    match state {
        Some(VideoPhase::Ready) => ok_text_color(),
        Some(VideoPhase::Playing) => GREEN,
        Some(VideoPhase::Paused | VideoPhase::Stopped | VideoPhase::Ended) => ui_accent(),
        Some(VideoPhase::Preparing | VideoPhase::Closing) => ui_accent(),
        Some(VideoPhase::Failed | VideoPhase::Closed) => RED,
        None => ui_muted(),
    }
}

fn video_mute_safe(participant: &ParticipantView) -> bool {
    !participant.video_desired_muted
        || participant
            .video
            .as_ref()
            .is_some_and(|video| video.muted_confirmed == Some(true))
}

fn video_can_start(group: &GroupView) -> bool {
    !group.closing
        && group.participants.iter().any(|participant| {
            participant.online
                && matches!(
                    video_participant_state(participant),
                    Some(VideoPhase::Ready | VideoPhase::Stopped | VideoPhase::Ended)
                )
                && video_mute_safe(participant)
        })
}

fn video_can_pause(group: &GroupView) -> bool {
    !group.closing
        && group
            .participants
            .iter()
            .any(|participant| participant.online && video_participant_state(participant) == Some(VideoPhase::Playing))
}

fn video_can_resume(group: &GroupView) -> bool {
    !group.closing
        && group.participants.iter().any(|participant| {
            participant.online
                && video_participant_state(participant) == Some(VideoPhase::Paused)
                && video_mute_safe(participant)
        })
}

fn video_can_stop(group: &GroupView) -> bool {
    !group.closing
        && group.participants.iter().any(|participant| {
            participant.online
                && matches!(
                    video_participant_state(participant),
                    Some(
                        VideoPhase::Ready
                            | VideoPhase::Playing
                            | VideoPhase::Paused
                            | VideoPhase::Ended
                    )
                )
        })
}

fn video_can_seek(group: &GroupView) -> bool {
    !group.closing
        && group
            .participants
            .iter()
            .any(|participant| !participant.retired && participant.online)
        && group
            .participants
            .iter()
            .filter(|participant| !participant.retired && participant.online)
            .all(|participant| participant.video_seek_capable)
        && group.participants.iter().any(|participant| {
            participant.online
                && video_participant_state(participant).is_some_and(video_seek_phase_allowed)
                && participant
                    .video
                    .as_ref()
                    .and_then(|video| video.duration)
                    .is_some_and(|duration| duration.is_finite() && duration > 0.0)
        })
}

/// Опорная позиция/длительность для ползунка: первый онлайн-участник с
/// известной длительностью. Точная синхронизация после Seek не обещается.
fn video_seek_reference(group: &GroupView) -> Option<(f64, f64)> {
    group
        .participants
        .iter()
        .filter(|participant| !participant.retired && participant.online)
        .filter_map(|participant| {
            let video = participant.video.as_ref()?;
            let duration = video.duration.filter(|value| value.is_finite() && *value > 0.0)?;
            let position = video.position.unwrap_or(0.0).clamp(0.0, duration);
            Some((position, duration))
        })
        .next()
}

fn video_can_restart(group: &GroupView) -> bool {    !group.closing
        && group.participants.iter().any(|participant| {
            participant.online
                && matches!(
                    video_participant_state(participant),
                    Some(
                        VideoPhase::Ready
                            | VideoPhase::Playing
                            | VideoPhase::Paused
                            | VideoPhase::Stopped
                            | VideoPhase::Ended
                    )
                )
                && video_mute_safe(participant)
        })
}

fn video_agent_readiness(
    supported: bool,
    file_error: Option<&str>,
    file_ready: bool,
    file_known: bool,
    participant: Option<&ParticipantView>,
    participating: bool,
) -> (String, Color32) {
    if !supported {
        return ("Agent не поддерживает удалённое видео".into(), RED);
    }
    if file_error.is_some() {
        return ("ошибка передачи видео".into(), RED);
    }
    if file_ready {
        return match participant.and_then(video_participant_state) {
            Some(VideoPhase::Ready) => ("файл передан; видео готово к запуску".into(), ok_text_color()),
            Some(VideoPhase::Playing) => ("файл передан; видео воспроизводится".into(), GREEN),
            Some(VideoPhase::Paused) => ("файл передан; видео на паузе".into(), ui_accent()),
            Some(state @ (VideoPhase::Stopped | VideoPhase::Ended)) => (
                format!("файл передан; {}", video_phase_label(state)),
                ui_accent(),
            ),
            Some(VideoPhase::Preparing) => ("файл передан; подготовка проигрывателя".into(), warn_text_color()),
            Some(VideoPhase::Failed) => ("ошибка проигрывателя видео".into(), RED),
            Some(VideoPhase::Closing | VideoPhase::Closed) => ("видео закрывается".into(), warn_text_color()),
            None if participating => ("файл передан; проигрыватель не подтверждён".into(), warn_text_color()),
            None => ("файл передан; проигрыватель будет подготовлен при запуске".into(), ok_text_color()),
        };
    }
    if file_known {
        ("файл проверен; ожидание передачи".into(), warn_text_color())
    } else {
        ("подготовка файла видео".into(), warn_text_color())
    }
}

fn video_counts(participants: &[ParticipantView]) -> VideoCounts {
    let mut counts = VideoCounts::default();
    for participant in participants.iter().filter(|participant| !participant.retired) {
        counts.total += 1;
        if !participant.online {
            continue;
        }
        counts.online += 1;
        match video_participant_state(participant) {
            Some(VideoPhase::Preparing) => counts.preparing += 1,
            Some(VideoPhase::Ready) => counts.ready += 1,
            Some(VideoPhase::Playing) => counts.playing += 1,
            Some(VideoPhase::Paused) => counts.paused += 1,
            Some(VideoPhase::Stopped) => counts.stopped += 1,
            Some(VideoPhase::Ended) => counts.ended += 1,
            Some(VideoPhase::Failed) => counts.failed += 1,
            Some(VideoPhase::Closing | VideoPhase::Closed) => {}
            None => counts.preparing += 1,
        }
        let playback_error = participant
            .video
            .as_ref()
            .is_some_and(|video| video.playback_error.is_some() || video.mute_error.is_some());
        if participant.error.is_some() || playback_error {
            counts.errors += 1;
        }
        if participant.video_desired_muted {
            counts.desired_muted += 1;
        }
        if participant
            .video
            .as_ref()
            .is_some_and(|video| video.muted_confirmed == Some(true))
        {
            counts.confirmed_muted += 1;
        }
        if participant.video_muted_pending.is_some() {
            counts.mute_pending += 1;
        }
    }
    counts
}

fn video_position_text(participant: &ParticipantView) -> Option<String> {
    let video = participant.video.as_ref()?;
    let position = video.position?;
    let duration = video.duration?;
    Some(format!(
        "{} / {}",
        fmt_seconds(position),
        fmt_seconds(duration)
    ))
}

fn fmt_seconds(value: f64) -> String {
    let total = value.max(0.0).round() as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

#[derive(Clone, Default)]
pub(crate) struct MaterialReadiness {
    /// Используется тестами и диагностикой выбора материала.
    #[allow(dead_code)]
    pub(crate) kind: Option<crate::material::MaterialKind>,
    pub(crate) ready: usize,
    pub(crate) total: usize,
    pub(crate) reasons: Vec<String>,
}

impl App {
    pub(crate) fn operator_open(&mut self) {
        self.operator.open = true;
        self.operator.positioned = false;
        // Повторное открытие показывает текущую цель, а не начало ленты.
        if let Some(target) = self.show_control.active().and_then(|active| active.target_slide.index()) {
            self.operator.scroll_target = Some(target);
            self.operator.last_target = Some(target);
        }
    }

    pub(crate) fn operator_auto_open_after_start(&mut self, started: bool) {
        if started && self.cfg.operator_auto_open {
            self.operator_open();
        }
    }

    /// FIX №6.5.1: первый кадр выбранного/демонстрируемого видео. Запрос
    /// ставится только при смене идентичности файла; старые результаты
    /// отбрасываются, окно и звук не создаются.
    pub(crate) fn media_thumbnail_tick(&mut self, ctx: &egui::Context) {
        if self.shutdown_begun {
            return;
        }
        let desired = self.media_thumbnail_identity();
        if let Some(identity) = desired.as_ref() {
            let failed_same = self
                .video_thumb_error
                .as_ref()
                .is_some_and(|(failed, _)| failed == identity);
            let pending_same = self
                .video_thumbs
                .requested()
                .is_some_and(|(_, pending)| pending == identity);
            let texture_same = self
                .video_thumb_texture
                .as_ref()
                .is_some_and(|(_, ready, _)| ready == identity);
            if !failed_same && !pending_same && !texture_same {
                self.video_thumbs.request(identity.clone());
            }
        } else if self.video_thumbs.requested().is_some() {
            self.video_thumbs.cancel_all();
        }
        for result in self.video_thumbs.poll() {
            if !self
                .video_thumbs
                .is_current(result.request_id, &result.identity)
            {
                continue;
            }
            match result.result {
                Ok(thumb) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [thumb.width as usize, thumb.height as usize],
                        &thumb.rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("video-thumb-{}", result.request_id),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.video_thumb_texture =
                        Some((result.request_id, result.identity, texture));
                    self.video_thumb_error = None;
                }
                Err(error) => {
                    self.video_thumb_error = Some((result.identity, error));
                }
            }
        }
        if let Some((_, identity)) = self.video_thumbs.requested() {
            if !self.video_thumbs.is_alive()
                && !self
                    .video_thumb_error
                    .as_ref()
                    .is_some_and(|(failed, _)| failed == identity)
                && !self
                    .video_thumb_texture
                    .as_ref()
                    .is_some_and(|(_, ready, _)| ready == identity)
            {
                self.video_thumb_error = Some((
                    identity.clone(),
                    "фоновый декодер миниатюр не запущен".into(),
                ));
            }
        }
        let pending = self
            .video_thumbs
            .requested()
            .is_some_and(|(_, identity)| {
                self.video_thumbs.is_alive()
                    && !self
                        .video_thumb_error
                        .as_ref()
                        .is_some_and(|(failed, _)| failed == identity)
                    && !self
                        .video_thumb_texture
                        .as_ref()
                        .is_some_and(|(_, ready, _)| ready == identity)
            });
        if pending {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn media_thumbnail_identity(&mut self) -> Option<crate::video_thumb::VideoThumbIdentity> {
        let active_video = self
            .show_control
            .active()
            .filter(|active| active.kind == Some(crate::material::MaterialKind::Video))
            .map(|active| (active.material.sha256.clone(), active.material.name.clone()));
        if let Some((sha, name)) = active_video {
            // Сначала используем фактический путь операторского runtime, затем
            // локальный исходник группы. Видео не проходит через PreviewEngine,
            // но его первый кадр остаётся доступен существующему video_thumb.
            let path = self
                .operator_runtime_material_key()
                .map(|material| material.path)
                .or_else(|| self.preview_source_for_sha(&sha))
                .or_else(|| {
                    self.session
                        .items
                        .iter()
                        .find(|item| item.name == name)
                        .map(|item| item.src.clone())
                })?;
            return crate::video_thumb::VideoThumbIdentity::from_path(&path);
        }
        if self.show_control.active().is_some() {
            // Активная группа другого формата имеет приоритет над выбором.
            return None;
        }
        let item = self
            .ui
            .selected
            .and_then(|id| self.session.items.iter().find(|item| item.id == id))?;
        if crate::material::MaterialKind::from_name(&item.name)
            != Some(crate::material::MaterialKind::Video)
        {
            return None;
        }
        crate::video_thumb::VideoThumbIdentity::from_path(&item.src)
    }

    pub(crate) fn operator_tick(&mut self, now: Instant) {
        self.operator.timer.tick(&self.show_control, now);
        self.operator_runtime_physical_arrow_tick(now);
        self.operator_video_seek_pending_tick(now);
        self.ppt_close_tick(now);
        let target = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index())
            .or_else(|| {
                self.operator_runtime_local_position()
                    .filter(|position| position.kind.supports_navigation())
                    .map(|position| position.slide)
            });
        if target != self.operator.last_target {
            self.operator.last_target = target;
            self.operator.scroll_target = target;
        }
        if self
            .ui
            .selected
            .is_some_and(|id| !self.session.items.iter().any(|item| item.id == id))
        {
            self.ui.selected = None;
        }
        // Выбор в списке всегда определяет материал ленты. Активная группа
        // задаёт только цель навигации и не должна блокировать просмотр
        // миниатюр другого материала.
        if let Some(id) = self.ui.selected {
            let supported = self
                .session
                .items
                .iter()
                .find(|item| item.id == id)
                .and_then(|item| crate::material::MaterialKind::from_name(&item.name))
                .is_some_and(|kind| {
                    matches!(
                        kind,
                        crate::material::MaterialKind::PowerPoint
                            | crate::material::MaterialKind::Pdf
                            | crate::material::MaterialKind::Image
                    )
                });
            if supported && self.preview_selected != Some(id) {
                self.preview_select_item(id);
                self.operator.scroll_target = Some(1);
            } else if !supported
                && self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| crate::material::MaterialKind::from_name(&item.name))
                    == Some(crate::material::MaterialKind::Video)
            {
                // Видео не использует PreviewEngine: старые миниатюры
                // PPTX/PDF не должны оставаться под новым материалом.
                self.preview_clear_selection();
                self.operator.scroll_target = Some(1);
            }
        }
    }

    fn operator_group_view(&self) -> Option<GroupView> {
        let active = self.show_control.active()?;
        let chairman_id = match self.show_control.control_source() {
            crate::show_coordinator::ControlSource::Chairman(agent_id) => Some(agent_id),
            crate::show_coordinator::ControlSource::Operator => None,
        };
        let candidate_id = self
            .show_control
            .chairman_transfer()
            .map(|transfer| transfer.candidate.clone());
        let sync_snapshot = self
            .fleet
            .controller
            .sync
            .as_ref()
            .map(|sync| sync.snapshot());
        let transfer_key = sync_snapshot.as_ref().and_then(|snapshot| {
            snapshot
                .materials
                .iter()
                .find(|(_, material)| {
                    material.file.as_ref().is_some_and(|file| {
                        file.sha256
                            .eq_ignore_ascii_case(&active.material.sha256)
                            && file.size == active.material.size
                    })
                })
                .map(|(key, _)| key.clone())
        });
        let transfer_material = transfer_key
            .as_ref()
            .and_then(|key| sync_snapshot.as_ref()?.materials.get(key));
        let transfer_file = transfer_key
            .as_ref()
            .and_then(|key| sync_snapshot.as_ref()?.files.get(key));
        let mut participants = Vec::new();
        for participant in active.participants.values() {
            let name = self.fleet
                .registry
                .get(&participant.agent_id)
                .map(|record| record.name.clone())
                .unwrap_or_else(|| participant.agent_id.clone());
            let error = participant
                .pending
                .as_ref()
                .and_then(|pending| pending.error.clone())
                .or_else(|| participant.error.clone());
            participants.push(ParticipantView {
                agent_id: participant.agent_id.clone(),
                name,
                phase: participant.phase,
                desired_mode: participant.display_mode,
                actual_mode: participant.actual_display_mode,
                transition_phase: participant
                    .display_transition
                    .as_ref()
                    .map(|transition| transition.phase),
                transition_error: participant
                    .display_transition
                    .as_ref()
                    .and_then(|transition| transition.error.clone()),
                actual_material: participant.actual_material.as_ref().map(|file| file.name.clone()),
                actual: participant.current_position,
                total: participant.total_slides,
                click_index: participant.current_click,
                click_count: participant.current_click_count,
                animation_sync: participant.animation_sync,
                embedded_media: participant.embedded_media,
                media: participant.current_media.clone(),
                sync: participant.state_in_group(active),
                focus: participant.focus,
                locally_closed: participant.locally_closed,
                restore: self.show_control.restore_result(&participant.agent_id),
                chairman: chairman_id.as_deref() == Some(participant.agent_id.as_str()),
                chairman_capable: participant.chairman_control,
                video_chairman_capable: participant.chairman_video,
                video_seek_capable: participant.video_seek,
                chairman_candidate: candidate_id.as_deref()
                    == Some(participant.agent_id.as_str()),
                error,
                retired: false,
                online: participant.online,
                video: participant.video.status.clone(),
                video_desired_muted: participant.video.desired_muted,
                video_muted_pending: participant.video.muted_pending,
                transfer_ready: participant.agent_id == LOCAL_TARGET
                    || transfer_material
                        .and_then(|material| material.agents.get(&participant.agent_id))
                        .is_some_and(|status| status.ready),
                transfer_error: transfer_material
                    .and_then(|material| material.agents.get(&participant.agent_id))
                    .and_then(|status| status.error.clone()),
                transfer_active: transfer_file.is_some_and(|status| status.active),
                transfer_percent: transfer_file.map_or(0, |status| status.percent),
            });
        }
        let retired = self
            .show_control
            .retired()
            .map(|retired| {
                let p = &retired.participant;
                let name = self.fleet
                    .registry
                    .get(&p.agent_id)
                    .map(|record| record.name.clone())
                    .unwrap_or_else(|| p.agent_id.clone());
                ParticipantView {
                    agent_id: p.agent_id.clone(),
                    name,
                    phase: p.phase,
                    desired_mode: p.display_mode,
                    actual_mode: p.actual_display_mode,
                    transition_phase: p.display_transition.as_ref().map(|transition| transition.phase),
                    transition_error: p.display_transition.as_ref().and_then(|transition| transition.error.clone()),
                    actual_material: p.actual_material.as_ref().map(|file| file.name.clone()),
                    actual: p.current_position,
                    total: p.total_slides,
                    click_index: p.current_click,
                    click_count: p.current_click_count,
                    animation_sync: p.animation_sync,
                    embedded_media: p.embedded_media,
                    media: p.current_media.clone(),
                    sync: p.state(active.target_slide),
                    focus: p.focus,
                    locally_closed: p.locally_closed,
                    restore: None,
                    chairman: false,
                    chairman_capable: p.chairman_control,
                    video_chairman_capable: p.chairman_video,
                    video_seek_capable: p.video_seek,
                    chairman_candidate: false,
                    error: p
                        .pending
                        .as_ref()
                        .and_then(|pending| pending.error.clone())
                        .or_else(|| p.error.clone()),
                    retired: true,
                    online: p.online,
                    video: p.video.status.clone(),
                    video_desired_muted: p.video.desired_muted,
                    video_muted_pending: p.video.muted_pending,
                    transfer_ready: p.agent_id == LOCAL_TARGET
                        || transfer_material
                            .and_then(|material| material.agents.get(&p.agent_id))
                            .is_some_and(|status| status.ready),
                    transfer_error: transfer_material
                        .and_then(|material| material.agents.get(&p.agent_id))
                        .and_then(|status| status.error.clone()),
                    transfer_active: transfer_file.is_some_and(|status| status.active),
                    transfer_percent: transfer_file.map_or(0, |status| status.percent),
                }
            })
            .collect();
        let name_of = |agent_id: &str| -> String {
            participants
                .iter()
                .find(|participant| participant.agent_id == agent_id)
                .map(|participant| participant.name.clone())
                .or_else(|| {
                    self.fleet
                        .registry
                        .get(agent_id)
                        .map(|record| record.name.clone())
                })
                .unwrap_or_else(|| agent_id.to_string())
        };
        let chairman_name = chairman_id.as_deref().map(name_of);
        let transfer = self.show_control.chairman_transfer().map(|transfer| {
            ChairmanTransferView {
                candidate_name: name_of(&transfer.candidate),
                phase: transfer.phase,
            }
        });
        let video = (active.kind == Some(crate::material::MaterialKind::Video))
            .then(|| video_counts(&participants));
        let (display_click, display_count) = self.show_control.display_animation_step();
        Some(GroupView {
            group_id: active.group_id,
            material: active.material.name.clone(),
            sha256: active.material.sha256.clone(),
            kind: active.kind,
            target: active.target_slide.index().unwrap_or(0),
            total: active.total_slides,
            target_click: display_click,
            restore_click: active.restore_click,
            click_count: display_count,
            media: participants
                .iter()
                .find(|participant| participant.agent_id == LOCAL_TARGET)
                .and_then(|participant| participant.media.clone())
                .or_else(|| participants.iter().find_map(|participant| participant.media.clone())),
            closing: active.closing,
            participants,
            retired,
            synced: self.show_control.sync_summary(),
            chairman_name,
            transfer,
            video,
            video_seek: self.show_control.video_seek_view(),
        })
    }

    pub(crate) fn operator_workspace(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let mut close = false;
        self.operator_panels(ui, view, false, &mut close);
    }

    /// Нижняя информационная строка Controller. Высота задаётся панелью;
    /// длинные значения обрезаются и доступны в подсказке.
    pub(crate) fn controller_status_bar(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let group = self.operator_group_view();
        let local = self.operator_runtime_local_position();
        let mode = if group.as_ref().is_some_and(|group| group.closing) {
            "Завершение"
        } else if group.is_some() {
            "Группа"
        } else if self.operator_runtime.standalone {
            "Только оператор"
        } else if view.active.is_some() {
            "Локально"
        } else {
            "Нет показа"
        };
        let material = group
            .as_ref()
            .map(|group| group.material.clone())
            .or_else(|| {
                self.operator_runtime
                    .material
                    .as_ref()
                    .map(|material| material.file.name.clone())
            })
            .or_else(|| {
                view.active.and_then(|id| {
                    view.items
                        .iter()
                        .find(|item| item.id == id)
                        .map(|item| item.name.clone())
                })
            })
            .or_else(|| {
                self.ui.selected.and_then(|id| {
                    self.session
                        .items
                        .iter()
                        .find(|item| item.id == id)
                        .map(|item| item.name.clone())
                })
            })
            .unwrap_or_default();
        let position = if let Some(group) = group.as_ref() {
            match group.kind {
                Some(crate::material::MaterialKind::Image) => "изображение".to_string(),
                Some(crate::material::MaterialKind::Video) => "видео".to_string(),
                _ => format!(
                    "{} / {}",
                    group.target,
                    group
                        .total
                        .map_or_else(|| "?".into(), |total| total.to_string())
                ),
            }
        } else if let Some(position) = local {
            format!(
                "{} / {}",
                position.slide,
                position
                    .total
                    .map_or_else(|| "?".into(), |total| total.to_string())
            )
        } else if view.active.is_some() {
            format!("{} / {}", view.page + 1, view.pages)
        } else {
            "—".into()
        };
        let step = if let Some(group) = group.as_ref() {
            if let Some(click) = group.restore_click {
                format!("сохранён шаг {click}")
            } else {
                match (group.target_click, group.click_count) {
                    (Some(-2), _) => "после анимаций".to_string(),
                    (Some(click), Some(count)) if click > 0 || count > 0 => {
                        format!("шаг {click} / {count}")
                    }
                    _ => "—".to_string(),
                }
            }
        } else if let Some(position) = local {
            match (position.click, position.click_count) {
                (Some(-2), _) => "после анимаций".to_string(),
                (Some(click), Some(count)) if click > 0 || count > 0 => {
                    format!("шаг {click} / {count}")
                }
                _ => "—".to_string(),
            }
        } else {
            "—".into()
        };
        let sync = group
            .as_ref()
            .and_then(|group| group.synced)
            .map(|(synced, total)| format!("{synced} / {total}"))
            .unwrap_or_else(|| "—".into());
        let chairman = group
            .as_ref()
            .map(|group| {
                group
                    .chairman_name
                    .clone()
                    .or_else(|| {
                        group
                            .transfer
                            .as_ref()
                            .map(|transfer| transfer.candidate_name.clone())
                    })
                    .unwrap_or_else(|| "—".into())
            })
            .unwrap_or_else(|| "—".into());
        let compact_group = self.show_control.compact_group_status();
        let restore = group
            .as_ref()
            .and_then(|group| restore_summary(&group.participants));
        let problem = self
            .operator_runtime
            .user_problem()
            .map(str::to_owned)
            .or_else(|| restore.clone())
            .or_else(|| self.compact_status_text());
        let mode_hover = compact_group.or(restore);
        let problem_color = if self.operator_runtime.state
            == crate::operator_runtime::OperatorRuntimeState::Failed
        {
            RED
        } else {
            warn_text_color()
        };
        let mut force_finish = false;
        let mut capture = false;
        let mut cancel_transfer = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            fixed_control_slot(ui, 96.0, |ui| {
                let response =
                    ui.label(RichText::new(mode).size(11.0).strong().color(ui_ink()));
                if let Some(hover) = mode_hover.as_deref() {
                    response.on_hover_text(hover);
                }
            });
            fixed_control_slot(ui, 220.0, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&material).size(10.5).color(ui_muted()))
                        .truncate(),
                )
                .on_hover_text(if material.is_empty() {
                    "Материал не выбран".to_string()
                } else {
                    material.clone()
                });
            });
            fixed_control_slot(ui, 100.0, |ui| {
                ui.label(RichText::new(position).size(10.5).color(ui_ink()));
            });
            fixed_control_slot(ui, 112.0, |ui| {
                ui.label(RichText::new(step).size(10.5).color(ui_accent()));
            });
            fixed_control_slot(ui, 80.0, |ui| {
                ui.label(RichText::new(format!("Синхр. {sync}")).size(10.5).color(ui_muted()))
                    .on_hover_text("Синхронизировано участников / всего в группе");
            });
            fixed_control_slot(ui, 150.0, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Председатель: {chairman}"))
                            .size(10.5)
                            .color(if chairman == "—" { ui_muted() } else { ui_accent() }),
                    )
                    .truncate(),
                )
                .on_hover_text(if chairman == "—" {
                    "Председатель не назначен"
                } else {
                    "Действующий председатель"
                });
            });
            if let Some(problem) = problem.as_deref() {
                ui.add(
                    egui::Label::new(
                        RichText::new(problem).size(10.5).color(problem_color),
                    )
                    .truncate(),
                )
                .on_hover_text(problem);
            }
            if let Some(group) = group.as_ref() {
                if group.chairman_name.is_some() {
                    if ui.add(cbutton("Забрать", GRAY)).clicked() {
                        capture = true;
                    }
                } else if group.transfer.is_some() && ui.add(cbutton("Отменить", GRAY)).clicked() {
                    cancel_transfer = true;
                }
                if group.closing && ui.add(cbutton("Аварийно", RED)).clicked() {
                    force_finish = true;
                }
            }
        });
        if capture {
            self.show_capture_control();
        }
        if cancel_transfer {
            self.show_cancel_chairman();
        }
        if force_finish {
            self.ui.force_finish_confirm = true;
        }
    }

    fn compact_status_text(&self) -> Option<String> {
        let status = self.ui.status.trim();
        if status.is_empty() || status.len() > 140 || status_is_critical(status) {
            return None;
        }
        let technical = [
            "Some(", "None", "gen=", "request", "HRESULT", "COM", "SHA-256",
            "подавлен", "операторский переход", "PowerPoint:", "\\",
        ]
        .iter()
        .any(|marker| status.contains(marker));
        (!technical).then(|| status.to_string())
    }

    fn operator_panels(&mut self, ui: &mut egui::Ui, view: &StateMsg, detached: bool, close: &mut bool) {
        let group = if detached {
            self.operator_top_controls(ui, detached, close, Some(&view.background))
        } else {
            self.operator_group_view()
        };
        if ui.available_width() < OPERATOR_WIDE_MIN_WIDTH {
            crate::ui_settings::section_tabs(ui, &mut self.operator.compact_page, &["Материалы", "Показ", "Устройства"]);
            match self.operator.compact_page {
                0 => self.operator_materials_panel(ui, view),
                2 => self.operator_devices_panel(ui),
                _ => self.operator_center_column(ui, group.as_ref(), detached),
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.operator.workspace_left_open, "Материалы")
                .on_hover_text("Свернуть или восстановить панель материалов")
                .clicked()
            {
                self.operator.workspace_left_open = !self.operator.workspace_left_open;
            }
            if ui
                .selectable_label(self.operator.workspace_right_open, "Устройства")
                .on_hover_text("Свернуть или восстановить панель устройств")
                .clicked()
            {
                self.operator.workspace_right_open = !self.operator.workspace_right_open;
            }
        });
        ui.add_space(4.0);
        let workspace_width = ui.available_width();
        let panel_frame = egui::Frame::new()
            .fill(ui_surface())
            .inner_margin(egui::Margin::symmetric(6, 4));
        // Центральная колонка остаётся узкой; материалы и устройства получают
        // освободившуюся площадь. Разделители остаются регулируемыми.
        let center_reserve = 186.0;
        if self.operator.workspace_left_open {
            let available_for_sides = (workspace_width - center_reserve).max(420.0);
            let width = (available_for_sides * 0.48)
                .clamp(220.0, (available_for_sides - 240.0).max(220.0));
            egui::SidePanel::left("controller_workspace_materials")
                .resizable(true)
                .default_width(width)
                .width_range(200.0..=(available_for_sides - 220.0).max(220.0))
                .frame(panel_frame)
                .show_inside(ui, |ui| self.operator_materials_panel(ui, view));
        } else {
            egui::SidePanel::left("controller_workspace_materials_collapsed")
                .resizable(false)
                .exact_width(30.0)
                .frame(panel_frame)
                .show_inside(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if ui.button(">").on_hover_text("Показать материалы").clicked() {
                            self.operator.workspace_left_open = true;
                        }
                    });
                });
        }
        if self.operator.workspace_right_open {
            let available_for_sides = (workspace_width - center_reserve).max(420.0);
            let width = (available_for_sides * 0.52)
                .clamp(240.0, (available_for_sides - 200.0).max(240.0));
            egui::SidePanel::right("controller_workspace_devices")
                .resizable(true)
                .default_width(width)
                .width_range(220.0..=(available_for_sides - 200.0).max(220.0))
                .frame(panel_frame)
                .show_inside(ui, |ui| self.operator_devices_panel(ui));
        } else {
            egui::SidePanel::right("controller_workspace_devices_collapsed")
                .resizable(false)
                .exact_width(30.0)
                .frame(panel_frame)
                .show_inside(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if ui.button("<").on_hover_text("Показать устройства").clicked() {
                            self.operator.workspace_right_open = true;
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(4, 0)))
            .show_inside(ui, |ui| self.operator_center_column(ui, group.as_ref(), detached));
    }

    /// Отдельное окно оператора сохраняет собственные фиксированные строки.
    /// Встроенное рабочее место рисует их общим верхним TopBottomPanel.
    fn operator_top_controls(
        &mut self,
        ui: &mut egui::Ui,
        _detached: bool,
        close: &mut bool,
        background: Option<&str>,
    ) -> Option<GroupView> {
        egui::Frame::new()
            .fill(ui_surface())
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                self.operator_controls_fixed(ui, true, Some(close), background)
            })
            .inner
    }

    /// FIX №6.5.2: две постоянные строки управления Controller. Слоты
    /// существуют всегда; динамический текст не вставляет и не удаляет
    /// соседние элементы.
    fn operator_controls_fixed(
        &mut self,
        ui: &mut egui::Ui,
        detached: bool,
        mut close_window: Option<&mut bool>,
        background: Option<&str>,
    ) -> Option<GroupView> {
        let group = self.operator_group_view();
        let now = Instant::now();
        let timer = self
            .operator
            .timer
            .elapsed(now)
            .map(fmt_duration)
            .unwrap_or_else(|| "00:00:00".into());
        let timer_running = self.operator.timer.running();
        let launch_ready = self.operator_launch_selected_enabled();
        let runtime_present = self.operator_runtime.material.is_some()
            || self.operator_runtime.has_backend()
            || self.operator_runtime.is_closing();
        let can_close = group.is_some()
            || self.show_control.retired().next().is_some()
            || runtime_present
            || self.session.show.is_some();
        let can_restore = (group.as_ref().is_some_and(|group| !group.closing)
            && !self.show_control.restore_running())
            || (self.operator_runtime.standalone && self.operator_runtime.material.is_some());
        let corrections = self.show_control.sync_correction_count();
        let can_sync = group.as_ref().is_some_and(|group| {
            !group.closing
                && corrections > 0
                && (group
                    .kind
                    .is_some_and(crate::material::MaterialKind::supports_navigation)
                    || group.kind == Some(crate::material::MaterialKind::Image))
        });
        let video_local = group
            .as_ref()
            .is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Video))
            || (self.operator_runtime.standalone
                && self.operator_runtime.material.as_ref().is_some_and(|material| {
                    material.kind == crate::material::MaterialKind::Video
                }));
        let mut show_material = self.cfg.operator_show_material;
        let mut help = false;

        ui.spacing_mut().item_spacing.x = CONTROLLER_CONTROL_GAP;
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[0].label,
                GREEN,
                CONTROLLER_PRIMARY_CONTROLS[0].width,
                launch_ready,
            )
            .on_hover_text(
                "Запустить на выбранных устройствах; без устройств — у оператора, если включена опция",
            )
            .clicked()
            {
                self.fleet_open_selected_presentation();
            }
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[1].label,
                RED,
                CONTROLLER_PRIMARY_CONTROLS[1].width,
                can_close,
            )
            .on_hover_text("Закрыть групповой или самостоятельный показ")
            .clicked()
            {
                if group.is_some()
                    || self.show_control.retired().next().is_some()
                    || runtime_present
                {
                    self.fleet_close_presentations();
                } else if self.session.show.is_some() {
                    self.act(Cmd::Close);
                }
            }
            let background_button = fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[2].label,
                GRAY,
                CONTROLLER_PRIMARY_CONTROLS[2].width,
                true,
            )
            .on_hover_text("Закрыть показ и вывести фон. Правый щелчок — выбрать фон");
            if background_button.clicked() {
                self.scene_background();
            }
            if let Some(background) = background {
                background_button.context_menu(|ui| self.background_menu(ui, background));
            }
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[3].label,
                GRAY,
                CONTROLLER_PRIMARY_CONTROLS[3].width,
                true,
            )
            .on_hover_text("Закрыть показ и вывести часы на экран устройств")
            .clicked()
            {
                self.scene_clock();
            }
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[4].label,
                GRAY,
                CONTROLLER_PRIMARY_CONTROLS[4].width,
                true,
            )
            .on_hover_text("Закрыть показ и вывести таймер на экран устройств")
            .clicked()
            {
                self.scene_timer();
            }
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[5].label,
                INSERT,
                CONTROLLER_PRIMARY_CONTROLS[5].width,
                can_restore,
            )
            .on_hover_text("Проверить и восстановить окно, позицию и материалы показа")
            .clicked()
            {
                if group.as_ref().is_some_and(|group| !group.closing) {
                    self.show_restore_all();
                } else {
                    self.operator_runtime_restore_lost();
                }
            }
            if fixed_control(
                ui,
                CONTROLLER_PRIMARY_CONTROLS[6].label,
                BLUE,
                CONTROLLER_PRIMARY_CONTROLS[6].width,
                can_sync,
            )
            .on_hover_text(if corrections > 0 {
                format!("Синхронизировать отстающих участников: {corrections}")
            } else {
                "Все доступные участники уже на целевой позиции".into()
            })
            .clicked()
            {
                self.show_synchronize();
            }
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    fixed_control_slot(ui, CONTROLLER_TIMER_WIDTH, |ui| {
                        ui.label(
                            RichText::new(&timer)
                                .monospace()
                                .size(16.0)
                                .strong()
                                .color(timer_color(timer_running)),
                        )
                        .on_hover_text("Таймер мероприятия");
                    });
                },
            );
        });
        ui.horizontal(|ui| {
            let option = ui
                .checkbox(&mut show_material, "Запускать материал у оператора")
                .on_hover_text(
                    "Открыть текущий материал в обычном оконном runtime на этом компьютере; Controller не становится участником показа",
                );
            if option.changed() {
                self.operator_runtime_set_option(show_material);
                ui.memory_mut(|memory| memory.surrender_focus(option.id));
            }
            let runtime_label = self.operator_runtime.button_label();
            let visibility = ui
                .push_id("controller_operator_visibility", |ui| {
                    fixed_control(
                        ui,
                        runtime_label,
                        PURPLE,
                        132.0,
                        self.cfg.operator_show_material
                            && (group.is_some() || runtime_present)
                            && !self.operator_runtime.visibility_busy(),
                    )
                })
                .inner
                .on_hover_text(
                    "Скрыть или показать операторское окно без завершения показа",
                );
            if visibility.clicked() {
                self.operator_runtime_toggle_visibility();
            }
            let muted = self.cfg.operator_local_muted;
            let audio = ui
                .push_id("controller_operator_audio", |ui| {
                    fixed_control(
                        ui,
                        if muted {
                            "Звук оператора: выкл"
                        } else {
                            "Звук оператора: вкл"
                        },
                        if muted { GRAY } else { BLUE },
                        158.0,
                        video_local,
                    )
                })
                .inner
                .on_hover_text(
                    "Независимый звук локального видео; Agent не меняются",
                );
            if audio.clicked() {
                self.operator_runtime_toggle_local_mute();
            }
            if fixed_control(ui, "Окно оператора", GRAY, 132.0, true)
                .on_hover_text("Отдельное рабочее окно оператора на втором мониторе")
                .clicked()
            {
                self.operator_open();
            }
            if fixed_control(ui, "Справка", GRAY, 76.0, true).clicked() {
                help = true;
            }
            if let Some(close) = close_window.as_deref_mut() {
                if detached && fixed_control(ui, "Закрыть", GRAY, 76.0, true).clicked() {
                    *close = true;
                }
            }
        });
        if help {
            self.ui.help_open = !self.ui.help_open;
        }
        group
    }

    /// Верхняя панель встроенного Controller.
    pub(crate) fn controller_controls_bar(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let _ = self.operator_controls_fixed(ui, false, None, Some(&view.background));
    }

    fn operator_center_column(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        _detached: bool,
    ) {
        let Some(group) = group else {
            let selected = self.ui.selected.and_then(|id| {
                self.session
                    .items
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| {
                        (
                            item.id,
                            item.name.clone(),
                            crate::material::MaterialKind::from_name(&item.name)
                                .or_else(|| crate::material::MaterialKind::from_path(&item.src)),
                        )
                    })
            });
            if let Some((_id, name, kind)) = selected {
                match kind {
                    Some(crate::material::MaterialKind::PowerPoint)
                    | Some(crate::material::MaterialKind::Pdf) => {
                        self.operator_slide_column(ui, None, Some(&name), true);
                    }
                    Some(crate::material::MaterialKind::Image)
                    | Some(crate::material::MaterialKind::Video) => {
                        self.operator_single_media_column(
                            ui,
                            kind.expect("checked"),
                            &name,
                            None,
                            false,
                        );
                        if kind == Some(crate::material::MaterialKind::Video)
                            && self.operator_runtime.standalone
                        {
                            ui.separator();
                            self.operator_standalone_video_controls(ui);
                        }
                    }
                    _ => {
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(name)
                                    .size(15.0)
                                    .strong()
                                    .color(ui_ink()),
                            )
                            .truncate(),
                        );
                        ui.label(
                            RichText::new(kind.map_or("материал", |kind| kind.label()))
                                .size(11.0)
                                .color(ui_muted()),
                        );
                    }
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Выберите материал слева.\nБольшое превью отключено; миниатюры появятся в этой колонке.")
                                .size(12.0)
                                .color(ui_muted()),
                        )
                        .wrap(),
                    );
                });
            }
            return;
        };
        match group.kind {
            Some(crate::material::MaterialKind::Video) => {
                egui::ScrollArea::vertical()
                    .id_salt("operator_video_compact_scroll")
                    .show(ui, |ui| {
                        self.operator_single_media_column(
                            ui,
                            crate::material::MaterialKind::Video,
                            &group.material,
                            Some(&group.sha256),
                            true,
                        );
                        ui.separator();
                        self.operator_video_compact(ui, group, true);
                    });
            }
            Some(crate::material::MaterialKind::PowerPoint)
            | Some(crate::material::MaterialKind::Pdf) => {
                self.operator_slide_column(ui, Some(group), None, true);
            }
            Some(crate::material::MaterialKind::Image) => {
                self.operator_single_media_column(
                    ui,
                    crate::material::MaterialKind::Image,
                    &group.material,
                    Some(&group.sha256),
                    true,
                );
                if let Some(name) = &group.chairman_name {
                    chairman_crown(ui);
                    ui.label(
                        RichText::new(format!("Председатель: {name}"))
                            .size(10.5)
                            .strong()
                            .color(ui_accent()),
                    );
                }
            }
            _ => {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Материал без постраничной навигации")
                            .size(12.0)
                            .color(ui_muted()),
                    );
                });
            }
        }
    }

    /// Компактное управление самостоятельным видео. Не создаёт групповых
    /// команд и не затрагивает Agent.
    fn operator_standalone_video_controls(&mut self, ui: &mut egui::Ui) {
        let Some(video) = self.operator_runtime.video.as_ref() else {
            ui.label(
                RichText::new("Видео ещё не подтвердило готовность")
                    .size(10.0)
                    .color(ui_muted()),
            );
            return;
        };
        use crate::fleet::protocol::VideoPhase;
        let phase = video.phase;
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(
                    matches!(
                        phase,
                        VideoPhase::Preparing
                            | VideoPhase::Ready
                            | VideoPhase::Stopped
                            | VideoPhase::Ended
                    ),
                    cbutton("Старт", GREEN),
                )
                .clicked()
            {
                command = Some(crate::fleet::protocol::VideoControl::Start);
            }
            if ui
                .add_enabled(phase == VideoPhase::Playing, cbutton("Пауза", BLUE))
                .clicked()
            {
                command = Some(crate::fleet::protocol::VideoControl::Pause);
            }
            if ui
                .add_enabled(
                    matches!(phase, VideoPhase::Paused | VideoPhase::Stopped),
                    cbutton("Продолжить", BLUE),
                )
                .clicked()
            {
                command = Some(crate::fleet::protocol::VideoControl::Resume);
            }
            if ui
                .add_enabled(
                    matches!(phase, VideoPhase::Playing | VideoPhase::Paused),
                    cbutton("Стоп", GRAY),
                )
                .clicked()
            {
                command = Some(crate::fleet::protocol::VideoControl::Stop);
            }
            if ui
                .add_enabled(!matches!(phase, VideoPhase::Preparing), cbutton("С начала", GRAY))
                .clicked()
            {
                command = Some(crate::fleet::protocol::VideoControl::Restart);
            }
        });
        if let Some(command) = command {
            self.operator_video_control(command, None);
        }
        let muted = self.cfg.operator_local_muted;
        if ui
            .add(cbutton(
                if muted {
                    "Звук оператора: выкл"
                } else {
                    "Звук оператора: вкл"
                },
                if muted { GRAY } else { BLUE },
            ))
            .on_hover_text("Независимый звук локального видео; Agent не меняются")
            .clicked()
        {
            self.operator_runtime_toggle_local_mute();
        }
    }

    /// Одна ячейка ленты для изображения или первого кадра видео. Нажатие не
    /// запускает и не перематывает видео: видеоуправление остаётся отдельным.
    fn operator_single_media_column(
        &mut self,
        ui: &mut egui::Ui,
        kind: crate::material::MaterialKind,
        name: &str,
        expected_sha: Option<&str>,
        active_group: bool,
    ) {
        ui.horizontal(|ui| {
            fixed_control(ui, "◀", GRAY, 34.0, false)
                .on_hover_text("Для изображения и видео постраничной навигации нет");
            fixed_control_slot(ui, CONTROLLER_COUNTER_WIDTH, |ui| {
                ui.label(RichText::new("1 / 1").size(13.0).strong().color(ui_ink()));
            });
            fixed_control(ui, "▶", GRAY, 34.0, false)
                .on_hover_text("Для изображения и видео постраничной навигации нет");
            ui.add_space(4.0);
            ui.label(RichText::new(kind.label()).size(10.0).color(ui_muted()));
            ui.add(
                egui::Label::new(RichText::new(name).size(10.5).color(ui_muted())).truncate(),
            )
            .on_hover_text(name);
        });
        let (cell_w, image_h, cell_h) = operator_thumb_cell(ui.available_width());
        let cell_w = cell_w.min(ui.available_width()).max(1.0);
        let mut texture = None;
        let mut placeholder = "Миниатюра готовится…".to_string();
        let mut failed = false;
        let mut hover_reason: Option<String> = None;
        if kind == crate::material::MaterialKind::Image {
            let key = self.preview.thumbnail_key(1);
            let material = self.preview.material().cloned();
            let matches = material.as_ref().is_some_and(|material| {
                expected_sha.is_none_or(|sha| material.sha256.eq_ignore_ascii_case(sha))
                    && (expected_sha.is_some() || material.name == name)
            });
            if matches {
                if let Some(key) = key {
                    let state = self.preview.state(&key);
                    if let Some(handle) = self.preview.texture(&key) {
                        texture = Some((handle.id(), handle.size_vec2()));
                    } else {
                        placeholder = match state {
                            PreviewState::Failed(error) | PreviewState::Unavailable(error) => {
                                failed = true;
                                hover_reason = Some(error);
                                "Изображение недоступно".into()
                            }
                            _ => "Изображение готовится…".into(),
                        };
                    }
                }
            } else {
                placeholder = "Ожидание проверки изображения…".into();
            }
        } else {
            let identity = self.media_thumbnail_identity();
            if let Some(identity) = identity.as_ref() {
                if let Some((_, _ready, handle)) = self
                    .video_thumb_texture
                    .as_ref()
                    .filter(|(_, ready, _)| ready == identity)
                {
                    texture = Some((handle.id(), handle.size_vec2()));
                } else if let Some((_, error)) = self
                    .video_thumb_error
                    .as_ref()
                    .filter(|(failed, _)| failed == identity)
                {
                    failed = true;
                    placeholder = "Кадр недоступен".into();
                    hover_reason = Some(format!("Первый кадр видео: {error}"));
                } else {
                    placeholder = "Первый кадр видео готовится…".into();
                }
            } else {
                placeholder = "Видеофайл недоступен".into();
            }
        }
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(cell_w, cell_h),
                egui::Sense::hover(),
            );
            if let Some(reason) = hover_reason.as_deref() {
                response.clone().on_hover_text(reason);
            }
            let image_rect =
                egui::Rect::from_min_size(rect.min, egui::vec2(cell_w, image_h));
            let painter = ui.painter();
            painter.rect_filled(image_rect, 3.0, ui_bg());
            if let Some((id, size)) = texture {
                let fitted = fit_rect(image_rect, size);
                painter.image(
                    id,
                    fitted,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.rect_stroke(
                    fitted,
                    2.0,
                    egui::Stroke::new(1.0_f32, ui_line()),
                    egui::StrokeKind::Outside,
                );
            } else {
                painter.text(
                    image_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    placeholder,
                    egui::FontId::proportional(9.5),
                    if failed { RED } else { ui_muted() },
                );
            }
            if active_group {
                painter.rect_stroke(
                    image_rect,
                    3.0,
                    egui::Stroke::new(2.5_f32, ok_text_color()),
                    egui::StrokeKind::Outside,
                );
            } else if response.hovered() {
                painter.rect_stroke(
                    image_rect,
                    3.0,
                    egui::Stroke::new(1.0_f32, ui_accent()),
                    egui::StrokeKind::Outside,
                );
            }
            painter.text(
                egui::pos2(rect.center().x, rect.bottom() - 7.0),
                egui::Align2::CENTER_CENTER,
                "1",
                egui::FontId::proportional(10.0),
                if active_group {
                    ok_text_color()
                } else {
                    ui_muted()
                },
            );
        });
    }

    pub(crate) fn offline_export_open(&mut self, _view: &StateMsg) {
        let ids: Vec<u64> = self.session.items.iter().map(|item| item.id).collect();
        self.offline.open(ids.into_iter());
    }

    fn offline_export_start(&mut self, destination: PathBuf) {
        if self.offline.job.is_some() || self.offline.pending.is_some() {
            self.offline.error = Some("экспорт уже выполняется".into());
            return;
        }
        let destination = if destination
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(offline::PACK_EXTENSION))
        {
            destination
        } else {
            destination.with_extension(offline::PACK_EXTENSION)
        };
        self.offline.error = None;
        self.offline.summary = None;
        self.offline.progress = None;
        self.offline.status.clear();
        let selected = self.offline.selected.clone();
        let include_original = self.offline.include_original;
        let include_raster = self.offline.include_raster;
        if include_raster && !include_original {
            self.offline.error = Some("Raster-слайды экспортируются вместе с оригиналами".into());
            return;
        }
        let mut materials = Vec::new();
        let mut raster_ids = Vec::new();
        let mut warnings = Vec::new();
        for item in &self.session.items {
            if !selected.contains(&item.id) {
                continue;
            }
            let kind = crate::material::MaterialKind::from_name(&item.name);
            if include_original {
                if kind.is_some_and(|kind| kind.has_remote_runtime()) {
                    materials.push(offline::ExportMaterial {
                        name: item.name.clone(),
                        path: item.src.clone(),
                    });
                }
            }
            if include_raster && kind == Some(crate::material::MaterialKind::PowerPoint) {
                raster_ids.push(item.id);
            }
            if kind == Some(crate::material::MaterialKind::PowerPoint) {
                let mut external = item.linked.len();
                let mut analysis_pending = false;
                match self.pptx_analysis.status(item.id) {
                    Some(pptx_analysis_app::AnalysisStatus::Ready(analysis)) => {
                        external = external.saturating_add(analysis.external_dependencies.len());
                    }
                    Some(pptx_analysis_app::AnalysisStatus::Pending)
                    | Some(pptx_analysis_app::AnalysisStatus::Running)
                    | None => analysis_pending = true,
                    _ => {}
                }
                if external > 0 {
                    warnings.push(format!(
                        "{}: внешних зависимостей — {external}; перенос ссылки на другой компьютер не гарантируется",
                        item.name
                    ));
                }
                if analysis_pending {
                    warnings.push(format!(
                        "{}: анализ PPTX ещё не завершён, внешние зависимости могут быть не учтены",
                        item.name
                    ));
                }
            }
        }
        if materials.is_empty() && raster_ids.is_empty() {
            self.offline.error = Some("не выбраны поддерживаемые материалы".into());
            return;
        }
        self.offline.dialog = false;
        if raster_ids.is_empty() {
            self.offline.job = Some(offline::start_export(
                destination,
                offline::ExportRequest { materials, raster: Vec::new(), warnings },
            ));
            self.offline.status = "экспорт запущен".into();
        } else {
            self.offline.pending = Some(offline::PendingExport {
                destination,
                materials,
                warnings,
                raster_ids,
                current_raster: None,
                raster_sets: Vec::new(),
            });
            self.offline.status = "подготовка растровых слайдов".into();
        }
    }

    pub(crate) fn offline_export_window(&mut self, ctx: &egui::Context) {
        if !self.offline.dialog {
            return;
        }
        let items: Vec<(u64, String, bool)> = self
            .session
            .items
            .iter()
            .map(|item| {
                let external = match self.pptx_analysis.status(item.id) {
                    Some(pptx_analysis_app::AnalysisStatus::Ready(analysis)) => {
                        !analysis.external_dependencies.is_empty()
                    }
                    _ => false,
                } || !item.linked.is_empty();
                (item.id, item.name.clone(), external)
            })
            .collect();
        let mut close = false;
        let mut start = false;
        let mut select_all = false;
        let mut select_current = false;
        let mut clear = false;
        egui::Window::new("Экспорт пакета материалов")
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Пакет .presentatorpack содержит только материалы и Raster-метаданные. \
                         Токены, сертификаты и настройки не включаются.",
                    )
                    .size(11.0)
                    .color(ui_muted()),
                );
                ui.horizontal(|ui| {
                    if ui.button("Все").clicked() {
                        select_all = true;
                    }
                    if ui.button("Выбранный в списке").clicked() {
                        select_current = true;
                    }
                    if ui.button("Снять").clicked() {
                        clear = true;
                    }
                });
                ui.checkbox(&mut self.offline.include_original, "Оригинальные материалы (Native)");
                ui.add_enabled(
                    self.offline.include_original,
                    egui::Checkbox::new(
                        &mut self.offline.include_raster,
                        "Растровые слайды для режима «Картинки»",
                    ),
                );
                ui.separator();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (id, name, external) in &items {
                        let mut checked = self.offline.selected.contains(id);
                        let label = if *external {
                            format!("{name}  ⚠ внешние ссылки")
                        } else {
                            name.clone()
                        };
                        if ui.checkbox(&mut checked, label).changed() {
                            if checked {
                                self.offline.selected.insert(*id);
                            } else {
                                self.offline.selected.remove(id);
                            }
                        }
                    }
                });
                let external_selected = items
                    .iter()
                    .filter(|(id, _, external)| *external && self.offline.selected.contains(id))
                    .count();
                if external_selected > 0 {
                    ui.label(
                        RichText::new(format!(
                            "Внешние зависимости: {external_selected}. Перенос ссылки на другой компьютер не гарантируется."
                        ))
                        .size(10.5)
                        .color(INSERT),
                    );
                }
                if !self.offline.selected.is_empty() && self.offline.include_raster {
                    let pptx = self
                        .session
                        .items
                        .iter()
                        .filter(|item| self.offline.selected.contains(&item.id))
                        .filter(|item| {
                            crate::material::MaterialKind::from_name(&item.name)
                                == Some(crate::material::MaterialKind::PowerPoint)
                        })
                        .count();
                    ui.label(
                        RichText::new(format!(
                            "Будет подготовлено Raster: {pptx} презентаций (все слайды)."
                        ))
                        .size(10.5)
                        .color(ui_muted()),
                    );
                }
                if let Some(error) = &self.offline.error {
                    ui.label(RichText::new(error).size(11.0).color(RED));
                }
                ui.horizontal(|ui| {
                    let can = !self.offline.selected.is_empty()
                        && (self.offline.include_original || self.offline.include_raster)
                        && (self.offline.include_original || !self.offline.include_raster)
                        && self.offline.job.is_none()
                        && self.offline.pending.is_none();
                    if ui.add_enabled(can, cbutton("Экспортировать", BLUE)).clicked() {
                        start = true;
                    }
                    if ui.button("Отмена").clicked() {
                        close = true;
                    }
                });
            });
        if select_all {
            self.offline.selected = items.iter().map(|(id, _, _)| *id).collect();
        }
        if select_current {
            if let Some(id) = self.ui.selected {
                self.offline.selected.insert(id);
            }
        }
        if clear {
            self.offline.selected.clear();
        }
        if close {
            self.offline.dialog = false;
        }
        if start {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Пакет материалов Presentator", &[offline::PACK_EXTENSION])
                .set_file_name(format!("materials.{}", offline::PACK_EXTENSION))
                .save_file()
            {
                self.offline_export_start(path);
            }
        }
    }

    pub(crate) fn offline_export_tick(&mut self, ctx: &egui::Context) {
        let mut finished = None;
        let mut progress = None;
        if let Some(job) = &self.offline.job {
            loop {
                match job.rx.try_recv() {
                    Ok(offline::ExportEvent::Progress(update)) => progress = Some(update),
                    Ok(offline::ExportEvent::Finished(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        if job.done.load(std::sync::atomic::Ordering::SeqCst) {
                            finished = Some(Err("экспорт завершился без результата".into()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(update) = progress {
            self.offline.progress = Some(update);
        }
        if let Some(result) = finished {
            self.offline.job = None;
            self.offline.progress = None;
            match result {
                Ok(summary) => {
                    let mut text = format!(
                        "Пакет готов: {} · {} материалов, {} объектов, {} Raster-слайдов · {}",
                        summary.path.display(),
                        summary.materials,
                        summary.objects,
                        summary.raster_slides,
                        offline_size_text(summary.bytes)
                    );
                    if !summary.warnings.is_empty() {
                        text.push_str(&format!(" · предупреждений: {}", summary.warnings.len()));
                    }
                    self.offline.status = text;
                    self.offline.summary = Some(summary);
                    self.offline.error = None;
                }
                Err(error) => {
                    self.offline.status.clear();
                    self.offline.error = Some(error);
                }
            }
        }

        let mut pending = match self.offline.pending.take() {
            Some(pending) => pending,
            None => {
                if self.offline.job.is_some() || self.offline.pending.is_some() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                return;
            }
        };
        if let Some(id) = pending.current_raster {
            if self.raster.current_item() != Some(id) {
                // Экспорт имеет приоритет: возвращаем подготовку к выбранной
                // презентации, если оператор переключил предпросмотр.
                self.raster_prepare_item(id);
            }
            if let Some(slides) = self.raster.prepared_slides(id, &self.preview) {
                if let Some((first, _)) = slides.first() {
                    pending.raster_sets.push(offline::ExportRasterSet {
                        profile: first.profile.clone(),
                        export_version: first.export_version,
                        total_slides: first.total_slides,
                        slides,
                    });
                }
                pending.current_raster = None;
            }
        }
        if pending.current_raster.is_none() {
            if let Some(id) = pending.raster_ids.pop() {
                pending.current_raster = Some(id);
                self.raster_prepare_item(id);
            }
        }
        if pending.current_raster.is_none() && pending.raster_ids.is_empty() {
            self.offline.job = Some(offline::start_export(
                pending.destination.clone(),
                offline::ExportRequest {
                    materials: pending.materials,
                    raster: pending.raster_sets,
                    warnings: pending.warnings,
                },
            ));
            self.offline.status = "упаковка пакета".into();
        } else {
            self.offline.progress = Some(offline::ExportProgress {
                phase: offline::ExportPhase::Raster,
                done: pending.raster_sets.len(),
                total: pending.raster_sets.len() + pending.raster_ids.len() + 1,
                bytes: 0,
                message: "подготовка растровых слайдов".into(),
            });
            self.offline.pending = Some(pending);
        }
        if self.offline.job.is_some() || self.offline.pending.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn operator_materials_panel(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Материалы").size(15.0).strong().color(ui_ink()));
            ui.label(RichText::new(format!("{}", view.items.len())).size(11.0).color(ui_muted()));
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
            if ui.add(cbutton("Добавить", BLUE)).clicked() {
                let ctx = ui.ctx().clone();
                self.add_dialog(&ctx);
            }
            if ui
                .add_enabled(!view.items.is_empty(), cbutton("Экспорт пакета", GRAY))
                .on_hover_text("Офлайн-пакет материалов для импорта на Agent")
                .clicked()
            {
                self.offline_export_open(view);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
            let selected = self.ui.selected.filter(|id| view.items.iter().any(|item| item.id == *id));
            let raster = selected.is_some_and(|id| {
                view.items.iter().find(|item| item.id == id).is_some_and(|item| {
                    crate::material::MaterialKind::from_name(&item.name)
                        == Some(crate::material::MaterialKind::PowerPoint)
                })
            });
            ui.menu_button("Действия со списком", |ui| {
                if ui.add_enabled(raster, cbutton("Подготовить изображения слайдов", GRAY)).clicked() {
                    if let Some(id) = selected {
                        self.raster_prepare_item(id);
                    }
                    ui.close_menu();
                }
                if ui.add_enabled(selected.is_some(), cbutton("Вверх", GRAY)).clicked() {
                    self.act(Cmd::Move { id: selected.unwrap(), up: true });
                }
                if ui.add_enabled(selected.is_some(), cbutton("Вниз", GRAY)).clicked() {
                    self.act(Cmd::Move { id: selected.unwrap(), up: false });
                }
                if ui.add_enabled(selected.is_some(), cbutton("Удалить", GRAY)).clicked() {
                    if let Some(id) = selected {
                        let name = view.items.iter().find(|item| item.id == id).map(|item| item.name.clone()).unwrap_or_default();
                        self.ui.confirm = Some((format!("Удалить «{name}» из списка?"), "Удалить", Cmd::Remove { id }));
                    }
                }
                if ui.add_enabled(!view.items.is_empty(), cbutton("Очистить список", RED)).clicked() {
                    self.ui.confirm = Some((format!("Очистить список презентаций ({} шт.)?", view.items.len()), "Очистить", Cmd::Clear));
                    ui.close_menu();
                }
            });
        });
        if self.offline.pending.is_some() || self.offline.job.is_some() {
            let hint = self
                .offline
                .progress
                .as_ref()
                .map(|progress| progress.message.clone())
                .unwrap_or_default();
            let text = if let Some(progress) = &self.offline.progress {
                format!(
                    "Экспорт: {} · {} / {} · {}",
                    progress.phase.label(),
                    progress.done,
                    progress.total,
                    offline_size_text(progress.bytes)
                )
            } else {
                "Экспорт: подготовка…".to_string()
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).size(10.5).color(ui_muted()))
                    .on_hover_text(hint);
                if ui.add(cbutton("Отменить экспорт", GRAY)).clicked() {
                    self.offline.cancel();
                }
            });
        }
        if let Some(error) = &self.offline.error {
            ui.label(RichText::new(error).size(10.5).color(RED));
        } else if !self.offline.status.is_empty() && self.offline.job.is_none() {
            ui.label(RichText::new(&self.offline.status).size(10.5).color(ui_muted()));
        }
        ui.add_space(3.0);
        let selected_before = self.ui.selected;
        self.list(ui, view);
        if self.ui.selected != selected_before {
            if let Some(id) = self.ui.selected {
                let supported = self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| crate::material::MaterialKind::from_name(&item.name))
                    .is_some_and(|kind| {
                        matches!(
                            kind,
                            crate::material::MaterialKind::PowerPoint
                                | crate::material::MaterialKind::Pdf
                                | crate::material::MaterialKind::Image
                        )
                    });
                if supported {
                    // Активная группа не мешает выбрать другой материал для
                    // ленты миниатюр. Клик по миниатюре при этом не отправляет
                    // группе слайд чужой презентации.
                    self.preview_select_item(id);
                    self.operator.scroll_target = Some(1);
                } else if self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| crate::material::MaterialKind::from_name(&item.name))
                    == Some(crate::material::MaterialKind::Video)
                {
                    self.preview_clear_selection();
                    self.operator.scroll_target = Some(1);
                }
            }
        }
    }

    pub(crate) fn operator_devices_panel(&mut self, ui: &mut egui::Ui) {
        let group = self.operator_group_view();
        let selected_item = self.ui.selected.and_then(|id| {
            self.session.items.iter().find(|item| item.id == id).map(|item| {
                let kind = crate::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::material::MaterialKind::from_path(&item.src));
                (kind, matches!(&item.status, Status::Ready))
            })
        });
        let video_ui = selected_item
            .as_ref()
            .is_some_and(|(kind, _)| *kind == Some(crate::material::MaterialKind::Video))
            || group
                .as_ref()
                .is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Video));
        let snapshot = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot());
        let material = self.ui.selected.and_then(|id| {
            snapshot.as_ref().and_then(|snapshot| snapshot.materials.get(&format!("i:{id}")))
        });
        let raster_readiness = self.ui.selected.map(|id| {
            self.raster.readiness(
                id,
                &self.preview,
                self.fleet.controller.sync.as_ref(),
            )
        });
        let mut bulk_mode: Option<crate::material::DisplayMode> = None;
        let mut mode_action: Option<(String, crate::material::DisplayMode, bool)> = None;
        let mut chairman_action: Option<String> = None;
        let mut chairman_cancel = false;
        let mut records = self.fleet.registry.agents().to_vec();
        if let Some(group) = &group {
            for participant in &group.participants {
                if participant.agent_id != LOCAL_TARGET
                    && !records.iter().any(|record| record.agent_id == participant.agent_id)
                {
                    let mut record = fleet::registry::AgentRecord::new(&participant.agent_id, &participant.name);
                    record.state = AgentConnectionState::Offline;
                    records.push(record);
                }
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Устройства").size(15.0).strong().color(ui_ink()));
            if let Some(group) = &group {
                ui.label(
                    RichText::new(format!("в группе: {}", group.participants.len()))
                        .size(10.5)
                        .color(ui_muted()),
                );
            }
        });
        ui.label(
            RichText::new("Выбор относится к следующему запуску и не меняет активную группу")
                .size(9.5)
                .color(ui_muted()),
        );
        ui.horizontal_wrapped(|ui| {
            let all = !records.is_empty()
                && records.iter().all(|record| self.show_control.selected_targets().contains(&record.agent_id));
            let mut select_all = all;
            if ui.checkbox(&mut select_all, "Все Agent").changed() {
                self.show_control.select_all(records.iter().map(|record| record.agent_id.clone()), select_all);
            }
        });
        if !video_ui {
            ui.horizontal_wrapped(|ui| {
                let selected_count = self.show_control.selected_targets().len();
                if ui
                    .add_enabled(selected_count > 0, cbutton("Все выбранные: PPTX", GRAY))
                    .on_hover_text("Режим следующего запуска или управляемый переход активных участников")
                    .clicked()
                {
                    bulk_mode = Some(crate::material::DisplayMode::Native);
                }
                if ui
                    .add_enabled(selected_count > 0, cbutton("Все выбранные: Картинки", GRAY))
                    .on_hover_text("Только для Agent с raster_show; остальные будут пропущены")
                    .clicked()
                {
                    bulk_mode = Some(crate::material::DisplayMode::Raster);
                }
            });
        }
        if let Some(mode) = bulk_mode {
            self.apply_bulk_display_mode(mode);
        }
        ui.separator();
        ui.add(egui::TextEdit::singleline(&mut self.operator.agent_search).hint_text("Поиск устройства").desired_width(f32::INFINITY));
        ui.checkbox(&mut self.operator.problems_only, "Только проблемные");
        let query = self.operator.agent_search.trim().to_lowercase();
        let devices_h = (ui.available_height() - 32.0).max(40.0);
        egui::ScrollArea::vertical()
            .id_salt("controller_operator_devices")
            .max_height(devices_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if records.is_empty() {
                    ui.label(
                        RichText::new("Нет зарегистрированных Agent. Регистрация — на вкладке «Агенты».")
                            .size(10.5)
                            .color(ui_muted()),
                    );
                }
                for record in records {
                    let participant = group.as_ref().and_then(|group| {
                        group.participants.iter().find(|participant| participant.agent_id == record.agent_id)
                    });
                    let participating = participant.is_some();
                    let selected_mode = participant
                        .map(|participant| participant.desired_mode)
                        .unwrap_or_else(|| self.show_control.next_display_mode(&record.agent_id));
                    let raster_selected = selected_mode == crate::material::DisplayMode::Raster
                        && selected_item.as_ref().is_some_and(|(kind, _)| {
                            *kind == Some(crate::material::MaterialKind::PowerPoint)
                        });
                    let readiness_error = material
                        .and_then(|material| material.agents.get(&record.agent_id))
                        .and_then(|status| status.error.clone());
                    let (readiness, readiness_color) = match selected_item {
                        None => ("материал не выбран".to_string(), ui_muted()),
                        Some((_, false)) => ("материал обрабатывается".to_string(), ui_accent()),
                        Some((None, _)) => ("формат не распознан".to_string(), warn_text_color()),
                        Some((Some(kind), _)) if !kind.has_remote_runtime() => {
                            (format!("удалённый показ {} недоступен", kind.label()), warn_text_color())
                        }
                        Some((Some(crate::material::MaterialKind::Video), _)) => {
                            let file_ready = material
                                .and_then(|material| material.agents.get(&record.agent_id))
                                .is_some_and(|status| status.ready);
                            video_agent_readiness(
                                record.capabilities.supports_video_show(),
                                readiness_error.as_deref(),
                                file_ready,
                                material.is_some_and(|material| material.file.is_some()),
                                participant,
                                participating,
                            )
                        }
                        Some((Some(crate::material::MaterialKind::PowerPoint), _)) if raster_selected => {
                            if !record.capabilities.supports_raster_show() {
                                ("Agent не поддерживает изображения слайдов".into(), RED)
                            } else {
                                match raster_readiness
                                    .as_ref()
                                    .and_then(|readiness| readiness.agents.get(&record.agent_id))
                                {
                                    Some(status) if status.total > 0 && status.ready == status.total => {
                                        (format!("Raster: готово {}", status.total), ok_text_color())
                                    }
                                    Some(status) if status.total > 0 => (
                                        format!("Raster: PNG {}/{}", status.ready, status.total),
                                        warn_text_color(),
                                    ),
                                    Some(_) => ("Raster: подготовка".into(), warn_text_color()),
                                    None => ("Raster: ожидание изображений".into(), warn_text_color()),
                                }
                            }
                        }
                        Some((Some(kind), _)) if !record.capabilities.declares_remote_show(kind) => {
                            (format!("Agent не поддерживает {}", kind.label()), warn_text_color())
                        }
                        Some((Some(crate::material::MaterialKind::PowerPoint), _))
                            if record.capabilities.powerpoint == fleet::protocol::Capability::Unavailable =>
                        {
                            ("PowerPoint недоступен".into(), RED)
                        }
                        Some(_) if readiness_error.is_some() => ("ошибка готовности".into(), RED),
                        Some(_) if material.and_then(|material| material.agents.get(&record.agent_id)).is_some_and(|status| status.ready) => {
                            ("материал готов".into(), ok_text_color())
                        }
                        Some(_) if material.is_some_and(|material| material.file.is_none()) => {
                            ("подготовка материала".into(), ui_accent())
                        }
                        Some(_) => ("готовность файла не подтверждена".into(), ui_muted()),
                    };
                    let online = record.state == AgentConnectionState::Online;
                    let problem = (selected_item.is_some() && readiness_color == warn_text_color()) || !online || !record.last_error.is_empty() || readiness_error.is_some()
                        || readiness_color == RED || participant.is_some_and(participant_problem);
                    if !dashboard::matches_name(&record.name, &query) || (self.operator.problems_only && !problem) {
                        continue;
                    }
                    let opened = self.operator.device_details.as_deref() == Some(record.agent_id.as_str());
                    let width = ui.available_width();
                    let show_mode = !video_ui && (if participating { group.as_ref().and_then(|g| g.kind) } else { selected_item.and_then(|s| s.0) }) == Some(material::MaterialKind::PowerPoint);
                    let mut lamps = vec![(dashboard::Lamp::Cache, if online { readiness_color } else { ui_muted() }, readiness.clone())];
                    if let Some(p) = participant {
                        lamps.extend(participant_lamps(p, group.as_ref()));
                    }
                    let has_error = !record.last_error.is_empty() || readiness_error.is_some() || readiness_color == RED
                        || participant.is_some_and(|p| p.error.is_some() || p.transition_error.is_some() || p.transfer_error.is_some());
                    if problem { lamps.push((dashboard::Lamp::Error, if has_error { RED } else { warn_text_color() }, "Есть замечания · открыть подробности".into())); }
                    ui.push_id(&record.agent_id, |ui| {
                        ui.horizontal(|ui| {
                            let mut selected = self.show_control.selected_targets().contains(&record.agent_id);
                            if ui.checkbox(&mut selected, "").changed() {
                                self.show_control.set_target_selected(&record.agent_id, selected);
                            }
                            let (row, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
                            let p = ui.painter();
                            p.rect_filled(row, 3.0, if opened { ui_selected() } else { ui_surface() });
                            let y = row.center().y;
                            dashboard::Lamp::Link.paint(p, egui::pos2(row.left()+8.0,y), if online { ok_text_color() } else { ui_muted() });
                            let mode_w = if show_mode { 37.0 } else { 0.0 };
                            let count = ((width - 118.0 - mode_w) / 17.0).clamp(1.0, 7.0) as usize;
                            let icons_x = row.right() - 16.0 - count as f32 * 17.0;
                            let name_rect = egui::Rect::from_min_max(row.left_top()+egui::vec2(19.0,0.0),egui::pos2(icons_x-mode_w,row.bottom()));
                            row_label(p, name_rect, &record.name, 12.0, ui_ink(), false);
                            let columns = [dashboard::Lamp::Cache, dashboard::Lamp::Show, dashboard::Lamp::Focus,
                                dashboard::Lamp::Sync, dashboard::Lamp::Chair, dashboard::Lamp::Sound, dashboard::Lamp::Steps];
                            for (i,column) in columns.iter().take(count).enumerate() {
                                let color = lamps.iter().find(|(lamp,_,_)| lamp == column).map_or(ui_line(), |entry| entry.1);
                                column.paint(p, egui::pos2(icons_x+8.0+i as f32*17.0,y), color);
                            }
                            let (action, color) = if has_error { (dashboard::Lamp::Error, RED) }
                                else if let Some((lamp,color,_)) = lamps.iter().find(|(lamp,_,_)| matches!(lamp,dashboard::Lamp::Restore | dashboard::Lamp::Transfer)) { (*lamp,*color) }
                                else { (dashboard::Lamp::Menu,ui_muted()) };
                            action.paint(p, egui::pos2(row.right()-8.0,y), color);
                            if show_mode {
                                let area = egui::Rect::from_center_size(egui::pos2(icons_x-18.0,y),egui::vec2(35.0,24.0));
                                let label = if selected_mode == material::DisplayMode::Native { "PPTX" } else { "IMG" };
                                row_label(p,area,label,10.5,ui_accent(),false);
                                let can_switch = !participant.is_some_and(|p| p.chairman) && (selected_mode == material::DisplayMode::Raster || record.capabilities.supports_raster_show());
                                if ui.interact(area,ui.id().with("mode"),egui::Sense::click()).on_hover_text("Режим PPTX / IMG").clicked() && can_switch {
                                    let next = if selected_mode == material::DisplayMode::Native { material::DisplayMode::Raster } else { material::DisplayMode::Native };
                                    mode_action = Some((record.agent_id.clone(),next,participating));
                                }
                            }
                            let mut tip = format!("{} · {}", record.name, record.state.label());
                            for (_,_,label) in &lamps { tip.push('\n'); tip.push_str(label); }
                            if response.on_hover_text(tip).clicked() { toggle_details(&mut self.operator.device_details,&record.agent_id); }
                        });
                        if self.operator.device_details.as_deref() != Some(record.agent_id.as_str()) { return; }
                        ui.label(RichText::new(&record.name).strong());
                        for (_, color, label) in &lamps { ui.colored_label(*color, label.as_str()); }
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(record.state.label())
                                        .size(10.0)
                                        .color(if record.state == AgentConnectionState::Online { ok_text_color() } else { ui_muted() }),
                                );
                                ui.label(RichText::new("·").size(10.0).color(ui_muted()));
                                ui.label(RichText::new(readiness).size(10.0).color(readiness_color));
                            });
                            let can_raster = record.capabilities.supports_raster_show()
                                && if participating {
                                    group.as_ref().and_then(|group| group.kind)
                                        == Some(crate::material::MaterialKind::PowerPoint)
                                } else {
                                    selected_item.as_ref().is_some_and(|(kind, _)| {
                                        *kind == Some(crate::material::MaterialKind::PowerPoint)
                                    })
                                };
                            let chairman_locked = participant.is_some_and(|p| p.chairman);
                            if !video_ui {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(if participating { "Сейчас:" } else { "Следующий запуск:" })
                                            .size(9.5)
                                            .color(ui_muted()),
                                    );
                                    if ui
                                        .add(cbutton(
                                            "PPTX",
                                            if selected_mode == crate::material::DisplayMode::Native { BLUE } else { GRAY },
                                        ))
                                        .on_hover_text(if participating {
                                            "Управляемый переход текущего показа на настоящий PowerPoint"
                                        } else {
                                            "Режим следующего запуска: настоящий PowerPoint"
                                        })
                                        .clicked()
                                    {
                                        mode_action = Some((record.agent_id.clone(), crate::material::DisplayMode::Native, participating));
                                    }
                                    if can_raster {
                                        if ui
                                            .add_enabled(
                                                !chairman_locked,
                                                cbutton(
                                                    "Картинки",
                                                    if selected_mode == crate::material::DisplayMode::Raster { BLUE } else { GRAY },
                                                )
                                            )
                                            .on_hover_text(if chairman_locked {
                                                "Председатель всегда работает в Native; сначала отзовите полномочия"
                                            } else {
                                                "Показ заранее подготовленных PNG без PowerPoint: без анимаций и встроенного медиа"
                                            })
                                            .clicked()
                                        {
                                            mode_action = Some((record.agent_id.clone(), crate::material::DisplayMode::Raster, participating));
                                        }
                                    } else {
                                        ui.label(RichText::new("Картинки недоступны").size(9.0).color(ui_muted()));
                                    }
                                });
                            }
                            let group_kind = group.as_ref().and_then(|group| group.kind);
                            let chairman_group = participating
                                && matches!(
                                    group_kind,
                                    Some(
                                        crate::material::MaterialKind::PowerPoint
                                            | crate::material::MaterialKind::Video
                                    )
                                );
                            let chairman_capable = participant.is_some_and(|p| {
                                if group_kind == Some(crate::material::MaterialKind::Video) {
                                    p.video_chairman_capable
                                } else {
                                    p.chairman_capable
                                }
                            });
                            if chairman_group && chairman_capable {
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(chairman) = participant.filter(|p| p.chairman) {
                                        let slide = chairman
                                            .actual
                                            .and_then(crate::material::ShowPosition::index)
                                            .map_or_else(|| "?".to_string(), |slide| slide.to_string());
                                        chairman_crown(ui);
                                        ui.label(
                                            RichText::new(if group_kind == Some(crate::material::MaterialKind::Video) {
                                                "Председатель · видео".to_string()
                                            } else {
                                                format!("Председатель · слайд {slide} · Native")
                                            })
                                                .size(10.0)
                                                .strong()
                                                .color(ui_accent()),
                                        );
                                    } else if let Some(transfer) = group
                                        .as_ref()
                                        .and_then(|group| group.transfer.as_ref())
                                        .filter(|_| {
                                            participant.is_some_and(|p| p.chairman_candidate)
                                        })
                                    {
                                        ui.label(
                                            RichText::new(format!(
                                                "Кандидат · {}",
                                                chairman_phase_label(transfer.phase)
                                            ))
                                            .size(10.0)
                                            .strong()
                                            .color(if transfer.phase
                                                == crate::show_coordinator::ChairmanTransferPhase::Failed
                                            {
                                                RED
                                            } else {
                                                ui_accent()
                                            }),
                                        );
                                        if ui.add(cbutton("Отменить", GRAY)).clicked() {
                                            chairman_cancel = true;
                                        }
                                    } else {
                                        let label = if group
                                            .as_ref()
                                            .and_then(|group| group.chairman_name.as_ref())
                                            .is_some()
                                        {
                                            "Сменить председателя"
                                        } else {
                                            "Назначить председателем"
                                        };
                                        let tip = if group_kind == Some(crate::material::MaterialKind::Video) {
                                            "Назначить председателя видео; остальные участники не переключаются в Raster"
                                        } else {
                                            "Подготовить Native PowerPoint председателя; режимы остальных устройств не изменяются"
                                        };
                                        if ui
                                            .add(cbutton(label, GRAY))
                                            .on_hover_text(tip)
                                            .clicked()
                                        {
                                            chairman_action = Some(record.agent_id.clone());
                                        }
                                    }
                                });
                            }
                            if let Some(participant) = participant {
                                self.operator_device_participant(ui, participant, group.as_ref());
                            }
                            let has_error = participant.is_some_and(|participant| participant.error.is_some())
                                || readiness_error.is_some()
                                || !record.last_error.is_empty();
                            if has_error {
                                ui.label(RichText::new("Есть ошибка · подробности ниже").size(9.5).color(RED));
                            }
                            if let Some(participant) = participant {
                                if group_kind == Some(crate::material::MaterialKind::PowerPoint) {
                                    if let Some(click) = participant.click_index {
                                        let count = participant
                                            .click_count
                                            .map_or_else(|| "?".into(), |count| count.to_string());
                                        ui.label(
                                            RichText::new(format!("Шаг анимации {click} / {count}"))
                                                .size(9.5)
                                                .color(ui_accent()),
                                        );
                                    }
                                    if participant.desired_mode == crate::material::DisplayMode::Native {
                                        if !participant.animation_sync {
                                            ui.label(
                                                RichText::new("Только слайды: шаги анимации недоступны")
                                                    .size(9.5)
                                                    .color(warn_text_color()),
                                            );
                                        }
                                        if !participant.embedded_media {
                                            ui.label(
                                                RichText::new("Встроенное медиа недоступно")
                                                    .size(9.5)
                                                    .color(ui_muted()),
                                            );
                                        }
                                        if participant.error.is_some() {
                                            ui.label(
                                                RichText::new(
                                                    "Native недоступен; при необходимости переключите устройство в «Картинки» вручную",
                                                )
                                                .size(9.5)
                                                .color(warn_text_color()),
                                            );
                                        }
                                    }
                                }
                            }
                            ui.collapsing("Диагностика", |ui| {
                                ui.label(RichText::new(format!("AgentId: {}", record.agent_id)).size(9.0).color(ui_muted()));
                                if let Some(participant) = participant {
                                    ui.label(RichText::new(format!("Фаза: {}", phase_label(participant.phase))).size(9.5).color(ui_muted()));
                                    if let Some(error) = &participant.error {
                                        ui.label(RichText::new(error).size(9.5).color(RED));
                                    }
                                }
                                if let Some(error) = &readiness_error {
                                    ui.label(RichText::new(format!("Материал: {error}")).size(9.5).color(RED));
                                }
                                if !record.last_error.is_empty() {
                                    ui.label(RichText::new(format!("Связь: {}", record.last_error)).size(9.5).color(RED));
                                }
                                if !record.last_result.is_empty() {
                                    ui.label(RichText::new(format!("Результат: {}", record.last_result)).size(9.5).color(ui_muted()));
                                }
                                for ((agent_id, operation_id), pending) in &self.fleet.controller.pending_presentations {
                                    if agent_id == &record.agent_id {
                                        let operation = match pending.kind {
                                            fleet::PendingPresentationKind::Open => "открытие",
                                            fleet::PendingPresentationKind::Close => "закрытие",
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "{operation}: показ {}, операция {operation_id}{}",
                                                pending.show_id,
                                                pending.error.as_deref().map(|error| format!(" · {error}")).unwrap_or_default()
                                            ))
                                            .size(9.5)
                                            .color(if pending.error.is_some() { RED } else { ui_muted() }),
                                        );
                                    }
                                }
                            });
                        });
                }
                if group.as_ref().is_some_and(|group| !group.retired.is_empty()) {
                    ui.collapsing("Прежние показы, ожидающие закрытия", |ui| {
                        if let Some(group) = &group {
                            for participant in &group.retired {
                                ui.label(
                                    RichText::new(format!(
                                        "{}{} · показ {} · {}",
                                        if participant.retired { "прежний · " } else { "" },
                                        participant.name,
                                        participant.actual_material.as_deref().unwrap_or("материал не подтверждён"),
                                        sync_label(participant.sync)
                                    ))
                                    .size(9.5)
                                    .color(warn_text_color()),
                                );
                                if let Some(error) = &participant.error {
                                    ui.label(RichText::new(error).size(9.5).color(RED));
                                }
                            }
                        }
                    });
                }
            });
        if let Some((agent_id, mode, active)) = mode_action {
            self.apply_agent_display_mode(&agent_id, mode, active);
        }
        if let Some(agent_id) = chairman_action {
            self.show_assign_chairman(&agent_id);
        }
        if chairman_cancel {
            self.show_cancel_chairman();
        }
        self.operator_diagnostics(ui, group.as_ref());
    }

    fn operator_video_device_participant(
        &mut self,
        ui: &mut egui::Ui,
        participant: &ParticipantView,
        group: Option<&GroupView>
    ) {
        let closing = group.is_some_and(|group| group.closing);
        let state = video_participant_state(participant);
        ui.label(
            RichText::new(if participant.online {
                format!(
                    "Проигрыватель: {}",
                    state.map_or("нет подтверждения", video_phase_label)
                )
            } else {
                format!(
                    "Недоступен · последнее состояние: {}",
                    state.map_or("неизвестно", video_phase_label)
                )
            })
            .size(10.0)
            .strong()
            .color(video_phase_color(state)),
        );
        let transfer = if participant.agent_id == LOCAL_TARGET {
            "Файл: локальный источник Controller".to_string()
        } else if let Some(error) = &participant.transfer_error {
            format!("Файл: ошибка — {error}")
        } else if participant.transfer_ready {
            "Файл: передан и проверен (не VideoReady)".to_string()
        } else if participant.transfer_active {
            format!("Файл: передаётся ({}%)", participant.transfer_percent)
        } else {
            "Файл: ожидает передачи или проверки".to_string()
        };
        ui.label(
            RichText::new(transfer)
                .size(9.5)
                .color(if participant.transfer_error.is_some() { RED } else { ui_muted() }),
        );
        if let Some(position) = video_position_text(participant) {
            ui.label(
                RichText::new(format!("Позиция: {position} (диагностика)"))
                    .size(9.5)
                    .color(ui_muted()),
            );
        }
        if let Some(video) = &participant.video {
            if let Some(error) = video.playback_error.as_deref() {
                ui.label(RichText::new(error).size(9.5).color(RED));
            }
            if let Some(error) = video.mute_error.as_deref() {
                ui.label(RichText::new(format!("Звук: {error}")).size(9.5).color(RED));
            }
        }
        let mute = if !participant.online {
            format!(
                "Звук: после подключения будет {}",
                if participant.video_desired_muted { "выключен" } else { "включён" }
            )
        } else if let Some(pending) = participant.video_muted_pending {
            format!("Звук: ожидает подтверждения ({})", if pending { "выкл." } else { "вкл." })
        } else if let Some(confirmed) = participant
            .video
            .as_ref()
            .and_then(|video| video.muted_confirmed)
        {
            if confirmed {
                "Звук: выключен (подтверждено)".to_string()
            } else {
                "Звук: включён (подтверждено)".to_string()
            }
        } else {
            format!(
                "Звук: нет подтверждения; желаемое — {}",
                if participant.video_desired_muted { "выключен" } else { "включён" }
            )
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(mute)
                    .size(9.5)
                    .color(if participant.video_muted_pending.is_some() {
                        warn_text_color()
                    } else {
                        ui_muted()
                    }),
            );
            let target_muted = !participant.video_desired_muted;
            let label = if target_muted { "Выключить звук" } else { "Включить звук" };
            if ui
                .add_enabled(!closing, cbutton(label, GRAY))
                .on_hover_text("Только это устройство; при offline настройка применится после reconnect")
                .clicked()
            {
                self.operator_video_control(
                    VideoControl::SetMuted(target_muted),
                    Some(&participant.agent_id),
                );
            }
        });
        if !closing {
            let running = participant.restore.as_ref().is_some_and(|result| {
                result.outcome == crate::show_coordinator::RestoreOutcome::InProgress
            });
            if ui
                .add_enabled(!running, cbutton("Восстановить показ", GREEN))
                .on_hover_text(
                    "Проверить актуальное видео, окно и звук; при потере runtime подготовить его до Ready без запуска",
                )
                .clicked()
            {
                self.show_restore_agent(&participant.agent_id);
            }
        }
        if let Some(result) = &participant.restore {
            ui.label(
                RichText::new(restore_label(result.outcome))
                    .size(10.0)
                    .strong()
                    .color(restore_color(result.outcome))
            );
            ui.add(
                egui::Label::new(RichText::new(&result.detail).size(9.5).color(ui_muted())).wrap()
            );
        }
        if let Some(error) = &participant.error {
            ui.label(RichText::new(error).size(9.5).color(RED));
        }
    }

    fn operator_device_participant(&mut self, ui: &mut egui::Ui, participant: &ParticipantView, group: Option<&GroupView>) {
        if group.is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Video)) {
            self.operator_video_device_participant(ui, participant, group);
            return;
        }
        let word = position_word(group.and_then(|group| group.kind));
        let position = match participant.actual {
            Some(crate::material::ShowPosition::Single) => "изображение".to_string(),
            Some(position) => {
                let mut text = format!(
                    "{word} {position} / {}",
                    participant.total.map_or_else(|| "?".into(), |total| total.to_string())
                );
                if let (Some(click), Some(count)) =
                    (participant.click_index, participant.click_count)
                {
                    if click > 0 || count > 0 {
                        text.push_str(&format!(" · шаг {click} / {count}"));
                    }
                }
                text
            }
            None => format!("{word} ?"),
        };
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "Показывает: {} · {position}",
                    participant.actual_material.as_deref().unwrap_or("материал не подтверждён")
                ))
                .size(9.5)
                .color(ui_ink()),
            )
            .truncate(),
        )
        .on_hover_text(participant.actual_material.as_deref().unwrap_or("Фактический материал ещё не подтверждён"));
        ui.label(RichText::new(sync_label(participant.sync)).size(10.0).color(sync_color(participant.sync)));
        let desired_label = display_mode_label(participant.desired_mode);
        let actual_label = participant.actual_mode.map(display_mode_label);
        let (mode_text, mode_color) = match participant.transition_phase {
            Some(crate::show_coordinator::DisplayTransitionPhase::Preparing)
                if participant.desired_mode == crate::material::DisplayMode::Raster =>
            {
                ("Подготовка изображений".to_string(), warn_text_color())
            }
            Some(crate::show_coordinator::DisplayTransitionPhase::Preparing) => {
                (format!("Переход на {desired_label}: ожидание готовности"), warn_text_color())
            }
            Some(crate::show_coordinator::DisplayTransitionPhase::ClosingOld) => {
                (format!("Переход на {desired_label}: закрытие прежнего показа"), warn_text_color())
            }
            Some(crate::show_coordinator::DisplayTransitionPhase::OpeningNew) => {
                (format!("Переход на {desired_label}: открытие"), warn_text_color())
            }
            Some(crate::show_coordinator::DisplayTransitionPhase::Navigating) => {
                (format!("Переход на {desired_label}: восстановление позиции"), warn_text_color())
            }
            Some(crate::show_coordinator::DisplayTransitionPhase::Failed) => {
                ("Ошибка переключения".to_string(), RED)
            }
            None => match participant.actual_mode {
                Some(actual) if actual != participant.desired_mode => (
                    format!(
                        "Фактически: {}; выбран {}",
                        display_mode_label(actual),
                        desired_label
                    ),
                    RED,
                ),
                _ => (desired_label.to_string(), ui_muted()),
            },
        };
        ui.label(RichText::new(mode_text).size(9.5).color(mode_color));
        if let Some(actual) = actual_label {
            if participant.transition_phase.is_some() && participant.actual_mode != Some(participant.desired_mode) {
                ui.label(
                    RichText::new(format!("Фактически: {actual}"))
                        .size(9.5)
                        .color(ui_muted()),
                );
            }
        }
        if let Some(error) = participant.transition_error.as_deref() {
            ui.label(RichText::new(error).size(9.5).color(RED));
        }
        if !participant.retired && group.is_some_and(|group| !group.closing) {
            let running = participant.restore.as_ref().is_some_and(|result| {
                result.outcome == crate::show_coordinator::RestoreOutcome::InProgress
            });
            if ui
                .add_enabled(!running, cbutton("Восстановить показ", GREEN))
                .on_hover_text("Проверить и восстановить актуальный материал, режим, позицию и окно только на этом устройстве")
                .clicked()
            {
                self.show_restore_agent(&participant.agent_id);
            }
        }
        if let Some(result) = &participant.restore {
            ui.label(
                RichText::new(restore_label(result.outcome))
                    .size(10.0)
                    .strong()
                    .color(restore_color(result.outcome))
            );
            ui.add(
                egui::Label::new(RichText::new(&result.detail).size(9.5).color(ui_muted())).wrap()
            );
        }
        if participant.focus == PresentationFocus::Unconfirmed {
            ui.label(
                RichText::new("клавиатурный фокус не подтверждён")
                    .size(9.5)
                    .color(warn_text_color()),
            );
        }
    }

    pub(crate) fn operator_window(&mut self, ctx: &egui::Context) {
        if self.mode != fleet::AppMode::Controller {
            self.operator.open = false;
        }
        if !self.operator.open {
            // Окно закрыто штатно или переключателем: сохраняем последнюю
            // нормальную геометрию один раз, не на каждом кадре.
            if self.operator.geometry_dirty {
                self.cfg.operator_window = self.operator.last_geometry;
                self.operator.geometry_dirty = false;
                self.save_cfg();
            }
            self.operator.titlebar_dark = None;
            crate::ppt::set_operator_focus(false);
            return;
        }
        // Сохранённая геометрия — в точках egui. Физические прямоугольники
        // мониторов переводим в точки текущего масштаба; при отсутствии
        // сохранённого монитора окно возвращается в центр основного.
        let ppp = ctx.pixels_per_point().max(0.5);
        let monitors: Vec<[f32; 4]> = crate::display::list()
            .iter()
            .map(|monitor| {
                [
                    monitor.rect.0 as f32 / ppp,
                    monitor.rect.1 as f32 / ppp,
                    monitor.rect.2 as f32 / ppp,
                    monitor.rect.3 as f32 / ppp,
                ]
            })
            .collect();
        let (position, size) = operator_window_geometry(self.cfg.operator_window, &monitors);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(OPERATOR_WINDOW_TITLE)
            .with_icon(app_icon())
            .with_min_inner_size(egui::vec2(640.0, 430.0))
            .with_resizable(true)
            // Обычное окно: не TopMost, чтобы не перекрывать локальный показ.
            .with_window_level(egui::WindowLevel::Normal);
        if !self.operator.positioned {
            // Размер и положение задаются только при создании окна: повторное
            // применение размера каждый кадр конфликтует с ручным изменением
            // размера и оставляет непрокрашенную область поверхности.
            builder = builder.with_inner_size(size).with_position(position);
        }
        let mut close = false;
        let mut captured_geometry = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(OPERATOR_VIEWPORT),
            builder,
            |ctx, _| {
                let viewport = ctx.input(|i| i.viewport().clone());
                if viewport.maximized != Some(true)
                    && viewport.minimized != Some(true)
                    && viewport.fullscreen != Some(true)
                {
                    if let Some(outer) = viewport.outer_rect {
                        // Позиция окна — outer, а размер — inner: иначе рамка
                        // Windows добавлялась бы при каждом повторном открытии.
                        let inner = viewport
                            .inner_rect
                            .map(|rect| rect.size())
                            .unwrap_or_else(|| outer.size());
                        if inner.x >= 200.0 && inner.y >= 150.0 {
                            captured_geometry = Some([
                                outer.min.x,
                                outer.min.y,
                                inner.x,
                                inner.y,
                            ]);
                        }
                    }
                }
                crate::ppt::set_operator_focus(
                    ctx.input(|i| i.viewport().focused.unwrap_or(false)),
                );
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                    return;
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    close = true;
                    return;
                }
                if self.operator.titlebar_dark != Some(self.cfg.dark)
                    && theme::apply_operator_titlebar(self.cfg.dark) {
                    self.operator.titlebar_dark = Some(self.cfg.dark);
                }
                self.operator_ui(ctx, &mut close);
                ctx.request_repaint_after(Duration::from_millis(250));
            },
        );
        self.operator.positioned = true;
        if let Some(geometry) = captured_geometry {
            let changed = self.operator.last_geometry.is_none_or(|old| {
                (old[0] - geometry[0]).abs() > 0.5
                    || (old[1] - geometry[1]).abs() > 0.5
                    || (old[2] - geometry[2]).abs() > 0.5
                    || (old[3] - geometry[3]).abs() > 0.5
            });
            if changed {
                self.operator.last_geometry = Some(geometry);
                self.operator.geometry_dirty = true;
                // `begin_shutdown_controller` сохранит это значение, даже если
                // приложение закроют без отдельного закрытия окна оператора.
                self.cfg.operator_window = Some(geometry);
            }
        }
        if close {
            self.operator.open = false;
            self.operator.titlebar_dark = None;
            crate::ppt::set_operator_focus(false);
            if self.operator.geometry_dirty {
                self.cfg.operator_window = self.operator.last_geometry;
                self.operator.geometry_dirty = false;
                self.save_cfg();
            }
            ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of(OPERATOR_VIEWPORT),
                egui::ViewportCommand::Close,
            );
        }
    }

    fn operator_ui(&mut self, ctx: &egui::Context, close_window: &mut bool) {
        let view = self.view();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.push_id(OPERATOR_VIEWPORT, |ui| self.operator_panels(ui, &view, true, close_window));
        });
        if self.operator.open {
            self.force_finish_window(ctx);
        }
    }

    /// Компактная шапка: две строки вместо трёх. Технические идентификаторы и
    /// подробные служебные сообщения остаются в «Диагностике».
    #[allow(clippy::too_many_arguments)]
    fn operator_total(&self, group: &GroupView) -> Option<u32> {
        group.total.or_else(|| {
            self.preview
                .material()
                .filter(|material| material.sha256.eq_ignore_ascii_case(&group.sha256))?;
            self.preview.total_slides()
        })
    }

    /// Та же готовность, что у кнопки «Запустить»: выбранный материал готов
    /// и имеет удалённый runtime.
    fn operator_launch_selected_enabled(&self) -> bool {
        let Some(id) = self.ui.selected else { return false };
        self.session.items.iter().find(|item| item.id == id).is_some_and(|item| {
            matches!(item.status, Status::Ready)
                && crate::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::material::MaterialKind::from_path(&item.src))
                    .is_some_and(crate::material::MaterialKind::has_remote_runtime)
        })
    }

    fn operator_goto_from_buffer(&mut self, group: &GroupView) {
        let text = self.operator.goto_buf.trim().to_string();
        self.operator.goto_buf.clear();
        let Ok(number) = text.parse::<u32>() else {
            self.operator.goto_error = Some(format!("Введите номер {}", if group.kind == Some(crate::material::MaterialKind::Pdf) { "страницы" } else { "слайда" }));
            return;
        };
        let before = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index())
            .unwrap_or(group.target);
        self.show_go_to(number);
        let after = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index())
            .unwrap_or(before);
        if after == before && number != before {
            let total = self
                .operator_total(group)
                .map_or_else(|| "?".into(), |total| total.to_string());
            self.operator.goto_error = Some(format!("Номер вне диапазона 1–{total}"));
        } else {
            self.operator.goto_error = None;
        }
    }

    fn operator_diagnostics(&mut self, ui: &mut egui::Ui, group: Option<&GroupView>) {
        egui::CollapsingHeader::new(RichText::new("Диагностика").size(12.0))
            .default_open(false)
            .show(ui, |ui| {
                if let Some(group) = group {
                    ui.label(
                        RichText::new(format!(
                            "Группа {} · материал {}",
                            group.group_id,
                            group.sha256.chars().take(12).collect::<String>()
                        ))
                        .size(10.0)
                        .color(ui_muted()),
                    );
                }
                if !self.ui.status.trim().is_empty() {
                    ui.label(
                        RichText::new(&self.ui.status)
                            .size(10.0)
                            .color(if status_is_critical(&self.ui.status) {
                                RED
                            } else {
                                ui_muted()
                            }),
                    );
                }
                if let Some(agent_id) = self.show_control.chairman_appointment() {
                    ui.label(
                        RichText::new(format!("Назначение председателя: {agent_id}"))
                            .size(10.0)
                            .color(ui_muted()),
                    );
                }
                let stats = self.preview.stats();
                ui.label(
                    RichText::new(format!(
                        "Кэш: {} попаданий, {} промахов, {} файлов, {:.1} МиБ; текстур {} ({:.1} МиБ)",
                        stats.cache_hits,
                        stats.cache_misses,
                        stats.cache.files,
                        stats.cache.bytes as f64 / (1024.0 * 1024.0),
                        stats.textures,
                        stats.texture_bytes as f64 / (1024.0 * 1024.0)
                    ))
                    .size(10.0)
                    .color(ui_muted()),
                );
                if let Some(error) = self
                    .preview_material_error
                    .as_deref()
                    .or_else(|| self.preview.last_error())
                    .or_else(|| self.preview.close_error())
                {
                    ui.label(RichText::new(error).size(10.0).color(RED));
                }
                if crate::profile::is_lab() {
                    ui.separator();
                    self.preview_diagnostic_panel(ui);
                    if let Some(status) = self.operator_runtime_status_text() {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("OperatorRuntime: {status}"))
                                .size(9.5)
                                .color(ui_muted()),
                        );
                    }
                }
            });
    }

    /// Абсолютная перемотка: групповая цель одна для всех Agent, локальный
    /// операторский плеер получает ту же позицию, если показывает этот материал.
    pub(crate) fn operator_video_seek_absolute(
        &mut self,
        position: f64,
        agent_id: Option<&str>,
    ) -> bool {
        if !position.is_finite() || position < 0.0 || position > 86_400.0 {
            self.ui.status = "Видео: некорректная позиция перемотки".into();
            self.operator.video_seek_pending = None;
            jlog!(
                "[OperatorRuntime] VIDEO_SEEK_PLAN_REJECTED position={position} reason=invalid_position individual={}",
                agent_id.is_some()
            );
            return false;
        }
        // Новое намерение заменяет предыдущее ожидание Seek.
        self.operator.video_seek_pending = None;
        let Some((from, duration, sha256)) = self.operator_video_seek_reference() else {
            self.ui.status = "Видео: длительность ещё неизвестна".into();
            jlog!(
                "[OperatorRuntime] VIDEO_SEEK_PLAN_REJECTED position={position:.3} reason=duration_or_material_unknown individual={}",
                agent_id.is_some()
            );
            return false;
        };
        let target = position.min(duration);
        if video_seek_reaches_end(target, duration) {
            // 6.6.4: Seek в длительность файла не создаётся. Используем
            // существующий маршрут Stop и отменяем ожидание прежней перемотки.
            self.operator.video_seek_pending = None;
            let stop_agent = self.show_control.active().is_some().then_some(agent_id).flatten();
            self.operator_video_control(VideoControl::Stop, stop_agent);
            jlog!(
                "[OperatorRuntime] VIDEO_SEEK_END_TO_STOP target={target:.3} duration={duration:.3} individual={}",
                agent_id.is_some()
            );
            return true;
        }
        if self.show_control.active().is_some() {
            let local_matches = self
                .show_control
                .active()
                .and_then(|active| {
                    self.operator_runtime.material.as_ref().map(|material| {
                        material.kind == crate::material::MaterialKind::Video
                            && material
                                .file
                                .sha256
                                .eq_ignore_ascii_case(&active.material.sha256)
                    })
                })
                .unwrap_or(false);
            if let Err(error) = self.fleet_video_seek(target, agent_id) {
                self.ui.status = error;
                return false;
            }
            if local_matches {
                self.operator_runtime_video_seek_to(target);
            }
            self.operator.video_seek_pending = Some(VideoSeekPending {
                target,
                from,
                sha256,
                since: Instant::now(),
            });
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_SEEK_PENDING target={target:.3} from={from:.3} individual={}",
                agent_id.is_some()
            );
            true
        } else if self.operator_runtime_video_seek_to(target) {
            self.operator.video_seek_pending = Some(VideoSeekPending {
                target,
                from,
                sha256,
                since: Instant::now(),
            });
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_SEEK_PENDING target={target:.3} from={from:.3} individual=false"
            );
            true
        } else {
            self.ui.status = "Видео: локальный плеер недоступен для перемотки".into();
            jlog!(
                "[OperatorRuntime] VIDEO_SEEK_PLAN_REJECTED target={target:.3} reason=local_runtime_unavailable individual=false"
            );
            false
        }
    }

    fn operator_video_seek_reference(&self) -> Option<(f64, f64, String)> {
        if self.show_control.active().is_some() {
            let group = self.operator_group_view()?;
            let (position, duration) = video_seek_reference(&group)?;
            Some((position, duration, group.sha256))
        } else {
            let video = self.operator_runtime.video.as_ref()?;
            let duration = video
                .duration
                .filter(|duration| duration.is_finite() && *duration > 0.0)?;
            let sha = self
                .operator_runtime
                .material
                .as_ref()
                .map(|material| material.file.sha256.clone())?;
            Some((
                video.position.unwrap_or(0.0).clamp(0.0, duration),
                duration,
                sha,
            ))
        }
    }

    fn operator_video_seek_pending_tick(&mut self, now: Instant) {
        let Some(pending) = self.operator.video_seek_pending.clone() else {
            return;
        };
        // Групповой Seek подтверждается только общим состоянием координатора:
        // операция, show_id, поколение и сессия каждого получателя. Позиция
        // одного участника (как и локального плеера) недостаточна.
        if self.show_control.active().is_some() {
            let Some(group) = self.operator_group_view() else {
                self.operator.video_seek_pending = None;
                return;
            };
            if !group.sha256.eq_ignore_ascii_case(&pending.sha256) {
                self.operator.video_seek_pending = None;
                self.ui.status = "Видео: материал сменился во время перемотки".into();
                return;
            }
            let elapsed = now.saturating_duration_since(pending.since);
            let result = group
                .video_seek
                .as_ref()
                .filter(|seek| (seek.target - pending.target).abs() <= 0.01);
            match result.and_then(|seek| seek.phase) {
                Some(crate::show_coordinator::VideoSeekPhase::Confirmed) => {
                    self.operator.video_seek_pending = None;
                }
                Some(crate::show_coordinator::VideoSeekPhase::Failed) => {
                    self.operator.video_seek_pending = None;
                    let (diagnostic, confirmed, required) = result.map_or_else(
                        || ("перемотка не подтверждена".to_string(), 0, 0),
                        |seek| {
                            (
                                seek.diagnostic.clone(),
                                seek.confirmed,
                                seek.required,
                            )
                        },
                    );
                    self.ui.status =
                        format!("Видео: {diagnostic} ({confirmed}/{required})");
                    jlog!(
                        "[OperatorRuntime] OPERATOR_VIDEO_SEEK_UNCONFIRMED target={:.3} elapsed_ms={} confirmed={confirmed}/{required} reason={diagnostic}",
                        pending.target,
                        elapsed.as_millis()
                    );
                }
                Some(crate::show_coordinator::VideoSeekPhase::Pending) => {
                    if elapsed >= VIDEO_SEEK_CONFIRM_TIMEOUT {
                        self.operator.video_seek_pending = None;
                        let diagnostic = result
                            .map(|seek| seek.diagnostic.clone())
                            .unwrap_or_else(|| "нет данных о ходе операции".into());
                        self.ui.status = format!(
                            "Видео: перемотка не подтверждена; {diagnostic}"
                        );
                        jlog!(
                            "[OperatorRuntime] OPERATOR_VIDEO_SEEK_TIMEOUT target={:.3} elapsed_ms={} reason={diagnostic}",
                            pending.target,
                            elapsed.as_millis()
                        );
                    }
                }
                None => {
                    if elapsed >= VIDEO_SEEK_CONFIRM_TIMEOUT {
                        self.operator.video_seek_pending = None;
                        self.ui.status = "Видео: перемотка не подтверждена".into();
                        jlog!(
                            "[OperatorRuntime] OPERATOR_VIDEO_SEEK_UNCONFIRMED target={:.3} reason=no_seek_state elapsed_ms={}",
                            pending.target,
                            elapsed.as_millis()
                        );
                    }
                }
            }
            return;
        }
        // Самостоятельный локальный показ не имеет сетевых operation_id:
        // подтверждением служит фактическая позиция единственного плеера.
        let Some((actual, duration, sha256)) = self.operator_video_seek_reference() else {
            self.operator.video_seek_pending = None;
            return;
        };
        if !sha256.eq_ignore_ascii_case(&pending.sha256) {
            self.operator.video_seek_pending = None;
            return;
        }
        if video_seek_confirmed(pending.target, pending.from, actual, now.saturating_duration_since(pending.since), duration) {
            self.operator.video_seek_pending = None;
        } else if now.saturating_duration_since(pending.since) >= VIDEO_SEEK_CONFIRM_TIMEOUT {
            self.operator.video_seek_pending = None;
            self.ui.status = "Видео: перемотка не подтверждена".into();
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_SEEK_UNCONFIRMED target={:.3} actual={:.3} elapsed_ms={}",
                pending.target,
                actual,
                now.saturating_duration_since(pending.since).as_millis()
            );
        }
    }

    pub(crate) fn operator_video_control(
        &mut self,
        control: VideoControl,
        agent_id: Option<&str>
    ) {        // C. Самостоятельный показ: Fleet не требуется и не должен быть
        // обязательным предварительным условием локальной команды.
        if agent_id.is_none()
            && video_route(
                self.show_control.active().is_some(),
                self.operator_runtime.standalone,
                self.operator_runtime.video.is_some(),
            ) == VideoRoute::LocalOperator
        {
            self.operator_runtime_video_control(control);
            self.ui.status = format!("Видео оператора: {}", video_control_label(control));
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_INTENT_ROUTED context=standalone source=controls command={:?}",
                control
            );
            return;
        }
        // A/B. Активная группа: Agent и, при наличии, операторский runtime.
        if let Err(error) = self.fleet_video_control(control, agent_id) {
            self.ui.status = error;
        }
    }

    fn operator_runtime_video_seek_to(&mut self, position: f64) -> bool {
        let Some(video) = self.operator_runtime.video.as_ref() else {
            return false;
        };
        if !video_seek_phase_allowed(video.phase) {
            return false;
        }
        let target = video
            .duration
            .filter(|duration| duration.is_finite() && *duration > 0.0)
            .map_or(position, |duration| position.min(duration));
        if !target.is_finite() || target < 0.0 {
            return false;
        }
        video.player.seek_to(target);
        jlog!(
            "[OperatorRuntime] OPERATOR_VIDEO_SEEK_TO position={target:.3} phase={:?}",
            video.phase
        );
        true
    }

    /// Одно намерение Space из активного окна/главного Controller. Возвращает
    /// false, если видео ещё не готово или состояние не допускает команду.
    /// Перемотка вычисляет единую абсолютную цель от текущей позиции и
    /// отправляет её группе (или локальному standalone-плееру).
    pub(crate) fn operator_video_seek_intent(&mut self, delta: i32, source: &str) -> bool {
        if !self.cfg.keyboard {
            return false;
        }
        let (base, duration) = if self.show_control.active().is_some() {
            let Some(group) = self.operator_group_view() else {
                return false;
            };
            let Some(reference) = video_seek_reference(&group) else {
                return false;
            };
            reference
        } else {
            let Some(video) = self.operator_runtime.video.as_ref() else {
                return false;
            };
            if !video_seek_phase_allowed(video.phase) {
                return false;
            }
            let Some(duration) = video
                .duration
                .filter(|duration| duration.is_finite() && *duration > 0.0)
            else {
                return false;
            };
            (video.position.unwrap_or(0.0).clamp(0.0, duration), duration)
        };
        let base = self
            .operator
            .video_seek_pending
            .as_ref()
            .map_or(base, |pending| pending.target.clamp(0.0, duration));
        let Some(target) = video_seek_target(base, f64::from(delta), duration) else {
            return false;
        };
        jlog!(
            "[OperatorRuntime] OPERATOR_VIDEO_SEEK_REQUESTED source={source} delta={delta} position={base:.3} target={target:.3} duration={duration:.3}"
        );
        self.operator_video_seek_absolute(target, None)
    }

    pub(crate) fn operator_video_space_intent(&mut self, source: &str) -> bool {
        if !self.cfg.keyboard {
            return false;
        }
        let Some(phase) = self.operator_runtime.video.as_ref().map(|video| video.phase) else {
            return false;
        };
        let Some(control) = video_space_control(phase) else {
            return false;
        };
        if phase == VideoPhase::Preparing {
            // Существующий pending_control сохранит намерение до Ready.
            self.operator_video_control(control, None);
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_KEY_SPACE source={source} phase=preparing command=start pending"
            );
            return true;
        }
        let context = if self.show_control.active().is_some() {
            "group"
        } else {
            "standalone"
        };
        jlog!(
            "[OperatorRuntime] OPERATOR_VIDEO_KEY_SPACE source={source} context={context} phase={phase:?} command={control:?}"
        );
        self.operator_video_control(control, None);
        true
    }

    fn operator_video_compact(
        &mut self,
        ui: &mut egui::Ui,
        group: &GroupView,
        handle_keys: bool,
    ) {
        let counts = group.video.unwrap_or_default();
        if let Some(name) = &group.chairman_name {
            ui.horizontal_wrapped(|ui| {
                chairman_crown(ui);
                ui.label(
                    RichText::new(format!("Видео: председатель {name}"))
                        .size(10.0)
                        .strong()
                        .color(ui_accent()),
                );
                if ui.add(cbutton("Забрать", GRAY)).clicked() {
                    self.show_capture_control();
                }
            });
        } else if let Some(transfer) = &group.transfer {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Председатель видео: {} · {}",
                        transfer.candidate_name,
                        chairman_phase_label(transfer.phase)
                    ))
                    .size(9.5)
                    .color(if transfer.phase
                        == crate::show_coordinator::ChairmanTransferPhase::Failed
                    {
                        RED
                    } else {
                        ui_accent()
                    }),
                );
                if ui.add(cbutton("Отменить", GRAY)).clicked() {
                    self.show_cancel_chairman();
                }
            });
        }
        let (state_text, state_color) = if group.closing {
            ("Завершение показа".to_string(), warn_text_color())
        } else if counts.online == 0 {
            ("Нет доступных устройств".to_string(), RED)
        } else if counts.failed > 0 {
            (
                format!("Ошибки проигрывателей: {}", counts.failed),
                RED,
            )
        } else if counts.playing > 0 {
            (
                format!("Воспроизведение · {} устройств", counts.playing),
                GREEN,
            )
        } else if counts.paused > 0 {
            (
                format!("Пауза · {} устройств", counts.paused),
                warn_text_color(),
            )
        } else if counts.preparing > 0 {
            (
                format!("Подготовка · {} устройств", counts.preparing),
                warn_text_color(),
            )
        } else {
            (
                format!("Готово к запуску · {} устройств", counts.ready),
                ok_text_color(),
            )
        };
        ui.label(
            RichText::new(state_text)
                .size(13.0)
                .strong()
                .color(state_color),
        );
        ui.label(
            RichText::new(format!(
                "всего {} · онлайн {} · ошибки {}",
                counts.total,
                counts.online,
                counts.errors
            ))
            .size(9.5)
            .color(ui_muted()),
        );
        ui.add_space(3.0);
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(video_can_start(group), cbutton("Старт", GREEN))
                .on_hover_text("Запустить подготовленные и доступные проигрыватели")
                .clicked()
            {
                command = Some(VideoControl::Start);
            }
            if ui
                .add_enabled(video_can_pause(group), cbutton("Пауза", BLUE))
                .clicked()
            {
                command = Some(VideoControl::Pause);
            }
            if ui
                .add_enabled(video_can_resume(group), cbutton("Продолжить", BLUE))
                .clicked()
            {
                command = Some(VideoControl::Resume);
            }
            if ui
                .add_enabled(video_can_stop(group), cbutton("Стоп", GRAY))
                .clicked()
            {
                command = Some(VideoControl::Stop);
            }
            if ui
                .add_enabled(video_can_restart(group), cbutton("С начала", GRAY))
                .clicked()
            {
                command = Some(VideoControl::Restart);
            }
        });
        if let Some(control) = command {
            self.operator_video_control(control, None);
        }
        if let Some((position, duration)) = video_seek_reference(group) {
            let enabled = video_can_seek(group);
            let pending_target = self
                .operator
                .video_seek_pending
                .as_ref()
                .filter(|pending| pending.sha256.eq_ignore_ascii_case(&group.sha256))
                .map(|pending| pending.target.clamp(0.0, duration));
            let mut value = if self.operator.video_seek_active {
                self.operator.video_seek_value.unwrap_or(position)
            } else {
                pending_target.unwrap_or(position)
            };
            let mut seek_target = None;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Перемотка").size(9.5).color(ui_muted()));
                let response = ui.add_enabled(
                    enabled,
                    egui::Slider::new(&mut value, 0.0..=duration)
                        .show_value(true)
                        .text("с"),
                );
                if response.drag_started() || response.dragged() {
                    self.operator.video_seek_active = true;
                    self.operator.video_seek_value = Some(value);
                }
                if response.drag_stopped() {
                    seek_target = Some(value);
                } else if response.changed() && !response.dragged() {
                    seek_target = Some(value);
                }
            });
            if let Some(target) = seek_target {
                self.operator.video_seek_active = false;
                self.operator.video_seek_value = None;
                self.operator_video_seek_absolute(target, None);
            } else if !self.operator.video_seek_active {
                self.operator.video_seek_value = None;
            }
        }
        ui.add_space(3.0);
        let all_muted = counts.total > 0 && counts.desired_muted == counts.total;
        let mute_text = if all_muted {
            "Звук группы: выключен"
        } else if counts.desired_muted == 0 {
            "Звук группы: включён"
        } else {
            "Звук группы: индивидуально"
        };
        ui.label(RichText::new(mute_text).size(9.5).color(ui_muted()));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(!group.closing && counts.total > 0, cbutton("Звук всем", GRAY))
                .on_hover_text("Включить звук всем Agent")
                .clicked()
            {
                self.operator_video_control(VideoControl::SetMuted(false), None);
            }
            if ui
                .add_enabled(!group.closing && counts.total > 0, cbutton("Тихо всем", GRAY))
                .on_hover_text("Выключить звук всем Agent")
                .clicked()
            {
                self.operator_video_control(VideoControl::SetMuted(true), None);
            }
        });
        if handle_keys {
            self.operator_handle_video_keys(ui.ctx(), group);
        }
    }

    fn operator_handle_video_keys(&mut self, ctx: &egui::Context, group: &GroupView) {
        if group.closing
            || ctx.wants_keyboard_input()
            || !ctx.input(|i| i.viewport().focused.unwrap_or(true))
        {
            return;
        }
        let online: Vec<&ParticipantView> = group
            .participants
            .iter()
            .filter(|participant| !participant.retired && participant.online)
            .collect();
        if online.is_empty()
            || online
                .iter()
                .any(|participant| video_participant_state(participant).is_none())
        {
            // Неизвестное/неподтверждённое состояние делает горячую клавишу
            // неоднозначной; оператор использует явные кнопки.
            return;
        }
        let states: Vec<(VideoPhase, bool)> = online
            .iter()
            .filter_map(|participant| {
                video_participant_state(participant)
                    .map(|state| (state, video_mute_safe(participant)))
            })
            .collect();
        let control = if states.iter().all(|(state, _)| *state == VideoPhase::Playing) {
            Some(VideoControl::Pause)
        } else if states
            .iter()
            .all(|(state, safe)| *state == VideoPhase::Paused && *safe)
        {
            Some(VideoControl::Resume)
        } else if states.iter().all(|(state, safe)| {
            matches!(state, VideoPhase::Ready | VideoPhase::Stopped | VideoPhase::Ended) && *safe
        }) {
            Some(VideoControl::Start)
        } else {
            None
        };
        let Some(control) = control else { return };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.operator_video_control(control, None);
        }
    }

    fn operator_media_panel(&mut self, ui: &mut egui::Ui, group: &GroupView) {
        use crate::fleet::protocol::{MediaControl, MediaPlaybackState};
        let Some(media) = &group.media else {
            if group
                .participants
                .iter()
                .any(|participant| participant.desired_mode == crate::material::DisplayMode::Raster)
            {
                ui.label(
                    RichText::new("Встроенный медиаконтент недоступен для Raster")
                        .size(10.0)
                        .color(ui_muted()),
                );
            }
            return;
        };
        if media.is_empty() {
            return;
        }
        ui.add_space(3.0);
        egui::Frame::new()
            .fill(ui_surface_alt())
            .inner_margin(egui::Margin::symmetric(7, 5))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Встроенные медиа слайда")
                        .size(11.5)
                        .strong()
                        .color(ui_ink()),
                );
                for item in media {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(if item.video { "Видео" } else { "Аудио" })
                                .size(9.5)
                                .strong()
                                .color(ui_accent()),
                        );
                        ui.label(
                            RichText::new(if item.name.trim().is_empty() {
                                format!("объект {}", item.shape_id)
                            } else {
                                item.name.clone()
                            })
                            .size(10.0)
                            .color(ui_ink()),
                        );
                        let state = group
                            .participants
                            .iter()
                            .find_map(|participant| {
                                participant.media.as_ref().and_then(|media| {
                                    media.iter().find(|m| m.shape_id == item.shape_id)
                                })
                            })
                            .and_then(|m| m.state);
                        let state_label = match state {
                            Some(MediaPlaybackState::Playing) => "играет",
                            Some(MediaPlaybackState::Paused) => "пауза",
                            Some(MediaPlaybackState::Stopped) => "остановлено",
                            Some(MediaPlaybackState::NotStarted) => "не запускалось",
                            None => "состояние неизвестно"
                        };
                        ui.label(RichText::new(state_label).size(9.5).color(ui_muted()));
                        if let (Some(pos), Some(dur)) = (item.position, item.duration) {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {}",
                                    fmt_seconds(pos as f64),
                                    fmt_seconds(dur as f64)
                                ))
                                .size(9.5)
                                .color(ui_muted()),
                            );
                        }
                        let pause = state == Some(MediaPlaybackState::Playing);
                        let resume = state == Some(MediaPlaybackState::Paused);
                        let play = matches!(
                            state,
                            None | Some(MediaPlaybackState::Stopped)
                                | Some(MediaPlaybackState::NotStarted)
                        );
                        if ui.add_enabled(play, cbutton("Играть", GREEN)).clicked() {
                            self.show_media(item.shape_id, MediaControl::Play);
                        }
                        if ui.add_enabled(pause, cbutton("Пауза", BLUE)).clicked() {
                            self.show_media(item.shape_id, MediaControl::Pause);
                        }
                        if ui.add_enabled(resume, cbutton("Продолжить", BLUE)).clicked() {
                            self.show_media(item.shape_id, MediaControl::Resume);
                        }
                        if ui.add_enabled(!play || pause || resume, cbutton("Стоп", RED)).clicked() {
                            self.show_media(item.shape_id, MediaControl::Stop);
                        }
                        if ui.add(cbutton("С начала", GRAY)).clicked() {
                            self.show_media(item.shape_id, MediaControl::Restart);
                        }
                    });
                    let mut states = Vec::new();
                    for participant in &group.participants {
                        let Some(media) = &participant.media else { continue };
                        let Some(item) = media.iter().find(|m| m.shape_id == item.shape_id) else {
                            continue;
                        };
                        let label = match item.state {
                            Some(MediaPlaybackState::Playing) => "играет",
                            Some(MediaPlaybackState::Paused) => "пауза",
                            Some(MediaPlaybackState::Stopped) => "стоп",
                            Some(MediaPlaybackState::NotStarted) => "не запускалось",
                            None => "?"
                        };
                        states.push(format!("{}: {label}", participant.name));
                    }
                    if !states.is_empty() {
                        ui.label(
                            RichText::new(states.join(" · "))
                                .size(9.0)
                                .color(ui_muted()),
                        );
                    }
                }
            });
    }

    #[cfg(test)]
    fn operator_material_readiness(&self, id: u64) -> Option<MaterialReadiness> {
        let snapshot = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot());
        self.operator_material_readiness_with_snapshot(id, snapshot.as_ref())
    }

    pub(crate) fn operator_material_readiness_with_snapshot(
        &self,
        id: u64,
        snapshot: Option<&fleet::sync::Snapshot>,
    ) -> Option<MaterialReadiness> {
        let item = self.session.items.iter().find(|item| item.id == id)?;
        let kind = crate::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::material::MaterialKind::from_path(&item.src));
        let mut result = MaterialReadiness { kind, ..MaterialReadiness::default() };
        let Some(kind) = kind.filter(|kind| kind.has_remote_runtime()) else {
            return Some(result);
        };
        if self.show_control.selected_targets().is_empty() {
            return Some(result);
        }
        let snapshot = snapshot?;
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
            if !record.capabilities.declares_remote_show(kind) {
                result
                    .reasons
                    .push(format!("{}: удалённый показ {} не поддерживается", record.name, kind.label()));
                continue;
            }
            if kind == crate::material::MaterialKind::PowerPoint
                && record.capabilities.powerpoint == fleet::protocol::Capability::Unavailable
            {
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

    fn operator_slide_column(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        selected_name: Option<&str>,
        handle_keys: bool,
    ) {
        let selected_id = self.ui.selected;
        let selected_item = selected_id.and_then(|id| {
            self.session
                .items
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.name.clone(), item.pages))
        });
        let selected_sha = selected_id.and_then(|id| {
            let item = self.session.items.iter().find(|item| item.id == id)?;
            self.material_identity
                .get(id, &item.src)
                .map(|identity| identity.sha256)
        });
        let no_group_preview_ready = self
            .preview_selected
            .is_some_and(|id| Some(id) == selected_id);
        let standalone = group.is_none().then(|| self.operator_runtime_local_position()).flatten();
        let standalone_for_selected = standalone.filter(|_| {
            selected_id.is_none()
                || selected_sha.as_deref().is_some_and(|sha| {
                    self.operator_runtime_showing_material_sha()
                        .is_some_and(|shown| shown.eq_ignore_ascii_case(sha))
                })
        });
        let selected_preview = self.preview_selected.and_then(|id| {
            let item = self.session.items.iter().find(|item| item.id == id)?;
            let identity = self.material_identity.get(id, &item.src)?;
            let manifest = self
                .thumbnail_store
                .as_ref()
                .and_then(|store| store.load(&identity.sha256))
                .filter(|manifest| manifest.expected > 0)?;
            self.preview
                .material()
                .is_some_and(|material| {
                    material.sha256.eq_ignore_ascii_case(&identity.sha256)
                })
                .then_some((identity.sha256, manifest.expected, item.name.clone()))
        });
        let (expected_sha, total, target, material_name, thumbnails_ready) =
            if let Some((sha, total, name)) = selected_preview {
                let selected_is_group = group
                    .as_ref()
                    .is_some_and(|group| group.sha256.eq_ignore_ascii_case(&sha));
                let selected_is_standalone = standalone.is_some()
                    && self
                        .operator_runtime_showing_material_sha()
                        .is_some_and(|shown| shown.eq_ignore_ascii_case(&sha));
                let target = if selected_is_group {
                    group.as_ref().map_or(1, |group| group.target)
                } else if selected_is_standalone {
                    standalone.map_or(1, |position| position.slide)
                } else {
                    self.preview.target_slide().unwrap_or(1)
                };
                (Some(sha), total, target, name, true)
            } else if let Some(group) = group {
                (
                    Some(group.sha256.clone()),
                    self.operator_total(group).unwrap_or(0),
                    group.target,
                    group.material.clone(),
                    true,
                )
            } else {
                let name = selected_name
                    .map(str::to_owned)
                    .or_else(|| selected_item.as_ref().map(|(name, _)| name.clone()))
                    .unwrap_or_default();
                let verified = no_group_preview_ready
                    .then(|| self.preview.material())
                    .flatten()
                    .filter(|material| material.name == name);
                let total = standalone_for_selected
                    .and_then(|position| position.total)
                    .or_else(|| verified.and_then(|_| self.preview.total_slides()))
                    .or_else(|| selected_item.as_ref().and_then(|(_, pages)| u32::try_from(*pages).ok()))
                    .unwrap_or(0);
                (
                    verified.map(|material| material.sha256.clone()),
                    total,
                    standalone_for_selected
                        .map(|position| position.slide)
                        .unwrap_or_else(|| self.preview.target_slide().unwrap_or(1)),
                    name,
                    verified.is_some(),
                )
            };

        egui::TopBottomPanel::top("operator_center_nav")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(ui_surface())
                    .inner_margin(egui::Margin::symmetric(6, 4)),
            )
            .show_inside(ui, |ui| {
                let single = group.is_some_and(|group| {
                    group.kind == Some(crate::material::MaterialKind::Image)
                });
                let navigable = operator_navigation_allowed(
                    group.and_then(|group| group.kind),
                    group.is_some_and(|group| group.closing),
                    total,
                    standalone.map(|position| position.kind),
                );
                let chairman_active = group.is_some_and(|group| group.chairman_name.is_some());
                let (available_prev, available_next) = if group.is_some() {
                    let availability = self.show_control.navigation_availability();
                    (availability.prev, availability.next)
                } else if let Some(position) = standalone {
                    let step = match position.click {
                        Some(index) => crate::material::NavStep::At {
                            index,
                            count: position.click_count,
                        },
                        None if position.kind == crate::material::MaterialKind::Pdf => {
                            crate::material::NavStep::Unsupported
                        }
                        None => crate::material::NavStep::Unknown,
                    };
                    let availability = crate::material::navigation_availability(
                        Some(position.kind),
                        position.slide,
                        position.total.filter(|total| *total > 0),
                        step,
                    );
                    (availability.prev, availability.next)
                } else {
                    (target > 1 && total > 0, total > 0 && target < total)
                };
                let (prev_enabled, next_enabled) = if navigable && !chairman_active {
                    (available_prev, available_next)
                } else {
                    (false, false)
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if fixed_control(ui, "◀", GRAY, 34.0, prev_enabled)
                        .on_hover_text("Предыдущий слайд или страница")
                        .clicked()
                    {
                        if group.is_some() || self.operator_runtime.standalone {
                            self.presentation_prev();
                        } else {
                            let next = target.saturating_sub(1).max(1);
                            self.preview.set_target(next);
                            self.operator.scroll_target = Some(next);
                        }
                    }
                    let total_text = if total > 0 {
                        total.to_string()
                    } else {
                        "?".into()
                    };
                    fixed_control_slot(ui, CONTROLLER_COUNTER_WIDTH, |ui| {
                        ui.label(
                            RichText::new(format!("{} / {}", target.max(1), total_text))
                                .size(13.0)
                                .strong()
                                .color(ui_ink()),
                        );
                    });
                    if fixed_control(ui, "▶", GRAY, 34.0, next_enabled)
                        .on_hover_text("Следующий слайд или страница")
                        .clicked()
                    {
                        if group.is_some() || self.operator_runtime.standalone {
                            self.presentation_next();
                        } else {
                            let next = target.saturating_add(1);
                            self.preview.set_target(next);
                            self.operator.scroll_target = Some(next);
                        }
                    }
                });
                if navigable && !single {
                    ui.horizontal(|ui| {
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.operator.goto_buf)
                                .hint_text("№")
                                .desired_width(48.0),
                        );
                        if response.changed() {
                            self.operator.goto_error = None;
                        }
                        let submitted =
                            response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let clicked = ui
                            .add_enabled(
                                !self.operator.goto_buf.trim().is_empty(),
                                cbutton(">", GRAY),
                            )
                            .on_hover_text("Перейти по номеру (Enter)")
                            .clicked();
                        if submitted || clicked {
                            if let Some(group) = group {
                                self.operator_goto_from_buffer(group);
                            } else if let Ok(number) = self.operator.goto_buf.trim().parse::<u32>() {
                                self.operator.goto_buf.clear();
                                if number >= 1 && (total == 0 || number <= total) {
                                    if self.operator_runtime.standalone {
                                        self.operator_runtime_standalone_go_to(number);
                                    } else {
                                        self.preview.set_target(number);
                                    }
                                    self.operator.scroll_target = Some(number);
                                }
                            }
                        }
                        if let Some(error) = &self.operator.goto_error {
                            ui.label(RichText::new(error).size(9.5).color(RED));
                        }
                    });
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(4, 2)))
            .show_inside(ui, |ui| {
                if group.is_some_and(|group| {
                    group.kind == Some(crate::material::MaterialKind::PowerPoint)
                }) {
                    if let Some(group) = group {
                        egui::CollapsingHeader::new("Медиа слайда")
                            .default_open(false)
                            .show(ui, |ui| self.operator_media_panel(ui, group));
                    }
                }
                if let Some(group) = group {
                    if handle_keys {
                        self.operator_handle_keys_idle(ui.ctx(), group);
                    }
                }
                self.operator_thumbnail_column(
                    ui,
                    expected_sha.as_deref(),
                    thumbnails_ready,
                    total,
                    target,
                    group,
                    &material_name,
                );
            });
    }

    fn operator_thumbnail_column(
        &mut self,
        ui: &mut egui::Ui,
        expected_sha: Option<&str>,
        thumbnails_ready: bool,
        total: u32,
        target: u32,
        group: Option<&GroupView>,
        material_name: &str,
    ) {
        if total == 0 {
            ui.centered_and_justified(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Количество {}{} ещё не подтверждено",
                            if group.is_some_and(|group| {
                                group.kind == Some(crate::material::MaterialKind::Pdf)
                            }) {
                                "страниц"
                            } else {
                                "слайдов"
                            },
                            if material_name.is_empty() {
                                String::new()
                            } else {
                                format!(" · {material_name}")
                            }
                        ))
                        .size(11.0)
                        .color(ui_muted()),
                    )
                    .wrap(),
                );
            });
            return;
        }
        let (cell_w, image_h, cell_h) = operator_thumb_cell(ui.available_width());
        let gap = 8.0;
        let step = cell_h + gap;
        let total_usize = total as usize;
        let estimated_view_h = ui.available_height().max(cell_h);
        let scroll_offset = self.operator.scroll_target.take().map(|slide| {
            ((slide.saturating_sub(1)) as f32 * step - (estimated_view_h - cell_h) / 2.0).max(0.0)
        });
        let mut clicked = None;
        let preview = &mut self.preview;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("operator_vertical_thumbnails")
            .auto_shrink([false, true]);
        if let Some(offset) = scroll_offset {
            area = area.vertical_scroll_offset(offset);
        }
        area.show_viewport(ui, |ui, viewport| {
            let content_h = total_usize as f32 * step;
            let (content_rect, _) = ui.allocate_exact_size(
                egui::vec2(cell_w, content_h),
                egui::Sense::hover(),
            );
            let (first, last) = visible_thumbnail_rows(
                viewport.min.y,
                viewport.max.y,
                cell_h,
                gap,
                total_usize,
            );
            if last > first {
                preview.set_thumbnail_range((first + 1) as u32, last.min(total_usize) as u32);
            }
            for index in first..last {
                let slide = index as u32 + 1;
                let rect = egui::Rect::from_min_size(
                    content_rect.min + egui::vec2(0.0, index as f32 * step),
                    egui::vec2(cell_w, cell_h),
                );
                let response = ui.interact(
                    rect,
                    ui.id().with(("operator_vertical_thumb", index)),
                    egui::Sense::click(),
                );
                let image_rect = egui::Rect::from_min_size(rect.min, egui::vec2(cell_w, image_h));
                let painter = ui.painter();
                painter.rect_filled(image_rect, 3.0, ui_bg());
                let key = preview.thumbnail_key(slide);
                let key_matches = thumbnail_key_matches(
                    thumbnails_ready,
                    key.as_ref(),
                    expected_sha,
                );
                let state = key.as_ref().map(|key| preview.state(key));
                let texture = key
                    .as_ref()
                    .filter(|_| key_matches)
                    .and_then(|key| preview.texture(key))
                    .map(|texture| (texture.id(), texture.size_vec2()));
                if let Some((id, size)) = texture {
                    let image = fit_rect(image_rect, size);
                    painter.image(
                        id,
                        image,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    painter.rect_stroke(
                        image,
                        2.0,
                        egui::Stroke::new(1.0_f32, ui_line()),
                        egui::StrokeKind::Outside,
                    );
                } else {
                    let text = if !key_matches {
                        "—"
                    } else {
                        state.as_ref().map_or("—", |state| state.label())
                    };
                    painter.text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(9.0),
                        ui_muted(),
                    );
                }
                if slide == target {
                    painter.rect_stroke(
                        image_rect,
                        3.0,
                        egui::Stroke::new(2.5_f32, ok_text_color()),
                        egui::StrokeKind::Outside,
                    );
                } else if response.hovered() {
                    painter.rect_stroke(
                        image_rect,
                        3.0,
                        egui::Stroke::new(1.0_f32, ui_accent()),
                        egui::StrokeKind::Outside,
                    );
                }
                let state_color = state.as_ref().map_or(GRAY, |state| match state {
                    PreviewState::Ready => ok_text_color(),
                    PreviewState::Failed(_) | PreviewState::Unavailable(_) => RED,
                    _ => warn_text_color(),
                });
                painter.circle_filled(
                    egui::pos2(rect.left() + 6.0, rect.top() + 6.0),
                    2.2,
                    state_color,
                );
                painter.text(
                    egui::pos2(rect.center().x, rect.bottom() - 7.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{slide}"),
                    egui::FontId::proportional(10.0),
                    if slide == target {
                        ok_text_color()
                    } else {
                        ui_muted()
                    },
                );
                if response.clicked() {
                    clicked = Some(slide);
                    ui.memory_mut(|memory| memory.surrender_focus(response.id));
                }
            }
        });
        if let Some(slide) = clicked {
            if let Some(group) = group {
                let preview_shows_other = self.preview.material().is_some_and(|material| {
                    !material.sha256.eq_ignore_ascii_case(&group.sha256)
                });
                if !preview_shows_other && !group.closing && group.chairman_name.is_none() {
                    self.show_go_to(slide);
                } else if preview_shows_other {
                    // Лента показывает другой материал: клик меняет только
                    // позицию его предпросмотра, а не слайд демонстрируемой
                    // презентации A.
                    self.preview.set_target(slide);
                }
            } else if self.operator_runtime.standalone {
                self.show_go_to(slide);
            } else {
                self.preview.set_target(slide);
            }
        }
    }

    fn operator_handle_keys_idle(&mut self, ctx: &egui::Context, group: &GroupView) {
        // Ввод номера слайда и любой другой клавиатурный фокус полностью
        // подавляют навигационные горячие клавиши.
        if group.closing
            || !group.kind.is_some_and(crate::material::MaterialKind::supports_navigation)
            || ctx.wants_keyboard_input()
            || !ctx.input(|i| i.viewport().focused.unwrap_or(true))
        {
            return;
        }
        // Left/Right идут через общую маршрутизацию кнопок; остальные
        // существующие горячие клавиши обрабатываются ниже.
        if self.handle_presentation_arrows(ctx) {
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
            Some(OperatorNav::Prev) => self.presentation_prev(),
            Some(OperatorNav::Next) => self.presentation_next(),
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

    #[test]
    fn operator_geometry_restores_monitor_and_falls_back_when_missing() {
        let monitors = [
            [0.0, 0.0, 1920.0, 1040.0],
            [-1920.0, -200.0, 1920.0, 1080.0],
        ];
        let (pos, size) = operator_window_geometry(Some([-1800.0, -100.0, 1400.0, 800.0]), &monitors);
        assert_eq!(pos, egui::pos2(-1800.0, -100.0));
        assert_eq!(size, egui::vec2(1400.0, 800.0));
        let (fallback, size) = operator_window_geometry(
            Some([5000.0, 5000.0, 1200.0, 700.0]),
            &monitors,
        );
        assert!(fallback.x >= 0.0 && fallback.x < 1920.0);
        assert!(fallback.y >= 0.0 && fallback.y < 1040.0);
        assert!(size.x <= 1920.0 && size.y <= 1040.0);
    }

    #[test]
    fn operator_geometry_clamps_offscreen_size_and_invalid_values() {
        let monitors = [[0.0, 0.0, 1280.0, 720.0]];
        let (pos, size) = operator_window_geometry(Some([-5000.0, -5000.0, 5000.0, 4000.0]), &monitors);
        assert!(pos.x >= 0.0 && pos.y >= 0.0);
        assert!(size.x <= 1280.0 && size.y <= 720.0);
        let (fallback, _) = operator_window_geometry(Some([f32::NAN, 0.0, 800.0, 600.0]), &monitors);
        assert!(fallback.x >= 0.0 && fallback.y >= 0.0);
        let (default, default_size) = operator_window_geometry(None, &monitors);
        assert!(default_size.x <= 1280.0 && default_size.y <= 720.0);
        assert!(default.x >= 0.0 && default.y >= 0.0);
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
            chairman_control: false, raster_show: false, chairman_ack: false,
            })
            .collect();
        let handles = seeds
            .iter()
            .map(|seed| (seed.agent_id.clone(), seed.show_id))
            .collect();
        let _ = app.show_control.start(7, meta(SHA), seeds);
        handles
    }

    fn video_meta() -> FileMeta {
        FileMeta { sha256: SHA.into(), size: 2048, name: "clip.mp4".into() }
    }

    fn start_video_group(app: &mut App, agents: &[&str]) -> Vec<(String, u64)> {
        let seeds: Vec<ParticipantSeed> = agents
            .iter()
            .enumerate()
            .map(|(index, agent)| ParticipantSeed {
                agent_id: (*agent).into(),
                session_id: 1,
                show_id: 200 + index as u64,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            })
            .collect();
        let handles = seeds
            .iter()
            .map(|seed| (seed.agent_id.clone(), seed.show_id))
            .collect();
        let _ = app.show_control.start(7, video_meta(), seeds);
        handles
    }


    #[allow(clippy::too_many_arguments)]
    fn send_video_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        state: VideoPhase,
        muted_confirmed: Option<bool>,
    ) {
        send_video_status_custom(app, agent, show, seq, state, muted_confirmed, None, None);
    }

    fn send_video_seek_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        operation_id: u64,
        position: f64,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = PresentationPhase::Shown;
        status.file = Some(video_meta());
        status.state_seq = seq;
        status.operation_id = operation_id;
        status.video = Some(VideoStatus {
            generation: show,
            operation_id,
            seek_operation_id: operation_id,
            show_id: show,
            material_sha256: SHA.into(),
            state: VideoPhase::Playing,
            duration: Some(10.0),
            position: Some(position),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None,
        });
        app.show_control.on_status(agent, &status, Instant::now());
    }

    #[allow(clippy::too_many_arguments)]
    fn send_video_status_custom(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        state: VideoPhase,
        muted_confirmed: Option<bool>,
        mute_error: Option<&str>,
        playback_error: Option<&str>,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = match state {
            VideoPhase::Preparing => PresentationPhase::Preparing,
            VideoPhase::Ready
            | VideoPhase::Playing
            | VideoPhase::Paused
            | VideoPhase::Stopped
            | VideoPhase::Ended => PresentationPhase::Shown,
            VideoPhase::Closing => PresentationPhase::Closing,
            VideoPhase::Closed => PresentationPhase::Idle,
            VideoPhase::Failed => PresentationPhase::Failed,
        };
        status.file = (state != VideoPhase::Closed).then(video_meta);
        status.state_seq = seq;
        status.video = Some(VideoStatus {
            generation: show,
            operation_id: 0,
            seek_operation_id: 0,
            show_id: show,
            material_sha256: SHA.into(),
            state,
            duration: Some(10.0),
            position: Some(2.0),
            muted_desired: muted_confirmed == Some(true),
            muted_confirmed,
            mute_error: mute_error.map(str::to_owned),
            playback_error: playback_error.map(str::to_owned),
        });
        app.show_control.on_status(agent, &status, Instant::now());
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
            click_index: None,
            click_count: None,
            media: None,
            state_seq: seq,
            display_mode: material::DisplayMode::Native,
            video: None,
        };
        app.show_control.on_status(agent, &status, now);
    }

    fn send_status_click(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        slide: u32,
        click: i32,
        count: i32,
        now: Instant,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(slide);
        status.total_slides = Some(10);
        status.click_index = Some(click);
        status.click_count = Some(count);
        status.state_seq = seq;
        status.file = Some(meta(SHA));
        app.show_control.on_status(agent, &status, now);
    }

    #[test]
    fn stage673_operator_media_view_clears_on_slide_change() {
        use crate::fleet::protocol::{MediaObjectStatus, MediaPlaybackState};
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        let media = vec![
            MediaObjectStatus {
                shape_id: 5,
                name: "VideoA".into(),
                video: true,
                state: Some(MediaPlaybackState::Playing),
                position: Some(2),
                duration: Some(10),
                rect: [0.0, 0.0, 0.2, 0.2]
            },
            MediaObjectStatus {
                shape_id: 6,
                name: "AudioB".into(),
                video: false,
                state: Some(MediaPlaybackState::NotStarted),
                position: Some(0),
                duration: Some(10),
                rect: [0.2, 0.0, 0.4, 0.2]
            }
        ];
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = handles[0].1;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(1);
        status.total_slides = Some(3);
        status.state_seq = 1;
        status.file = Some(meta(SHA));
        status.media = Some(media);
        app.show_control.on_status("agent-a", &status, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.media.as_ref().unwrap().len(), 2);
        assert_eq!(
            group.participants[0].media.as_ref().unwrap()[0].shape_id,
            5
        );

        status.current_slide = Some(2);
        status.state_seq = 2;
        status.media = None;
        app.show_control.on_status("agent-a", &status, Instant::now());
        assert!(app.operator_group_view().unwrap().media.is_none());
    }

    #[test]
    fn stage672_operator_view_shows_step_only_for_native_animation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        app.show_control
            .update_slide_animation_capability("agent-a", true);
        send_status_click(&mut app, "agent-a", handles[0].1, 1, 2, 0, 3, Instant::now());
        let mut id = 9100;
        app.show_control
            .next(Instant::now(), &mut || {
                id += 1;
                id
            })
            .unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.target, 2);
        assert_eq!(group.target_click, Some(1));
        assert_eq!(group.click_count, Some(3));
        let participant = &group.participants[0];
        assert_eq!(participant.click_index, Some(0));
        assert_eq!(participant.click_count, Some(3));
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
        assert!(!app.cfg.operator_auto_open, "в новой конфигурации отдельное окно не открывается автоматически");
        app.operator_auto_open_after_start(true);
        assert!(!app.operator.open);
        app.cfg.operator_auto_open = true;
        app.operator_auto_open_after_start(true);
        assert!(app.operator.open);
        app.operator.open = false;
        app.cfg.operator_auto_open = false;
        app.operator_auto_open_after_start(true);
        assert!(!app.operator.open, "выключенная настройка не открывает окно");
        app.operator_auto_open_after_start(false);
        assert!(!app.operator.open);

        let saved: Config = serde_json::from_str(r#"{"operator_auto_open":true}"#).unwrap();
        assert!(saved.operator_auto_open, "явно сохранённый выбор пользователя сохраняется");
        let missing: Config = serde_json::from_str("{}").unwrap();
        assert!(!missing.operator_auto_open);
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
    fn embedded_workspace_does_not_duplicate_main_hotkeys() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let ctx = app.ctx.clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1366.0, 768.0),
            )),
            events: vec![key_event(egui::Key::ArrowRight, false)],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let view = app.view();
            app.keys(ctx, &view);
            egui::CentralPanel::default().show(ctx, |ui| app.operator_workspace(ui, &view));
        });
        assert_eq!(
            app.show_control.active().unwrap().target_slide,
            2,
            "одно нажатие во встроенном операторе создаёт только один групповой переход"
        );
    }

    #[test]
    fn selecting_next_material_does_not_interrupt_active_group() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 3, 10, Instant::now());
        app.show_go_to(3);
        app.session.items.push(Item {
            id: 515,
            name: "next.pdf".into(),
            kind: "PDF".into(),
            src: std::path::PathBuf::from("next.pdf"),
            pdf: Some(std::path::PathBuf::from("next.pdf")),
            pages: 8,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.ui.selected = Some(515);
        app.operator_tick(Instant::now());
        assert_eq!(app.ui.selected, Some(515));
        assert_eq!(
            app.preview_selected,
            Some(515),
            "выбор другого материала обновляет ленту при активной группе"
        );
        assert_eq!(app.show_control.active().unwrap().group_id, 7);
        assert_eq!(app.show_control.active().unwrap().material.name, NAME);
        assert_eq!(app.show_control.active().unwrap().target_slide, 3);
    }

    #[test]
    fn operator_key_nav_does_not_handle_left_right() {
        let right = [key_event(egui::Key::ArrowRight, false)];
        assert_eq!(
            operator_key_nav(&right, false, false, 1, Some(5)),
            None,
            "Left/Right обрабатываются общим presentation_arrows"
        );
        let ctrl_left = [egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers { ctrl: true, ..Default::default() }
        }];
        assert_eq!(
            operator_key_nav(&ctrl_left, false, false, 3, Some(5)),
            None,
            "Ctrl+стрелка не должна перелистывать слайд"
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
        let (first, last) = visible_thumbnail_rows(0.0, 1400.0, 132.0, 8.0, 100);
        assert_eq!(first, 0);
        assert!(last > 0 && last < 20, "в кадре только видимые элементы: {last}");
        let (first, last) = visible_thumbnail_rows(7000.0, 8400.0, 132.0, 8.0, 100);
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
            chairman_control: false, raster_show: false, chairman_ack: false,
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
            click_index: None,
            click_count: None,
            media: None,
            state_seq: 1,
            display_mode: material::DisplayMode::Native,
            video: None,
        };
        show.on_status("agent-a", &status, t0);
        timer.tick(&show, t0 + Duration::from_secs(5));
        assert_eq!(timer.elapsed(t0 + Duration::from_secs(5)), Some(Duration::from_secs(5)));

        let seeds = vec![ParticipantSeed {
            agent_id: "agent-b".into(),
            session_id: 2,
            show_id: 22,
            slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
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
        assert_ne!(
            sync_color(SlideSyncState::OutOfSync),
            GRAY,
            "рассинхронизация не должна сливаться с offline"
        );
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
            click_index: None,
            click_count: None,
            media: None,
            state_seq: 1,
            display_mode: material::DisplayMode::Native,
            video: None,
        };
        app.show_control
            .on_status("agent-a", &status, Instant::now());
        let view = app.operator_group_view().unwrap();
        let participant = &view.participants[0];
        assert_eq!(participant.sync, SlideSyncState::Synchronized);
        assert_eq!(participant.focus, PresentationFocus::Unconfirmed);
        assert_eq!(view.synced, Some((1, 1)));
        let lamps = participant_lamps(participant, Some(&view));
        assert!(lamps.iter().any(|(lamp, color, _)| *lamp == dashboard::Lamp::Focus && *color == warn_text_color()));
        assert!(lamps.iter().any(|(lamp, color, _)| *lamp == dashboard::Lamp::Sync && *color == ok_text_color()));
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
        assert_eq!(agent.current_position.and_then(crate::material::ShowPosition::index), Some(3));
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

        app.show_restore_all();
        assert_eq!(
            app.session.show.as_ref().map(|show| show.gen),
            Some(local_gen),
            "комплексное восстановление группы не закрывает независимый локальный материал"
        );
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
        let output = ctx.run(first, |ctx| app.operator_ui(ctx, &mut close));
        let pos = output.shapes.iter().find_map(|shape| {
            let egui::epaint::Shape::Text(text) = &shape.shape else { return None };
            let center = text.pos + text.galley.size() * 0.5;
            (text.galley.job.text == "3" && shape.clip_rect.contains(center)).then_some(center)
        }).expect("видимая подпись третьей миниатюры");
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
    fn controller_center_column_is_a_narrow_thumbnail_strip() {
        for width in [150.0_f32, 186.0, 320.0, 900.0] {
            let (cell_w, image_h, cell_h) = operator_thumb_cell(width);
            assert!((132.0..=190.0).contains(&cell_w), "ширина колонки: {cell_w}");
            assert!((72.0..=120.0).contains(&image_h), "высота кадра: {image_h}");
            assert!(cell_h > image_h, "номер и индикатор не перекрывают кадр");
            if width >= 480.0 {
                assert!(cell_w < width / 2.0, "лента не занимает большое превью");
            }
        }
    }

    #[test]
    fn thumbnail_texture_requires_ready_material_and_matching_sha() {
        let key = crate::preview::PreviewKey::new(
            SHA,
            1,
            crate::preview::THUMB_SIZE,
            crate::preview::PREVIEW_CACHE_VERSION,
        );
        assert!(
            thumbnail_key_matches(true, Some(&key), Some(SHA)),
            "миниатюра своего материала принимается"
        );
        assert!(
            !thumbnail_key_matches(true, Some(&key), Some(OTHER_SHA)),
            "миниатюра другого материала не выдаётся за текущую"
        );
        assert!(
            !thumbnail_key_matches(false, Some(&key), Some(SHA)),
            "пока материал не подтверждён, текстура не показывается"
        );
    }

    #[test]
    fn invalid_goto_is_rejected_without_changing_target() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 3, Instant::now());
        let group = app.operator_group_view().unwrap();
        app.operator.goto_buf = "99".into();
        app.operator_goto_from_buffer(&group);
        assert_eq!(app.show_control.active().unwrap().target_slide, 1);
        assert!(app.operator.goto_error.is_some());

        app.operator.goto_buf = "2".into();
        app.operator_goto_from_buffer(&group);
        assert_eq!(app.show_control.active().unwrap().target_slide, 2);
        assert!(app.operator.goto_error.is_none());
    }

    #[test]
    fn technical_sync_message_is_not_a_visible_error() {
        assert!(!status_is_critical("Синхронизация запрошена: 2 Agent"));
        assert!(!status_is_critical(""));
        assert!(status_is_critical("PowerPoint недоступен"));
        assert!(status_is_critical("Не удалось закрыть показ"));
    }

    #[test]
    fn timer_and_status_contrast_with_both_palettes() {
        fn channel(value: u8) -> f32 {
            let value = value as f32 / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        fn luminance(color: Color32) -> f32 {
            0.2126 * channel(color.r())
                + 0.7152 * channel(color.g())
                + 0.0722 * channel(color.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        for dark in [false, true] {
            theme::configure(&egui::Context::default(), dark);
            for running in [false, true] {
                assert!(contrast(timer_color(running), ui_surface()) >= 4.5);
            }
            for color in [ok_text_color(), warn_text_color()] {
                for surface in [ui_surface(), ui_bg()] {
                    assert!(contrast(color, surface) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn unimplemented_audio_is_listed_but_never_ready_or_started() {
        let mut app = app();
        for (index, (name, kind)) in [
            ("sound.mp3", "АУДИО"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = 500 + index as u64;
            app.session.items.push(Item {
                id,
                name: name.into(),
                kind: kind.into(),
                src: std::path::PathBuf::from(name),
                pdf: None,
                pages: 5,
                status: Status::Ready,
                slides: None,
                repeat: false,
                linked: Vec::new(),
            });
            app.ui.selected = Some(id);
            app.operator_tick(Instant::now());
            assert_eq!(app.ui.selected, Some(id));
            let readiness = app.operator_material_readiness(id).unwrap();
            assert_eq!(readiness.ready, 0);
            assert_eq!(readiness.total, 0, "локальный показ не доказывает удалённый runtime");
            app.fleet_start_presentation(id);
            assert!(app.show_control.active().is_none());
            assert!(app.ui.status.contains("пока не реализован"));
        }
    }

    #[test]
    fn pptx_analysis_warning_neither_switches_mode_nor_blocks_presentation_open() {
        let dir = crate::pptx_analysis::fixtures::scratch("operator-analysis");
        let path = dir.join("animated.pptx");
        crate::pptx_analysis::fixtures::write_pptx(
            &path,
            &[crate::pptx_analysis::fixtures::TestSlide::new("ppt/slides/slide1.xml")],
        );
        let mut app = app();
        app.show_control
            .set_next_display_mode(show_coordinator::LOCAL_TARGET, material::DisplayMode::Raster);
        app.session.items.push(Item {
            id: 505,
            name: "animated.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let analysis = crate::pptx_analysis::PptxAnalysis {
            slide_count: 1,
            animation_slides: std::collections::BTreeSet::from([1]),
            ..crate::pptx_analysis::PptxAnalysis::default()
        };
        app.pptx_analysis.set_ready(505, path, "a", analysis);
        let readiness = app.operator_material_readiness(505).unwrap();
        assert_eq!(
            (readiness.ready, readiness.total),
            (0, 0),
            "Controller больше не учитывается как демонстрационное устройство"
        );
        app.apply(Cmd::Open { id: 505 });
        assert_eq!(app.session.show.as_ref().map(|show| show.id), Some(505));
        assert_eq!(
            app.show_control.next_display_mode(show_coordinator::LOCAL_TARGET),
            material::DisplayMode::Raster,
            "предупреждение не переключает Raster в Native"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_is_ready_without_powerpoint_and_has_no_position_navigation() {
        let mut app = app();
        app.session.items.push(Item {
            id: 510,
            name: "photo.png".into(),
            kind: KIND_IMAGE.into(),
            src: std::path::PathBuf::from("photo.png"),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let readiness = app.operator_material_readiness(510).unwrap();
        assert_eq!(readiness.kind, Some(crate::material::MaterialKind::Image));
        assert_eq!(readiness.ready, 0);
        assert_eq!(readiness.total, 0);
        let mut next = 1;
        let plan = app.show_control.start(
            600,
            crate::fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 600,
                slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
            }],
        );
        assert!(plan.close.is_empty());
        assert!(app.show_control.next(Instant::now(), &mut || { next += 1; next }).is_err());
        assert_eq!(app.show_control.active().unwrap().target_slide, crate::material::ShowPosition::Single);
    }

    #[test]
    fn image_group_uses_single_preview_without_next_or_goto() {
        let mut app = app();
        app.show_control.start(
            700,
            crate::fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 700,
                slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
            }],
        );
        app.preview.select_material(&"a".repeat(64), "photo.png", "photo.png");
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::material::MaterialKind::Image));
        assert_eq!(group.target, 0);
        assert!(app.show_control.next(Instant::now(), &mut || 1).is_err());
    }

    #[test]
    fn video_group_view_uses_video_pult_and_rejects_slide_navigation() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::material::MaterialKind::Video));
        assert_eq!(group.target, 0);
        assert_eq!(group.total, None);
        let counts = group.video.unwrap();
        assert_eq!((counts.total, counts.online, counts.ready), (2, 2, 2));
        assert!(video_can_start(&group));
        assert!(!video_can_pause(&group));
        assert!(!video_can_resume(&group));
        assert!(video_can_stop(&group));
        assert!(video_can_restart(&group));
        assert!(!group.kind.unwrap().supports_navigation());
        assert!(
            app.show_control
                .go_to(1, Instant::now(), &mut || 1)
                .is_err(),
            "видео не получает GoToSlide"
        );
    }

    #[test]
    fn video_group_does_not_change_existing_slide_operator_model() {
        let mut app = app();
        let video_handles = start_video_group(&mut app, &["agent-a"]);
        for (agent, show) in &video_handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        assert!(app.operator_group_view().unwrap().video.is_some());
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::material::MaterialKind::PowerPoint));
        assert!(group.video.is_none());
        assert_eq!(group.target, 1);
        assert!(group.total.is_some());
        assert!(group.kind.unwrap().supports_navigation());
    }

    #[test]
    fn video_partial_readiness_and_mixed_playback_control_availability() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        let (a, a_show) = &handles[0];
        let (b, b_show) = &handles[1];
        send_video_status(&mut app, a, *a_show, 1, VideoPhase::Ready, Some(false));
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().ready, 1);
        assert_eq!(group.video.unwrap().preparing, 1);
        assert!(video_can_start(&group), "готовый участник доступен при частичной готовности");
        send_video_status(&mut app, b, *b_show, 1, VideoPhase::Preparing, None);
        send_video_status(&mut app, a, *a_show, 2, VideoPhase::Playing, Some(false));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_pause(&group));
        assert!(!video_can_start(&group), "подготовка второго участника не маскируется");
        send_video_status(&mut app, b, *b_show, 2, VideoPhase::Paused, Some(false));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_pause(&group));
        assert!(video_can_resume(&group));
        assert!(!group.closing);
    }

    #[test]
    fn video_mute_is_per_device_and_blocks_start_until_confirmed() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let mut next = {
            let mut id = 9000;
            move || { id += 1; id }
        };
        app.show_control.video_set_muted_all(true, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 2);
        assert!(!video_can_start(&group), "Start ждёт подтверждения mute");
        let (a, a_show) = &handles[0];
        let (b, b_show) = &handles[1];
        send_video_status(&mut app, a, *a_show, 2, VideoPhase::Ready, Some(true));
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().confirmed_muted, 1);
        assert!(
            video_can_start(&group),
            "подтверждённый mute ready-участника не блокирует запуск; второй ещё ждёт"
        );
        send_video_status(&mut app, b, *b_show, 2, VideoPhase::Ready, Some(true));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_start(&group));
        app.show_control.video_set_muted_agent("agent-b", false, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 1, "индивидуальный unmute не меняет agent-a");
        send_video_status(&mut app, b, *b_show, 3, VideoPhase::Ready, Some(false));
        app.show_control.on_offline("agent-b", 1);
        app.show_control.video_set_muted_agent("agent-b", true, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        let b_view = group.participants.iter().find(|p| p.agent_id == "agent-b").unwrap();
        assert!(!b_view.online);
        assert!(b_view.video_desired_muted, "offline сохраняет последнее желаемое mute");
        assert_eq!(group.video.unwrap().total, 2);
    }

    #[test]
    fn video_group_mute_and_unmute_are_absolute() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let mut id = 9500;
        let mut next = || { id += 1; id };
        app.show_control.video_set_muted_all(true, &mut next).unwrap();
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 2, VideoPhase::Ready, Some(true));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 2);
        assert_eq!(group.video.unwrap().confirmed_muted, 2);
        app.show_control.video_set_muted_all(false, &mut next).unwrap();
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 3, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 0);
        assert_eq!(group.video.unwrap().confirmed_muted, 0);
        assert!(video_can_start(&group));
    }

    #[test]
    fn video_mute_error_is_visible_and_blocks_safe_start() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        let mut id = 9600;
        let mut next = || { id += 1; id };
        app.show_control.video_set_muted_all(true, &mut next).unwrap();
        send_video_status_custom(
            &mut app,
            agent,
            *show,
            2,
            VideoPhase::Ready,
            None,
            Some("engine mute failed"),
            None,
        );
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().errors, 1);
        assert!(!video_can_start(&group));
        let participant = &group.participants[0];
        assert_eq!(
            participant.video.as_ref().unwrap().mute_error.as_deref(),
            Some("engine mute failed")
        );
    }

    #[test]
    fn standalone_video_routes_locally_without_fleet() {
        assert_eq!(video_route(false, true, true), VideoRoute::LocalOperator);
        assert_eq!(video_route(false, true, false), VideoRoute::Fleet);
        assert_eq!(video_route(true, true, true), VideoRoute::Fleet);
        assert_eq!(video_route(true, false, false), VideoRoute::Fleet);
    }

    #[test]
    fn video_seek_is_available_in_supported_phases_and_clamped() {
        for phase in [
            VideoPhase::Ready,
            VideoPhase::Playing,
            VideoPhase::Paused,
            VideoPhase::Stopped,
            VideoPhase::Ended,
        ] {
            assert!(video_seek_phase_allowed(phase), "{phase:?}");
        }
        for phase in [
            VideoPhase::Preparing,
            VideoPhase::Closing,
            VideoPhase::Closed,
            VideoPhase::Failed,
        ] {
            assert!(!video_seek_phase_allowed(phase), "{phase:?}");
        }
        assert_eq!(video_seek_target(30.0, 60.0, 100.0), Some(90.0));
        assert_eq!(video_seek_target(5.0, -10.0, 100.0), Some(0.0));
        assert_eq!(video_seek_target(95.0, 10.0, 100.0), Some(100.0));
        assert_eq!(video_seek_target(f64::NAN, 1.0, 100.0), None);
        assert_eq!(video_seek_target(1.0, 1.0, 0.0), None);
        assert!(video_seek_reaches_end(80.0, 80.0));
        assert!(video_seek_reaches_end(100.0, 80.0));
        assert!(!video_seek_reaches_end(79.9, 80.0));
        assert!(!video_seek_reaches_end(0.0, 80.0));
        assert!(!video_seek_reaches_end(80.0, f64::NAN));
        assert!(video_seek_confirmed(
            90.0,
            20.0,
            91.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(!video_seek_confirmed(
            90.0,
            20.0,
            70.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(!video_seek_confirmed(
            90.0,
            20.0,
            20.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(
            !video_seek_confirmed(
                90.0,
                20.0,
                95.0,
                Duration::from_secs(4),
                200.0
            ),
            "допуск не расширяется со временем: естественное воспроизведение не подтверждает Seek"
        );
        assert!(video_seek_confirmed(
            90.0,
            20.0,
            90.8,
            Duration::from_secs(4),
            200.0
        ));
    }

    #[test]
    fn video_space_maps_ready_playing_paused_and_edges() {
        assert_eq!(video_space_control(VideoPhase::Preparing), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Ready), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Playing), Some(VideoControl::Pause));
        assert_eq!(video_space_control(VideoPhase::Paused), Some(VideoControl::Resume));
        assert_eq!(video_space_control(VideoPhase::Stopped), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Ended), Some(VideoControl::Start));
        for phase in [VideoPhase::Closing, VideoPhase::Closed, VideoPhase::Failed] {
            assert_eq!(video_space_control(phase), None, "{phase:?}");
        }
    }

    #[test]
    fn group_video_seek_routes_absolute_position_only_with_capability() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert!(!video_can_seek(&group), "без capability Seek запрещён");
        for (agent, _) in &handles {
            app.show_control.update_video_seek_capability(agent, true);
        }
        let group = app.operator_group_view().unwrap();
        assert!(video_can_seek(&group));
        assert_eq!(video_seek_reference(&group), Some((2.0, 10.0)));
        let mut id = 4000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = app
            .show_control
            .video_control_all(VideoControl::Seek(7.5), &mut next)
            .expect("Seek формирует единую цель");
        assert_eq!(plan.video.len(), 2);
        assert!(plan
            .video
            .iter()
            .all(|command| command.control == VideoControl::Seek(7.5)));
        for (agent, _) in &handles {
            assert!(
                app.show_control
                    .active()
                    .and_then(|active| active.participants.get(agent))
                    .map(|participant| participant.video.last_operation)
                    .is_some_and(|operation| operation > 0),
                "Seek отправлен {agent}"
            );
        }
        app.operator.video_seek_pending = Some(VideoSeekPending {
            target: 7.5,
            from: 2.0,
            sha256: SHA.into(),
            since: Instant::now(),
        });
        let (agent, show) = handles.first().unwrap();
        let operation = app
            .show_control
            .active()
            .and_then(|active| active.participants.get(agent.as_str()))
            .map_or(0, |participant| participant.video.last_operation);
        send_video_seek_status(&mut app, agent, *show, 2, operation, 7.4);
        app.operator_video_seek_pending_tick(Instant::now());
        assert!(
            app.operator.video_seek_pending.is_some(),
            "позиция одного Agent не подтверждает групповой Seek"
        );
        app.operator_video_seek_pending_tick(
            Instant::now() + VIDEO_SEEK_CONFIRM_TIMEOUT + Duration::from_millis(1),
        );
        assert!(
            app.operator.video_seek_pending.is_none(),
            "timeout завершает неподтверждённое ожидание"
        );
        assert!(app.ui.status.contains("не подтверждена"));
    }

    #[test]
    fn operator_video_seek_without_fleet_server_reports_concrete_failure() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
            app.show_control.update_video_seek_capability(agent, true);
        }
        assert!(!app.operator_video_seek_absolute(7.5, None));
        assert!(app.operator.video_seek_pending.is_none());
        assert!(
            app.ui.status.contains("не отправлена") || app.ui.status.contains("Fleet"),
            "диагностика должна называть причину: {}",
            app.ui.status
        );
    }

    #[test]
    fn presentation_next_uses_native_action_without_precomputing_click_target() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_status(
                &mut app,
                agent,
                *show,
                1,
                PresentationPhase::Shown,
                Some(1),
                Some(10),
                Instant::now(),
            );
            app.show_control.update_native_action_capability(agent, true);
        }
        let before = app.show_control.active().unwrap().target_slide;
        app.presentation_next();
        assert_eq!(
            app.show_control.active().unwrap().target_slide,
            before,
            "прямое действие не меняет цель до фактической телеметрии"
        );
        assert!(
            app.ui.status.contains("Native") || app.ui.status.contains("Fleet"),
            "ошибка отправки относится к прямому действию: {}",
            app.ui.status
        );
    }

    #[test]
    fn video_seek_to_end_uses_stop_route_and_cancels_pending_seek() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        app.show_control.update_video_seek_capability(agent, true);
        app.operator.video_seek_pending = Some(VideoSeekPending {
            target: 9.0,
            from: 2.0,
            sha256: SHA.into(),
            since: Instant::now(),
        });
        assert!(app.operator_video_seek_absolute(10.0, None));
        assert!(app.operator.video_seek_pending.is_none());
        assert!(
            app.show_control.video_seek_state().is_none(),
            "Stop отменяет ожидание прежнего Seek"
        );
    }

    #[test]
    fn presentation_arrows_route_group_video_to_seek_not_slide_navigation() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        app.show_control.update_video_seek_capability(agent, true);
        app.presentation_next();
        assert!(
            app.ui.status.contains("Видео") || app.ui.status.contains("Fleet"),
            "стрелка должна идти в видеоперемотку, а не в слайдовую навигацию: {}",
            app.ui.status
        );
        assert!(
            !app.ui.status.contains("не поддерживает навигацию по слайдам"),
            "слайдовая ошибка для видео не создаётся: {}",
            app.ui.status
        );
    }

    #[test]
    fn video_hotkey_space_consumes_one_group_action() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        let last_ops = |app: &App| {
            app.show_control
                .active()
                .map(|active| {
                    active
                        .participants
                        .values()
                        .map(|p| p.video.last_operation)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let before = last_ops(&app);
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.events.push(key_event(egui::Key::Space, false));
        let mut after_first = Vec::new();
        let _ = ctx.run(raw, |ctx| {
            app.operator_handle_video_keys(ctx, &group);
            after_first = last_ops(&app);
            app.operator_handle_video_keys(ctx, &group);
        });
        let after_second = last_ops(&app);
        assert_ne!(before, after_first, "пробел запускает групповую команду");
        assert_eq!(after_first, after_second, "повторная обработка того же пробела запрещена");
    }

    #[test]
    fn video_stop_does_not_finish_group_and_close_uses_existing_contract() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        app.fleet_video_control(VideoControl::Stop, None).unwrap();
        assert!(app.show_control.active().is_some(), "Stop не завершает мероприятие");
        assert!(!app.show_control.active().unwrap().closing);
        assert!(app.fleet_close_presentations());
        assert!(app.show_control.active().unwrap().closing);
    }

    #[test]
    fn file_ready_is_not_displayed_as_video_ready() {
        use crate::fleet::sync::{FileStatus, MaterialAgentStatus, MaterialStatus, Snapshot};
        let mut app = app();
        app.session.items.push(Item {
            id: 77,
            name: "clip.mp4".into(),
            kind: "ВИДЕО".into(),
            src: std::path::PathBuf::from("clip.mp4"),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.show_control.set_target_selected("agent-a", true);
        let mut record = fleet::registry::AgentRecord::new("agent-a", "Agent A");
        record.state = AgentConnectionState::Online;
        record.capabilities.remote_show = true;
        record.capabilities.video = true;
        record.capabilities.video_show = true;
        record.capabilities.file_transfer = true;
        app.fleet.registry.upsert(record);
        let mut snapshot = Snapshot::default();
        let mut agents = HashMap::new();
        agents.insert("agent-a".into(), MaterialAgentStatus { ready: true, ..Default::default() });
        snapshot.materials.insert(
            "i:77".into(),
            MaterialStatus { file: Some(video_meta()), agents },
        );
        snapshot.files.insert(
            "i:77".into(),
            FileStatus { ready: 1, total: 1, ..FileStatus::default() },
        );
        let readiness = app
            .operator_material_readiness_with_snapshot(77, Some(&snapshot))
            .unwrap();
        assert_eq!(readiness.kind, Some(crate::material::MaterialKind::Video));
        assert_eq!(readiness.ready, 1);
        let handles = start_video_group(&mut app, &["agent-a"]);
        let _ = handles;
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().ready, 0, "FileReady не является VideoReady");
        assert_eq!(
            video_agent_readiness(false, None, true, true, None, false).0,
            "Agent не поддерживает удалённое видео",
            "несовместимый Agent отображается явно"
        );
        assert_eq!(
            video_agent_readiness(true, None, true, true, None, false).0,
            "файл передан; проигрыватель будет подготовлен при запуске"
        );
        assert_eq!(
            video_phase_label(VideoPhase::Ready),
            "Готово к запуску"
        );
        for (state, label) in [
            (VideoPhase::Preparing, "Подготовка"),
            (VideoPhase::Playing, "Воспроизведение"),
            (VideoPhase::Paused, "Пауза"),
            (VideoPhase::Stopped, "Остановлено"),
            (VideoPhase::Ended, "Видео завершено"),
            (VideoPhase::Closing, "Закрытие"),
            (VideoPhase::Closed, "Закрыто"),
            (VideoPhase::Failed, "Ошибка"),
        ] {
            assert_eq!(video_phase_label(state), label);
        }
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

    fn primary_control_rects(ctx: &egui::Context, enabled: [bool; 7]) -> Vec<egui::Rect> {
        let mut rects = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = CONTROLLER_CONTROL_GAP;
                ui.horizontal(|ui| {
                    for (index, spec) in CONTROLLER_PRIMARY_CONTROLS.iter().enumerate() {
                        rects.push(
                            fixed_control(ui, spec.label, GRAY, spec.width, enabled[index]).rect,
                        );
                    }
                });
            });
        });
        rects
    }

    #[test]
    fn primary_controller_controls_keep_rects_for_enabled_and_disabled_states() {
        let ctx = egui::Context::default();
        let all_enabled = primary_control_rects(&ctx, [true; 7]);
        let all_disabled = primary_control_rects(&ctx, [false; 7]);
        let mixed = primary_control_rects(&ctx, [true, false, true, true, false, false, true]);
        assert_eq!(all_enabled, all_disabled);
        assert_eq!(all_enabled, mixed);
        assert_eq!(all_enabled.len(), CONTROLLER_PRIMARY_CONTROLS.len());
        let mut x = all_enabled[0].min.x;
        for rect in &all_enabled {
            assert!((rect.min.x - x).abs() < 0.01, "слоты идут строго по порядку");
            x = rect.max.x + CONTROLLER_CONTROL_GAP;
        }
    }

    #[test]
    fn dynamic_visibility_label_does_not_change_its_reserved_slot() {
        let ctx = egui::Context::default();
        let mut rects = Vec::new();
        for label in ["Скрыть", "Показать", "Открыть у оператора", "Восстановить"] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        rect = fixed_control(ui, label, GRAY, 132.0, true).rect;
                    });
                });
            });
            rects.push(rect);
        }
        assert!(rects.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn technical_navigation_message_is_not_shown_in_status_bar() {
        let mut app = app();
        app.ui.status =
            "окно оператора: ошибка · deck.pptx · операторский переход 5/Some(-2) не приблизился к цели; повтор подавлен"
                .into();
        assert!(app.compact_status_text().is_none());
        app.ui.status = "Синхронизация выполнена".into();
        assert_eq!(app.compact_status_text().as_deref(), Some("Синхронизация выполнена"));
    }

    #[test]
    fn standalone_pdf_screen_and_keyboard_arrows_share_navigation_route() {
        let mut app = app();
        app.cfg.operator_show_material = true;
        let id = app.session.next_id;
        app.session.next_id += 1;
        let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/3.0/pdf_10_slides.pdf");
        app.session.items.push(Item {
            id,
            name: "standalone.pdf".into(),
            kind: "PDF".into(),
            src: src.clone(),
            pdf: None,
            pages: 10,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let sha = crate::fleet::transfer::sha256_file_cancellable(
            &src,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let size = std::fs::metadata(&src).unwrap().len();
        app.material_identity.seed(id, &src, &sha, size);
        app.fleet_start_presentation(id);
        assert!(app.operator_runtime.standalone);
        assert_eq!(app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page), Some(1));
        app.presentation_next();
        assert_eq!(
            app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page),
            Some(2),
            "экранная стрелка использует самостоятельный runtime"
        );
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut handled = false;
        let _ = ctx.run(input, |ctx| {
            handled = app.handle_presentation_arrows(ctx);
        });
        assert!(handled, "Left/Right маршрутизируются в самостоятельный показ");
        assert_eq!(
            app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page),
            Some(3),
            "клавиатурная стрелка использует тот же маршрут"
        );
        app.operator_runtime_close_material("test");
        app.operator_runtime_tick(Instant::now());
    }

    #[test]
    fn navigation_counter_width_is_fixed_for_9_99_and_100() {
        let ctx = egui::Context::default();
        let mut arrow_rects = Vec::new();
        for (target, total) in [(9, 9), (99, 100), (100, 99)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut left = egui::Rect::NOTHING;
            let mut right = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        left = fixed_control(ui, "◀", GRAY, 34.0, true).rect;
                        fixed_control_slot(ui, CONTROLLER_COUNTER_WIDTH, |ui| {
                            ui.label(format!("{target} / {total}"));
                        });
                        right = fixed_control(ui, "▶", GRAY, 34.0, true).rect;
                    });
                });
            });
            arrow_rects.push((left, right));
        }
        assert!(arrow_rects
            .windows(2)
            .all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn standalone_powerpoint_navigation_is_allowed_while_total_is_unknown() {
        assert!(operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::material::MaterialKind::PowerPoint)
        ));
        assert!(operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::material::MaterialKind::Pdf)
        ));
        assert!(!operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::material::MaterialKind::Video)
        ));
        assert!(operator_navigation_allowed(
            Some(crate::material::MaterialKind::Pdf),
            false,
            0,
            None
        ));
    }
}

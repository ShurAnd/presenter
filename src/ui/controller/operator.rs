//! Рабочее место технического оператора (этап 5.2.2).
//!
//! Окно — отдельный immediate viewport того же `App`: команды, сеть, COM и
//! предпросмотр остаются в одном Controller. `ShowCoordinator` остаётся
//! единственным источником целевого слайда, участников и синхронизации.

use crate::*;

/// Команда OfflineExport, ожидающая подтверждения Runtime. Хранит точное
/// намерение, чтобы поздний Accepted не запустил чужой/последний план.
pub(crate) struct PendingOfflineExport {
    pub(crate) command: crate::application::commands::CommandId,
    pub(crate) destination: PathBuf,
    pub(crate) include_original: bool,
    pub(crate) include_raster: bool,
}

use crate::fleet::offline;
use crate::fleet::protocol::{
    PresentationFocus, PresentationPhase, VideoControl, VideoPhase, VideoStatus,
};
use crate::fleet::registry::AgentConnectionState;
use crate::materials::preview::PreviewState;
use crate::application::show_coordinator::{SlideSyncState, LOCAL_TARGET};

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
    group_kind: Option<crate::core::material::MaterialKind>,
    group_closing: bool,
    total: u32,
    standalone_kind: Option<crate::core::material::MaterialKind>,
) -> bool {
    if group_kind.is_some() {
        group_kind.is_some_and(crate::core::material::MaterialKind::supports_navigation)
            && !group_closing
    } else {
        standalone_kind.is_some_and(crate::core::material::MaterialKind::supports_navigation)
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

fn offline_pack_path(path: &std::path::Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(offline::PACK_EXTENSION))
    {
        path.to_path_buf()
    } else {
        path.with_extension(offline::PACK_EXTENSION)
    }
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
    crate::application::show_coordinator::VIDEO_SEEK_CONFIRM_TIMEOUT;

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
    fn tick(&mut self, show: &crate::application::show::ShowSnapshot, now: Instant) {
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
    key: Option<&crate::materials::preview::PreviewKey>,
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

fn position_word(kind: Option<crate::core::material::MaterialKind>) -> &'static str {
    kind.map_or("слайд", crate::core::material::MaterialKind::position_label)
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

fn display_mode_label(mode: crate::core::material::DisplayMode) -> &'static str {
    match mode {
        crate::core::material::DisplayMode::Native => "PPTX",
        crate::core::material::DisplayMode::Pse => "PSE",
        crate::core::material::DisplayMode::Raster => "Картинки",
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

fn chairman_phase_label(phase: crate::application::show_coordinator::ChairmanTransferPhase) -> &'static str {
    use crate::application::show_coordinator::ChairmanTransferPhase;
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

fn restore_label(outcome: crate::application::show_coordinator::RestoreOutcome) -> &'static str {
    use crate::application::show_coordinator::RestoreOutcome;
    match outcome {
        RestoreOutcome::AlreadyHealthy => "Показ уже исправен",
        RestoreOutcome::Restored => "Показ восстановлен",
        RestoreOutcome::InProgress => "Восстановление выполняется",
        RestoreOutcome::Unavailable => "Устройство недоступно",
        RestoreOutcome::Impossible => "Восстановление невозможно",
        RestoreOutcome::Unconfirmed => "Результат не подтверждён"
    }
}

fn restore_color(outcome: crate::application::show_coordinator::RestoreOutcome) -> Color32 {
    use crate::application::show_coordinator::RestoreOutcome;
    match outcome {
        RestoreOutcome::AlreadyHealthy | RestoreOutcome::Restored => ok_text_color(),
        RestoreOutcome::InProgress => BLUE,
        RestoreOutcome::Unavailable | RestoreOutcome::Unconfirmed => warn_text_color(),
        RestoreOutcome::Impossible => RED
    }
}

fn restore_summary(participants: &[ParticipantView]) -> Option<String> {
    use crate::application::show_coordinator::RestoreOutcome;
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
    desired_mode: crate::core::material::DisplayMode,
    actual_mode: Option<crate::core::material::DisplayMode>,
    transition_phase: Option<crate::application::show_coordinator::DisplayTransitionPhase>,
    transition_error: Option<String>,
    actual_material: Option<String>,
    actual: Option<crate::core::material::ShowPosition>,
    total: Option<u32>,
    click_index: Option<i32>,
    click_count: Option<i32>,
    animation_sync: bool,
    embedded_media: bool,
    media: Option<Vec<crate::fleet::protocol::MediaObjectStatus>>,
    sync: SlideSyncState,
    focus: PresentationFocus,
    locally_closed: bool,
    restore: Option<crate::application::show_coordinator::RestoreResult>,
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
    phase: crate::application::show_coordinator::ChairmanTransferPhase,
}

#[derive(Clone)]
struct GroupView {
    group_id: u64,
    material: String,
    sha256: String,
    kind: Option<crate::core::material::MaterialKind>,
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
    video_seek: Option<crate::application::show_coordinator::VideoSeekView>,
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
    (actual - target).abs() <= crate::application::show_coordinator::VIDEO_SEEK_POSITION_TOLERANCE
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
    pub(crate) kind: Option<crate::core::material::MaterialKind>,
    pub(crate) ready: usize,
    pub(crate) total: usize,
    pub(crate) reasons: Vec<String>,
}

impl App {
    pub(crate) fn operator_open(&mut self) {
        self.operator.open = true;
        self.operator.positioned = false;
        // Повторное открытие показывает текущую цель, а не начало ленты.
        if let Some(target) = self.show.active().and_then(|active| active.target_slide.index()) {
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

    fn media_thumbnail_identity(&mut self) -> Option<crate::materials::video_thumb::VideoThumbIdentity> {
        let active_video = self
            .show
            .active()
            .filter(|active| active.kind == Some(crate::core::material::MaterialKind::Video))
            .map(|active| (active.material.sha256.clone(), active.material.name.clone()));
        if let Some((sha, name)) = active_video {
            // Сначала используем фактический путь операторского runtime, затем
            // локальный исходник группы. Видео не проходит через PreviewEngine,
            // но его первый кадр остаётся доступен существующему video_thumb.
            let path = self
                .material_snapshot
                .materials
                .iter()
                .find(|material| {
                    material
                        .sha256
                        .as_deref()
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&sha))
                })
                .map(|material| material.src.clone())
                .or_else(|| self.preview_source_for_sha(&sha))
                .or_else(|| {
                    self.session
                        .items
                        .iter()
                        .find(|item| item.name == name)
                        .map(|item| item.src.clone())
                })?;
            return crate::materials::video_thumb::VideoThumbIdentity::from_path(&path);
        }
        if self.show.active().is_some() {
            // Активная группа другого формата имеет приоритет над выбором.
            return None;
        }
        let item = self
            .ui
            .selected
            .and_then(|id| self.session.items.iter().find(|item| item.id == id))?;
        if crate::core::material::MaterialKind::from_name(&item.name)
            != Some(crate::core::material::MaterialKind::Video)
        {
            return None;
        }
        crate::materials::video_thumb::VideoThumbIdentity::from_path(&item.src)
    }

    pub(crate) fn operator_tick(&mut self, now: Instant) {
        self.operator.timer.tick(&self.show, now);
        self.operator_runtime_physical_arrow_tick(now);
        self.operator_video_seek_pending_tick(now);
        self.ppt_close_tick(now);
        let target = self
            .show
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
                .and_then(|item| crate::core::material::MaterialKind::from_name(&item.name))
                .is_some_and(|kind| {
                    matches!(
                        kind,
                        crate::core::material::MaterialKind::PowerPoint
                            | crate::core::material::MaterialKind::Pdf
                            | crate::core::material::MaterialKind::Image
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
                    .and_then(|item| crate::core::material::MaterialKind::from_name(&item.name))
                    == Some(crate::core::material::MaterialKind::Video)
            {
                // Видео не использует PreviewEngine: старые миниатюры
                // PPTX/PDF не должны оставаться под новым материалом.
                self.preview_clear_selection();
                self.operator.scroll_target = Some(1);
            }
        }
    }

    fn operator_group_view(&self) -> Option<GroupView> {
        let active = self.show.active()?;
        let chairman_id = match self.show.control_source() {
            crate::application::show_coordinator::ControlSource::Chairman(agent_id) => Some(agent_id),
            crate::application::show_coordinator::ControlSource::Operator => None,
        };
        let candidate_id = self
            .show
            .chairman_transfer()
            .map(|transfer| transfer.candidate.clone());
        let transfer_key = self
            .material_snapshot
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material.sha256))
                    && material.size == Some(active.material.size)
            })
            .map(|material| format!("i:{}", material.id));
        let sync_snapshot = self.application.sync_snapshot().snapshot;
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
                sync: self
                    .show
                    .participant_sync_state(&participant.agent_id)
                    .unwrap_or(crate::application::show_coordinator::SlideSyncState::OutOfSync),
                focus: participant.focus,
                locally_closed: participant.locally_closed,
                restore: self.show.restore_result(&participant.agent_id),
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
            .show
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
        let transfer = self.show.chairman_transfer().map(|transfer| {
            ChairmanTransferView {
                candidate_name: name_of(&transfer.candidate),
                phase: transfer.phase,
            }
        });
        let video = (active.kind == Some(crate::core::material::MaterialKind::Video))
            .then(|| video_counts(&participants));
        let (display_click, display_count) = self.show.display_animation_step();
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
            synced: self.show.sync_summary(),
            chairman_name,
            transfer,
            video,
            video_seek: self.show.video_seek_view(),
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
                Some(crate::core::material::MaterialKind::Image) => "изображение".to_string(),
                Some(crate::core::material::MaterialKind::Video) => "видео".to_string(),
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
        let compact_group = self.show.compact_group_status();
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
            == crate::ui::controller::runtime::OperatorRuntimeState::Failed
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
            crate::ui::common::settings::section_tabs(ui, &mut self.operator.compact_page, &["Материалы", "Показ", "Устройства"]);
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
            || self.show.retired().next().is_some()
            || runtime_present
            || self.session.show.is_some();
        let can_restore = (group.as_ref().is_some_and(|group| !group.closing)
            && !self.show.restore_running())
            || (self.operator_runtime.standalone && self.operator_runtime.material.is_some());
        let corrections = self.show.sync_correction_count();
        let can_sync = group.as_ref().is_some_and(|group| {
            !group.closing
                && corrections > 0
                && (group
                    .kind
                    .is_some_and(crate::core::material::MaterialKind::supports_navigation)
                    || group.kind == Some(crate::core::material::MaterialKind::Image))
        });
        let video_local = group
            .as_ref()
            .is_some_and(|group| group.kind == Some(crate::core::material::MaterialKind::Video))
            || (self.operator_runtime.standalone
                && self.operator_runtime.material.as_ref().is_some_and(|material| {
                    material.kind == crate::core::material::MaterialKind::Video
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
                    || self.show.retired().next().is_some()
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
                            crate::core::material::MaterialKind::from_name(&item.name)
                                .or_else(|| crate::core::material::MaterialKind::from_path(&item.src)),
                        )
                    })
            });
            if let Some((_id, name, kind)) = selected {
                match kind {
                    Some(crate::core::material::MaterialKind::PowerPoint)
                    | Some(crate::core::material::MaterialKind::Pdf) => {
                        self.operator_slide_column(ui, None, Some(&name), true);
                    }
                    Some(crate::core::material::MaterialKind::Image)
                    | Some(crate::core::material::MaterialKind::Video) => {
                        self.operator_single_media_column(
                            ui,
                            kind.expect("checked"),
                            &name,
                            None,
                            false,
                        );
                        if kind == Some(crate::core::material::MaterialKind::Video)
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
            Some(crate::core::material::MaterialKind::Video) => {
                egui::ScrollArea::vertical()
                    .id_salt("operator_video_compact_scroll")
                    .show(ui, |ui| {
                        self.operator_single_media_column(
                            ui,
                            crate::core::material::MaterialKind::Video,
                            &group.material,
                            Some(&group.sha256),
                            true,
                        );
                        ui.separator();
                        self.operator_video_compact(ui, group, true);
                    });
            }
            Some(crate::core::material::MaterialKind::PowerPoint)
            | Some(crate::core::material::MaterialKind::Pdf) => {
                self.operator_slide_column(ui, Some(group), None, true);
            }
            Some(crate::core::material::MaterialKind::Image) => {
                self.operator_single_media_column(
                    ui,
                    crate::core::material::MaterialKind::Image,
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
        kind: crate::core::material::MaterialKind,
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
        if kind == crate::core::material::MaterialKind::Image {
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
        if self.offline.job.is_some()
            || self.offline.pending.is_some()
            || self.pending_offline_export.is_some()
        {
            self.offline.error = Some("экспорт уже выполняется".into());
            return;
        }
        let selected: Vec<u64> = self.offline.selected.iter().copied().collect();
        self.offline.error = None;
        self.offline.summary = None;
        self.offline.progress = None;
        self.offline.status.clear();
        match self.application.submit(
            crate::application::commands::AppCommand::OfflineExport(
                crate::application::offline::OfflineExportCommand::Export {
                    destination: destination.clone(),
                    selected: selected.clone(),
                    include_original: self.offline.include_original,
                    include_raster: self.offline.include_raster,
                },
            ),
        ) {
            crate::application::commands::CommandReply::Accepted { .. } => {
                self.offline_export_continue(None);
            }
            crate::application::commands::CommandReply::Pending { command } => {
                self.pending_offline_export = Some(PendingOfflineExport {
                    command,
                    destination,
                    include_original: self.offline.include_original,
                    include_raster: self.offline.include_raster,
                });
                self.offline.status =
                    "Экспорт принят; ожидается подтверждение прикладного runtime".into();
            }
            crate::application::commands::CommandReply::Cancelled { .. } => {
                self.offline.status = "Экспорт отменён shutdown".into();
            }
            crate::application::commands::CommandReply::Rejected(error) => {
                self.offline.error = Some(error.message);
            }
            other => {
                self.offline.error = Some(format!("Экспорт: неожиданный ответ {other:?}"));
            }
        }
    }

    /// Продолжить экспорт только по плану точного принятого намерения.
    fn offline_export_continue(&mut self, expected: Option<&PendingOfflineExport>) {
        let snapshot = self.application.snapshot().offline_export.clone();
        if snapshot.state != crate::application::offline::OfflineExportState::Planned {
            self.offline.error = snapshot
                .error
                .or_else(|| Some("прикладной runtime не сформировал план экспорта".into()));
            return;
        }
        let Some(plan) = snapshot.plan else {
            self.offline.error =
                Some("прикладной runtime не сформировал план экспорта".into());
            return;
        };
        if let Some(expected) = expected {
            if plan.destination != offline_pack_path(&expected.destination)
                || plan.include_original != expected.include_original
                || plan.include_raster != expected.include_raster
            {
                self.offline.error =
                    Some("поздний Accepted относится к другому экспорту".into());
                return;
            }
        }
        self.offline_export_generation = plan.generation;
        self.offline.warnings = plan.warnings.clone();
        let materials: Vec<offline::ExportMaterial> = plan
            .materials
            .iter()
            .map(|material| offline::ExportMaterial {
                name: material.name.clone(),
                path: material.path.clone(),
            })
            .collect();
        self.offline.dialog = false;
        if plan.raster_ids.is_empty() {
            self.offline.job = Some(offline::start_export(
                plan.destination.clone(),
                offline::ExportRequest {
                    materials,
                    raster: Vec::new(),
                    warnings: plan.warnings,
                },
            ));
            self.offline.status = "экспорт запущен".into();
            let _ = self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Started {
                        generation: plan.generation,
                    },
                ),
            );
        } else {
            self.offline.pending = Some(offline::PendingExport {
                destination: plan.destination,
                materials,
                warnings: plan.warnings,
                raster_ids: plan.raster_ids,
                current_raster: None,
                raster_sets: Vec::new(),
            });
            // Дальнейшую последовательность Raster определяет
            // OfflineExportService через snapshot.raster_current/state.
            self.offline.status = "подготовка Raster-слайдов".into();
            let _ = self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Started {
                        generation: plan.generation,
                    },
                ),
            );
        }
    }

    fn offline_export_pending_tick(&mut self) {
        let Some(pending) = self.pending_offline_export.take() else {
            return;
        };
        match self.application.command_result(pending.command) {
            Some(crate::application::commands::CommandReply::Accepted { .. }) => {
                self.offline_export_continue(Some(&pending));
            }
            Some(crate::application::commands::CommandReply::Rejected(error)) => {
                self.offline.error = Some(format!("Экспорт отклонён: {}", error.message));
            }
            Some(crate::application::commands::CommandReply::Cancelled { .. }) => {
                self.offline.status = "Экспорт отменён shutdown".into();
            }
            Some(_) | None => {
                self.pending_offline_export = Some(pending);
            }
        }
    }

    pub(crate) fn offline_export_cancel(&mut self) {
        let mut cancel_generation = None;
        let mut had_raster = false;
        if let Some(pending) = self.pending_offline_export.take() {
            self.application.cancel_command(pending.command);
            let snapshot = self.application.snapshot().offline_export.clone();
            if matches!(
                snapshot.state,
                crate::application::offline::OfflineExportState::Planned
                    | crate::application::offline::OfflineExportState::WaitingForRaster
            ) {
                if let Some(plan) = snapshot.plan {
                    if plan.destination == offline_pack_path(&pending.destination)
                        && plan.include_original == pending.include_original
                        && plan.include_raster == pending.include_raster
                    {
                        cancel_generation = Some(plan.generation);
                        had_raster = !plan.raster_ids.is_empty();
                    }
                }
            }
        } else if self.offline.job.is_some() || self.offline.pending.is_some() {
            if self.offline_export_generation != 0 {
                cancel_generation = Some(self.offline_export_generation);
                had_raster = self
                    .offline
                    .pending
                    .as_ref()
                    .is_some_and(|pending| !pending.raster_ids.is_empty());
            }
        }
        self.offline.cancel();
        if had_raster {
            let _ = self.application.submit(
                crate::application::commands::AppCommand::Raster(
                    crate::application::raster::RasterCommand::Cancel,
                ),
            );
        }
        if let Some(generation) = cancel_generation {
            let _ = self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Cancel {
                        generation: Some(generation),
                    },
                ),
            );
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
                            crate::core::material::MaterialKind::from_name(&item.name)
                                == Some(crate::core::material::MaterialKind::PowerPoint)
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
        self.offline_export_pending_tick();
        if let Some((generation, result)) = self.offline.pending_terminal.clone() {
            match self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Finished {
                        generation,
                        result,
                    },
                ),
            ) {
                crate::application::commands::CommandReply::Accepted { .. } => {
                    self.offline.pending_terminal = None;
                }
                crate::application::commands::CommandReply::Pending { .. } => {}
                crate::application::commands::CommandReply::Rejected(_)
                | crate::application::commands::CommandReply::Cancelled { .. } => {}
                _ => {}
            }
        }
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
            let _ = self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Progress {
                        generation: self.offline_export_generation,
                        phase: update.phase.label().into(),
                        done: update.done,
                        total: update.total,
                        bytes: update.bytes,
                        message: update.message.clone(),
                    },
                ),
            );
            self.offline.progress = Some(update);
        }
        if let Some(result) = &finished {
            let generation = self.offline_export_generation;
            match self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Finished {
                        generation,
                        result: result.clone(),
                    },
                ),
            ) {
                crate::application::commands::CommandReply::Accepted { .. } => {}
                _ => {
                    // Runtime занят/остановлен: terminal result не теряется
                    // вместе с job handle и повторяется на следующем tick.
                    self.offline.pending_terminal = Some((generation, result.clone()));
                }
            }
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
        let mut export = self.application.snapshot().offline_export.clone();
        if matches!(
            export.state,
            crate::application::offline::OfflineExportState::Cancelled
                | crate::application::offline::OfflineExportState::Failed
        ) {
            return;
        }
        if let Some(id) = export.raster_current {
            if pending.current_raster != Some(id) {
                // Экспорт имеет приоритет: adapter готовит ровно тот материал,
                // который назначил OfflineExportService.
                pending.current_raster = Some(id);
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
                let _ = self.application.submit(
                    crate::application::commands::AppCommand::OfflineExport(
                        crate::application::offline::OfflineExportCommand::RasterReady {
                            generation: self.offline_export_generation,
                            item_id: id,
                        },
                    ),
                );
                export = self.application.snapshot().offline_export.clone();
            }
        }
        if export.state == crate::application::offline::OfflineExportState::ReadyToExport
            && pending.current_raster.is_none()
        {
            self.offline.job = Some(offline::start_export(
                pending.destination.clone(),
                offline::ExportRequest {
                    materials: pending.materials,
                    raster: pending.raster_sets,
                    warnings: pending.warnings,
                },
            ));
            let _ = self.application.submit(
                crate::application::commands::AppCommand::OfflineExport(
                    crate::application::offline::OfflineExportCommand::Started {
                        generation: self.offline_export_generation,
                    },
                ),
            );
            self.offline.status = "упаковка пакета".into();
        } else {
            pending.current_raster = export.raster_current;
            if let Some(id) = pending.current_raster {
                if self.raster.current_item() != Some(id) {
                    self.raster_prepare_item(id);
                }
            }
            self.offline.progress = Some(offline::ExportProgress {
                phase: offline::ExportPhase::Raster,
                done: export.raster_ready,
                total: export.raster_total,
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
                    crate::core::material::MaterialKind::from_name(&item.name)
                        == Some(crate::core::material::MaterialKind::PowerPoint)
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
                    self.offline_export_cancel();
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
                    .and_then(|item| crate::core::material::MaterialKind::from_name(&item.name))
                    .is_some_and(|kind| {
                        matches!(
                            kind,
                            crate::core::material::MaterialKind::PowerPoint
                                | crate::core::material::MaterialKind::Pdf
                                | crate::core::material::MaterialKind::Image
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
                    .and_then(|item| crate::core::material::MaterialKind::from_name(&item.name))
                    == Some(crate::core::material::MaterialKind::Video)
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
                let kind = crate::core::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::core::material::MaterialKind::from_path(&item.src));
                (kind, matches!(&item.status, Status::Ready))
            })
        });
        let video_ui = selected_item
            .as_ref()
            .is_some_and(|(kind, _)| *kind == Some(crate::core::material::MaterialKind::Video))
            || group
                .as_ref()
                .is_some_and(|group| group.kind == Some(crate::core::material::MaterialKind::Video));
        let material = self
            .ui
            .selected
            .and_then(|id| self.material_snapshot.get(id).cloned());
        let raster_readiness = self.ui.selected.map(|id| {
            self.raster.readiness(
                id,
                &self.preview,
                Some(&self.application),
            )
        });
        let mut bulk_mode: Option<crate::core::material::DisplayMode> = None;
        let mut mode_action: Option<(String, crate::core::material::DisplayMode, bool)> = None;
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
                && records.iter().all(|record| self.show.selected_targets().contains(&record.agent_id));
            let mut select_all = all;
            if ui.checkbox(&mut select_all, "Все Agent").changed() {
                let _ = self.submit_show(crate::application::commands::ShowCommand::SelectAll {
                    agent_ids: records.iter().map(|record| record.agent_id.clone()).collect(),
                    selected: select_all,
                });
            }
        });
        if !video_ui {
            ui.horizontal_wrapped(|ui| {
                let selected_count = self.show.selected_targets().len();
                if ui
                    .add_enabled(selected_count > 0, cbutton("Все выбранные: PPTX", GRAY))
                    .on_hover_text("Режим следующего запуска или управляемый переход активных участников")
                    .clicked()
                {
                    bulk_mode = Some(crate::core::material::DisplayMode::Native);
                }
                if ui
                    .add_enabled(selected_count > 0, cbutton("Все выбранные: Картинки", GRAY))
                    .on_hover_text("Только для Agent с raster_show; остальные будут пропущены")
                    .clicked()
                {
                    bulk_mode = Some(crate::core::material::DisplayMode::Raster);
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
                        .unwrap_or_else(|| self.show.next_display_mode(&record.agent_id));
                    let raster_selected = selected_mode == crate::core::material::DisplayMode::Raster
                        && selected_item.as_ref().is_some_and(|(kind, _)| {
                            *kind == Some(crate::core::material::MaterialKind::PowerPoint)
                        });
                    let readiness_error = material
                        .as_ref()
                        .and_then(|material| material.agent_error(&record.agent_id))
                        .map(str::to_string);
                    let (readiness, readiness_color) = match selected_item {
                        None => ("материал не выбран".to_string(), ui_muted()),
                        Some((_, false)) => ("материал обрабатывается".to_string(), ui_accent()),
                        Some((None, _)) => ("формат не распознан".to_string(), warn_text_color()),
                        Some((Some(kind), _)) if !kind.has_remote_runtime() => {
                            (format!("удалённый показ {} недоступен", kind.label()), warn_text_color())
                        }
                        Some((Some(crate::core::material::MaterialKind::Video), _)) => {
                            let file_ready = material
                                .as_ref()
                                .is_some_and(|material| {
                                    material.agent_ready(&record.agent_id)
                                });
                            video_agent_readiness(
                                record.capabilities.supports_video_show(),
                                readiness_error.as_deref(),
                                file_ready,
                                material
                                    .as_ref()
                                    .is_some_and(|material| material.sha256.is_some()),
                                participant,
                                participating,
                            )
                        }
                        Some((Some(crate::core::material::MaterialKind::PowerPoint), _)) if raster_selected => {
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
                        Some((Some(crate::core::material::MaterialKind::PowerPoint), _))
                            if record.capabilities.powerpoint == fleet::protocol::Capability::Unavailable =>
                        {
                            ("PowerPoint недоступен".into(), RED)
                        }
                        Some(_) if readiness_error.is_some() => ("ошибка готовности".into(), RED),
                        Some(_) if material.as_ref().is_some_and(|material| material.agent_ready(&record.agent_id)) => {
                            ("материал готов".into(), ok_text_color())
                        }
                        Some(_) if material.as_ref().is_some_and(|material| material.sha256.is_none()) => {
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
                            let mut selected = self.show.selected_targets().contains(&record.agent_id);
                            if ui.checkbox(&mut selected, "").changed() {
                                let _ = self.submit_show(
                                    crate::application::commands::ShowCommand::SetTargetSelected {
                                        agent_id: record.agent_id.clone(),
                                        selected,
                                    },
                                );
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
                                        == Some(crate::core::material::MaterialKind::PowerPoint)
                                } else {
                                    selected_item.as_ref().is_some_and(|(kind, _)| {
                                        *kind == Some(crate::core::material::MaterialKind::PowerPoint)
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
                                            if selected_mode == crate::core::material::DisplayMode::Native { BLUE } else { GRAY },
                                        ))
                                        .on_hover_text(if participating {
                                            "Управляемый переход текущего показа на настоящий PowerPoint"
                                        } else {
                                            "Режим следующего запуска: настоящий PowerPoint"
                                        })
                                        .clicked()
                                    {
                                        mode_action = Some((record.agent_id.clone(), crate::core::material::DisplayMode::Native, participating));
                                    }
                                    if can_raster {
                                        if ui
                                            .add_enabled(
                                                !chairman_locked,
                                                cbutton(
                                                    "Картинки",
                                                    if selected_mode == crate::core::material::DisplayMode::Raster { BLUE } else { GRAY },
                                                )
                                            )
                                            .on_hover_text(if chairman_locked {
                                                "Председатель всегда работает в Native; сначала отзовите полномочия"
                                            } else {
                                                "Показ заранее подготовленных PNG без PowerPoint: без анимаций и встроенного медиа"
                                            })
                                            .clicked()
                                        {
                                            mode_action = Some((record.agent_id.clone(), crate::core::material::DisplayMode::Raster, participating));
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
                                        crate::core::material::MaterialKind::PowerPoint
                                            | crate::core::material::MaterialKind::Video
                                    )
                                );
                            let chairman_capable = participant.is_some_and(|p| {
                                if group_kind == Some(crate::core::material::MaterialKind::Video) {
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
                                            .and_then(crate::core::material::ShowPosition::index)
                                            .map_or_else(|| "?".to_string(), |slide| slide.to_string());
                                        chairman_crown(ui);
                                        ui.label(
                                            RichText::new(if group_kind == Some(crate::core::material::MaterialKind::Video) {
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
                                                == crate::application::show_coordinator::ChairmanTransferPhase::Failed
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
                                        let tip = if group_kind == Some(crate::core::material::MaterialKind::Video) {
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
                                if group_kind == Some(crate::core::material::MaterialKind::PowerPoint) {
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
                                    if participant.desired_mode == crate::core::material::DisplayMode::Native {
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
                result.outcome == crate::application::show_coordinator::RestoreOutcome::InProgress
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
        if group.is_some_and(|group| group.kind == Some(crate::core::material::MaterialKind::Video)) {
            self.operator_video_device_participant(ui, participant, group);
            return;
        }
        let word = position_word(group.and_then(|group| group.kind));
        let position = match participant.actual {
            Some(crate::core::material::ShowPosition::Single) => "изображение".to_string(),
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
            Some(crate::application::show_coordinator::DisplayTransitionPhase::Preparing)
                if participant.desired_mode == crate::core::material::DisplayMode::Raster =>
            {
                ("Подготовка изображений".to_string(), warn_text_color())
            }
            Some(crate::application::show_coordinator::DisplayTransitionPhase::Preparing) => {
                (format!("Переход на {desired_label}: ожидание готовности"), warn_text_color())
            }
            Some(crate::application::show_coordinator::DisplayTransitionPhase::ClosingOld) => {
                (format!("Переход на {desired_label}: закрытие прежнего показа"), warn_text_color())
            }
            Some(crate::application::show_coordinator::DisplayTransitionPhase::OpeningNew) => {
                (format!("Переход на {desired_label}: открытие"), warn_text_color())
            }
            Some(crate::application::show_coordinator::DisplayTransitionPhase::Navigating) => {
                (format!("Переход на {desired_label}: восстановление позиции"), warn_text_color())
            }
            Some(crate::application::show_coordinator::DisplayTransitionPhase::Failed) => {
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
                result.outcome == crate::application::show_coordinator::RestoreOutcome::InProgress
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
            crate::engines::powerpoint::set_operator_focus(false);
            return;
        }
        // Сохранённая геометрия — в точках egui. Физические прямоугольники
        // мониторов переводим в точки текущего масштаба; при отсутствии
        // сохранённого монитора окно возвращается в центр основного.
        let ppp = ctx.pixels_per_point().max(0.5);
        let monitors: Vec<[f32; 4]> = crate::platform::windows::display::list()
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
                crate::engines::powerpoint::set_operator_focus(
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
            crate::engines::powerpoint::set_operator_focus(false);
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
                && crate::core::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::core::material::MaterialKind::from_path(&item.src))
                    .is_some_and(crate::core::material::MaterialKind::has_remote_runtime)
        })
    }

    fn operator_goto_from_buffer(&mut self, group: &GroupView) {
        let text = self.operator.goto_buf.trim().to_string();
        self.operator.goto_buf.clear();
        let Ok(number) = text.parse::<u32>() else {
            self.operator.goto_error = Some(format!("Введите номер {}", if group.kind == Some(crate::core::material::MaterialKind::Pdf) { "страницы" } else { "слайда" }));
            return;
        };
        let before = self
            .show
            .active()
            .and_then(|active| active.target_slide.index())
            .unwrap_or(group.target);
        self.show_go_to(number);
        let after = self
            .show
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
                if let Some(agent_id) = self.show.chairman_appointment() {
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
                if crate::storage::profile::is_lab() {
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
            let stop_agent = self.show.active().is_some().then_some(agent_id).flatten();
            self.operator_video_control(VideoControl::Stop, stop_agent);
            jlog!(
                "[OperatorRuntime] VIDEO_SEEK_END_TO_STOP target={target:.3} duration={duration:.3} individual={}",
                agent_id.is_some()
            );
            return true;
        }
        if self.show.active().is_some() {
            let local_matches = self
                .show
                .active()
                .and_then(|active| {
                    self.operator_runtime.material.as_ref().map(|material| {
                        material.kind == crate::core::material::MaterialKind::Video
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
        if self.show.active().is_some() {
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
        if self.show.active().is_some() {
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
                Some(crate::application::show_coordinator::VideoSeekPhase::Confirmed) => {
                    self.operator.video_seek_pending = None;
                }
                Some(crate::application::show_coordinator::VideoSeekPhase::Failed) => {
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
                Some(crate::application::show_coordinator::VideoSeekPhase::Pending) => {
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
                self.show.active().is_some(),
                self.operator_runtime.standalone,
                self.operator_runtime.video.is_some(),
            ) == VideoRoute::LocalOperator
        {
            let accepted = self.operator_runtime_video_control_intent(control);
            self.ui.status = if accepted {
                format!("Видео оператора: {}", video_control_label(control))
            } else {
                "Видео оператора: команда отклонена".into()
            };
            jlog!(
                "[OperatorRuntime] OPERATOR_VIDEO_INTENT_ROUTED context=standalone source=controls command={:?} accepted={accepted}",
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
        let phase = video.phase;
        if !video_seek_phase_allowed(phase) {
            return false;
        }
        let target = video
            .duration
            .filter(|duration| duration.is_finite() && *duration > 0.0)
            .map_or(position, |duration| position.min(duration));
        if !target.is_finite() || target < 0.0 {
            return false;
        }
        let accepted = self.operator_runtime_video_control_intent(VideoControl::Seek(target));
        jlog!(
            "[OperatorRuntime] OPERATOR_VIDEO_SEEK_TO position={target:.3} phase={phase:?} accepted={accepted}"
        );
        accepted
    }

    /// Одно намерение Space из активного окна/главного Controller. Возвращает
    /// false, если видео ещё не готово или состояние не допускает команду.
    /// Перемотка вычисляет единую абсолютную цель от текущей позиции и
    /// отправляет её группе (или локальному standalone-плееру).
    pub(crate) fn operator_video_seek_intent(&mut self, delta: i32, source: &str) -> bool {
        if !self.cfg.keyboard {
            return false;
        }
        let (base, duration) = if self.show.active().is_some() {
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
        let context = if self.show.active().is_some() {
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
                        == crate::application::show_coordinator::ChairmanTransferPhase::Failed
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
                .any(|participant| participant.desired_mode == crate::core::material::DisplayMode::Raster)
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
        self.operator_material_readiness_with_snapshot(id, None)
    }

    /// Production readiness: per-Agent данные приходят из application-owned
    /// sync через MaterialSnapshot, а не из отрисовки строки Agent.
    pub(crate) fn operator_material_readiness_from_runtime(
        &self,
        id: u64,
    ) -> Option<MaterialReadiness> {
        let item = self.session.items.iter().find(|item| item.id == id)?;
        let kind = crate::core::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::core::material::MaterialKind::from_path(&item.src));
        let mut result = MaterialReadiness { kind, ..MaterialReadiness::default() };
        let Some(kind) = kind.filter(|kind| kind.has_remote_runtime()) else {
            return Some(result);
        };
        if self.show.selected_targets().is_empty() {
            return Some(result);
        }
        let material = self.material_snapshot.get(id)?;
        for agent_id in self.show.selected_targets() {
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
            if kind == crate::core::material::MaterialKind::PowerPoint
                && record.capabilities.powerpoint == fleet::protocol::Capability::Unavailable
            {
                result.reasons.push(format!("{}: PowerPoint недоступен", record.name));
                continue;
            }
            if material.agent_ready(agent_id) {
                result.ready += 1;
            } else {
                result.reasons.push(format!(
                    "{}: {}",
                    record.name,
                    material
                        .agent_error(agent_id)
                        .unwrap_or("материал ещё не готов")
                ));
            }
        }
        Some(result)
    }

    #[cfg(test)]
    pub(crate) fn operator_material_readiness_with_snapshot(
        &self,
        id: u64,
        snapshot: Option<&fleet::sync::Snapshot>,
    ) -> Option<MaterialReadiness> {
        let item = self.session.items.iter().find(|item| item.id == id)?;
        let kind = crate::core::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::core::material::MaterialKind::from_path(&item.src));
        let mut result = MaterialReadiness { kind, ..MaterialReadiness::default() };
        let Some(kind) = kind.filter(|kind| kind.has_remote_runtime()) else {
            return Some(result);
        };
        if self.show.selected_targets().is_empty() {
            return Some(result);
        }
        let snapshot = snapshot?;
        let material = snapshot.materials.get(&format!("i:{id}"))?;
        for agent_id in self.show.selected_targets() {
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
            if kind == crate::core::material::MaterialKind::PowerPoint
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
                    group.kind == Some(crate::core::material::MaterialKind::Image)
                });
                let navigable = operator_navigation_allowed(
                    group.and_then(|group| group.kind),
                    group.is_some_and(|group| group.closing),
                    total,
                    standalone.map(|position| position.kind),
                );
                let chairman_active = group.is_some_and(|group| group.chairman_name.is_some());
                let (available_prev, available_next) = if group.is_some() {
                    let availability = self.show.navigation_availability();
                    (availability.prev, availability.next)
                } else if let Some(position) = standalone {
                    let step = match position.click {
                        Some(index) => crate::core::material::NavStep::At {
                            index,
                            count: position.click_count,
                        },
                        None if position.kind == crate::core::material::MaterialKind::Pdf => {
                            crate::core::material::NavStep::Unsupported
                        }
                        None => crate::core::material::NavStep::Unknown,
                    };
                    let availability = crate::core::material::navigation_availability(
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
                    group.kind == Some(crate::core::material::MaterialKind::PowerPoint)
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
                                group.kind == Some(crate::core::material::MaterialKind::Pdf)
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
            || !group.kind.is_some_and(crate::core::material::MaterialKind::supports_navigation)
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
mod tests;

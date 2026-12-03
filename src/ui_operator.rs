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

pub(crate) struct OperatorState {
    pub(crate) open: bool,
    pub(crate) material_search: String,
    pub(crate) material_details: Option<u64>,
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
    titlebar_dark: Option<bool>,
}

impl Default for OperatorState {
    fn default() -> Self {
        Self {
            open: false,
            material_search: String::new(),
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

/// Геометрия окна оператора считается по доступным логическим точкам, а не
/// по физическому разрешению монитора. Сначала резервируются шапка, лента и
/// навигация, затем текущий слайд получает основную площадь.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OperatorLayout {
    compact: bool,
    header_h: f32,
    thumbs_h: f32,
    side_w: f32,
    next_h: f32,
}

fn operator_layout(size: egui::Vec2) -> OperatorLayout {
    // 900x500 — минимальное окно; компактным считается и 1366x768 при 150 %.
    let compact = size.x < 1180.0 || size.y < 720.0;
    let header_h = if compact { 78.0 } else { 66.0 };
    let thumbs_h = (size.y * 0.15).clamp(78.0, 120.0);
    let central_h = (size.y - header_h - thumbs_h).max(120.0);
    let side_w = (size.x * if compact { 0.30 } else { 0.26 }).clamp(238.0, 380.0);
    // Следующий слайд заведомо меньше текущего: не выше 30 % оставшейся
    // площади и не шире правой панели с сохранением пропорций.
    let next_h = (central_h * 0.30).clamp(78.0, 170.0).min(side_w * 0.62);
    OperatorLayout {
        compact,
        header_h,
        thumbs_h,
        side_w,
        next_h,
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NextSlideKind {
    Unknown,
    Last,
    Exists,
}

/// Наличие следующего слайда определяется целевой позицией и общим числом
/// слайдов, а не наличием готовой текстуры. Отсутствие изображения — это
/// placeholder, а не «нет следующего слайда».
fn next_slide_kind(total: Option<u32>, target: u32) -> NextSlideKind {
    match total {
        None => NextSlideKind::Unknown,
        Some(total) if target >= total => NextSlideKind::Last,
        Some(_) => NextSlideKind::Exists,
    }
}

/// Номер в заголовке «Следующий слайд»: именно следующего, не текущего.
fn next_slide_label(total: Option<u32>, target: u32) -> String {
    match total {
        Some(total) if target < total => format!("{} / {}", target + 1, total),
        _ => "-".to_string(),
    }
}

fn position_word(kind: Option<crate::material::MaterialKind>) -> &'static str {
    kind.map_or("слайд", crate::material::MaterialKind::position_label)
}

/// Повторная попытка attach для того же generation/HWND/PID запрещена:
/// иначе неустранимая DPI-ошибка повторялась бы каждый кадр. Новая
/// generation или другое окно снова разрешают попытку.
fn embed_retry_allowed(
    failed: Option<(u64, isize, u32)>,
    generation: u64,
    hwnd: isize,
    pid: u32,
) -> bool {
    failed != Some((generation, hwnd, pid))
}

/// Режим текущего runtime фиксируется при запуске. Изменение Fullscreen
/// применяется только к следующему запуску и не отсоединяет работающий host.
fn fixed_runtime_windowed(fixed: Option<(u64, bool)>, generation: u64) -> Option<bool> {
    fixed.filter(|(fixed_gen, _)| *fixed_gen == generation).map(|(_, windowed)| windowed)
}

fn next_position_title(kind: Option<crate::material::MaterialKind>) -> &'static str {
    if kind == Some(crate::material::MaterialKind::Pdf) {
        "Следующая страница"
    } else {
        "Следующий слайд"
    }
}

fn last_position_title(kind: Option<crate::material::MaterialKind>) -> &'static str {
    if kind == Some(crate::material::MaterialKind::Pdf) {
        "Последняя страница"
    } else {
        "Последний слайд"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreviewUiState {
    NoGroup,
    Ready,
    Preparing,
    Deferred,
    Unavailable,
    Failed,
}

impl PreviewUiState {
    fn label(&self) -> &'static str {
        match self {
            Self::NoGroup => "Показ не запущен",
            Self::Ready => "готов",
            Self::Preparing => "готовится",
            Self::Deferred => "отложен",
            Self::Unavailable => "недоступен",
            Self::Failed => "ошибка подготовки",
        }
    }

    fn color(&self) -> Color32 {
        match self {
            Self::Ready => ok_text_color(),
            Self::Preparing => warn_text_color(),
            Self::Deferred | Self::NoGroup => ui_muted(),
            Self::Unavailable | Self::Failed => RED,
        }
    }

    fn retryable(&self) -> bool {
        matches!(self, Self::Unavailable | Self::Failed)
    }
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
    candidate_id: String,
    candidate_name: String,
    phase: crate::show_coordinator::ChairmanTransferPhase,
    error: Option<String>,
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
}

fn video_participant_state(participant: &ParticipantView) -> Option<VideoPhase> {
    participant
        .video
        .as_ref()
        .map(|video| video.state)
        .or_else(|| (participant.phase == PresentationPhase::Preparing).then_some(VideoPhase::Preparing))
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

fn video_can_restart(group: &GroupView) -> bool {
    !group.closing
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

    /// Обновлять таймер независимо от того, открыто ли окно.
    /// 8.10 FIX: операторский runtime не является participant, но должен
    /// закрываться вместе со своим мероприятием.
    pub(crate) fn operator_runtime_tick(&mut self) {
        let Some(group_id) = self.operator_ppt_group else { return };
        let group_active = self
            .show_control
            .active()
            .is_some_and(|active| active.group_id == group_id && !active.closing);
        if group_active {
            return;
        }
        let item_id = self.operator_ppt_item;
        let owns_show = self
            .session
            .show
            .as_ref()
            .is_some_and(|show| Some(show.id) == item_id);
        if owns_show {
            self.close_show();
        }
        self.operator_ppt_group = None;
        self.operator_ppt_item = None;
        self.ppt_embed_detach();
    }

    pub(crate) fn operator_tick(&mut self, now: Instant) {
        self.operator.timer.tick(&self.show_control, now);
        self.operator_runtime_tick();
        if let Some(embed) = &self.ppt_embed {
            if !embed.is_alive() {
                let generation = embed.generation();
                let hwnd = embed.hwnd();
                let pid = self.ppt.host.powerpoint_pid();
                self.ppt_embed_failed = Some((generation, hwnd, pid));
                self.ppt_embed_error =
                    Some("Окно PowerPoint закрылось; показано статическое превью.".into());
                self.ppt_embed_detach();
            }
        }
        let target = self.show_control.active().and_then(|active| active.target_slide.index());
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
                candidate_id: transfer.candidate.clone(),
                candidate_name: name_of(&transfer.candidate),
                phase: transfer.phase,
                error: transfer.error.clone(),
            }
        });
        let video = (active.kind == Some(crate::material::MaterialKind::Video))
            .then(|| video_counts(&participants));
        Some(GroupView {
            group_id: active.group_id,
            material: active.material.name.clone(),
            sha256: active.material.sha256.clone(),
            kind: active.kind,
            target: active.target_slide.index().unwrap_or(0),
            total: active.total_slides,
            target_click: active.target_click,
            restore_click: active.restore_click,
            click_count: active.target_click_count.or_else(|| {
                let target = active.target_slide;
                participants
                    .iter()
                    .find(|participant| participant.actual == Some(target))
                    .and_then(|participant| participant.click_count)
            }),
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
        })
    }

    pub(crate) fn operator_workspace(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let mut close = false;
        self.operator_panels(ui, view, false, &mut close);
    }

    fn operator_panels(&mut self, ui: &mut egui::Ui, view: &StateMsg, detached: bool, close: &mut bool) {
        if ui.available_width() < 960.0 {
            crate::ui_settings::section_tabs(ui, &mut self.operator.compact_page, &["Материалы", "Показ", "Устройства"]);
            if self.operator.compact_page != 1 {
                self.ppt_embed_detach();
            }
            match self.operator.compact_page {
                0 => self.operator_materials_panel(ui, view),
                2 => self.operator_devices_panel(ui),
                _ => self.operator_embedded(ui, detached, close),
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
        if self.operator.workspace_left_open {
            let width = (ui.available_width() * 0.25).clamp(200.0, 370.0);
            egui::SidePanel::left("controller_workspace_materials")
                .resizable(true)
                .default_width(width)
                .width_range(185.0..=(workspace_width * 0.35).min(480.0))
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
            let width = (ui.available_width() * 0.35).clamp(225.0, 395.0);
            egui::SidePanel::right("controller_workspace_devices")
                .resizable(true)
                .default_width(width)
                .width_range(210.0..=(ui.available_width() - 335.0).clamp(210.0,480.0))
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
            .show_inside(ui, |ui| self.operator_embedded(ui, detached, close));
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
            let selected = self.ui.selected.and_then(|id| view.items.iter().find(|item| item.id == id));
            let remote = selected.is_some_and(|item| {
                item.ready
                    && crate::material::MaterialKind::from_name(&item.name)
                        .is_some_and(crate::material::MaterialKind::has_remote_runtime)
            });
            if ui
                .add_enabled(remote, cbutton("Запустить выбранный", GREEN))
                .on_hover_text("Запустить на устройствах, выбранных на правой панели")
                .clicked()
            {
                self.fleet_open_selected_presentation();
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
            if let Some(id) = selected.filter(|_| raster) {
                ui.label(
                    RichText::new(self.raster_status_text(id))
                        .size(10.0)
                        .color(ui_muted()),
                );
            }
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
        if let Some(elapsed) = self.operator.timer.frozen {
            ui.label(RichText::new(format!("Завершённый показ: {} · {}", self.operator.timer.material, fmt_duration(elapsed))).small());
        }
        self.list(ui, view);
    }

    fn operator_embedded(&mut self, ui: &mut egui::Ui, detached: bool, close_window: &mut bool) {
        let group = self.operator_group_view();
        let now = Instant::now();
        let timer = self.operator.timer.elapsed(now).map(fmt_duration).unwrap_or_else(|| "00:00:00".into());
        let timer_running = self.operator.timer.running();
        let material_name = group
            .as_ref()
            .map(|group| group.material.clone())
            .unwrap_or_else(|| self.operator.timer.material.clone());
        let alert = self.operator_alert_text().map(str::to_owned);
        let size = ui.available_size();
        let layout = operator_layout(size);
        let short = size.y - layout.header_h < 350.0;
        let thumbs_h = if short { 70.0 } else { layout.thumbs_h.min(104.0) };

        egui::TopBottomPanel::top("embedded_operator_header")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(ui_surface()).inner_margin(egui::Margin::symmetric(8, 4)))
            .show_inside(ui, |ui| {
                self.operator_header(
                    ui,
                    group.as_ref(),
                    close_window,
                    &timer,
                    timer_running,
                    &material_name,
                    alert.as_deref(),
                    layout.compact,
                    detached,
                );
            });
        let navigable = group
            .as_ref()
            .is_some_and(|group| group.kind.is_some_and(crate::material::MaterialKind::supports_navigation));
        if navigable {
            let next_w = (layout.side_w * 0.65).clamp(100.0, 230.0).min(size.x * 0.26);
            let next_h = layout.next_h.min(130.0);
            egui::SidePanel::right("embedded_operator_next")
                .resizable(false)
                .exact_width(next_w)
                .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(5, 3)))
                .show_inside(ui, |ui| self.operator_next_preview(ui, group.as_ref(), next_h));
            egui::TopBottomPanel::bottom("embedded_operator_thumbs")
                .show_separator_line(false)
                .exact_height(thumbs_h)
                .frame(egui::Frame::new().fill(ui_surface()).inner_margin(egui::Margin::symmetric(6, 3)))
                .show_inside(ui, |ui| self.operator_thumbnails(ui, group.as_ref(), thumbs_h));
        }
        let video_keys = group
            .as_ref()
            .is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Video));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(5, 3)))
            .show_inside(ui, |ui| self.operator_current(ui, group.as_ref(), layout, detached || video_keys, detached));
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
            let mut local = self.show_control.local_selected();
            if ui.checkbox(&mut local, "Этот компьютер").changed() {
                self.show_control.set_local_selected(local);
            }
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
                let local_participant = group.as_ref().and_then(|group| {
                    group.participants.iter().find(|participant| participant.agent_id == LOCAL_TARGET)
                });
                let local_selected = self.show_control.local_selected();
                if dashboard::matches_name("Этот компьютер", &query)
                    && (!self.operator.problems_only || local_participant.is_some_and(participant_problem)) {
                    ui.horizontal(|ui| {
                        let mut selected = local_selected;
                        if ui.checkbox(&mut selected, "").changed() { self.show_control.set_local_selected(selected); }
                        if ui.selectable_label(self.operator.device_details.as_deref() == Some(LOCAL_TARGET), "Этот компьютер").clicked() {
                            toggle_details(&mut self.operator.device_details, LOCAL_TARGET);
                        }
                    });
                    if self.operator.device_details.as_deref() == Some(LOCAL_TARGET) {
                        let readiness = match selected_item {
                            Some((_, false)) => "материал ещё обрабатывается",
                            Some((Some(crate::material::MaterialKind::Video), true))
                                if local_selected =>
                            {
                                "локальный файл; проигрыватель подготовится при запуске"
                            }
                            Some((_, true)) if local_selected => "готов локально",
                            Some((_, true)) => "не выбран для запуска",
                            None => "материал не выбран",
                        };
                        ui.label(RichText::new(readiness).size(10.0).color(ui_muted()));
                        if let Some(participant) = local_participant {
                            self.operator_device_participant(ui, participant, group.as_ref());
                        }
                        if let Some(error) = local_participant.and_then(|participant| participant.error.as_deref()) {
                            ui.label(RichText::new(error).size(9.5).color(RED));
                        }
                    }
                }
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
            if !self.ppt_embed_detach_window() {
                self.operator.open = true;
                self.ui.status = "Окно оператора не закрыто: не подтверждено отсоединение PowerPoint".into();
                return;
            }
            self.operator.titlebar_dark = None;
            crate::ppt::set_operator_focus(false);
            return;
        }
        // Окно подстраивается под монитор в точках: при 1280x720 и масштабе
        // Windows 125–150 % минимальный размер ещё помещается на экран.
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1600.0, 900.0));
        let size = egui::vec2(
            (monitor.x * 0.92).clamp(640.0, 1800.0),
            (monitor.y * 0.90).clamp(430.0, 1000.0),
        );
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
            builder = builder.with_inner_size(size);
            // Центрируем по монитору, чтобы окно не оказалось ниже панели
            // задач; после первого показа пользователь может двигать его сам.
            let position = egui::pos2(
                ((monitor.x - size.x) * 0.5).max(0.0),
                ((monitor.y - size.y) * 0.5).max(0.0),
            );
            builder = builder.with_position(position);
        }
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
        if close {
            if !self.ppt_embed_detach_window() {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of(OPERATOR_VIEWPORT),
                    egui::ViewportCommand::CancelClose,
                );
                self.ui.status =
                    "Окно оператора не закрыто: не подтверждено отсоединение PowerPoint".into();
                return;
            }
            self.operator.open = false;
            self.operator.titlebar_dark = None;
            crate::ppt::set_operator_focus(false);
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
    fn operator_header(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        close_window: &mut bool,
        timer: &str,
        timer_running: bool,
        material_name: &str,
        alert: Option<&str>,
        compact: bool,
        detached: bool,
    ) {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
        ui.horizontal(|ui| {
            let timer_w = if compact { 104.0 } else { 128.0 };
            let title_w = (ui.available_width() - timer_w - 10.0).max(80.0);
            ui.allocate_ui_with_layout(
                egui::vec2(title_w, 26.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let title = if material_name.is_empty() {
                        "Режим оператора"
                    } else {
                        material_name
                    };
                    let badge_w = if group.is_some() { 76.0 } else { 0.0 };
                    ui.scope(|ui| {
                        ui.set_max_width((title_w - badge_w - 4.0).max(60.0));
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .size(if compact { 17.0 } else { 19.0 })
                                    .strong()
                                    .color(ui_ink()),
                            )
                            .truncate(),
                        )
                        .on_hover_text(title);
                    });
                    if let Some(group) = group {
                        if group.kind == Some(crate::material::MaterialKind::Image) {
                            ui.label(RichText::new("изображение").size(13.0).strong().color(ui_accent()));
                        } else if group.kind == Some(crate::material::MaterialKind::Video) {
                            ui.label(RichText::new("видео").size(13.0).strong().color(ui_accent()));
                        } else {
                            let total = self
                                .operator_total(group)
                                .map_or_else(|| "?".into(), |total| total.to_string());
                            let mut text = format!("{} / {}", group.target, total);
                            let native_steps = group.kind
                                == Some(crate::material::MaterialKind::PowerPoint)
                                && group.participants.iter().any(|participant| {
                                    participant.click_index.is_some()
                                        || participant.click_count.is_some()
                                });
                            if native_steps {
                                if let (Some(click), Some(count)) =
                                    (group.target_click, group.click_count)
                                {
                                    if click >= 0 && (click > 0 || count > 0) {
                                        text.push_str(&format!(" · шаг {click} / {count}"));
                                    } else if click == -2 {
                                        text.push_str(" · шаг: после всех");
                                    }
                                }
                            }
                            if let Some(click) = group.restore_click {
                                text.push_str(&format!(
                                    " · сохранён шаг {click} (не применён автоматически)"
                                ));
                            }
                            ui.label(
                                RichText::new(text)
                                    .size(13.0)
                                    .strong()
                                    .color(ui_accent()),
                            );
                        }
                    }
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(timer)
                        .monospace()
                        .size(if compact { 21.0 } else { 24.0 })
                        .strong()
                        .color(timer_color(timer_running)),
                )
                .on_hover_text(if timer_running {
                    "Продолжительность группы с первого подтверждённого показа"
                } else if self.operator.timer.frozen.is_some() {
                    "Показ завершён; таймер остановлен"
                } else {
                    "Таймер начнётся с первого подтверждённого показа"
                });
            });
        });
        ui.horizontal_wrapped(|ui| {
            let subtitle = if group.is_some_and(|group| group.closing) {
                self.show_control
                    .close_summary()
                    .map(|summary| {
                        format!(
                            "Завершение: {}/{} · закрываются: {} · недоступны: {} · ошибки: {}",
                            summary.confirmed,
                            summary.total,
                            summary.closing,
                            summary.offline,
                            summary.failed
                        )
                    })
                    .unwrap_or_else(|| "Завершение показа".into())
            } else if group.is_some() {
                self.show_control
                    .compact_group_status()
                    .unwrap_or_else(|| "Показ идёт".into())
            } else if self.operator.timer.frozen.is_some() {
                "Показ завершён".into()
            } else {
                "Показ не запущен".into()
            };
            ui.label(RichText::new(subtitle).size(10.5).color(ui_muted()));
            self.ppt_interactive_toggle(ui);
            let mut controls = |ui: &mut egui::Ui| {
                if detached && ui.add(cbutton("Закрыть", GRAY)).clicked() {
                    *close_window = true;
                }
                if group.is_none() {
                    return;
                }
                let close_label = if group.is_some_and(|group| group.closing) {
                    "Повторить закрытие"
                } else {
                    "Завершить показ"
                };
                if ui
                    .add(cbutton(close_label, RED))
                    .on_hover_text("Закрыть групповой показ; окно оператора останется открытым")
                    .clicked()
                {
                    self.fleet_close_presentations();
                }
                if group.is_some_and(|group| group.closing)
                    && ui
                        .add(cbutton("Принудительно завершить", GRAY))
                        .on_hover_text(
                            "Освободить мероприятие, не дожидаясь зависших Agent; незакрытые окна останутся в списке для очистки",
                        )
                        .clicked()
                {
                    self.ui.force_finish_confirm = true;
                }
                let is_video = group.is_some_and(|group| {
                    group.kind == Some(crate::material::MaterialKind::Video)
                });
                let can_restore = group.is_some_and(|group| !group.closing)
                    && !self.show_control.restore_running();
                if ui
                    .add_enabled(
                        can_restore,
                        cbutton("Восстановить показ на всех устройствах", GREEN),
                    )
                    .on_hover_text(if is_video {
                        "Проверить видео, окно, звук и при необходимости подготовить runtime до Ready без запуска"
                    } else {
                        "Без завершения мероприятия: сначала окно и позиция, повторное открытие только при неисправном runtime"
                    })
                    .clicked()
                {
                    self.show_restore_all();
                }
                if !is_video {
                    let corrections = self.show_control.sync_correction_count();
                    let desync = corrections > 0
                        || group.is_some_and(|group| {
                            group
                                .synced
                                .is_none_or(|(synced, total)| synced != total)
                                || group.participants.iter().any(|participant| {
                                    matches!(
                                        participant.sync,
                                        SlideSyncState::Pending | SlideSyncState::OutOfSync
                                    )
                                })
                        });
                    let can_sync = group.is_some_and(|group| {
                        !group.closing
                            && corrections > 0
                            && (group.kind.is_some_and(crate::material::MaterialKind::supports_navigation)
                                || group.kind == Some(crate::material::MaterialKind::Image))
                    });
                    let sync_color = if desync { INSERT } else { BLUE };
                    let sync_label = if corrections > 0 {
                        format!("Синхронизировать ({corrections})")
                    } else {
                        "Синхронизировать".into()
                    };
                    let image = group.is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Image));
                    let target_hint = if image {
                        "активному изображению; отсутствующие показы будут восстановлены"
                    } else if group.is_some_and(|group| group.kind == Some(crate::material::MaterialKind::Pdf)) {
                        "целевой странице; отсутствующие показы будут восстановлены"
                    } else {
                        "целевому слайду; отсутствующие показы будут восстановлены"
                    };
                    if ui
                        .add_enabled(can_sync, cbutton(&sync_label, sync_color))
                        .on_hover_text(if corrections > 0 {
                            format!("Доступная коррекция нужна {corrections} участникам")
                        } else if desync {
                            "Недоступные или неподтверждённые участники не получают команду; используйте «Восстановить показ» при необходимости"
                                .to_string()
                        } else {
                            format!("Все доступные участники уже выровнены по {target_hint}")
                        })
                        .clicked()
                    {
                        self.show_synchronize();
                    }
                    if let Some((synced, total)) = group.and_then(|group| group.synced) {
                        ui.label(
                            RichText::new(format!("{synced} из {total}"))
                                .size(11.5)
                                .color(if total == 0 { ui_muted() } else if synced == total {
                                    ok_text_color()
                                } else {
                                    warn_text_color()
                                }),
                        )
                        .on_hover_text("Синхронизировано участников / всего в группе");
                    }
                }
            };
            controls(ui);
        });
        if let Some(summary) = group.and_then(|group| restore_summary(&group.participants)) {
            ui.add(
                egui::Label::new(RichText::new(summary).size(10.0).color(ui_muted())).wrap()
            );
        }
        if let Some(alert) = alert {
            ui.add(
                egui::Label::new(RichText::new(alert).size(11.0).color(RED)).wrap(),
            )
            .on_hover_text(alert);
        }
    }

    /// Единственный блок состояния предпросмотра и единственная кнопка повтора.
    fn operator_preview_status(&mut self, ui: &mut egui::Ui, group: &GroupView) {
        let state = self.operator_preview_state(Some(group));
        let detail = match state {
            PreviewUiState::Deferred => Some("идёт локальный показ PowerPoint".to_string()),
            PreviewUiState::Unavailable => self
                .preview_material_error
                .clone()
                .or_else(|| self.preview.unavailable_reason().map(str::to_owned)),
            PreviewUiState::Failed => self
                .preview
                .last_error()
                .map(str::to_owned)
                .or_else(|| self.preview.close_error().map(str::to_owned)),
            _ => None,
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Предпросмотр")
                    .size(10.5)
                    .strong()
                    .color(ui_muted()),
            )
            .on_hover_text(
                "Статический снимок материала по SHA-256, а не трансляция экрана Agent",
            );
            ui.label(
                RichText::new(state.label())
                    .size(10.5)
                    .strong()
                    .color(state.color()),
            );
            if let Some(detail) = &detail {
                if state == PreviewUiState::Deferred {
                    ui.label(RichText::new(detail).size(10.0).color(ui_muted()));
                } else {
                    ui.add(
                        egui::Label::new(RichText::new(detail).size(10.0).color(RED))
                            .truncate(),
                    )
                    .on_hover_text(detail);
                }
            }
            if state.retryable() && ui.add(cbutton("Повторить", GRAY)).clicked() {
                self.preview.retry_failed();
                self.preview_retry_material();
            }
            if self.preview.close_error().is_some()
                && ui
                    .add(cbutton("Повторить закрытие", GRAY))
                    .clicked()
            {
                self.preview.retry_close();
            }
        });
    }

    fn operator_preview_state(&self, group: Option<&GroupView>) -> PreviewUiState {
        let Some(group) = group else {
            return PreviewUiState::NoGroup;
        };
        if !matches!(
            group.kind,
            Some(crate::material::MaterialKind::Pdf | crate::material::MaterialKind::Image)
        ) && self
            .session
            .show
            .as_ref()
            .is_some_and(|show| matches!(show.kind, ShowKind::Ppt(_)))
        {
            return PreviewUiState::Deferred;
        }
        if self.preview_material_error.is_some() || self.preview.unavailable_reason().is_some() {
            return PreviewUiState::Unavailable;
        }
        if self.preview.close_error().is_some() {
            return PreviewUiState::Failed;
        }
        let Some(key) = self.operator_current_key(group) else {
            return PreviewUiState::Preparing;
        };
        match self.preview.state(&key) {
            PreviewState::Ready => PreviewUiState::Ready,
            PreviewState::Failed(_) => PreviewUiState::Failed,
            PreviewState::Unavailable(_) => PreviewUiState::Unavailable,
            _ => PreviewUiState::Preparing,
        }
    }

    fn operator_total(&self, group: &GroupView) -> Option<u32> {
        group.total.or_else(|| {
            self.preview
                .material()
                .filter(|material| material.sha256.eq_ignore_ascii_case(&group.sha256))?;
            self.preview.total_slides()
        })
    }

    /// Текущая текстура принимается только при совпадении SHA-256 материала,
    /// номера целевого слайда и актуального запроса движка.
    fn operator_current_key(&self, group: &GroupView) -> Option<crate::preview::PreviewKey> {
        let key = self.preview.current_key()?;
        let position_matches = if group.kind == Some(crate::material::MaterialKind::Image) {
            key.slide == 1
        } else {
            key.slide == group.target
        };
        (key.sha256.eq_ignore_ascii_case(&group.sha256) && position_matches).then_some(key)
    }

    fn operator_next_key(&self, group: &GroupView) -> Option<crate::preview::PreviewKey> {
        if group.kind == Some(crate::material::MaterialKind::Image) {
            return None;
        }
        let total = self.operator_total(group)?;
        if group.target >= total {
            return None;
        }
        let key = self.preview.next_key()?;
        (key.sha256.eq_ignore_ascii_case(&group.sha256) && key.slide == group.target + 1)
            .then_some(key)
    }

    fn operator_alert_text(&self) -> Option<&str> {
        let status = self.ui.status.trim();
        status_is_critical(status).then_some(status)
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
                }
            });
    }

    fn operator_video_control(
        &mut self,
        control: VideoControl,
        agent_id: Option<&str>
    ) {
        if let Err(error) = self.fleet_video_control(control, agent_id) {
            self.ui.status = error;
        }
    }

    fn operator_video_panel(
        &mut self,
        ui: &mut egui::Ui,
        group: &GroupView,
        handle_keys: bool
    ) {
        let counts = group.video.unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Групповой видеопоказ")
                    .size(18.0)
                    .strong()
                    .color(ui_ink()),
            );
            ui.label(
                RichText::new(&group.material)
                    .size(11.5)
                    .color(ui_muted()),
            );
        });
        if let Some(name) = &group.chairman_name {
            ui.horizontal_wrapped(|ui| {
                chairman_crown(ui);
                ui.label(
                    RichText::new(format!("Управление видео: председатель {name}"))
                        .size(10.5)
                        .strong()
                        .color(ui_accent()),
                );
                if ui.add(cbutton("Забрать управление", GRAY)).clicked() {
                    self.show_capture_control();
                }
            });
        } else if let Some(transfer) = &group.transfer {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Подготовка председателя видео: {} · {}",
                        transfer.candidate_name,
                        chairman_phase_label(transfer.phase)
                    ))
                    .size(10.0)
                    .color(if transfer.phase
                        == crate::show_coordinator::ChairmanTransferPhase::Failed
                    {
                        RED
                    } else {
                        ui_accent()
                    }),
                );
                if ui.add(cbutton("Отменить назначение", GRAY)).clicked() {
                    self.show_cancel_chairman();
                }
                if let Some(error) = &transfer.error {
                    ui.label(RichText::new(error).size(9.5).color(RED));
                }
            });
        }
        let state_text = if group.closing {
            "Завершение показа".to_string()
        } else if counts.online == 0 {
            "Нет доступных устройств".to_string()
        } else if counts.playing > 0
            && counts.paused == 0
            && counts.ready == 0
            && counts.stopped == 0
            && counts.ended == 0
            && counts.preparing == 0
            && counts.failed == 0
        {
            "Воспроизведение".to_string()
        } else if counts.paused > 0
            && counts.playing == 0
            && counts.ready == 0
            && counts.stopped == 0
            && counts.ended == 0
            && counts.preparing == 0
            && counts.failed == 0
        {
            "Пауза".to_string()
        } else if counts.playing > 0 || counts.paused > 0 || counts.preparing > 0 {
            "Смешанное состояние".to_string()
        } else if counts.failed > 0 {
            "Есть ошибки проигрывателей".to_string()
        } else {
            "Готово к запуску".to_string()
        };
        let state_color = if counts.failed > 0 {
            RED
        } else if counts.playing > 0 {
            GREEN
        } else if counts.paused > 0 || counts.preparing > 0 {
            warn_text_color()
        } else {
            ok_text_color()
        };
        ui.label(
            RichText::new(state_text)
                .size(14.0)
                .strong()
                .color(state_color),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "Участники: {} · онлайн: {} · готово к запуску: {} · воспроизведение: {} · пауза: {} · недоступно: {} · ошибки: {}",
                    counts.total,
                    counts.online,
                    counts.ready,
                    counts.playing,
                    counts.paused,
                    counts.total.saturating_sub(counts.online),
                    counts.errors
                ))
                .size(10.5)
                .color(ui_muted()),
            );
        });
        if counts.stopped > 0 || counts.ended > 0 {
            ui.label(
                RichText::new(format!(
                    "Остановлено: {} · завершено: {} · подготовка: {}",
                    counts.stopped, counts.ended, counts.preparing
                ))
                .size(10.0)
                .color(ui_muted()),
            );
        }
        ui.add_space(3.0);
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui
                .add_enabled(video_can_start(group), cbutton("Запустить", GREEN))
                .on_hover_text("Запустить подготовленные и доступные проигрыватели; неготовые не запускаются")
                .clicked()
            {
                command = Some(VideoControl::Start);
            }
            if ui
                .add_enabled(video_can_pause(group), cbutton("Пауза", BLUE))
                .on_hover_text("Абсолютная пауза всех воспроизводящих участников")
                .clicked()
            {
                command = Some(VideoControl::Pause);
            }
            if ui
                .add_enabled(video_can_resume(group), cbutton("Продолжить", BLUE))
                .on_hover_text("Абсолютное продолжение всех участников на паузе")
                .clicked()
            {
                command = Some(VideoControl::Resume);
            }
            if ui
                .add_enabled(video_can_stop(group), cbutton("Стоп", GRAY))
                .on_hover_text("Остановить воспроизведение и вернуть фон; групповой показ не завершается")
                .clicked()
            {
                command = Some(VideoControl::Stop);
            }
            if ui
                .add_enabled(video_can_restart(group), cbutton("С начала", GRAY))
                .on_hover_text("Явный запуск с начала; не является выравниванием устройств")
                .clicked()
            {
                command = Some(VideoControl::Restart);
            }
        });
        if let Some(control) = command {
            self.operator_video_control(control, None);
        }
        ui.add_space(3.0);
        let all_muted = counts.total > 0 && counts.desired_muted == counts.total;
        let all_unmuted = counts.desired_muted == 0;
        let mute_text = if all_muted {
            "Звук группы: выключен на всех устройствах"
        } else if all_unmuted {
            "Звук группы: включён на всех устройствах"
        } else {
            "Звук группы: настроен индивидуально"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(mute_text).size(10.5).color(ui_muted()));
            if counts.mute_pending > 0 {
                ui.label(
                    RichText::new(format!("ожидает подтверждения: {}", counts.mute_pending))
                        .size(10.0)
                        .color(warn_text_color()),
                );
            }
            if counts.confirmed_muted > 0 {
                ui.label(
                    RichText::new(format!("подтверждено выключено: {}", counts.confirmed_muted))
                        .size(10.0)
                        .color(ok_text_color()),
                );
            }
        });
        let mut mute_all = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!group.closing && counts.total > 0, cbutton("Включить звук всем", GRAY))
                .on_hover_text("SetMuted(false) для всех участников; системная громкость Windows не меняется")
                .clicked()
            {
                mute_all = Some(false);
            }
            if ui
                .add_enabled(!group.closing && counts.total > 0, cbutton("Выключить звук всем", GRAY))
                .on_hover_text("SetMuted(true) для всех участников; системная громкость Windows не меняется")
                .clicked()
            {
                mute_all = Some(true);
            }
        });
        if let Some(muted) = mute_all {
            self.operator_video_control(VideoControl::SetMuted(muted), None);
        }
        ui.separator();
        ui.label(
            RichText::new("Участники")
                .size(12.0)
                .strong()
                .color(ui_ink()),
        );
        let mut individual_mute = None;
        ui.push_id("operator_video_participants", |ui| {
                for participant in group.participants.iter().filter(|participant| !participant.retired) {
                    egui::Frame::new()
                        .fill(if participant.online { ui_surface() } else { ui_surface_alt() })
                        .stroke(egui::Stroke::new(1.0_f32, ui_line()))
                        .corner_radius(7.0)
                        .inner_margin(6.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&participant.name).strong().color(ui_ink()));
                                if participant.online {
                                    ui.label(RichText::new("онлайн").size(9.5).color(ok_text_color()));
                                } else {
                                    ui.label(RichText::new("недоступен").size(9.5).color(RED));
                                }
                                let state = video_participant_state(participant);
                                ui.label(
                                    RichText::new(if participant.online {
                                        state.map_or("Нет подтверждения".to_string(), |state| video_phase_label(state).to_string())
                                    } else {
                                        state.map_or("Последнее состояние неизвестно".to_string(), |state| {
                                            format!("Последнее состояние: {}", video_phase_label(state))
                                        })
                                    })
                                    .size(10.5)
                                    .strong()
                                    .color(video_phase_color(state)),
                                );
                            });
                            let transfer = if participant.agent_id == LOCAL_TARGET {
                                "Файл: локальный источник Controller".to_string()
                            } else if let Some(error) = &participant.transfer_error {
                                format!("Файл: ошибка передачи — {error}")
                            } else if participant.transfer_ready {
                                "Файл: передан и проверен".to_string()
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
                                    RichText::new(format!("Позиция (диагностика): {position}"))
                                        .size(9.5)
                                        .color(ui_muted()),
                                );
                            }
                            if let Some(video) = &participant.video {
                                if let Some(error) = video.playback_error.as_deref() {
                                    ui.label(RichText::new(format!("Ошибка воспроизведения: {error}")).size(9.5).color(RED));
                                }
                                if let Some(error) = video.mute_error.as_deref() {
                                    ui.label(RichText::new(format!("Ошибка звука: {error}")).size(9.5).color(RED));
                                }
                            }
                            let mute_state = if !participant.online {
                                format!(
                                    "Звук: будет применено после подключения ({})",
                                    if participant.video_desired_muted { "выключить" } else { "включить" }
                                )
                            } else if let Some(pending) = participant.video_muted_pending {
                                format!("Звук: ожидает подтверждения ({})", if pending { "выключить" } else { "включить" })
                            } else if let Some(confirmed) = participant.video.as_ref().and_then(|video| video.muted_confirmed) {
                                if confirmed { "Звук: выключен (подтверждено)".to_string() } else { "Звук: включён (подтверждено)".to_string() }
                            } else {
                                format!(
                                    "Звук: нет подтверждения; желаемое — {}",
                                    if participant.video_desired_muted { "выключен" } else { "включён" }
                                )
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(mute_state)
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
                                    .add_enabled(!group.closing, cbutton(label, GRAY))
                                    .on_hover_text("Изменить звук только этого участника; SetMuted является абсолютным")
                                    .clicked()
                                {
                                    individual_mute = Some((participant.agent_id.clone(), target_muted));
                                }
                            });
                            if let Some(error) = &participant.error {
                                ui.label(RichText::new(error).size(9.5).color(RED));
                            }
                        });
                    ui.add_space(4.0);
                }
            });
        if let Some((agent_id, muted)) = individual_mute {
            self.operator_video_control(VideoControl::SetMuted(muted), Some(&agent_id));
        }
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
            } else if group
                .participants
                .iter()
                .any(|participant| participant.desired_mode == crate::material::DisplayMode::Native)
            {
                ui.label(
                    RichText::new("Встроенные медиа текущего слайда недоступны или ещё не подтверждены")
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

    /// Локальный показ без группы: тот же кадр и та же пара ◀/▶, что в
    /// групповом режиме. Отдельное окно оператора переиспользует этот путь.
    fn operator_local_current(&mut self, ui: &mut egui::Ui, handle_keys: bool, detached: bool) -> bool {
        let view = self.local_state();
        let Some(id) = view.active else { return false };
        if view.video.is_some() {
            return false;
        }
        let Some(item) = view.items.iter().find(|item| item.id == id) else { return false };
        let (name, single) = (item.name.clone(), item.kind == KIND_IMAGE);
        let (page, pages) = (view.page, view.pages);
        let nav = self.preview_navigation_availability(&view);
        if handle_keys {
            self.handle_presentation_arrows(ui.ctx());
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Локальный показ").size(10.5).strong().color(ui_muted()));
            ui.add(
                egui::Label::new(RichText::new(&name).size(12.0).color(ui_ink())).truncate()
            ).on_hover_text(&name);
            if !single {
                ui.label(
                    RichText::new(format!("{} / {}", page + 1, pages.max(1)))
                        .size(11.0)
                        .color(ui_accent()),
                );
            }
        });
        if self.ppt_embed.is_some() {
            ui.label(RichText::new("Живой PowerPoint · Native").size(9.5).color(ui_accent()));
        } else if let Some(error) = self.ppt_embed_error.as_ref() {
            ui.label(RichText::new(error).size(9.5).color(ui_muted()));
        }
        let frame = ui.available_rect_before_wrap();
        let show_nav = !single && pages > 0;
        let nav_h = if show_nav { 24.0 } else { 0.0 };
        let preview_h = (frame.height() - nav_h).max(1.0);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(frame.width(), preview_h),
            egui::Sense::hover()
        );
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return true;
        }
        self.ppt_embed_tick(ui, detached, rect, true);
        let texture = self
            .render
            .previews
            .get(&(id, page))
            .map(|texture| (texture.id(), texture.size_vec2()));
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, ui_surface_alt());
        if let Some((texture, size)) = texture {
            let image_rect = fit_rect(rect, size);
            painter.image(
                texture,
                image_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            painter.rect_stroke(
                image_rect,
                3.0,
                egui::Stroke::new(1.0_f32, ui_line()),
                egui::StrokeKind::Outside,
            );
        } else if single {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Изображение",
                egui::FontId::proportional(14.0),
                ui_muted(),
            );
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Подготовка изображения…",
                egui::FontId::proportional(14.0),
                ui_muted(),
            );
        }
        if show_nav {
            let (prev, next) = crate::ui_preview::preview_nav_pair(
                ui,
                frame.width(),
                nav.prev,
                nav.next
            );
            if prev {
                self.presentation_prev();
            }
            if next {
                self.presentation_next();
            }
        }
        true
    }

    fn local_ppt_runtime(&self) -> Option<(u64, isize, u32)> {
        let show = self.session.show.as_ref()?;
        let pid = self.ppt.host.powerpoint_pid();
        if pid == 0 {
            return None;
        }
        match &show.kind {
            // Встроенный runtime можно присоединять сразу после появления
            // HWND, не дожидаясь Reveal/фокуса: так самостоятельное окно
            // PowerPoint не успевает появиться на экране.
            ShowKind::Ppt(ppt)
                if ppt.hwnd != 0 && crate::ppt::slideshow_window_valid(ppt.hwnd) =>
            {
                Some((show.gen, ppt.hwnd, pid))
            }
            _ => None,
        }
    }

    pub(crate) fn operator_group_runtime_gen(&self) -> Option<u64> {
        let group_id = self.operator_ppt_group?;
        let item_id = self.operator_ppt_item?;
        let active = self.show_control.active()?;
        if active.group_id != group_id {
            return None;
        }
        let show = self.session.show.as_ref()?;
        if show.id != item_id || show.gen == 0 {
            return None;
        }
        Some(show.gen)
    }

    pub(crate) fn ppt_embed_detach(&mut self) -> bool {
        if let Some(embed) = &mut self.ppt_embed {
            match embed.detach() {
                Ok(()) => {
                    self.ppt_embed = None;
                }
                Err(error) => {
                    self.ppt_embed_error = Some(format!("Отсоединение PowerPoint: {error}"));
                    crate::jlog!("[PptHost] DETACH_RETAINED reason={error}");
                    return false;
                }
            }
        }
        self.ppt_embed_detached = false;
        true
    }

    pub(crate) fn ppt_embed_detach_window(&mut self) -> bool {
        if self.ppt_embed_detached {
            self.ppt_embed_detach()
        } else {
            true
        }
    }

    pub(crate) fn ppt_embed_modal(&mut self, modal: bool) {
        self.ppt_embed_modal_open = modal;
        if let Some(embed) = &mut self.ppt_embed {
            embed.set_visible(!modal);
        }
    }

    fn ppt_embed_tick(
        &mut self,
        ui: &egui::Ui,
        detached: bool,
        rect: egui::Rect,
        allow_input: bool,
    ) {
        if self.cfg.operator_ppt_static_preview {
            let _ = self.ppt_embed_detach();
            return;
        }
        if !detached && self.operator.open {
            // Отдельное окно оператора уже является владельцем host; основное
            // рабочее место не создаёт второй host того же HWND и не отбирает
            // уже переданный host.
            if !self.ppt_embed_detached {
                self.ppt_embed_detach();
            }
            return;
        }
        let Some((generation, hwnd, ppt_pid)) = self.local_ppt_runtime() else {
            self.ppt_embed_detach();
            if self.ppt_embed_error.is_none() {
                self.ppt_embed_error = Some(
                    "Нет активного локального PowerPoint с известным PID; ожидание оконного показа."
                        .into(),
                );
            }
            return;
        };
        let windowed = fixed_runtime_windowed(self.operator_ppt_runtime_windowed, generation)
            .unwrap_or_else(|| self.local_ppt_windowed());
        if !windowed {
            if !self.ppt_embed_detach() {
                return;
            }
            self.ppt_embed_error = None;
            return;
        }
        if embed_retry_allowed(self.ppt_embed_failed, generation, hwnd, ppt_pid) {
            self.ppt_embed_failed = None;
        } else {
            self.ppt_embed_detach();
            // Сохраняем исходную причину (DPI/PID/Win32), а не подменяем её
            // общим сообщением о прежнем отказе.
            if self.ppt_embed_error.is_none() {
                self.ppt_embed_error = Some(
                    "Встраивание этого окна ранее завершилось ошибкой; показано статическое превью."
                        .into(),
                );
            }
            return;
        }
        let parent = if detached {
            crate::ppt_host::find_operator_window(
                std::process::id(),
                OPERATOR_WINDOW_TITLE,
            )
        } else {
            self.stage.main_hwnd
        };
        if parent == 0 {
            self.ppt_embed_error = Some("Ожидание нативного окна оператора…".into());
            return;
        }
        let Some((client_w, client_h)) = crate::ppt_host::client_size_of(parent) else {
            return;
        };
        if client_w < 2 || client_h < 2 || rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        let physical = crate::ppt_host::physical_rect(
            (rect.min.x, rect.min.y),
            (rect.width(), rect.height()),
            ui.ctx().pixels_per_point(),
            (client_w, client_h),
        );
        if physical.w < 2 || physical.h < 2 {
            return;
        }
        let stale_embed = self.ppt_embed.as_ref().is_some_and(|embed| {
            embed.generation() != generation || embed.hwnd() != hwnd || embed.parent() != parent
        });
        if stale_embed && !self.ppt_embed_detach() {
            return;
        }
        if self.ppt_embed.is_none() {
            match crate::ppt_host::PptEmbedder::attach(hwnd, ppt_pid, generation, parent, physical)
            {
                Ok(mut embed) => {
                    self.ppt_embed_detached = detached;
                    self.ppt_embed_error = None;
                    embed.set_enabled(allow_input);
                    self.ppt_embed = Some(embed);
                }
                Err(error) => {
                    self.ppt_embed_failed = Some((generation, hwnd, ppt_pid));
                    self.ppt_embed_error = Some(format!("Встраивание PowerPoint: {error}"));
                    crate::jlog!("[PptHost] ATTACH_REJECTED hwnd={hwnd:#x} gen={generation} reason={error}");
                    self.ppt_embed_detach();
                }
            }
        }
        if let Some(embed) = &mut self.ppt_embed {
            if !embed.is_alive() {
                self.ppt_embed_failed = Some((generation, hwnd, ppt_pid));
                self.ppt_embed_error = Some("Окно PowerPoint закрылось; показано статическое превью.".into());
                self.ppt_embed_detach();
                return;
            }
            if let Err(error) = embed.update_rect(physical) {
                self.ppt_embed_error = Some(format!("Геометрия встроенного PowerPoint: {error}"));
            } else {
                self.ppt_embed_error = None;
            }
            embed.set_enabled(allow_input);
            embed.set_visible(!self.ppt_embed_modal_open);
        }
    }

    fn ppt_interactive_toggle(&mut self, ui: &mut egui::Ui) {
        let interactive = !self.cfg.operator_ppt_static_preview;
        ui.separator();
        if ui.selectable_label(!interactive, "Статическое превью").clicked() && interactive {
            self.cfg.operator_ppt_static_preview = true;
            self.ppt_embed_detach();
            self.save_cfg();
        }
        if ui
            .selectable_label(interactive, "Интерактивный PowerPoint")
            .clicked()
            && !interactive
        {
            self.cfg.operator_ppt_static_preview = false;
            self.ppt_embed_failed = None;
            self.save_cfg();
        }
    }

    /// 8.10.3: встроенный PowerPoint получает ввод только когда Controller —
    /// участник активной Native-группы и управление принадлежит оператору.
    fn ppt_embed_group_input(
        kind: Option<crate::material::MaterialKind>,
        local_selected: bool,
        operator_runtime: bool,
        chairman_active: bool,
    ) -> Option<bool> {
        if kind != Some(crate::material::MaterialKind::PowerPoint)
            || (!local_selected && !operator_runtime)
        {
            None
        } else {
            Some(!chairman_active)
        }
    }

    fn operator_current(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        _layout: OperatorLayout,
        handle_keys: bool,
        detached: bool,
    ) {
        let Some(group) = group else {
            if self.operator_local_current(ui, handle_keys, detached) {
                return;
            }
            self.ppt_embed_detach();
            ui.centered_and_justified(|ui| {
                ui.set_max_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new("Групповой показ не запущен.\nВыберите материал слева и устройства справа, затем нажмите «Запустить выбранный».")
                            .size(17.0)
                            .color(ui_muted()),
                    )
                    .wrap(),
                );
            });
            return;
        };
        if group.kind == Some(crate::material::MaterialKind::Video) {
            egui::ScrollArea::vertical().id_salt("operator_video_controls_scroll").show(ui, |ui| {
                self.operator_video_panel(ui, group, handle_keys);
            });
            return;
        }
        self.operator_preview_status(ui, group);
        let chairman_active = group.chairman_name.is_some();
        if self.ppt_embed.is_some() {
            ui.label(RichText::new("Живой PowerPoint · Native").size(9.5).color(ui_accent()));
        } else if let Some(error) = self.ppt_embed_error.as_ref() {
            ui.label(RichText::new(error).size(9.5).color(ui_muted()));
        }
        if chairman_active && self.ppt_embed.is_some() {
            ui.label(RichText::new("Ввод ограничен председателем").size(9.5).color(ui_muted()));
        }
        if group.kind == Some(crate::material::MaterialKind::PowerPoint) {
            self.operator_media_panel(ui, group);
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(name) = &group.chairman_name {
                chairman_crown(ui);
                ui.label(
                    RichText::new(format!("Управление: председатель {name}"))
                        .size(10.5)
                        .strong()
                        .color(ui_accent()),
                );
                if ui.add(cbutton("Перехватить управление", GREEN)).clicked() {
                    self.show_capture_control();
                }
            } else if let Some(transfer) = &group.transfer {
                ui.label(
                    RichText::new(format!(
                        "Подготовка председателя: {} · {}",
                        transfer.candidate_name,
                        chairman_phase_label(transfer.phase)
                    ))
                    .size(10.5)
                    .strong()
                    .color(if transfer.phase
                        == crate::show_coordinator::ChairmanTransferPhase::Failed
                    {
                        RED
                    } else {
                        ui_accent()
                    }),
                );
                if ui.add(cbutton("Отменить назначение", GRAY)).clicked() {
                    self.show_cancel_chairman();
                }
                if transfer.phase == crate::show_coordinator::ChairmanTransferPhase::Failed
                    && ui.add(cbutton("Повторить", BLUE)).clicked()
                {
                    self.show_assign_chairman(&transfer.candidate_id);
                }
                if ui.add(cbutton("Перехватить управление", GREEN)).clicked() {
                    self.show_capture_control();
                }
                if let Some(error) = &transfer.error {
                    ui.label(RichText::new(error).size(9.5).color(RED));
                }
            } else {
                ui.label(
                    RichText::new("Управление: оператор")
                        .size(10.5)
                        .strong()
                        .color(ui_muted()),
                );
            }
        });
        let target = group.target;
        let total = self.operator_total(group);
        let single = group.kind == Some(crate::material::MaterialKind::Image);
        let nav_allowed = !single
            && !group.closing
            && !chairman_active
            && group.kind.is_some_and(crate::material::MaterialKind::supports_navigation);
        if single {
            ui.label(RichText::new("Одиночное изображение").size(13.0).strong().color(ui_accent()));
        } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let enabled = nav_allowed;
            ui.label(
                RichText::new(format!(
                    "{target} / {}",
                    total.map_or_else(|| "?".into(), |total| total.to_string())
                ))
                .size(13.0)
                .strong(),
            );
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.operator.goto_buf)
                    .hint_text("№")
                    .desired_width(54.0),
            );
            if response.changed() {
                self.operator.goto_error = None;
            }
            let submitted =
                response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = ui
                .add_enabled(
                    enabled && !self.operator.goto_buf.trim().is_empty(),
                    cbutton(">", GRAY),
                )
                .on_hover_text("Перейти по номеру (Enter)")
                .clicked();
            if submitted || clicked {
                self.operator_goto_from_buffer(group);
            }
            if let Some(error) = &self.operator.goto_error {
                ui.label(RichText::new(error).size(10.0).color(RED));
            }
        });
        }
        if handle_keys && !chairman_active {
            self.operator_handle_keys_idle(ui.ctx(), group);
        }
        ui.add_space(2.0);
        let frame = ui.available_rect_before_wrap();
        let show_nav = !single
            && group.kind.is_some_and(crate::material::MaterialKind::supports_navigation);
        let nav_h = if show_nav { 24.0 } else { 0.0 };
        let preview_h = (frame.height() - nav_h).max(1.0);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(frame.width(), preview_h),
            egui::Sense::hover()
        );
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        if let Some(allow_input) = Self::ppt_embed_group_input(
            group.kind,
            self.show_control.local_selected(),
            self.operator_group_runtime_gen().is_some(),
            chairman_active,
        ) {
            self.ppt_embed_tick(ui, detached, rect, allow_input);
        } else {
            self.ppt_embed_detach();
        }
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, ui_surface_alt());
        let key = self.operator_current_key(group);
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
        if let Some((id, size)) = texture {
            let image_rect = fit_rect(rect, size);
            painter.image(
                id,
                image_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            painter.rect_stroke(
                image_rect,
                3.0,
                egui::Stroke::new(1.0_f32, ui_line()),
                egui::StrokeKind::Outside,
            );
        } else {
            let text = match state {
                PreviewState::Failed(_) | PreviewState::Unavailable(_) => {
                    "Изображение недоступно"
                }
                PreviewState::Ready => "Загрузка изображения из дискового кэша…",
                PreviewState::NotRequested => "Предпросмотр ещё не подготовлен",
                _ => "Подготовка изображения…",
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(14.0),
                ui_muted(),
            );
        }
        if show_nav {
            // Общая доступность учитывает целевой шаг анимаций группы,
            // временное отставание подтверждений и обычные границы PDF/Raster.
            let availability = self.show_control.navigation_availability();
            let prev_enabled = nav_allowed && availability.prev;
            let next_enabled = nav_allowed && availability.next;
            let (mut prev, mut next) = (false, false);
            let (p, n) = crate::ui_preview::preview_nav_pair(
                ui,
                frame.width(),
                prev_enabled,
                next_enabled
            );
            prev |= p;
            next |= n;
            if prev {
                self.presentation_prev();
            }
            if next {
                self.presentation_next();
            }
        }
    }

    fn operator_next_preview(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        max_h: f32,
    ) {
        if group.is_some_and(|group| {
            matches!(
                group.kind,
                Some(crate::material::MaterialKind::Image | crate::material::MaterialKind::Video)
            )
        }) {
            ui.label(
                RichText::new("Следующий материал выбирается в списке материалов")
                    .size(10.5)
                    .color(ui_muted()),
            );
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(next_position_title(group.and_then(|group| group.kind)))
                    .size(12.0)
                    .strong()
                    .color(ui_muted()),
            );
            if let Some(group) = group {
                if let Some(total) = self.operator_total(group) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // В заголовке «Следующий слайд» — номер следующего
                        // слайда, а не текущего: при 1/3 должно быть 2/3.
                        ui.label(
                            RichText::new(next_slide_label(Some(total), group.target))
                                .size(10.0)
                                .color(ui_muted()),
                        );
                    });
                }
            }
        });
        let Some(group) = group else {
            ui.label(
                RichText::new("Появится после запуска группы")
                    .size(10.5)
                    .color(ui_muted()),
            );
            return;
        };
        let total = self.operator_total(group);
        match next_slide_kind(total, group.target) {
            NextSlideKind::Last => {
                let frame = egui::vec2(ui.available_width(), max_h.max(72.0));
                let (rect, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, ui_surface_alt());
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    last_position_title(group.kind),
                    egui::FontId::proportional(12.0),
                    ui_muted(),
                );
                return;
            }
            NextSlideKind::Unknown => {
                ui.label(
                    RichText::new(format!("Количество {} уточняется", if group.kind == Some(crate::material::MaterialKind::Pdf) { "страниц" } else { "слайдов" }))
                        .size(10.5)
                        .color(ui_muted()),
                );
                return;
            }
            NextSlideKind::Exists => {}
        }
        let frame = egui::vec2(ui.available_width(), max_h.max(72.0));
        let (rect, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, ui_surface_alt());
        let key = self.operator_next_key(group);
        let mut state = None;
        if let Some(key) = key {
            let texture = self
                .preview
                .texture(&key)
                .map(|texture| (texture.id(), texture.size_vec2()));
            state = Some(self.preview.state(&key));
            if let Some((id, size)) = texture {
                let image_rect = fit_rect(rect, size);
                painter.image(
                    id,
                    image_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                painter.rect_stroke(
                    image_rect,
                    3.0,
                    egui::Stroke::new(1.0_f32, ui_line()),
                    egui::StrokeKind::Outside,
                );
            } else {
                let text = match state.as_ref() {
                    Some(PreviewState::Failed(_) | PreviewState::Unavailable(_)) => {
                        "Изображение недоступно"
                    }
                    Some(PreviewState::Ready) => "Загрузка из кэша…",
                    _ => "Готовится…",
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(11.0),
                    ui_muted(),
                );
            }
        } else {
            // Слайд существует (target < total), но проверенной текстуры нет:
            // это не «нет следующего слайда», а честный placeholder.
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Изображение недоступно",
                egui::FontId::proportional(11.0),
                ui_muted(),
            );
        }
        ui.horizontal(|ui| {
            if let Some(state) = state {
                ui.label(
                    RichText::new(state.label())
                        .size(9.5)
                        .color(if state == PreviewState::Ready {
                            ok_text_color()
                        } else {
                            ui_muted()
                        }),
                );
            } else {
                ui.label(
                    RichText::new(format!("{} существует; изображение ещё не готово", position_word(group.kind)))
                        .size(9.5)
                        .color(ui_muted()),
                );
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
        if self.show_control.local_selected() {
            result.total += 1;
            result.ready += 1;
        }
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

    fn operator_thumbnails(
        &mut self,
        ui: &mut egui::Ui,
        group: Option<&GroupView>,
        thumb_h: f32,
    ) {
        let Some(group) = group else {
            ui.label(
                RichText::new("Лента миниатюр появится после запуска группы")
                    .size(11.0)
                    .color(ui_muted()),
            );
            return;
        };
        if group.kind == Some(crate::material::MaterialKind::Image) {
            ui.label(RichText::new("Одиночное изображение · без ленты").size(11.0).color(ui_muted()));
            return;
        }
        let total = self.operator_total(group).unwrap_or(0);
        if total == 0 {
            ui.label(
                RichText::new(format!("Количество {} ещё не подтверждено", if group.kind == Some(crate::material::MaterialKind::Pdf) { "страниц" } else { "слайдов" }))
                    .size(11.0)
                    .color(ui_muted()),
            );
            return;
        }
        let target = group.target;
        let gap = 6.0;
        // Высота ленты адаптивная: на компактном окне остаются читаемые
        // миниатюры и номера, но лента не отнимает площадь у текущего слайда.
        let content_h = (thumb_h - 8.0).max(56.0);
        let number_h = 15.0;
        let image_h = (content_h - number_h).max(34.0);
        let cell_w = (image_h * 4.0 / 3.0).clamp(84.0, 150.0);
        let height = image_h + number_h;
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
            let (content_rect, _) =
                ui.allocate_exact_size(egui::vec2(content_w, height), egui::Sense::hover());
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
                let response = ui.interact(
                    rect,
                    ui.id().with(("operator_thumb", index)),
                    egui::Sense::click(),
                );
                let image_rect = egui::Rect::from_min_size(rect.min, egui::vec2(cell_w, image_h));
                let painter = ui.painter();
                painter.rect_filled(image_rect, 3.0, ui_bg());
                let key = preview.thumbnail_key(slide);
                let state = key.as_ref().map(|key| preview.state(key));
                let texture = key
                    .as_ref()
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
                    let text = state.as_ref().map_or("—", |state| state.label());
                    painter.text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(9.0),
                        ui_muted(),
                    );
                }
                if key
                    .as_ref()
                    .is_some_and(|key| !key.sha256.eq_ignore_ascii_case(&group.sha256))
                {
                    // Текстура другого материала не выдаётся за текущую.
                    painter.rect_filled(image_rect, 3.0, ui_bg());
                    painter.text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "—",
                        egui::FontId::proportional(11.0),
                        ui_muted(),
                    );
                }
                if slide == target {
                    painter.rect_stroke(
                        image_rect,
                        3.0,
                        egui::Stroke::new(3.0_f32, ok_text_color()),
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
                    2.5,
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
                if response.clicked() && group.chairman_name.is_none() {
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

    #[test]
    fn ppt_embed_input_requires_local_group_and_operator_control() {
        use crate::material::MaterialKind;
        assert_eq!(
            super::App::ppt_embed_group_input(Some(MaterialKind::PowerPoint), true, false, false),
            Some(true)
        );
        assert_eq!(
            super::App::ppt_embed_group_input(Some(MaterialKind::PowerPoint), true, false, true),
            Some(false),
            "председатель блокирует ввод встроенного окна"
        );
        assert_eq!(
            super::App::ppt_embed_group_input(Some(MaterialKind::PowerPoint), false, false, false),
            None,
            "Controller не участник группы"
        );
        assert_eq!(
            super::App::ppt_embed_group_input(Some(MaterialKind::PowerPoint), false, true, false),
            Some(true),
            "операторский runtime без участия Controller"
        );
        assert_eq!(
            super::App::ppt_embed_group_input(Some(MaterialKind::Pdf), true, true, false),
            None
        );
    }

    #[test]
    fn interactive_ppt_setting_is_automatic_by_default() {
        let app = app();
        assert!(!app.cfg.operator_ppt_static_preview);
        assert!(app.cfg.operator_ppt_interactive, "legacy default");
        assert!(app.ppt_embed.is_none());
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

    fn start_video_group_with_local(
        app: &mut App,
        agents: &[&str],
        local_show: u64,
    ) -> Vec<(String, u64)> {
        let mut seeds: Vec<ParticipantSeed> = agents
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
        seeds.push(ParticipantSeed {
            agent_id: LOCAL_TARGET.into(),
            session_id: 0,
            show_id: local_show,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        });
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
        assert_eq!(app.show_control.active().unwrap().group_id, 7);
        assert_eq!(app.show_control.active().unwrap().material.name, NAME);
        assert_eq!(app.show_control.active().unwrap().target_slide, 3);
    }

    #[test]
    fn operator_local_preview_and_arrows_work_without_group() {
        let mut app = app();
        app.session.items.push(Item {
            id: 516,
            name: "local.pdf".into(),
            kind: "PDF".into(),
            src: std::path::PathBuf::from("local.pdf"),
            pdf: Some(std::path::PathBuf::from("local.pdf")),
            pages: 4,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.apply(Cmd::Open { id: 516 });
        assert!(app.show_control.active().is_none());
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.events = vec![egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE
        }];
        let mut rendered = false;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                rendered = app.operator_local_current(ui, true, false);
            });
        });
        assert!(rendered, "локальный слайд должен отображаться без группы");
        assert_eq!(app.session.show.as_ref().unwrap().page, 1);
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

    fn stage88_local_app() -> App {
        let mut app = app();
        app.session.items.push(Item {
            id: 77,
            name: "deck.pptx".into(),
            kind: "PPTX".into(),
            src: std::env::temp_dir().join("stage88-local.pptx"),
            pdf: None,
            pages: 10,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.recovery_material_item_id = Some(77);
        app.show_control.start(
            1,
            meta(SHA),
            vec![ParticipantSeed {
                agent_id: LOCAL_TARGET.into(),
                session_id: 0,
                show_id: 30,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            }],
        );
        app
    }

    #[test]
    fn stage88_local_reopen_waits_for_source_verification() {
        let mut app = stage88_local_app();
        app.show_restore_agent(LOCAL_TARGET);
        assert!(app.recovery_local_pending.is_some());
        assert!(app.recovery_local_hold);
        assert!(app.session.show.is_none(), "до SHA-256 новый runtime не создан");
        assert_eq!(
            app.show_control.restore_result(LOCAL_TARGET).unwrap().outcome,
            crate::show_coordinator::RestoreOutcome::InProgress
        );
    }

    #[test]
    fn stage88_local_unconfirmed_release_blocks_reopen() {
        let mut app = stage88_local_app();
        app.ppt.opened_gens.insert(30);
        app.show_restore_agent(LOCAL_TARGET);
        assert!(app.recovery_local_pending.is_none());
        assert!(app.session.show.is_none());
        assert_eq!(
            app.show_control.restore_result(LOCAL_TARGET).unwrap().outcome,
            crate::show_coordinator::RestoreOutcome::Unconfirmed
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
    fn compact_layout_current_slide_dominates_next() {
        for (w, h) in [
            (900.0_f32, 500.0_f32),
            (1177.0, 648.0),
            (1280.0, 720.0),
            (1366.0, 768.0),
            (1920.0, 1080.0),
        ] {
            let layout = operator_layout(egui::vec2(w, h));
            assert!(
                layout.next_h <= layout.thumbs_h.max(78.0) * 2.2,
                "следующий слайд не должен резервировать основную площадь: {w}x{h}"
            );
            // После шапки, ленты, строки состояния и навигации.
            let central_w = (w - layout.side_w - 20.0).max(200.0);
            let central_h = (h - layout.header_h - layout.thumbs_h - 20.0 - 34.0 - 16.0)
                .max(100.0);
            for aspect in [4.0_f32 / 3.0, 16.0_f32 / 9.0] {
                let current = fit_rect(
                    egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(central_w, central_h),
                    ),
                    egui::vec2(aspect, 1.0),
                );
                let next = fit_rect(
                    egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2((layout.side_w - 18.0).max(120.0), layout.next_h),
                    ),
                    egui::vec2(aspect, 1.0),
                );
                assert!(
                    current.height() > next.height() * 1.4,
                    "текущий слайд должен быть заметно выше следующего: {w}x{h} {aspect}: {current:?} vs {next:?}"
                );
                assert!(
                    current.width() > next.width() * 1.4,
                    "текущий слайд должен быть заметно шире следующего: {w}x{h} {aspect}: {current:?} vs {next:?}"
                );
                let ratio = current.width() / current.height();
                assert!(
                    (ratio - aspect).abs() < 0.01,
                    "пропорции текущего слайда сохранены: {ratio} vs {aspect}"
                );
            }
        }
    }

    #[test]
    fn next_slide_header_uses_next_number() {
        assert_eq!(next_slide_label(Some(3), 1), "2 / 3");
        assert_eq!(next_slide_label(Some(3), 2), "3 / 3");
        assert_eq!(next_slide_label(Some(3), 3), "-");
        assert_eq!(next_slide_label(None, 1), "-");
    }

    #[test]
    fn next_slide_is_not_confused_with_missing_image() {
        assert_eq!(next_slide_kind(Some(3), 1), NextSlideKind::Exists);
        assert_eq!(next_slide_kind(Some(3), 2), NextSlideKind::Exists);
        assert_eq!(next_slide_kind(Some(3), 3), NextSlideKind::Last);
        assert_eq!(next_slide_kind(None, 1), NextSlideKind::Unknown);

        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 3, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(app.operator_total(&group), Some(3));
        assert!(
            app.operator_next_key(&group).is_none(),
            "изображение ещё не подготовлено"
        );
        assert_eq!(next_slide_kind(Some(3), 1), NextSlideKind::Exists);
    }

    #[test]
    fn stale_material_texture_is_not_shown_as_current() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 3, Instant::now());
        let group = app.operator_group_view().unwrap();
        let path = std::env::temp_dir().join("operator-other.pptx");
        app.preview.select_material(OTHER_SHA, "other.pptx", &path);
        app.preview.set_target(1);
        assert!(
            app.operator_current_key(&group).is_none(),
            "текстура другого материала не должна выдаваться за текущую"
        );
        app.preview
            .select_material(SHA, NAME, std::env::temp_dir().join("operator-own.pptx"));
        app.preview.set_target(1);
        assert!(
            app.operator_current_key(&group).is_some(),
            "текстура совпадающего SHA-256 и целевого слайда принимается"
        );
    }

    #[test]
    fn preview_state_distinguishes_preparing_and_unavailable() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 3, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(
            app.operator_preview_state(Some(&group)),
            PreviewUiState::Preparing,
            "без готовой текстуры предпросмотр ещё готовится, а не недоступен"
        );
        app.preview_worker_unavailable("тестовая недоступность");
        assert_eq!(
            app.operator_preview_state(Some(&group)),
            PreviewUiState::Unavailable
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
        app.show_control.set_local_selected(true);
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
        app.show_control.set_local_selected(true);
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
        assert_eq!((readiness.ready, readiness.total), (1, 1));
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
        app.show_control.set_local_selected(true);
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
        assert_eq!(readiness.ready, 1);
        assert_eq!(readiness.total, 1);
        let mut next = 1;
        let plan = app.show_control.start(
            600,
            crate::fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() },
            vec![show_coordinator::ParticipantSeed {
                agent_id: show_coordinator::LOCAL_TARGET.into(),
                session_id: 0,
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
        assert!(app.operator_current_key(&group).is_some());
        assert!(app.operator_next_key(&group).is_none());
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
    fn local_video_status_is_used_without_treating_shown_as_playing() {
        let mut app = app();
        app.session.items.push(Item {
            id: 1,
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
        let handles = start_video_group_with_local(&mut app, &["agent-a"], 50);
        let (a, a_show) = &handles[0];
        send_video_status(&mut app, a, *a_show, 1, VideoPhase::Ready, Some(false));
        let local_status = |state: VideoPhase, confirmed: Option<bool>| VideoStatus {
            generation: 50,
            material_sha256: SHA.into(),
            state,
            duration: Some(10.0),
            position: Some(1.0),
            muted_desired: confirmed == Some(true),
            muted_confirmed: confirmed,
            mute_error: None,
            playback_error: None,
        };
        app.show_control
            .on_local_video_status(50, local_status(VideoPhase::Ready, Some(false)));
        let group = app.operator_group_view().unwrap();
        let local = group.participants.iter().find(|p| p.agent_id == LOCAL_TARGET).unwrap();
        assert_eq!(video_participant_state(local), Some(VideoPhase::Ready));
        assert!(video_can_start(&group));
        app.show_control
            .on_local_video_status(50, local_status(VideoPhase::Playing, Some(false)));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_pause(&group));
        app.show_control
            .on_local_video_status(50, local_status(VideoPhase::Stopped, Some(false)));
        let group = app.operator_group_view().unwrap();
        let local = group.participants.iter().find(|p| p.agent_id == LOCAL_TARGET).unwrap();
        assert_eq!(video_participant_state(local), Some(VideoPhase::Stopped));
        assert!(video_can_start(&group), "Stopped остаётся готовым к новому запуску");
        app.show_control
            .on_local_video_status(50, local_status(VideoPhase::Ended, Some(false)));
        let group = app.operator_group_view().unwrap();
        let local = group.participants.iter().find(|p| p.agent_id == LOCAL_TARGET).unwrap();
        assert_eq!(video_phase_label(video_participant_state(local).unwrap()), "Видео завершено");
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
    fn independent_local_video_is_not_controlled_by_group() {
        let mut app = app();
        let handles = start_video_group_with_local(&mut app, &["agent-a"], 50);
        let _ = handles;
        app.session.show_gen = 77;
        app.session.show = Some(Show {
            id: 1,
            page: 0,
            pages: 1,
            gen: 77,
            kind: ShowKind::Video(VideoShow {
                player: video::mock_for_tests(),
                hwnd: None,
                state: VideoState::Armed,
                phase: VideoPhase::Ready,
                pos: 0.0,
                dur: 10.0,
                muted_desired: false,
                muted_confirmed: Some(false),
                mute_error: None,
                playback_error: None,
            }),
            opened: Instant::now(),
            zoom: 1.0,
            center: (0.5, 0.5),
        });
        app.apply_local_video_control(VideoControl::Start);
        assert!(app.ui.status.contains("не принадлежит активной группе"));
    }

    #[test]
    fn local_group_video_close_waits_for_confirmed_closed() {
        let mut app = app();
        app.session.items.push(Item {
            id: 1,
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
        let handles = start_video_group_with_local(&mut app, &[], 50);
        assert_eq!(handles[0].1, 50);
        app.session.show_gen = 50;
        app.session.show = Some(Show {
            id: 1,
            page: 0,
            pages: 1,
            gen: 50,
            kind: ShowKind::Video(VideoShow {
                player: video::mock_for_tests(),
                hwnd: None,
                state: VideoState::Armed,
                phase: VideoPhase::Ready,
                pos: 0.0,
                dur: 10.0,
                muted_desired: false,
                muted_confirmed: Some(false),
                mute_error: None,
                playback_error: None,
            }),
            opened: Instant::now(),
            zoom: 1.0,
            center: (0.5, 0.5),
        });
        assert!(app.local_group_video_gen().is_some());
        app.close_show();
        assert_eq!(app.local_video_closing.len(), 1, "локальное видео ждёт Closed");
        assert!(app.show_control.active().is_some(), "группа ещё не подтвердила освобождение");
        app.local_video_closed(50);
        assert!(app.local_video_closing.is_empty());
        assert!(app.show_control.active().is_none(), "после Closed группа завершается");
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
        app.show_control.set_local_selected(false);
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
}

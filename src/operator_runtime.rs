//! FIX №6.4: независимый оконный runtime оператора.
//!
//! Он не является участником Fleet, не получает show_id демонстрационного
//! устройства, не входит в N/N, retired, ошибки и файловую синхронизацию.
//! Материал открывается только по явной настройке «Запускать материал у
//! оператора» и всегда в обычном оконном режиме.

use super::*;
use crate::fleet::protocol::{FileMeta, VideoControl, VideoPhase, VideoStatus};
use crate::material::MaterialKind;
use std::collections::{BTreeMap, VecDeque};

const OPERATOR_OPEN_TIMEOUT: Duration = Duration::from_secs(25);
const OPERATOR_RELEASE_TIMEOUT: Duration = Duration::from_secs(12);
const OPERATOR_PPT_ECHO: Duration = Duration::from_millis(1200);
const OPERATOR_PPT_RETRY_DELAY: Duration = Duration::from_millis(180);
const OPERATOR_PPT_REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
const OPERATOR_PPT_MAX_NO_PROGRESS: u8 = 3;
const OPERATOR_PPT_MAX_CORRECTIONS: u32 = 12;
const OPERATOR_PPT_CORRECTION_BUDGET: Duration = Duration::from_secs(12);
const OPERATOR_MAX_SEQUENCE: usize = 32;
const OPERATOR_VISIBILITY_RETRY: Duration = Duration::from_millis(400);
const OPERATOR_VISIBILITY_MAX_BACKOFF: Duration = Duration::from_secs(8);
const OPERATOR_VISIBILITY_MAX_FAILURES: u32 = 6;
const OPERATOR_VISIBILITY_RECHECK: Duration = Duration::from_millis(650);
const OPERATOR_LOCAL_INTENT_STABLE: Duration = Duration::from_millis(600);
const OPERATOR_UNKNOWN_CLICK_WAIT: Duration = Duration::from_secs(3);

/// Пассивное чтение стрелок различает нажатие и удержание: автоповтор не
/// создаёт новую групповую команду.
fn physical_arrow_edge(
    previous_down: bool,
    next_down: bool,
    last: (bool, bool),
) -> (Option<ppt::NavAction>, (bool, bool)) {
    let previous_edge = previous_down && !last.0;
    let next_edge = next_down && !last.1;
    let action = if next_edge {
        Some(ppt::NavAction::Next)
    } else if previous_edge {
        Some(ppt::NavAction::Previous)
    } else {
        None
    };
    (action, (previous_down, next_down))
}

fn animation_prefetch_order(
    current: u32,
    total: u32,
    requested: &std::collections::BTreeSet<u32>,
) -> Vec<u32> {
    if current == 0 || total == 0 {
        return Vec::new();
    }
    let first = current.saturating_sub(3).max(1);
    let last = current.saturating_add(3).min(total);
    let mut window: Vec<u32> = (first..=last)
        .filter(|slide| !requested.contains(slide))
        .collect();
    window.sort_by_key(|slide| slide.abs_diff(current));
    window
}

fn pdf_page_step(page: u32, total: Option<u32>, direction: i32) -> Option<u32> {
    if direction > 0 {
        let next = page.saturating_add(1);
        if total.is_some_and(|total| next > total) {
            None
        } else {
            Some(next)
        }
    } else if page > 1 {
        Some(page - 1)
    } else {
        None
    }
}

fn visibility_backoff(failures: u32) -> Duration {
    let shift = failures.saturating_sub(1).min(5);
    OPERATOR_VISIBILITY_RETRY
        .saturating_mul(1u32 << shift)
        .min(OPERATOR_VISIBILITY_MAX_BACKOFF)
}
const OPERATOR_PDF_RENDER_VERSION: u32 = crate::preview::PREVIEW_CACHE_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperatorRuntimeState {
    Disabled,
    Idle,
    Opening,
    Visible,
    Hidden,
    Closing,
    Failed,
}

impl OperatorRuntimeState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Disabled => "выключено",
            Self::Idle => "нет окна",
            Self::Opening => "открытие",
            Self::Visible => "видимо",
            Self::Hidden => "скрыто",
            Self::Closing => "закрытие",
            Self::Failed => "ошибка",
        }
    }

    fn is_open(self) -> bool {
        matches!(self, Self::Opening | Self::Visible | Self::Hidden)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OperatorMaterial {
    /// 0 — самостоятельный показ без удалённой группы.
    pub(crate) group_id: u64,
    pub(crate) standalone: bool,
    pub(crate) kind: MaterialKind,
    pub(crate) file: FileMeta,
    pub(crate) path: PathBuf,
    /// Известное количество слайдов/страниц до подтверждения runtime.
    pub(crate) total_hint: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OperatorLocalPosition {
    pub kind: MaterialKind,
    pub slide: u32,
    pub total: Option<u32>,
    pub click: Option<i32>,
    pub click_count: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PptTarget {
    slide: u32,
    click: Option<i32>,
}

#[derive(Clone, Copy, Debug)]
struct OperatorPptFlight {
    request_id: u64,
    target: PptTarget,
    started_position: (Option<u32>, Option<i32>),
    started_at: Instant,
    deadline: Instant,
    timed_out: bool,
}

/// Резервный `SlideShowView.Next`, отправленный в COM worker. Нажатие не
/// считается выполненным, пока не пришёл `NextCompleted` с этим request_id.
#[derive(Clone, Copy, Debug)]
struct OperatorNextFallback {
    request_id: u64,
    slide: u32,
    click_before: Option<i32>,
    click_count_before: Option<i32>,
    telemetry_seq_before: u64,
    started_at: Instant,
}

#[derive(Clone, Debug)]
struct PptSuppression {
    target: PptTarget,
    reason: String,
    since: Instant,
}

#[derive(Default)]
struct PptPumpOutcome {
    error: Option<String>,
    notice: Option<String>,
    suppressed: bool,
    recovered: bool,
    started: bool,
}

#[derive(Clone, Debug)]
struct PendingOperatorIntent {
    group_id: u64,
    sha256: String,
    ppt_gen: u64,
    /// Групповая цель на момент появления самостоятельного действия.
    group_target: (u32, Option<i32>),
    slide: u32,
    click: i32,
    click_count: Option<i32>,
}

struct OperatorPpt {
    gen: u64,
    hwnd: isize,
    total: Option<u32>,
    slide: Option<u32>,
    click: Option<i32>,
    click_count: Option<i32>,
    ready: bool,
    desired: Option<PptTarget>,
    queued: VecDeque<PptTarget>,
    /// Цель, ожидающая подтверждённого ClickCount. Не угадывается и не
    /// превращается в переход на следующий слайд.
    pending_unknown: Option<PptTarget>,
    unknown_since: Option<Instant>,
    in_flight: Option<OperatorPptFlight>,
    request_seq: u64,
    /// Сколько подтверждённых GotoCompleted подряд не изменили позицию.
    no_progress: u8,
    retry_at: Option<Instant>,
    /// Слайд, к которому относятся click/click_count. Устаревшие данные
    /// предыдущего слайда не участвуют в навигации.
    animation_slide: Option<u32>,
    /// Предыдущий подтверждённый слайд: запоздавший Click не должен
    /// возвращать на него ни телеметрию, ни групповое намерение.
    previous_slide: Option<u32>,
    /// Общий бюджет коррекций одной недостижимой цели (не сбрасывается
    /// колебанием позиции).
    correction_started: Option<Instant>,
    last_forward_at: Option<Instant>,
    /// Лучшее (наименьшее) расстояние до цели за операцию. Сравнение с ним
    /// не даёт колебанию 1→2→1→2 выглядеть движением вперёд.
    best_distance: Option<i64>,
    corrections: u32,
    suppressed: Option<PptSuppression>,
    /// Документ и путь нужны для ограниченного восстановления release.
    path: PathBuf,
    doc_name: String,
    suppress_until: Instant,
    last_observed: Option<(u32, Option<i32>)>,
    observed_since: Instant,
    blocked_notice_at: Option<Instant>,
    blocked_position: Option<(u32, Option<i32>)>,
    /// Позиция, для которой уже отправлено локальное намерение. Повторные
    /// Click/Pos того же положения не создают циклическую групповую команду.
    intent_sent_for: Option<(u32, Option<i32>)>,
    /// 6.6.4: подтверждение прямого Native-действия текущего runtime.
    native_action_inflight: Option<(u64, ppt::NavAction)>,
}

pub(crate) struct OperatorPdf {
    gen: u64,
    request_seq: u64,
    preview: pdf_preview::PdfPreview,
    pub(crate) total: Option<u32>,
    pub(crate) page: u32,
    page_size: Option<(f64, f64)>,
    rendered: Option<(u32, egui::ColorImage)>,
    texture: Option<(u32, egui::TextureHandle)>,
    requested: Option<(u32, u32, u32)>,
    last_render_request: Option<u64>,
}

struct OperatorImage {
    gen: u64,
    decoded: Option<egui::ColorImage>,
    texture: Option<(u64, egui::TextureHandle)>,
    rx: Option<Receiver<Result<egui::ColorImage, String>>>,
}

pub(crate) struct OperatorVideo {
    gen: u64,
    pub(crate) player: video::Video,
    hwnd: Option<isize>,
    pub(crate) phase: VideoPhase,
    pub(crate) position: Option<f64>,
    pub(crate) duration: Option<f64>,
    desired_after_ready: Option<(VideoPhase, Option<f64>)>,
    pending_control: Option<VideoControl>,
    muted_desired: bool,
    muted_confirmed: Option<bool>,
}

struct OperatorClosing {
    generation: u64,
    kind: MaterialKind,
    started: Instant,
    deadline: Instant,
    /// Подтверждение завершения PDF/video worker. Для PPT authoritative
    /// является PptEvent::Closed/CloseFailed.
    done: Option<Receiver<()>>,
    wait_ppt: bool,
    reason: String,
    path: Option<PathBuf>,
    doc_name: String,
    /// Завершающиеся backend сохраняются под контролем до фактического
    /// подтверждения. Явное «Восстановить» не считается освобождением.
    pdf: Option<OperatorPdf>,
    video: Option<OperatorVideo>,
    confirmed: bool,
}

struct PendingOpen {
    material: OperatorMaterial,
    visible: bool,
    foreground: bool,
    requested_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ReleasePoll {
    Pending,
    Confirmed,
    Failed(String),
}

fn operator_release_poll(
    done: Option<&Receiver<()>>,
    wait_ppt: bool,
    deadline: Instant,
    now: Instant,
) -> ReleasePoll {
    if let Some(done) = done {
        match done.try_recv() {
            Ok(()) => return ReleasePoll::Confirmed,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return ReleasePoll::Failed(
                    "worker завершился без подтверждения освобождения".into(),
                );
            }
        }
    } else if !wait_ppt {
        return ReleasePoll::Confirmed;
    }
    if now >= deadline {
        return ReleasePoll::Failed(format!(
            "не подтверждено освобождение операторского runtime за {} с",
            OPERATOR_RELEASE_TIMEOUT.as_secs()
        ));
    }
    ReleasePoll::Pending
}

pub(crate) struct OperatorRuntime {
    pub(crate) state: OperatorRuntimeState,
    /// Желаемая видимость окна. Не является состоянием Closed.
    pub(crate) visible: bool,
    pub(crate) material: Option<OperatorMaterial>,
    pub(crate) error: Option<String>,
    pub(crate) notice: Option<String>,
    /// Оператор явно закрыл окно крестиком; автоматически не переоткрываем.
    pub(crate) closed_by_user: bool,
    pub(crate) local_muted: bool,
    /// Текущая политика видимости переживает смену материала: скрытое окно
    /// не должно неожиданно открыться с новым материалом.
    visibility_policy_hidden: bool,
    pub(crate) generation: u64,
    opened_at: Instant,
    ppt: Option<OperatorPpt>,
    pub(crate) pdf: Option<OperatorPdf>,
    image: Option<OperatorImage>,
    pub(crate) video: Option<OperatorVideo>,
    /// Предыдущий runtime, который ещё не подтвердил освобождение.
    closing: Option<OperatorClosing>,
    /// Только последнее ожидающее открытие; промежуточные материалы не
    /// создают окон и не образуют неограниченную очередь.
    pending_open: Option<PendingOpen>,
    viewport_open: bool,
    positioned: bool,
    pending_intent: Option<PendingOperatorIntent>,
    last_group_target: Option<(u32, Option<i32>)>,
    /// Операторское окно догоняет цель группы; самостоятельные намерения
    /// в это время запрещены.
    catch_up: bool,
    catch_up_since: Instant,
    last_video_group: Option<(VideoPhase, Option<f64>)>,
    /// Самостоятельный оконный показ без Fleet-группы.
    pub(crate) standalone: bool,
    local_target: (u32, Option<i32>),
    local_total: Option<u32>,
    /// Последняя явно запрошенная цель самостоятельной последовательности.
    /// Не сбрасывается фактической позицией, пока очередь ещё выполняется.
    standalone_intent: Option<(u32, Option<i32>)>,
    /// Принятые, но ещё не разрешённые последовательные Next/Previous.
    /// Направления хранятся отдельно от последней вычисленной цели, чтобы
    /// шесть/семь быстрых нажатий не терялись при неизвестном ClickCount или
    /// незавершённом переходе между слайдами.
    standalone_pending: VecDeque<i32>,
    /// Общий timeout ожидания ClickCount. Новые нажатия не продлевают его.
    standalone_wait_since: Option<Instant>,
    /// Последний принятый атомарный снимок COM-телеметрии. Старые Pos/Click
    /// игнорируются, пока источник передаёт такие снимки.
    last_telemetry_seq: u64,
    telemetry_seen: bool,
    /// 6.6.4: после прямого действия ждём первую новую телеметрию, чтобы
    /// обновить групповую цель без обратной команды.
    native_action_wait_seq: Option<u64>,
    native_action_wait_baseline: Option<(u32, Option<i32>)>,
    native_action_wait_since: Option<Instant>,
    /// 6.6.4: пассивное чтение физических стрелок в окне управляемого
    /// PowerPoint. Не hook и не перехват: PowerPoint выполняет действие сам.
    physical_arrow_down: (bool, bool),
    physical_arrow_polled: Instant,
    /// XML-карта анимаций текущего материала и окно предзагрузки +/-3.
    animation_sha: Option<String>,
    animation_map: Option<std::sync::Arc<crate::pptx_analysis::PptxAnalysis>>,
    animation_slide: Option<u32>,
    animation_entry_seq: u64,
    animation_expected_steps: Option<u32>,
    /// Оба источника дали определённый ответ для текущего слайда. Пока это
    /// false, отсутствие шагов не угадывается: действует ограниченная
    /// последовательная проверка/резервный Next.
    animation_metadata_known: bool,
    animation_prefetched: std::collections::BTreeSet<u32>,
    /// Независимый источник `com_metadata` для соседних слайдов.
    animation_com: BTreeMap<u32, crate::ppt::PptAnimationMetadata>,
    /// Слайды, для которых уже отправлен COM-запрос (успешный или нет).
    animation_com_requested: std::collections::BTreeSet<u32>,
    animation_com_inflight: Option<(u64, u32)>,
    animation_com_seq: u64,
    animation_settle_at: Option<Instant>,
    animation_settled: bool,
    animation_wait_slide: Option<u32>,
    animation_conflict_logged: Option<u32>,
    /// Резервный Next ожидает фактического завершения COM-вызова.
    animation_fallback: Option<OperatorNextFallback>,
    animation_next_seq: u64,
    /// Компактная пользовательская причина, не содержащая COM/request/gen.
    pub(crate) nav_problem: Option<&'static str>,
    visibility_seq: u64,
    visibility_pending: Option<(u64, bool)>,
    visibility_pending_since: Option<Instant>,
    visibility_retry_at: Option<Instant>,
    last_visibility_reassert: Option<Instant>,
    /// Последнее запрошенное направление видимости. При ошибке оно остаётся
    /// намерением для повтора, а не превращается в противоположное действие.
    visibility_target: Option<bool>,
    visibility_request_origin_user: bool,
    visibility_failures: u32,
    visibility_exhausted: bool,
    pub(crate) visibility_confirmed: Option<bool>,
}

impl Default for OperatorRuntime {
    fn default() -> Self {
        Self {
            state: OperatorRuntimeState::Idle,
            visible: true,
            material: None,
            error: None,
            notice: None,
            closed_by_user: false,
            local_muted: true,
            visibility_policy_hidden: false,
            generation: 0,
            opened_at: Instant::now(),
            ppt: None,
            pdf: None,
            image: None,
            video: None,
            closing: None,
            pending_open: None,
            viewport_open: false,
            positioned: false,
            pending_intent: None,
            last_group_target: None,
            catch_up: false,
            catch_up_since: Instant::now(),
            last_video_group: None,
            standalone: false,
            local_target: (1, Some(0)),
            local_total: None,
            standalone_intent: None,
            standalone_pending: VecDeque::new(),
            standalone_wait_since: None,
            last_telemetry_seq: 0,
            telemetry_seen: false,
            native_action_wait_seq: None,
            native_action_wait_baseline: None,
            native_action_wait_since: None,
            physical_arrow_down: (false, false),
            physical_arrow_polled: Instant::now(),
            animation_sha: None,
            animation_map: None,
            animation_slide: None,
            animation_entry_seq: 0,
            animation_expected_steps: None,
            animation_metadata_known: false,
            animation_prefetched: std::collections::BTreeSet::new(),
            animation_com: BTreeMap::new(),
            animation_com_requested: std::collections::BTreeSet::new(),
            animation_com_inflight: None,
            animation_com_seq: 0,
            animation_settle_at: None,
            animation_settled: false,
            animation_wait_slide: None,
            animation_conflict_logged: None,
            animation_fallback: None,
            animation_next_seq: 0,
            nav_problem: None,
            visibility_seq: 0,
            visibility_pending: None,
            visibility_pending_since: None,
            visibility_retry_at: None,
            last_visibility_reassert: None,
            visibility_target: None,
            visibility_request_origin_user: false,
            visibility_failures: 0,
            visibility_exhausted: false,
            visibility_confirmed: None,
        }
    }
}

impl OperatorRuntime {
    pub(crate) fn new(local_muted: bool) -> Self {
        Self {
            local_muted,
            ..Self::default()
        }
    }

    pub(crate) fn has_material(&self) -> bool {
        self.material.is_some()
    }

    pub(crate) fn has_backend(&self) -> bool {
        self.ppt.is_some() || self.pdf.is_some() || self.image.is_some() || self.video.is_some()
    }

    /// PowerPoint COM занят любым операторским runtime, включая групповой,
    /// скрытый, Preparing и незавершённое подтверждённое закрытие. Наличие
    /// текущей позиции standalone здесь намеренно не используется.
    pub(crate) fn ppt_com_busy(&self) -> bool {
        self.ppt.is_some()
            || self.material.as_ref().is_some_and(|material| material.kind == MaterialKind::PowerPoint)
            || self.pending_open.as_ref().is_some_and(|pending| pending.material.kind == MaterialKind::PowerPoint)
            || self.closing.as_ref().is_some_and(|closing| {
                closing.kind == MaterialKind::PowerPoint && !closing.confirmed
            })
    }

    pub(crate) fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    pub(crate) fn owns_ppt(&self, gen: u64) -> bool {
        self.ppt.as_ref().is_some_and(|ppt| ppt.gen == gen)
            || self.closing.as_ref().is_some_and(|closing| {
                closing.generation == gen && closing.wait_ppt
            })
    }

    pub(crate) fn owns_video(&self, gen: u64) -> bool {
        self.video.as_ref().is_some_and(|video| video.gen == gen)
            || self
                .closing
                .as_ref()
                .is_some_and(|closing| closing.video.as_ref().is_some_and(|video| video.gen == gen))
    }

    pub(crate) fn visibility_busy(&self) -> bool {
        self.visibility_pending.is_some()
    }

    pub(crate) fn button_label(&self) -> &'static str {
        if self.state == OperatorRuntimeState::Failed {
            return "Восстановить";
        }
        if self.ppt.is_some() {
            // Для PowerPoint подпись отражает последнее подтверждённое
            // фактическое состояние. Ошибка Hide не должна выдаваться за
            // успешное скрытие и превращать кнопку в «Показать».
            if let Some((_, target)) = self.visibility_pending {
                return if target { "Показать…" } else { "Скрыть…" };
            }
            if let Some(confirmed) = self.visibility_confirmed {
                return if confirmed { "Скрыть" } else { "Показать" };
            }
            if let Some(target) = self.visibility_target {
                return if target { "Показать" } else { "Скрыть" };
            }
        }
        match self.state {
            OperatorRuntimeState::Hidden => "Показать",
            OperatorRuntimeState::Visible | OperatorRuntimeState::Opening => "Скрыть",
            _ if self.closed_by_user => "Открыть у оператора",
            _ => "Открыть у оператора",
        }
    }

    fn next_generation(&mut self) -> u64 {
        // Общий монотонный источник идентификаторов: операторское поколение
        // не должно совпасть с небольшим поколением Classic/предпросмотра,
        // иначе чужое событие COM/видео будет принято за своё.
        self.generation = crate::ui_fleet::next_presentation_id();
        self.generation
    }

    /// Короткая причина для нижней статусной строки. Технические детали
    /// (COM, request_id, generation, Some/None) остаются в журнале и
    /// диагностической панели.
    pub(crate) fn user_problem(&self) -> Option<&'static str> {
        match self.state {
            // Техническая причина и состояние Failed доступны в журнале и
            // диагностике. В рабочей строке не показываем «Окно оператора
            // недоступно»; вмешательство обозначает кнопка «Восстановить».
            OperatorRuntimeState::Failed => None,
            OperatorRuntimeState::Closing if self.error.is_some() => None,
            _ => self.nav_problem,
        }
    }

    fn fits(&self, material: &OperatorMaterial) -> bool {
        self.material.as_ref().is_some_and(|current| {
            current.group_id == material.group_id
                && current.kind == material.kind
                && current.file.sha256.eq_ignore_ascii_case(&material.file.sha256)
                && current.file.size == material.file.size
        })
    }
}

impl App {
    pub(crate) fn operator_runtime_material_key(&mut self) -> Option<OperatorMaterial> {
        let (group_id, active_material, active_kind, active_total) = {
            let active = self.show_control.active()?;
            (
                active.group_id,
                active.material.clone(),
                active.kind?,
                active.total_slides.filter(|total| *total > 0),
            )
        };
        let source = self.recovery_material_item_id.and_then(|id| {
            self.session
                .items
                .iter()
                .find(|item| item.id == id)
                .map(|item| item.src.clone())
        });
        let source = source
            .or_else(|| {
                self.preview_group_source
                    .as_ref()
                    .filter(|source| source.sha256.eq_ignore_ascii_case(&active_material.sha256))
                    .map(|source| source.path.clone())
            })
            .or_else(|| {
                self.recovery_material_source
                    .as_ref()
                    .filter(|source| !source.trim().is_empty())
                    .map(PathBuf::from)
            })?;
        if let Some(item) = self
            .session
            .items
            .iter()
            .find(|item| item.src == source)
        {
            let Some(identity) = self.material_identity.get(item.id, &item.src) else {
                self.material_identity
                    .request(&mut self.preview_worker, item.id, &item.src);
                self.ui.status = "Проверка содержимого материала ещё выполняется".into();
                return None;
            };
            if !identity.sha256.eq_ignore_ascii_case(&active_material.sha256) {
                crate::jlog!(
                    "[OperatorRuntime] MATERIAL_CONTENT_CHANGED item={} expected={} actual={}",
                    item.id,
                    &active_material.sha256[..active_material.sha256.len().min(12)],
                    &identity.sha256[..identity.sha256.len().min(12)]
                );
                self.ui.status = "Содержимое материала изменилось; требуется повторная подготовка".into();
                return None;
            }
        }
        Some(OperatorMaterial {
            group_id,
            standalone: false,
            kind: active_kind,
            file: active_material,
            path: source,
            total_hint: active_total,
        })
    }

    pub(crate) fn operator_runtime_pending_material_sha(&self) -> Option<String> {
        self.operator_runtime
            .pending_open
            .as_ref()
            .map(|pending| pending.material.file.sha256.to_ascii_lowercase())
    }

    /// Самостоятельный показ выбранного материала без Agent и Fleet-сервера.
    /// Это не участник группы и не локальный Classic: используется тот же
    /// оконный operator_runtime с отдельной локальной позицией.
    pub(crate) fn operator_runtime_open_standalone(&mut self, item_id: u64) -> bool {
        if self.mode != fleet::AppMode::Controller {
            return false;
        }
        if !self.cfg.operator_show_material {
            self.ui.status = "Выберите устройства или включите «Запускать материал у оператора»".into();
            jlog!("[OperatorRuntime] OPERATOR_STANDALONE_REJECTED reason=option_disabled");
            return false;
        }
        if self.show_control.active().is_some() {
            self.ui.status =
                "Сначала завершите действующий групповой показ или выберите Agent".into();
            jlog!("[OperatorRuntime] OPERATOR_STANDALONE_REJECTED reason=active_group");
            return false;
        }
        let Some((status, item_name, item_src, item_pages)) = self
            .session
            .items
            .iter()
            .find(|item| item.id == item_id)
            .map(|item| {
                (
                    item.status.clone(),
                    item.name.clone(),
                    item.src.clone(),
                    item.pages,
                )
            })
        else {
            return false;
        };
        if !matches!(status, Status::Ready) {
            self.ui.status = "Материал ещё не готов к показу".into();
            return false;
        }
        let kind = crate::material::MaterialKind::from_name(&item_name)
            .or_else(|| crate::material::MaterialKind::from_path(&item_src));
        let Some(kind) = kind else {
            self.ui.status = "Формат материала не распознан".into();
            return false;
        };
        if !kind.has_remote_runtime() {
            self.ui.status = format!("Формат «{}» пока не поддерживается оператором", kind.label());
            return false;
        }
        if !item_src.is_file() {
            self.ui.status = format!("Файл материала недоступен: {}", item_src.display());
            return false;
        }
        let Some(identity) = self.material_identity.get(item_id, &item_src) else {
            self.material_identity
                .request(&mut self.preview_worker, item_id, &item_src);
            self.thumb_prep.pending_operator_open = Some(item_id);
            self.ui.status = "Проверка содержимого материала ещё выполняется".into();
            jlog!("[OperatorRuntime] OPERATOR_IDENTITY_PENDING item={item_id}");
            return false;
        };
        let total_hint = (kind == MaterialKind::PowerPoint || kind == MaterialKind::Pdf)
            .then(|| {
                u32::try_from(item_pages)
                    .ok()
                    .filter(|pages| *pages > 0)
                    .or_else(|| {
                        self.thumbnail_store
                            .as_ref()
                            .and_then(|store| store.load(&identity.sha256))
                            .map(|manifest| manifest.expected)
                            .filter(|expected| *expected > 0)
                    })
            })
            .flatten();
        let material = OperatorMaterial {
            group_id: 0,
            standalone: true,
            kind,
            file: FileMeta {
                sha256: identity.sha256,
                size: identity.size,
                name: item_name,
            },
            path: item_src.clone(),
            total_hint,
        };
        // Миниатюры PPTX/PDF/изображения готовим через существующий
        // PreviewEngine. Видео использует отдельный кадровый декодер.
        if kind == MaterialKind::Video {
            self.preview_selected = None;
        } else {
            self.preview_selected = Some(item_id);
            self.preview_select_item(item_id);
        }
        jlog!(
            "[OperatorRuntime] OPERATOR_STANDALONE_OPEN item={item_id} format={kind:?} path={}",
            item_src.display()
        );
        let now = Instant::now();
        // Смена материала не отменяет явно выбранную политику Hidden.
        let visible = !(self.operator_runtime.visibility_policy_hidden
            || self.operator_runtime.state == OperatorRuntimeState::Hidden);
        if self.operator_runtime.has_backend()
            || self.operator_runtime.material.is_some()
            || self.operator_runtime.closing.is_some()
        {
            self.operator_runtime.pending_open = Some(PendingOpen {
                material,
                visible,
                foreground: visible,
                requested_at: now,
            });
            if self.operator_runtime.closing.is_none() {
                self.operator_runtime_begin_close("standalone_change", now);
            }
        } else {
            self.operator_runtime_open_material_now(material, visible, visible);
        }
        true
    }

    pub(crate) fn operator_runtime_set_option(&mut self, enabled: bool) {
        if self.cfg.operator_show_material == enabled {
            return;
        }
        self.cfg.operator_show_material = enabled;
        if !enabled {
            self.operator_runtime.pending_open = None;
            if self.operator_runtime.has_backend() || self.operator_runtime.material.is_some() {
                self.operator_runtime_close_material("option_disabled");
            } else if self.operator_runtime.closing.is_none() {
                self.operator_runtime.state = OperatorRuntimeState::Disabled;
            }
        } else if self.show_control.active().is_some() {
            // Явное включение опции снова показывает материал.
            self.operator_runtime.visibility_policy_hidden = false;
            self.operator_runtime_open_current(false);
        } else {
            self.operator_runtime.visibility_policy_hidden = false;
            self.operator_runtime.state = OperatorRuntimeState::Idle;
        }
        jlog!(
            "[OperatorRuntime] OPTION enabled={enabled} active={}",
            self.show_control.active().is_some()
        );
    }

    /// Следующее явное намерение видимости. Для PowerPoint основа — последнее
    /// подтверждённое состояние; при ошибке повторяется то же направление, а не
    /// противоположное. Для PDF/видео/изображения используется политика/state.
    fn operator_runtime_next_visibility_target(&self) -> bool {
        if self.operator_runtime.ppt.is_some() {
            if let Some(confirmed) = self.operator_runtime.visibility_confirmed {
                return !confirmed;
            }
            if let Some(target) = self.operator_runtime.visibility_target {
                return target;
            }
        }
        self.operator_runtime.state == OperatorRuntimeState::Hidden
    }

    fn operator_runtime_request_visibility(&mut self, visible: bool, source: &str) {
        self.operator_runtime.visible = visible;
        self.operator_runtime.visibility_policy_hidden = !visible;
        self.operator_runtime.visibility_target = Some(visible);
        self.operator_runtime.visibility_request_origin_user = true;
        self.operator_runtime.visibility_pending = None;
        self.operator_runtime.visibility_pending_since = None;
        self.operator_runtime.visibility_retry_at = None;
        self.operator_runtime.visibility_failures = 0;
        self.operator_runtime.visibility_exhausted = false;
        self.operator_runtime.last_visibility_reassert = None;
        self.operator_runtime.state = if visible {
            if self.operator_runtime.has_backend() {
                OperatorRuntimeState::Visible
            } else {
                OperatorRuntimeState::Opening
            }
        } else {
            OperatorRuntimeState::Hidden
        };
        self.operator_runtime_apply_visibility(visible);
        // Постановка в очередь не подтверждает результат; подпись успеха
        // появится только после VisibilityConfirmed.
        self.ui.status = if visible {
            "Показ окна оператора…".into()
        } else {
            "Скрытие окна оператора…".into()
        };
        jlog!(
            "[OperatorRuntime] OPERATOR_VISIBILITY_REQUESTED gen={} visible={} source={source}",
            self.operator_runtime.generation,
            visible
        );
    }

    pub(crate) fn operator_runtime_toggle_visibility(&mut self) {
        if self.show_control.active().is_none()
            && self.operator_runtime.standalone
            && matches!(
                self.operator_runtime.state,
                OperatorRuntimeState::Visible
                    | OperatorRuntimeState::Opening
                    | OperatorRuntimeState::Hidden
            )
        {
            let visible = self.operator_runtime_next_visibility_target();
            self.operator_runtime_request_visibility(visible, "standalone_button");
            return;
        }
        if self.show_control.active().is_none() {
            if self.operator_runtime.closing.is_some()
                || self.operator_runtime.has_backend()
                || self.operator_runtime.material.is_some()
            {
                // Явное восстановление/очистка застрявшего локального runtime
                // после завершения группы. Новый материал не открывается.
                self.operator_runtime_restore_lost();
            } else {
                self.ui.status = "Нет активного материала для операторского окна".into();
            }
            return;
        }
        if !self.cfg.operator_show_material && self.operator_runtime.material.is_none() {
            self.ui.status = "Сначала включите «Запускать материал у оператора»".into();
            return;
        }
        match self.operator_runtime.state {
            OperatorRuntimeState::Visible | OperatorRuntimeState::Opening | OperatorRuntimeState::Hidden => {
                let visible = self.operator_runtime_next_visibility_target();
                self.operator_runtime_request_visibility(visible, "group_button");
                if visible {
                    self.operator_runtime_check_lost_window();
                }
            }
            OperatorRuntimeState::Failed
            | OperatorRuntimeState::Idle
            | OperatorRuntimeState::Closing => {
                if self.show_control.active().is_some() {
                    if self.operator_runtime.closing.is_some() {
                        self.operator_runtime_restore_lost();
                    } else {
                        self.operator_runtime_open_current(true);
                    }
                } else {
                    self.ui.status = "Нет активного материала для операторского окна".into();
                }
            }
            OperatorRuntimeState::Disabled => {
                self.ui.status = "Операторский runtime выключен".into();
            }
        }
    }

    /// Открыть материал текущей группы в операторском окне. Вызывается при
    /// запуске новой группы и по явному действию оператора. Recovery этот путь
    /// не использует.
    pub(crate) fn operator_runtime_open_current(&mut self, foreground: bool) {
        if !self.cfg.operator_show_material {
            return;
        }
        let Some(material) = self.operator_runtime_material_key() else {
            // Идентичность содержимого может ещё вычисляться worker'ом.
            // Не выдаём это за окончательную ошибку и не блокируем GUI.
            self.operator_runtime.error = None;
            if self.operator_runtime.state != OperatorRuntimeState::Visible
                && self.operator_runtime.state != OperatorRuntimeState::Hidden
            {
                self.operator_runtime.state = OperatorRuntimeState::Opening;
            }
            return;
        };
        if self.operator_runtime.fits(&material)
            && self.operator_runtime.has_backend()
            && self.operator_runtime.state.is_open()
            && self.operator_runtime.closing.is_none()
        {
            if foreground {
                self.operator_runtime.visible = true;
                self.operator_runtime_apply_visibility(true);
            }
            return;
        }
        // Политика видимости переживает смену материала: намеренно скрытое
        // окно не должно неожиданно появиться с новым материалом.
        let previous_hidden = self.operator_runtime.visibility_policy_hidden
            || self.operator_runtime.state == OperatorRuntimeState::Hidden
            || (!self.operator_runtime.visible && self.operator_runtime.has_material());
        let visible = foreground || !previous_hidden;
        let now = Instant::now();
        if self.operator_runtime.has_backend()
            || self.operator_runtime.material.is_some()
            || self.operator_runtime.closing.is_some()
        {
            let superseded = self.operator_runtime.pending_open.is_some();
            self.operator_runtime.pending_open = Some(PendingOpen {
                material,
                visible,
                foreground,
                requested_at: now,
            });
            jlog!(
                "[OperatorRuntime] {} action=open",
                if superseded {
                    "OPERATOR_OPEN_SUPERSEDED"
                } else {
                    "OPERATOR_OPEN_DEFERRED"
                }
            );
            if self.operator_runtime.closing.is_none() {
                self.operator_runtime_begin_close("material_change", now);
            }
            return;
        }
        self.operator_runtime_open_material_now(material, visible, foreground);
    }

    /// Открыть материал немедленно. Вызывается только когда подтверждённое
    /// освобождение предыдущего runtime уже получено (или его не было).
    fn operator_runtime_open_material_now(
        &mut self,
        material: OperatorMaterial,
        visible: bool,
        _foreground: bool,
    ) {
        if self.operator_runtime.closing.is_some() {
            self.operator_runtime.pending_open = Some(PendingOpen {
                material,
                visible,
                foreground: _foreground,
                requested_at: Instant::now(),
            });
            jlog!("[OperatorRuntime] OPERATOR_OPEN_DEFERRED reason=closing");
            return;
        }
        match std::fs::metadata(&material.path) {
            Ok(meta) if material.file.size == 0 || meta.len() == material.file.size => {}
            Ok(_) => {
                self.operator_runtime.pending_open = None;
                self.operator_runtime.state = OperatorRuntimeState::Failed;
                self.operator_runtime.error =
                    Some("размер локального файла не совпадает с проверенным материалом".into());
                return;
            }
            Err(error) => {
                self.operator_runtime.pending_open = None;
                self.operator_runtime.state = OperatorRuntimeState::Failed;
                self.operator_runtime.error =
                    Some(format!("локальный материал недоступен: {error}"));
                return;
            }
        }
        self.operator_runtime.pending_open = None;
        let gen = self.operator_runtime.next_generation();
        self.operator_runtime.material = Some(material.clone());
        self.operator_runtime.error = None;
        self.operator_runtime.notice = None;
        self.operator_runtime.closed_by_user = false;
        self.operator_runtime.visible = visible;
        self.operator_runtime.visibility_policy_hidden = !visible;
        self.operator_runtime.positioned = false;
        self.operator_runtime.viewport_open = false;
        self.operator_runtime.opened_at = Instant::now();
        self.operator_runtime.state = OperatorRuntimeState::Opening;
        self.operator_runtime.last_group_target = None;
        self.operator_runtime.last_video_group = None;
        self.operator_runtime.pending_intent = None;
        self.operator_runtime.catch_up = material.kind == MaterialKind::PowerPoint;
        self.operator_runtime.catch_up_since = Instant::now();
        self.operator_runtime.standalone = material.standalone;
        self.operator_runtime.local_target = (1, Some(0));
        self.operator_runtime.local_total = material.total_hint.or_else(|| {
            matches!(material.kind, MaterialKind::Image | MaterialKind::Video).then_some(1)
        });
        self.operator_runtime.standalone_intent = None;
        self.operator_runtime.standalone_pending.clear();
        self.operator_runtime.standalone_wait_since = None;
        self.operator_runtime.nav_problem = None;
        self.operator_runtime.last_telemetry_seq = 0;
        self.operator_runtime.telemetry_seen = false;
        self.operator_runtime.animation_sha = None;
        self.operator_runtime.animation_map = None;
        self.operator_runtime.animation_slide = None;
        self.operator_runtime.animation_entry_seq = 0;
        self.operator_runtime.animation_expected_steps = None;
        self.operator_runtime.animation_metadata_known = false;
        self.operator_runtime.animation_prefetched.clear();
        self.operator_runtime.animation_com.clear();
        self.operator_runtime.animation_com_requested.clear();
        self.operator_runtime.animation_com_inflight = None;
        self.operator_runtime.animation_com_seq = 0;
        self.operator_runtime.animation_settle_at = None;
        self.operator_runtime.animation_settled = true;
        self.operator_runtime.animation_wait_slide = None;
        self.operator_runtime.animation_conflict_logged = None;
        self.operator_runtime.animation_fallback = None;
        self.operator_runtime.animation_next_seq = 0;
        self.operator_runtime.visibility_pending = None;
        self.operator_runtime.visibility_pending_since = None;
        self.operator_runtime.visibility_retry_at = None;
        self.operator_runtime.last_visibility_reassert = None;
        self.operator_runtime.visibility_target = None;
        self.operator_runtime.visibility_request_origin_user = false;
        self.operator_runtime.visibility_failures = 0;
        self.operator_runtime.visibility_exhausted = false;
        self.operator_runtime.visibility_confirmed = None;
        jlog!(
            "[OperatorRuntime] OPERATOR_RUNTIME_OPEN format={:?} group={} sha={} path={}",
            material.kind,
            material.group_id,
            material.file.sha256,
            material.path.display()
        );
        let result = match material.kind {
            MaterialKind::PowerPoint => self.operator_runtime_open_ppt(gen, &material),
            MaterialKind::Pdf => self.operator_runtime_open_pdf(gen, &material),
            MaterialKind::Image => self.operator_runtime_open_image(gen, &material),
            MaterialKind::Video => self.operator_runtime_open_video(gen, &material),
            MaterialKind::Audio => Err("аудио пока не поддерживается операторским окном".into()),
        };
        if let Err(error) = result {
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some(error.clone());
            self.ui.status = "Операторское окно не открылось".into();
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED reason={error}");
        }
    }

    /// Начать неблокирующее закрытие текущего runtime. Старый backend
    /// переносится в `closing`; новый материал не открывается до подтверждения.
    fn operator_runtime_begin_close(&mut self, reason: &str, now: Instant) {
        if self.operator_runtime.closing.is_some() {
            return;
        }
        let had_material = self.operator_runtime.material.is_some();
        let had_backend = self.operator_runtime.has_backend();
        if !had_material && !had_backend {
            self.operator_runtime.state = if self.cfg.operator_show_material {
                OperatorRuntimeState::Idle
            } else {
                OperatorRuntimeState::Disabled
            };
            return;
        }
        let generation = self.operator_runtime.generation;
        // Закрытие отменяет принятые, но ещё не выполненные навигационные
        // намерения; команды не должны уходить в закрываемый SlideShowView.
        self.operator_runtime.standalone_pending.clear();
        self.operator_runtime.standalone_wait_since = None;
        self.operator_runtime.standalone_intent = None;
        self.operator_runtime.animation_wait_slide = None;
        self.operator_runtime.animation_settle_at = None;
        self.operator_runtime.animation_fallback = None;
        let kind = self
            .operator_runtime
            .material
            .as_ref()
            .map(|material| material.kind)
            .unwrap_or(MaterialKind::PowerPoint);
        let mut closing = OperatorClosing {
            generation,
            kind,
            started: now,
            deadline: now + OPERATOR_RELEASE_TIMEOUT,
            done: None,
            wait_ppt: false,
            reason: reason.into(),
            path: None,
            doc_name: String::new(),
            pdf: None,
            video: None,
            confirmed: false,
        };
        if let Some(ppt) = self.operator_runtime.ppt.take() {
            closing.wait_ppt = true;
            closing.path = Some(ppt.path.clone());
            closing.doc_name = ppt.doc_name.clone();
            if ppt.gen != 0 {
                let _ = self.ppt.host.close_generation(ppt.gen);
            }
        }
        if let Some(mut pdf) = self.operator_runtime.pdf.take() {
            let request = pdf.request_seq.wrapping_add(1).max(1);
            let _ = pdf.preview.close(pdf.gen, request);
            closing.done = pdf.preview.stop_async();
            closing.pdf = Some(pdf);
        }
        self.operator_runtime.image = None;
        if let Some(mut video) = self.operator_runtime.video.take() {
            closing.done = video.player.stop_async();
            closing.video = Some(video);
        }
        if self.operator_runtime.viewport_open {
            self.ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of("operator_material"),
                egui::ViewportCommand::Close,
            );
            self.operator_runtime.viewport_open = false;
        }
        self.operator_runtime.material = None;
        self.operator_runtime.pending_intent = None;
        self.operator_runtime.last_group_target = None;
        self.operator_runtime.last_video_group = None;
        self.operator_runtime.catch_up = false;
        self.operator_runtime.standalone = false;
        self.operator_runtime.standalone_intent = None;
        self.operator_runtime.standalone_pending.clear();
        self.operator_runtime.standalone_wait_since = None;
        self.operator_runtime.nav_problem = None;
        self.operator_runtime.animation_fallback = None;
        self.operator_runtime.closing = Some(closing);        self.operator_runtime.state = OperatorRuntimeState::Closing;
        self.operator_runtime.visible = true;
        jlog!(
            "[OperatorRuntime] OPERATOR_RUNTIME_CLOSE_REQUESTED reason={reason} gen={generation} format={kind:?}"
        );
    }

    /// Проверить подтверждение освобождения предыдущего runtime и, если оно
    /// получено, открыть только последний ожидающий материал.
    fn operator_runtime_poll_release(&mut self, now: Instant) {
        let Some(closing) = self.operator_runtime.closing.as_mut() else { return };
        // Завершающийся PDF worker может сам подтвердить Closed раньше, чем
        // придёт сигнал done. Не выдаём тайм-аут за освобождение, но и не
        // теряем фактическое подтверждение.
        if let Some(pdf) = closing.pdf.as_mut() {
            for event in pdf.preview.poll() {
                if matches!(
                    event,
                    pdf_preview::PdfPreviewEvent::Closed {
                        generation,
                        result: Ok(()),
                        ..
                    } if generation == closing.generation
                ) {
                    closing.confirmed = true;
                }
            }
        }
        let gen = closing.generation;
        let wait_ppt = closing.wait_ppt;
        let waited_ms = now.duration_since(closing.started).as_millis();
        let close_reason = closing.reason.clone();
        let poll = if closing.confirmed {
            ReleasePoll::Confirmed
        } else {
            operator_release_poll(
                closing.done.as_ref(),
                wait_ppt,
                closing.deadline,
                now,
            )
        };
        if poll == ReleasePoll::Confirmed {
            self.operator_runtime.closing = None;
            self.operator_runtime.state = if self.cfg.operator_show_material {
                OperatorRuntimeState::Idle
            } else {
                OperatorRuntimeState::Disabled
            };
            // Активный показ освобождён: предпросмотр снова откроет свой
            // документ, сохраняя готовые миниатюры и текстуры.
            let _ = self.preview.rebind_document_for_active_show();
            jlog!(
                "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_CONFIRMED gen={gen} waited_ms={waited_ms} reason={close_reason}"
            );
            self.operator_runtime_open_pending_after_release();
            return;
        }
        if let ReleasePoll::Failed(reason) = poll {
            let first = self.operator_runtime.state != OperatorRuntimeState::Failed;
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some(reason.clone());
            if first {
                jlog!(
                    "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_TIMEOUT gen={gen} waited_ms={waited_ms} close_reason={close_reason} reason={reason}"
                );
            }
        }
    }

    fn operator_runtime_open_pending_after_release(&mut self) {
        let Some(pending) = self.operator_runtime.pending_open.take() else {
            return;
        };
        if !self.cfg.operator_show_material {
            self.operator_runtime.state = OperatorRuntimeState::Disabled;
            return;
        }
        if self.operator_runtime.closing.is_some() {
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            return;
        }
        if !pending.material.standalone {
            let Some(active) = self.show_control.active() else {
                self.operator_runtime.state = OperatorRuntimeState::Idle;
                return;
            };
            if pending.material.group_id != active.group_id
                || !pending
                    .material
                    .file
                    .sha256
                    .eq_ignore_ascii_case(&active.material.sha256)
            {
                self.operator_runtime.state = OperatorRuntimeState::Idle;
                return;
            }
        }
        jlog!(
            "[OperatorRuntime] OPERATOR_OPEN_RESUMED waited_ms={}",
            pending.requested_at.elapsed().as_millis()
        );
        self.operator_runtime_open_material_now(
            pending.material,
            pending.visible,
            pending.foreground,
        );
    }

    fn operator_runtime_open_ppt(
        &mut self,
        gen: u64,
        material: &OperatorMaterial,
    ) -> Result<(), String> {
        if self
            .session
            .show
            .as_ref()
            .is_some_and(|show| matches!(show.kind, ShowKind::Ppt(_)))
        {
            return Err(
                "локальный Classic PowerPoint уже использует COM; завершите его перед операторским окном"
                    .into(),
            );
        }
        if !material.path.is_file() {
            return Err(format!("файл не найден: {}", material.path.display()));
        }
        if let Ok(meta) = std::fs::metadata(&material.path) {
            if material.file.size != 0 && meta.len() != material.file.size {
                return Err("размер локального файла не совпадает с проверенным материалом".into());
            }
        }
        self.thumbnail_prep_pause_ppt_for_main_show();
        self.ppt
            .host
            .open_operator(
                gen,
                &material.path,
                true,
                "",
                None,
                0,
                &material.file.sha256,
            )
            .map_err(|error| format!("PowerPoint: {error}"))?;
        // Собственный документ предпросмотра закрыт перед Open. Готовые
        // миниатюры и текстуры сохраняются, но движок должен заново
        // привязаться к активному показу по подтверждённому SHA-256.
        if self.preview.rebind_document_for_active_show() {
            jlog!(
                "[OperatorRuntime] PREVIEW_REBIND_FOR_ACTIVE_SHOW gen={gen} sha={}",
                &material.file.sha256[..material.file.sha256.len().min(12)]
            );
        }
        self.operator_runtime.ppt = Some(OperatorPpt {
            gen,
            hwnd: 0,
            total: None,
            slide: None,
            click: None,
            click_count: None,
            ready: false,
            desired: None,
            queued: VecDeque::new(),
            pending_unknown: None,
            unknown_since: None,
            in_flight: None,
            request_seq: 0,
            no_progress: 0,
            retry_at: None,
            animation_slide: None,
            previous_slide: None,
            correction_started: None,
            last_forward_at: None,
            best_distance: None,
            corrections: 0,
            suppressed: None,
            path: material.path.clone(),
            doc_name: material
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string(),
            suppress_until: Instant::now(),
            last_observed: None,
            observed_since: Instant::now(),
            blocked_notice_at: None,
            blocked_position: None,
            intent_sent_for: None,
        native_action_inflight: None,
        });
        Ok(())
    }

    fn operator_runtime_open_pdf(
        &mut self,
        gen: u64,
        material: &OperatorMaterial,
    ) -> Result<(), String> {
        if !material.path.is_file() {
            return Err(format!("файл не найден: {}", material.path.display()));
        }
        let engine = self.render.engine.engine().as_str();
        let mut preview = pdf_preview::PdfPreview::new(engine);
        preview.open(gen, 1, material.path.clone())?;
        self.operator_runtime.pdf = Some(OperatorPdf {
            gen,
            request_seq: 1,
            preview,
            total: None,
            page: 1,
            page_size: None,
            rendered: None,
            texture: None,
            requested: None,
            last_render_request: None,
        });
        Ok(())
    }

    fn operator_runtime_open_image(
        &mut self,
        gen: u64,
        material: &OperatorMaterial,
    ) -> Result<(), String> {
        if !material.path.is_file() {
            return Err(format!("файл не найден: {}", material.path.display()));
        }
        let path = material.path.clone();
        let max_side = self.ctx.input(|input| input.max_texture_side) as u32;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("operator-image".into())
            .spawn(move || {
                let _ = tx.send(background::load_static_file(&path, max_side));
            })
            .map_err(|error| format!("не удалось запустить декодирование изображения: {error}"))?;
        self.operator_runtime.image = Some(OperatorImage {
            gen,
            decoded: None,
            texture: None,
            rx: Some(rx),
        });
        Ok(())
    }

    fn operator_runtime_open_video(
        &mut self,
        gen: u64,
        material: &OperatorMaterial,
    ) -> Result<(), String> {
        if !material.path.is_file() {
            return Err(format!("файл не найден: {}", material.path.display()));
        }
        let muted = self.cfg.operator_local_muted;
        let (tx, ctx) = (self.bus.tx.clone(), self.ctx.clone());
        let player = video::Video::start_operator(&material.path, None, muted, move |event| {
            let _ = tx.send(Out::Video { gen, ev: event });
            ctx.request_repaint();
        });
        let desired = self.operator_runtime_group_video_state();
        self.operator_runtime.video = Some(OperatorVideo {
            gen,
            player,
            hwnd: None,
            phase: VideoPhase::Preparing,
            position: None,
            duration: None,
            desired_after_ready: desired,
            pending_control: None,
            muted_desired: muted,
            muted_confirmed: None,
        });
        Ok(())
    }

    pub(crate) fn operator_runtime_close_material(&mut self, reason: &str) {
        let now = Instant::now();
        self.operator_runtime.pending_open = None;
        if self.operator_runtime.has_backend() || self.operator_runtime.material.is_some() {
            self.operator_runtime_begin_close(reason, now);
        } else if self.operator_runtime.closing.is_none() {
            self.operator_runtime.state = if self.cfg.operator_show_material {
                OperatorRuntimeState::Idle
            } else {
                OperatorRuntimeState::Disabled
            };
        }
        // Освобождение уже начатого runtime не отменяется повторным Close.
    }

    /// Штатное завершение текущего материала группы или Force Finish.
    /// Ошибка локального окна не задерживает закрытие Agent.
    pub(crate) fn operator_runtime_close_for_group(&mut self, group_id: u64) {
        let belongs = self
            .operator_runtime
            .material
            .as_ref()
            .is_some_and(|material| material.group_id == group_id);
        if belongs
            || self.show_control.active().is_none()
            || self.operator_runtime.closing.is_some()
        {
            self.operator_runtime_close_material("group_close");
        }
    }

    pub(crate) fn operator_runtime_apply_visibility(&mut self, foreground: bool) {
        if matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Closing
                | OperatorRuntimeState::Idle
                | OperatorRuntimeState::Disabled
        ) {
            return;
        }
        if self.operator_runtime.visibility_pending.is_some() {
            // Не наслаиваем новые ShowWindow/Hide на неподтверждённую
            // операцию; повторная сверка выполнится после подтверждения.
            return;
        }
        if self.operator_runtime.visibility_exhausted {
            // Серия безрезультатных обнаружений исчерпана. Ждём явного
            // действия, WindowChanged/Ready или нового поколения.
            return;
        }
        let visible = self.operator_runtime.visible;
        self.operator_runtime.visibility_target = Some(visible);
        let mut lost = None;
        let mut requested = None;
        if let Some(ppt) = self.operator_runtime.ppt.as_ref() {
            // Даже если HWND ещё не подтверждён, COM worker может выполнить
            // ограниченный поиск актуального SlideShowWindow. Это не подставляет
            // сохранённый managed_hwnd как готовое доказательство.
            self.operator_runtime.visibility_seq = self
                .operator_runtime
                .visibility_seq
                .wrapping_add(1)
                .max(1);
            let request_id = self.operator_runtime.visibility_seq;
            match self.ppt.host.operator_visibility(
                ppt.gen,
                request_id,
                visible,
                foreground,
            ) {
                Ok(()) => requested = Some((request_id, visible)),
                Err(error) => lost = Some((ppt.gen, error)),
            }
        }
        if let Some(request) = requested {
            self.operator_runtime.visibility_pending = Some(request);
            self.operator_runtime.visibility_pending_since = Some(Instant::now());
        }
        if let Some((gen, error)) = lost {
            // Неподтверждённая операция видимости сама по себе не доказывает
            // потерю документа. Failed допустим только при явно исчезнувшем
            // ранее подтверждённом HWND; неизвестный/нулевой HWND оставляет
            // runtime в Opening и ограниченную повторную сверку.
            let window_lost = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                ppt.hwnd != 0 && !ppt::slideshow_window_valid(ppt.hwnd)
            });
            if window_lost {
                self.set_operator_window_lost(
                    gen,
                    &format!("окно PowerPoint действительно потеряно: {error}"),
                );
            } else {
                self.operator_runtime.visibility_failures =
                    self.operator_runtime.visibility_failures.saturating_add(1);
                let failures = self.operator_runtime.visibility_failures;
                let backoff = visibility_backoff(failures);
                self.operator_runtime.error =
                    Some(format!("операция видимости не подтверждена: {error}"));
                if !self.operator_runtime.visibility_request_origin_user {
                    self.operator_runtime.visibility_target = None;
                }
                self.operator_runtime.visibility_retry_at = Some(Instant::now() + backoff);
                self.operator_runtime.visibility_confirmed = None;
                if failures >= OPERATOR_VISIBILITY_MAX_FAILURES {
                    self.operator_runtime.visibility_exhausted = true;
                    jlog!(
                        "[OperatorRuntime] OPERATOR_VISIBILITY_EXHAUSTED gen={gen} hwnd={:#x} desired={} failures={failures} reason={error}",
                        self.operator_runtime.ppt.as_ref().map_or(0, |ppt| ppt.hwnd),
                        visible
                    );
                } else {
                    jlog!(
                        "[OperatorRuntime] OPERATOR_VISIBILITY_UNCONFIRMED gen={gen} hwnd={:#x} desired={} failures={failures} backoff_ms={} reason={error}",
                        self.operator_runtime.ppt.as_ref().map_or(0, |ppt| ppt.hwnd),
                        visible,
                        backoff.as_millis()
                    );
                }
            }
        }
        if let Some(video) = self.operator_runtime.video.as_ref() {
            video.player.set_visible(visible);
        }
        if self.operator_runtime.viewport_open
            && self.operator_runtime.material.as_ref().is_some_and(|material| {
                matches!(material.kind, MaterialKind::Pdf | MaterialKind::Image)
            })
        {
            self.ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of("operator_material"),
                egui::ViewportCommand::Visible(visible),
            );
        }
        if matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Visible | OperatorRuntimeState::Hidden
        ) {
            self.ctx.request_repaint();
        }
    }

    fn operator_runtime_check_lost_window(&mut self) {
        let gen = self.operator_runtime.generation;
        let managed = self.ppt.host.managed_hwnd();
        let mut update = None;
        let lost = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
            if managed != 0
                && managed != ppt.hwnd
                && ppt::slideshow_window_valid(managed)
            {
                update = Some(managed);
            }
            ppt.hwnd != 0 && !ppt::slideshow_window_valid(ppt.hwnd)
        });
        if let Some(hwnd) = update {
            if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                ppt.hwnd = hwnd;
            }
            self.operator_runtime.visibility_pending = None;
            self.operator_runtime.visibility_pending_since = None;
            self.operator_runtime.visibility_failures = 0;
            self.operator_runtime.visibility_exhausted = false;
            self.operator_runtime.visibility_retry_at = None;
            self.operator_runtime.visibility_confirmed = None;
        }
        if lost {
            self.set_operator_window_lost(gen, "окно PowerPoint действительно потеряно");
        }
    }

    /// Незавершённая операция видимости не должна навсегда блокировать
    /// кнопку. Timeout не считается успехом: это такая же неподтверждённая
    /// попытка с ограниченным backoff.
    fn operator_runtime_poll_visibility(&mut self, now: Instant) {
        let Some(since) = self.operator_runtime.visibility_pending_since else {
            return;
        };
        if now.saturating_duration_since(since) < OPERATOR_PPT_REQUEST_TIMEOUT {
            return;
        }
        self.operator_runtime.visibility_pending = None;
        self.operator_runtime.visibility_pending_since = None;
        self.operator_runtime.visibility_confirmed = None;
        self.operator_runtime.visibility_failures =
            self.operator_runtime.visibility_failures.saturating_add(1);
        let failures = self.operator_runtime.visibility_failures;
        let backoff = visibility_backoff(failures);
        self.operator_runtime.visibility_retry_at = Some(now + backoff);
        if failures >= OPERATOR_VISIBILITY_MAX_FAILURES {
            self.operator_runtime.visibility_exhausted = true;
            jlog!(
                "[OperatorRuntime] OPERATOR_VISIBILITY_EXHAUSTED gen={} reason=timeout failures={failures}",
                self.operator_runtime.generation
            );
        } else {
            jlog!(
                "[OperatorRuntime] OPERATOR_VISIBILITY_UNCONFIRMED gen={} reason=timeout failures={failures} backoff_ms={}",
                self.operator_runtime.generation,
                backoff.as_millis()
            );
        }
    }

    /// Ограниченная идемпотентная сверка желаемой видимости. Нужна потому,
    /// что PowerPoint может вернуть окно на экран после навигационной
    /// COM-команды. Не выполняется каждый кадр и не создаёт второй механизм
    /// управления окном.
    fn operator_runtime_visibility_guard(&mut self, now: Instant) {
        if !matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Visible
                | OperatorRuntimeState::Hidden
                | OperatorRuntimeState::Opening
        ) || self.operator_runtime.ppt.is_none()
            || self.operator_runtime.visibility_pending.is_some()
            || self.operator_runtime.visibility_exhausted
        {
            return;
        }
        if self.operator_runtime.visibility_retry_at.is_some_and(|at| now < at) {
            return;
        }
        if self.operator_runtime.visible
            && self
                .operator_runtime
                .visibility_confirmed
                .is_some_and(|confirmed| confirmed)
        {
            return;
        }
        if self
            .operator_runtime
            .last_visibility_reassert
            .is_some_and(|last| now.saturating_duration_since(last) < OPERATOR_VISIBILITY_RECHECK)
        {
            return;
        }
        self.operator_runtime.last_visibility_reassert = Some(now);
        if !self.operator_runtime.visible {
            // Пока окно действительно скрыто, не отправляем повторный Hide.
            // Проверка только читает IsWindowVisible; ShowWindow выполняется
            // лишь если PowerPoint снова показал окно.
            let still_hidden = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                ppt.hwnd != 0 && !ppt::slideshow_window_visible(ppt.hwnd)
            });
            if still_hidden {
                return;
            }
        }
        self.operator_runtime.visibility_retry_at = None;
        self.operator_runtime_apply_visibility(false);
    }

    fn set_operator_window_lost(&mut self, gen: u64, reason: &str) {
        if self.operator_runtime.owns_ppt(gen) {
            if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                ppt.hwnd = 0;
                ppt.desired = None;
                ppt.in_flight = None;
                ppt.queued.clear();
            }
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some(reason.into());
            jlog!("[OperatorRuntime] OPERATOR_WINDOW_LOST gen={gen} reason={reason}");
        }
    }

    pub(crate) fn operator_runtime_restore_lost(&mut self) {
        if !self.cfg.operator_show_material {
            return;
        }
        if self.show_control.active().is_none()
            && self.operator_runtime.closing.is_none()
            && !(self.operator_runtime.standalone && self.operator_runtime.material.is_some())
        {
            return;
        }
        if self.operator_runtime.state == OperatorRuntimeState::Hidden {
            // Намеренно скрытое окно не раскрываем восстановлением Agent.
            return;
        }
        if let Some(closing) = self.operator_runtime.closing.as_mut() {
            if closing.wait_ppt && closing.path.is_some() {
                let path = closing.path.clone().expect("checked");
                let gen = closing.generation;
                self.operator_runtime.state = OperatorRuntimeState::Closing;
                self.operator_runtime.error = None;
                if let Err(error) = self.ppt.host.recover_generation(gen, &path) {
                    self.operator_runtime.state = OperatorRuntimeState::Failed;
                    self.operator_runtime.error =
                        Some(format!("восстановление PowerPoint не запущено: {error}"));
                } else {
                    jlog!("[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_RETRY gen={gen}");
                }
                return;
            }
            // Явное «Восстановить» не является подтверждением освобождения.
            // Повторно просим worker остановиться, но сохраняем closing,
            // done-receiver и backend под контролем до фактического Closed.
            let gen = closing.generation;
            let mut retried = false;
            if let Some(pdf) = closing.pdf.as_mut() {
                let request = pdf.request_seq.wrapping_add(1).max(1);
                let _ = pdf.preview.close(pdf.gen, request);
                retried = true;
            }
            if let Some(video) = closing.video.as_ref() {
                video.player.stop();
                retried = true;
            }
            if self.operator_runtime.state == OperatorRuntimeState::Failed {
                self.operator_runtime.state = OperatorRuntimeState::Closing;
                self.operator_runtime.error = None;
            }
            self.operator_runtime.notice = Some(
                "Освобождение прежнего операторского worker ещё не подтверждено; повторный запуск отложен"
                    .into(),
            );
            jlog!(
                "[OperatorRuntime] OPERATOR_RELEASE_STILL_PENDING gen={gen} retry_requested={retried}"
            );
            return;
        }
        if self.operator_runtime.state == OperatorRuntimeState::Failed {
            if self.show_control.active().is_some() {
                self.operator_runtime_open_current(false);
            } else if self.operator_runtime.standalone {
                if let Some(material) = self.operator_runtime.material.clone() {
                    let now = Instant::now();
                    self.operator_runtime.pending_open = Some(PendingOpen {
                        material,
                        visible: self.operator_runtime.visible,
                        foreground: false,
                        requested_at: now,
                    });
                    if self.operator_runtime.has_backend() || self.operator_runtime.closing.is_some()
                    {
                        self.operator_runtime_begin_close("standalone_restore", now);
                    } else {
                        self.operator_runtime_open_pending_after_release();
                    }
                }
            }
        }
    }

    pub(crate) fn operator_runtime_tick(&mut self, now: Instant) {
        if self.mode != fleet::AppMode::Controller {
            if self.operator_runtime.has_backend()
                || self.operator_runtime.material.is_some()
                || self.operator_runtime.pending_open.is_some()
            {
                self.operator_runtime_close_material("agent_mode");
            }
            self.operator_runtime_poll_release(now);
            if self.operator_runtime.closing.is_none() {
                self.operator_runtime.state = OperatorRuntimeState::Disabled;
            }
            return;
        }
        if !self.cfg.operator_show_material {
            if self.operator_runtime.has_backend()
                || self.operator_runtime.material.is_some()
                || self.operator_runtime.pending_open.is_some()
            {
                self.operator_runtime_close_material("option_disabled");
            }
            self.operator_runtime.pending_open = None;
            self.operator_runtime_poll_release(now);
            if self.operator_runtime.closing.is_none() {
                self.operator_runtime.state = OperatorRuntimeState::Disabled;
            }
            return;
        }
        if self.operator_runtime.state == OperatorRuntimeState::Disabled {
            self.operator_runtime.state = OperatorRuntimeState::Idle;
        }
        self.operator_runtime_poll_release(now);
        self.operator_runtime_poll_pdf();
        self.operator_runtime_poll_image();
        if self.operator_runtime.closing.is_some() {
            self.ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        self.operator_runtime_poll_visibility(now);
        let current_slide = self.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.slide);
        self.operator_runtime_refresh_animation_metadata(current_slide, now);
        self.operator_runtime_visibility_guard(now);
        if self.operator_runtime.state == OperatorRuntimeState::Opening
            && now.duration_since(self.operator_runtime.opened_at) > OPERATOR_OPEN_TIMEOUT
            && !self
                .operator_runtime
                .ppt
                .as_ref()
                .is_some_and(|ppt| ppt.ready)
        {
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some("операторское окно не подтвердило готовность".into());
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED reason=open_timeout");
        }
        let Some(active) = self.show_control.active() else {
            // Самостоятельный показ не зависит от ActiveShow и Fleet-сервера.
            if self.operator_runtime.standalone || self.operator_runtime.closing.is_some() {
                self.operator_runtime_poll_release(now);
                if self.operator_runtime.closing.is_some() {
                    self.ctx.request_repaint_after(Duration::from_millis(250));
                    return;
                }
                if self.operator_runtime.standalone
                    && self.operator_runtime.material.is_some()
                {
                    self.operator_runtime_poll_pdf();
                    self.operator_runtime_poll_image();
                    self.operator_runtime_poll_ppt(now);
                    self.operator_runtime_standalone_refresh(now);
                    if self.operator_runtime.state.is_open() {
                        self.ctx.request_repaint_after(Duration::from_millis(250));
                    }
                } else if self.operator_runtime.state != OperatorRuntimeState::Disabled {
                    self.operator_runtime.state = OperatorRuntimeState::Idle;
                }
                return;
            }
            if self.operator_runtime.has_backend()
                || self.operator_runtime.material.is_some()
                || self.operator_runtime.pending_open.is_some()
            {
                self.operator_runtime_close_material("no_active_group");
            }
            self.operator_runtime_poll_release(now);
            if self.operator_runtime.closing.is_none() {
                self.operator_runtime.state = OperatorRuntimeState::Idle;
            }
            return;
        };
        let group_id = active.group_id;
        if self.operator_runtime.standalone
            || self
                .operator_runtime
                .material
                .as_ref()
                .is_some_and(|material| material.group_id != group_id)
        {
            self.operator_runtime_close_material("group_changed");
            if self.operator_runtime.pending_open.is_none() {
                self.operator_runtime_open_current(false);
            }
            return;
        }
        if self.operator_runtime.closing.is_some() || self.operator_runtime.material.is_none() {
            return;
        }
        self.operator_runtime_poll_ppt(now);
        if self
            .operator_runtime
            .native_action_wait_since
            .is_some_and(|since| now.saturating_duration_since(since) >= Duration::from_millis(2500))
        {
            self.operator_runtime.native_action_wait_seq = None;
            self.operator_runtime.native_action_wait_baseline = None;
            self.operator_runtime.native_action_wait_since = None;
            self.operator_runtime.pending_intent = None;
            if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                ppt.intent_sent_for = ppt
                    .slide
                    .map(|slide| (slide, operator_ppt_click(ppt)));
                ppt.suppress_until = now;
            }
            jlog!(
                "[OperatorRuntime] NATIVE_NAV_ACTION_WAIT_EXPIRED reason=no_changed_telemetry"
            );
        }
        self.operator_runtime_process_intent(now);
        // Истечение стабильности локального действия не сопровождается новой
        // телеметрией PowerPoint. Перепроверяем намерение в существующем tick,
        // иначе отложенная команда никогда не дойдёт до группы.
        let stable_due = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
            let observed = ppt.slide.map(|slide| (slide, operator_ppt_click(ppt)));
            observed.is_some()
                && ppt.intent_sent_for != observed
                && now.saturating_duration_since(ppt.observed_since)
                    >= OPERATOR_LOCAL_INTENT_STABLE
        });
        if stable_due {
            self.operator_runtime_after_ppt_position(now);
            self.operator_runtime_process_intent(now);
        }
        self.operator_runtime_follow_group(now);
        self.operator_runtime_follow_video(now);
        if self.operator_runtime.state.is_open() {
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Поддерживает локальные поля самостоятельного показа по фактическим
    /// данным backend. Групповые цели и намерения здесь не участвуют.
    fn operator_runtime_standalone_refresh(&mut self, now: Instant) {
        let Some(kind) = self.operator_runtime.material.as_ref().map(|material| material.kind)
        else {
            return;
        };
        match kind {
            MaterialKind::PowerPoint => {
                if let Some(ppt) = self.operator_runtime.ppt.as_ref() {
                    if let Some(slide) = ppt.slide {
                        self.operator_runtime.local_target = (slide, ppt.click);
                    }
                    if let Some(total) = ppt.total {
                        self.operator_runtime.local_total = Some(total);
                    }
                    if let Some(intent) = self.operator_runtime.standalone_intent {
                        if ppt.slide == Some(intent.0)
                            && operator_ppt_click(ppt) == intent.1
                        {
                            self.operator_runtime.standalone_intent = None;
                        } else if ppt.desired.is_none()
                            && ppt.in_flight.is_none()
                            && ppt.queued.is_empty()
                        {
                            // Пользователь перешёл в самом PowerPoint либо
                            // последовательность завершилась в другой позиции.
                            self.operator_runtime.standalone_intent = None;
                        }
                    }
                }
                self.operator_runtime_process_standalone_pending(now);
            }
            MaterialKind::Pdf => {
                if let Some(pdf) = self.operator_runtime.pdf.as_ref() {
                    self.operator_runtime.local_target = (pdf.page.max(1), None);
                    if let Some(total) = pdf.total {
                        self.operator_runtime.local_total = Some(total);
                    }
                }
            }
            MaterialKind::Image | MaterialKind::Video | MaterialKind::Audio => {
                self.operator_runtime.local_target = (1, None);
                self.operator_runtime.local_total = Some(1);
            }
        }
    }

    pub(crate) fn ppt_com_busy(&self) -> bool {
        self.session.show.as_ref().is_some_and(Show::is_ppt)
            || self.operator_runtime.ppt_com_busy()
    }

    /// SHA материала, который фактически открыт самостоятельным операторским
    /// runtime. Нужен для различения выбранного и демонстрируемого материала.
    pub(crate) fn operator_runtime_showing_material_sha(&self) -> Option<String> {        self.operator_runtime
            .material
            .as_ref()
            .map(|material| material.file.sha256.to_ascii_lowercase())
    }

    pub(crate) fn operator_runtime_local_position(&self) -> Option<OperatorLocalPosition> {
        if !self.operator_runtime.standalone {
            return None;
        }
        let material = self.operator_runtime.material.as_ref()?;
        let (slide, click, click_count) = match material.kind {
            MaterialKind::PowerPoint => self.operator_runtime.ppt.as_ref().map_or(
                (self.operator_runtime.local_target.0, self.operator_runtime.local_target.1, None),
                |ppt| {
                    (
                        ppt.slide.unwrap_or(self.operator_runtime.local_target.0),
                        ppt.click,
                        ppt.click_count.filter(|_| ppt.animation_slide == ppt.slide),
                    )
                },
            ),
            MaterialKind::Pdf => (
                self.operator_runtime
                    .pdf
                    .as_ref()
                    .map_or(self.operator_runtime.local_target.0, |pdf| pdf.page.max(1)),
                None,
                None,
            ),
            _ => (1, None, None),
        };
        Some(OperatorLocalPosition {
            kind: material.kind,
            slide: slide.max(1),
            total: self.operator_runtime.local_total,
            click,
            click_count,
        })
    }

    #[cfg(test)]
    pub(crate) fn refresh_animation_metadata_for_test(&mut self, slide: u32) {
        self.operator_runtime_refresh_animation_metadata(Some(slide), Instant::now());
    }

    fn operator_runtime_refresh_animation_metadata(&mut self, slide: Option<u32>, now: Instant) {
        let Some(material) = self.operator_runtime.material.as_ref() else {
            return;
        };
        if material.kind != MaterialKind::PowerPoint {
            return;
        }
        let sha = material.file.sha256.clone();
        let material_path = material.path.clone();
        if self.operator_runtime.animation_sha.as_deref() != Some(sha.as_str())
            || self.operator_runtime.animation_map.is_none()
        {
            let sha_changed =
                self.operator_runtime.animation_sha.as_deref() != Some(sha.as_str());
            self.operator_runtime.animation_sha = Some(sha.clone());
            self.operator_runtime.animation_map = self
                .pptx_analysis
                .analysis_for_sha(&sha)
                .or_else(|| self.pptx_analysis.analysis_for_path(&material_path));
            if sha_changed {
                self.operator_runtime.animation_prefetched.clear();
                self.operator_runtime.animation_com.clear();
                self.operator_runtime.animation_com_requested.clear();
                self.operator_runtime.animation_com_inflight = None;
                self.operator_runtime.animation_slide = None;
                self.operator_runtime.animation_expected_steps = None;
                self.operator_runtime.animation_metadata_known = false;
                self.operator_runtime.animation_settled = false;
                self.operator_runtime.animation_settle_at = None;
                self.operator_runtime.animation_wait_slide = None;
                self.operator_runtime.animation_fallback = None;
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_ANALYSIS_CACHE_HIT sha={} available={}",
                    &sha[..sha.len().min(12)],
                    self.operator_runtime.animation_map.is_some()
                );
            }
        }
        let Some(slide) = slide.filter(|slide| *slide > 0) else {
            return;
        };
        if self.operator_runtime.animation_slide != Some(slide) {
            self.operator_runtime.animation_slide = Some(slide);
            self.operator_runtime.animation_entry_seq = self.operator_runtime.last_telemetry_seq;
            self.operator_runtime.animation_settle_at = Some(now);
            self.operator_runtime.animation_settled = false;
            self.operator_runtime.animation_wait_slide = None;
            self.operator_runtime.animation_conflict_logged = None;
            // Уже уточнённая COM-карта приоритетнее XML: повторный вход на
            // слайд не должен откатывать подтверждённые шаги к оценке XML.
            let xml_steps = self
                .operator_runtime
                .animation_map
                .as_ref()
                .and_then(|map| map.slide_animation(slide))
                .and_then(|info| info.navigation_steps());
            let com_steps = self
                .operator_runtime
                .animation_com
                .get(&slide)
                .and_then(|metadata| metadata.estimated_navigation_steps());
            self.operator_runtime.animation_expected_steps = com_steps.or(xml_steps);
            self.operator_runtime.animation_metadata_known =
                com_steps.is_some() || xml_steps.is_some();
            if !self.operator_runtime.animation_metadata_known {
                // Ни XML, ни COM ещё не дали ответа. Не считаем это отсутствием
                // анимаций: консервативно ждём ограниченную проверку, после
                // чего безопасный Next решит шаг сам.
                self.operator_runtime.animation_expected_steps = Some(1);
                self.operator_runtime.animation_settled = false;
                self.operator_runtime.animation_settle_at = Some(now);
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_RUNTIME_EXPECTED slide={slide} steps=unknown_guard gen={} source=pending_metadata",
                    self.operator_runtime.generation
                );
            } else if let Some(expected) = self.operator_runtime.animation_expected_steps {
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_RUNTIME_EXPECTED slide={slide} steps={expected} source={} gen={} session_seq={}",
                    if com_steps.is_some() { "cached_com" } else { "xml" },
                    self.operator_runtime.generation,
                    self.operator_runtime.last_telemetry_seq
                );
            }
            if let Some(map) = self.operator_runtime.animation_map.as_ref() {
                let first = slide.saturating_sub(3).max(1);
                let last = slide.saturating_add(3).min(map.slide_count.max(1) as u32);
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_PREFETCH_WINDOW current={slide} range={first}-{last}"
                );
            }
        }
        // Противоречие источников не разрешается истечением времени. Состояние
        // считается подтверждённым только по данным, которые действительно
        // доказывают наличие/отсутствие шагов: подтверждённый COM-ноль или
        // фактический ClickCount > 0. Временный ноль оставляет ожидание.
        let actual_count = self
            .operator_runtime
            .ppt
            .as_ref()
            .and_then(operator_ppt_click_count);
        let expected = self.operator_runtime.animation_expected_steps;
        let confirmed = if !self.operator_runtime.animation_metadata_known {
            false
        } else {
            match expected {
                None | Some(0) => true,
                Some(_) => actual_count.is_some_and(|count| count > 0),
            }
        };
        if confirmed {
            if !self.operator_runtime.animation_settled {
                self.operator_runtime.animation_settled = true;
                self.operator_runtime.animation_wait_slide = None;
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_RUNTIME_CONFIRMED slide={slide} expected={:?} actual={:?} reason={} gen={}",
                    expected,
                    actual_count,
                    if expected.unwrap_or(0) == 0 { "no_steps" } else { "click_count" },
                    self.operator_runtime.generation
                );
            }
            // Фактический прогресс снимает прежний запрет повторной попытки.
            self.operator_runtime.animation_conflict_logged = None;
        } else {
            self.operator_runtime.animation_settled = false;
            if self.operator_runtime.animation_settle_at.is_none() {
                self.operator_runtime.animation_settle_at = Some(now);
            }
        }
        let Some(map) = self.operator_runtime.animation_map.clone() else {
            self.operator_runtime_schedule_animation_prefetch(now);
            return;
        };
        if !self.operator_runtime.animation_metadata_known {
            if let Some(steps) = map
                .slide_animation(slide)
                .and_then(|info| info.navigation_steps())
            {
                self.operator_runtime.animation_metadata_known = true;
                self.operator_runtime.animation_expected_steps = Some(steps);
                if steps > 0 {
                    self.operator_runtime.animation_settled = false;
                    self.operator_runtime.animation_settle_at = Some(now);
                    // Поздняя XML-карта после неизвестного результата даёт
                    // одну новую обоснованную попытку.
                    self.operator_runtime.animation_conflict_logged = None;
                } else {
                    self.operator_runtime.animation_settled = true;
                    self.operator_runtime.animation_wait_slide = None;
                }
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_RUNTIME_EXPECTED slide={slide} steps={steps} source=late_xml gen={} settled={}",
                    self.operator_runtime.generation,
                    self.operator_runtime.animation_settled
                );
            }
        }
        // Первоначальная XML-карта — только первый уровень. Второй уровень
        // уточняется через COM по одному слайду за раз, начиная с ближайшего.
        self.operator_runtime_schedule_animation_prefetch(now);
    }

    /// Отправить один низкоприоритетный запрос метаданных из окна ±3.
    /// Уже запрошенные слайды не повторяются; текущий слайд не меняется.
    fn operator_runtime_schedule_animation_prefetch(&mut self, now: Instant) {
        if self.operator_runtime.animation_com_inflight.is_some() {
            return;
        }
        let Some(ppt) = self.operator_runtime.ppt.as_ref() else {
            return;
        };
        let Some(current) = ppt.slide else {
            return;
        };
        let gen = ppt.gen;
        let total = ppt
            .total
            .map(|total| total as u32)
            .or_else(|| self.operator_runtime.animation_map.as_ref().map(|map| map.slide_count as u32))
            .unwrap_or(current);
        if total == 0 {
            return;
        }
        let Some(slide) = animation_prefetch_order(current, total, &self.operator_runtime.animation_com_requested)
            .into_iter()
            .next()
        else {
            return;
        };
        let request_id = self.operator_runtime.animation_com_seq.saturating_add(1);
        match self.ppt.host.animation_metadata(gen, request_id, slide) {
            Ok(()) => {
                self.operator_runtime.animation_com_seq = request_id;
                self.operator_runtime.animation_com_requested.insert(slide);
                self.operator_runtime.animation_com_inflight = Some((request_id, slide));
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_PREFETCH_STARTED slide={slide} current={current} source=com_metadata request={request_id}"
                );
            }
            Err(error) => {
                self.operator_runtime.animation_com_requested.insert(slide);
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_PREFETCH_UNAVAILABLE slide={slide} source=com_metadata error={error} at_ms={}",
                    now.elapsed().as_millis()
                );
            }
        }
    }

    /// Применить ответ независимого COM-уточнения. Устаревший ответ не меняет
    /// ожидания текущего поколения и не выдаётся за подтверждённый ClickCount.
    pub(crate) fn operator_runtime_on_animation_metadata(
        &mut self,
        gen: u64,
        request_id: u64,
        slide: u32,
        result: Result<crate::ppt::PptAnimationMetadata, String>,
    ) -> bool {
        let expected = self.operator_runtime.animation_com_inflight;
        if self.operator_runtime.generation != gen
            || expected != Some((request_id, slide))
        {
            jlog!(
                "[OperatorRuntime] PPT_ANIMATION_PREFETCH_STALE gen={gen} request={request_id} slide={slide}"
            );
            return false;
        }
        self.operator_runtime.animation_com_inflight = None;
        match result {
            Ok(metadata) => {
                let com_steps = metadata.estimated_navigation_steps();
                let was_known = self.operator_runtime.animation_metadata_known;
                let previous_complete = self
                    .operator_runtime
                    .animation_com
                    .get(&slide)
                    .and_then(|metadata| metadata.estimated_navigation_steps())
                    .is_some();
                // Если XML-оценка расходится с полной объектной моделью,
                // фиксируем конфликт источников. Неполный COM не участвует.
                let xml_steps = self
                    .operator_runtime
                    .animation_map
                    .as_ref()
                    .and_then(|map| map.slide_animation(slide))
                    .and_then(|info| info.navigation_steps());
                if let (Some(xml), Some(com)) = (xml_steps, com_steps) {
                    if xml != com {
                        jlog!(
                            "[OperatorRuntime] PPT_ANIMATION_METADATA_CONFLICT slide={slide} xml={xml} com_metadata={com} action=keep_runtime_final"
                        );
                    }
                }
                if com_steps.is_none() && previous_complete {
                    // Более достоверный полный результат не перезаписывается
                    // частичным/ошибочным нулём.
                    jlog!(
                        "[OperatorRuntime] PPT_ANIMATION_METADATA_KEPT slide={slide} reason=incomplete_com read={}/{} unread={} action=keep_previous",
                        metadata.effects_read,
                        metadata.effects_total,
                        metadata.effects_unread
                    );
                } else {
                    self.operator_runtime
                        .animation_com
                        .insert(slide, metadata.clone());
                    if com_steps.is_some() {
                        self.operator_runtime.animation_prefetched.insert(slide);
                    }
                }
                if let Some(steps) = com_steps {
                    jlog!(
                        "[OperatorRuntime] PPT_ANIMATION_PREFETCH_COMPLETED slide={slide} source=com_metadata steps={} main={:?} read={}/{}",
                        steps,
                        metadata.main_sequence_count,
                        metadata.effects_read,
                        metadata.effects_total
                    );
                } else {
                    jlog!(
                        "[OperatorRuntime] PPT_ANIMATION_COM_INCOMPLETE slide={slide} source=com_metadata main={:?} read={}/{} unread={} action=keep_xml_or_unknown",
                        metadata.main_sequence_count,
                        metadata.effects_read,
                        metadata.effects_total,
                        metadata.effects_unread
                    );
                }
                let current = self
                    .operator_runtime
                    .ppt
                    .as_ref()
                    .and_then(|ppt| ppt.slide);
                if current == Some(slide) {
                    if let Some(steps) = com_steps {
                        let actual_count = self
                            .operator_runtime
                            .ppt
                            .as_ref()
                            .and_then(operator_ppt_click_count);
                        let actual_click = self
                            .operator_runtime
                            .ppt
                            .as_ref()
                            .and_then(operator_ppt_click);
                        let confirmed = steps == 0
                            || actual_count.is_some_and(|count| count > 0)
                            || actual_click.is_some_and(|click| click > 0);
                        self.operator_runtime.animation_expected_steps = Some(steps);
                        self.operator_runtime.animation_metadata_known = true;
                        self.operator_runtime.animation_settled = confirmed;
                        self.operator_runtime.animation_settle_at = Some(Instant::now());
                        if confirmed {
                            self.operator_runtime.animation_wait_slide = None;
                        }
                        // Поздняя достоверная карта снимает запрет повторной
                        // попытки после неизвестного результата.
                        if !was_known && steps > 0 {
                            self.operator_runtime.animation_conflict_logged = None;
                        }
                        jlog!(
                            "[OperatorRuntime] PPT_ANIMATION_METADATA_APPLIED slide={slide} steps={steps} expected={steps} actual_click={:?} actual_count={:?} settled={confirmed} gen={} source=com_metadata",
                            actual_click,
                            actual_count,
                            self.operator_runtime.generation
                        );
                    }
                }
            }
            Err(error) => {
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_PREFETCH_UNAVAILABLE slide={slide} source=com_metadata error={error}"
                );
            }
        }
        self.operator_runtime_schedule_animation_prefetch(Instant::now());
        true
    }

    fn operator_runtime_enqueue_standalone(&mut self, direction: i32) -> bool {
        if self.operator_runtime.standalone_pending.len() >= OPERATOR_MAX_SEQUENCE {
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_SEQUENCE_OVERFLOW gen={} limit={} direction={direction}",
                self.operator_runtime.generation,
                OPERATOR_MAX_SEQUENCE
            );
            return false;
        }
        self.operator_runtime.standalone_pending.push_back(direction);
        true
    }

    /// На достигнутой границе убираем только ведущие Next до первой
    /// Previous/иной команды. Next после Previous может снова стать
    /// применимым и не должен теряться.
    fn drop_pending_next_boundary(&mut self) -> usize {
        let mut removed = 0;
        while self.operator_runtime.standalone_pending.front() == Some(&1) {
            self.operator_runtime.standalone_pending.pop_front();
            removed += 1;
        }
        removed
    }

    /// Выполнить принятые направления, когда фактическая позиция догнала
    /// предыдущую цель. Пока цель другого слайда ещё не достигнута, очередь
    /// сохраняется и не пересчитывается от устаревшей позиции.
    /// Ждать ограниченное время, пока PowerPoint подтвердит ClickCount слайда,
    /// для которого XML-карта ожидает анимационные шаги. Ноль, полученный сразу
    /// после перехода, не считается окончательным до повторной телеметрии.
    fn operator_runtime_animation_settle_pending(&mut self, now: Instant) -> bool {
        if self.operator_runtime.animation_fallback.is_some() {
            let expired = self.operator_runtime.animation_fallback.is_some_and(|fallback| {
                now.saturating_duration_since(fallback.started_at)
                    >= OPERATOR_PPT_REQUEST_TIMEOUT
            });
            if expired {
                if let Some(fallback) = self.operator_runtime.animation_fallback.take() {
                    self.operator_runtime.animation_wait_slide = None;
                    self.operator_runtime.standalone_pending.clear();
                    self.operator_runtime.standalone_wait_since = None;
                    self.operator_runtime.standalone_intent = None;
                    self.operator_runtime.animation_conflict_logged = Some(fallback.slide);
                    self.operator_runtime.nav_problem = Some("Результат шага не подтверждён");
                    jlog!(
                        "[OperatorRuntime] PPT_NAV_NEXT_TIMEOUT gen={} request={} slide={} elapsed_ms={} action=no_retry",
                        self.operator_runtime.generation,
                        fallback.request_id,
                        fallback.slide,
                        now.saturating_duration_since(fallback.started_at).as_millis()
                    );
                }
            }
            // Пока COM-вызов не завершён, следующее нажатие не пересчитывается
            // от устаревшей телеметрии.
            return true;
        }
        let Some(slide) = self.operator_runtime.animation_wait_slide else {
            return false;
        };
        if self.operator_runtime.animation_slide != Some(slide) {
            self.operator_runtime.animation_wait_slide = None;
            return false;
        }
        if self.operator_runtime.animation_settled {
            self.operator_runtime.animation_wait_slide = None;
            return false;
        }
        if self
            .operator_runtime
            .animation_settle_at
            .is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_millis(900))
        {
            if self.operator_runtime.standalone_pending.front() != Some(&1) {
                self.operator_runtime.animation_wait_slide = None;
                return false;
            }
            let actual = self
                .operator_runtime
                .ppt
                .as_ref()
                .and_then(operator_ppt_click_count);
            let expected = self.operator_runtime.animation_expected_steps.unwrap_or(0);
            let unresolved = expected > 0 && actual.is_none_or(|count| count == 0);
            self.operator_runtime.animation_wait_slide = None;
            if unresolved {
                // Истёкшее ожидание не доказывает отсутствие анимаций. Вместо
                // угадывания ClickCount используем штатный последовательный
                // Next PowerPoint. Нажатие снимается только после фактического
                // `NextCompleted`, а не после постановки команды в канал.
                let fallback = self.operator_runtime.ppt.as_ref().and_then(|ppt| {
                    (ppt.ready && ppt.hwnd != 0).then_some(ppt.gen)
                });
                if let Some(gen) = fallback {
                    let request_id = self.operator_runtime.animation_next_seq.saturating_add(1);
                    let expected_for_next = if self.operator_runtime.animation_metadata_known {
                        expected
                    } else {
                        0
                    };
                    match self.ppt.host.next_checked(gen, request_id, expected_for_next) {
                        Ok(()) => {
                            self.operator_runtime.animation_next_seq = request_id;
                            self.operator_runtime.animation_fallback = Some(OperatorNextFallback {
                                request_id,
                                slide,
                                click_before: self
                                    .operator_runtime
                                    .ppt
                                    .as_ref()
                                    .and_then(operator_ppt_click),
                                click_count_before: actual,
                                telemetry_seq_before: self.operator_runtime.last_telemetry_seq,
                                started_at: now,
                            });
                            self.operator_runtime.standalone_wait_since = None;
                            self.operator_runtime.standalone_intent = None;
                            self.operator_runtime.nav_problem = None;
                            jlog!(
                                "[OperatorRuntime] PPT_NAV_SEQUENTIAL_FALLBACK_QUEUED gen={} request={request_id} slide={slide} expected={:?} actual={:?} trusted={} pending_left={} action=SlideShowView.Next",
                                self.operator_runtime.generation,
                                expected,
                                actual,
                                self.operator_runtime.animation_metadata_known,
                                self.operator_runtime.standalone_pending.len()
                            );
                            return true;
                        }
                        Err(error) => {
                            jlog!(
                                "[OperatorRuntime] PPT_NAV_SEQUENTIAL_FALLBACK_FAILED gen={} request={request_id} slide={slide} error={error}",
                                self.operator_runtime.generation
                            );
                        }
                    }
                }
                // Резерв недоступен (показ уже закрыт/окно потеряно): не
                // отправляем команду в недействительный COM-объект.
                self.operator_runtime.animation_conflict_logged = Some(slide);
                self.operator_runtime.standalone_pending.clear();
                self.operator_runtime.standalone_wait_since = None;
                self.operator_runtime.standalone_intent = None;
                self.operator_runtime.nav_problem = Some("Шаг анимации не подтверждён");
                jlog!(
                    "[OperatorRuntime] PPT_ANIMATION_METADATA_CONFLICT slide={slide} expected={:?} actual={:?} action=hold_current_slide",
                    self.operator_runtime.animation_expected_steps,
                    actual
                );
                jlog!(
                    "[OperatorRuntime] PPT_NAV_CONFLICT_TIMEOUT slide={slide} expected={expected} actual={:?} action=no_automatic_slide_change",
                    actual
                );
            } else {
                self.operator_runtime.animation_settled = true;
                if self.operator_runtime.animation_conflict_logged != Some(slide) {
                    self.operator_runtime.animation_conflict_logged = Some(slide);
                    jlog!(
                        "[OperatorRuntime] PPT_ANIMATION_METADATA_CONFLICT slide={slide} expected={:?} actual={:?} action=limited_wait_resolved",
                        self.operator_runtime.animation_expected_steps,
                        actual
                    );
                }
            }
            return false;
        }
        true
    }

    fn operator_runtime_process_standalone_pending(&mut self, now: Instant) {
        if self.operator_runtime_animation_settle_pending(now) {
            return;
        }
        if self.operator_runtime.standalone_pending.is_empty() {
            return;
        }
        let Some(position) = self.operator_runtime_local_position() else {
            return;
        };
        if position.kind != MaterialKind::PowerPoint {
            return;
        }
        if let Some(intent) = self.operator_runtime.standalone_intent {
            if position.slide != intent.0 {
                return;
            }
        }
        if let Some(since) = self.operator_runtime.standalone_wait_since {
            let known = self
                .operator_runtime
                .ppt
                .as_ref()
                .is_some_and(|ppt| operator_ppt_click_count(ppt).is_some());
            if !known {
                if now.saturating_duration_since(since) >= OPERATOR_UNKNOWN_CLICK_WAIT {
                    self.operator_runtime.standalone_pending.clear();
                    self.operator_runtime.standalone_wait_since = None;
                    self.operator_runtime.nav_problem = Some("Переход не выполнен");
                    jlog!(
                        "[OperatorRuntime] OPERATOR_NAV_TIMEOUT reason=unknown_click_count"
                    );
                }
                return;
            }
            self.operator_runtime.standalone_wait_since = None;
        }
        let mut budget = OPERATOR_MAX_SEQUENCE;
        while let Some(direction) = self.operator_runtime.standalone_pending.pop_front() {
            if budget == 0 {
                break;
            }
            budget -= 1;
            if !self.operator_runtime_standalone_nav(direction) {
                // Направление не было молча отброшено: сообщаем о
                // недоставленном намерении и оставляем диагностический след.
                self.operator_runtime.nav_problem = Some("Переход не выполнен");
                jlog!(
                    "[OperatorRuntime] OPERATOR_NAV_PENDING_REJECTED gen={} direction={direction} pending={} slide={:?} click={:?}",
                    self.operator_runtime.generation,
                    self.operator_runtime.standalone_pending.len(),
                    self.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.slide),
                    self.operator_runtime.ppt.as_ref().and_then(operator_ppt_click)
                );
                break;
            }
            if self.operator_runtime.standalone_wait_since.is_some() {
                break;
            }
            // Ожидание анимационных данных уже поставлено: не извлекаем ту же
            // команду повторно в этом же проходе (busy loop).
            if self.operator_runtime.animation_wait_slide.is_some() {
                break;
            }
            let Some(position) = self.operator_runtime_local_position() else {
                break;
            };
            if let Some(intent) = self.operator_runtime.standalone_intent {
                if intent.0 != position.slide {
                    // Следующее принятое нажатие относится к новому слайду;
                    // продолжим после фактического достижения цели.
                    break;
                }
            }
        }
    }

    /// 6.6.4: физическая стрелка в окне операторского PowerPoint. PowerPoint
    /// обрабатывает её сам; Presentator только пассивно передаёт то же действие
    /// Native Agent. Никакого hook, SendInput или смены фокуса.
    pub(crate) fn operator_runtime_physical_arrow_tick(&mut self, now: Instant) {
        if now.saturating_duration_since(self.operator_runtime.physical_arrow_polled)
            < Duration::from_millis(50)
        {
            return;
        }
        self.operator_runtime.physical_arrow_polled = now;
        let Some(ppt) = self.operator_runtime.ppt.as_ref() else {
            return;
        };
        if !ppt.ready || ppt.hwnd == 0 || !self.operator_runtime.state.is_open() {
            return;
        }
        let previous_down = ppt::navigation_arrow_down(ppt::NavAction::Previous);
        let next_down = ppt::navigation_arrow_down(ppt::NavAction::Next);
        let (edge, state) = physical_arrow_edge(
            previous_down,
            next_down,
            self.operator_runtime.physical_arrow_down,
        );
        self.operator_runtime.physical_arrow_down = state;
        let Some(edge) = edge else {
            return;
        };
        let Some(active) = self.show_control.active() else {
            return;
        };
        if active.kind != Some(MaterialKind::PowerPoint)
            || active.closing
            || self.show_control.control_source()
                != crate::show_coordinator::ControlSource::Operator
            || self.operator_runtime.material.as_ref().is_none_or(|material| {
                material.group_id != active.group_id
                    || !material.file.sha256.eq_ignore_ascii_case(&active.material.sha256)
            })
            || !active.participants.values().any(|participant| {
                participant.online
                    && participant.display_mode == crate::material::DisplayMode::Native
                    && participant.slide_sync
                    && participant.native_action
            })
        {
            return;
        }
        if !matches!(
            ppt::probe_focus(ppt.hwnd, false),
            ppt::FocusProbe::Focused
        ) {
            return;
        }
        let telemetry_seq = self.operator_runtime.last_telemetry_seq;
        let wait_baseline = ppt.slide.map(|slide| (slide, operator_ppt_click(ppt)));
        if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
            ppt.suppress_until = now + OPERATOR_PPT_ECHO;
            ppt.intent_sent_for = None;
        }
        self.operator_runtime.native_action_wait_seq = Some(telemetry_seq);
        self.operator_runtime.native_action_wait_baseline = wait_baseline;
        self.operator_runtime.native_action_wait_since = Some(now);
        self.operator_runtime.pending_intent = None;
        let action = match edge {
            ppt::NavAction::Next => crate::fleet::protocol::NativeAction::Next,
            ppt::NavAction::Previous => crate::fleet::protocol::NativeAction::Previous,
        };
        let mut next = || crate::ui_fleet::next_presentation_id();
        match self.show_control.native_action(action, now, &mut next) {
            Ok(plan) => {
                let sent = plan.native_actions.len();
                self.dispatch_navigation_plan(plan);
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_ACTION_REQUESTED source=physical_arrow action={action:?} recipients={sent}"
                );
            }
            Err(error) => {
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_ACTION_FAILED source=physical_arrow action={action:?} reason={error}"
                );
            }
        }
    }

    /// 6.6.4: прямое действие в локальном операторском PowerPoint. Не строит
    /// цель по ClickIndex и не ждёт телеметрии. Возвращает false, если runtime
    /// отсутствует, не готов или показывает другой материал.
    pub(crate) fn operator_runtime_native_action(&mut self, action: ppt::NavAction) -> bool {
        let Some(material) = self.operator_runtime.material.as_ref() else {
            return false;
        };
        if material.kind != MaterialKind::PowerPoint {
            return false;
        }
        if let Some(active) = self.show_control.active() {
            if material.group_id != active.group_id
                || !material
                    .file
                    .sha256
                    .eq_ignore_ascii_case(&active.material.sha256)
                || self.show_control.control_source()
                    != crate::show_coordinator::ControlSource::Operator
            {
                return false;
            }
        }
        if !matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Visible | OperatorRuntimeState::Hidden
        ) {
            return false;
        }
        let telemetry_seq = self.operator_runtime.last_telemetry_seq;
        let action_started = Instant::now();
        let wait_baseline = self.operator_runtime.ppt.as_ref().and_then(|ppt| {
            ppt.slide
                .map(|slide| (slide, operator_ppt_click(ppt)))
        });
        let (gen, request_id) = {
            let Some(ppt) = self.operator_runtime.ppt.as_mut() else {
                return false;
            };
            if !ppt.ready {
                return false;
            }
            let now = Instant::now();
            let request_id = ppt.request_seq.wrapping_add(1).max(1);
            ppt.request_seq = request_id;
            // Новое явное действие отменяет ещё не начатую абсолютную очередь.
            // Уже выполняемый COM-вызов не обрывается принудительно.
            ppt.desired = None;
            ppt.queued.clear();
            ppt.pending_unknown = None;
            ppt.unknown_since = None;
            ppt.retry_at = None;
            ppt.no_progress = 0;
            ppt.correction_started = None;
            ppt.last_forward_at = None;
            ppt.best_distance = None;
            ppt.corrections = 0;
            ppt.suppressed = None;
            ppt.suppress_until = now + OPERATOR_PPT_ECHO;
            ppt.native_action_inflight = Some((request_id, action));
            (ppt.gen, request_id)
        };
        self.operator_runtime.standalone_pending.clear();
        self.operator_runtime.standalone_intent = None;
        self.operator_runtime.standalone_wait_since = None;
        self.operator_runtime.animation_fallback = None;
        self.operator_runtime.catch_up = false;
        self.operator_runtime.native_action_wait_seq = Some(telemetry_seq);
        self.operator_runtime.native_action_wait_baseline = wait_baseline;
        self.operator_runtime.native_action_wait_since = Some(action_started);
        match self.ppt.host.native_action(gen, request_id, action) {
            Ok(()) => {
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_ACTION_REQUESTED gen={gen} request={request_id} action={action:?}"
                );
                self.operator_runtime.nav_problem = None;
                true
            }
            Err(error) => {
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.native_action_inflight = None;
                }
                self.operator_runtime.native_action_wait_seq = None;
                self.operator_runtime.native_action_wait_baseline = None;
                self.operator_runtime.native_action_wait_since = None;
                self.operator_runtime.nav_problem = Some("Прямое действие не отправлено");
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_ACTION_FAILED gen={gen} request={request_id} action={action:?} reason={error}"
                );
                false
            }
        }
    }

    /// Навигация самостоятельного показа. Возвращает false, если активного
    /// локального показа нет или формат не поддерживает направление.
    pub(crate) fn operator_runtime_standalone_nav(&mut self, direction: i32) -> bool {
        let Some(position) = self.operator_runtime_local_position() else {
            return false;
        };
        let now = Instant::now();
        if self.operator_runtime.animation_fallback.is_some() {
            // Предыдущий резервный Next ещё не подтверждён. Сохраняем порядок
            // нажатий, но не строим новую цель по устаревшей телеметрии.
            return self.operator_runtime_enqueue_standalone(direction);
        }
        match position.kind {
            MaterialKind::PowerPoint => {
                let Some(ppt) = self.operator_runtime.ppt.as_mut() else { return false };
                let actual_slide = ppt.slide.unwrap_or(position.slide).max(1);
                let actual_click = operator_ppt_click(ppt);
                let actual = (actual_slide, actual_click);
                let mut base = self
                    .operator_runtime
                    .standalone_intent
                    .unwrap_or(actual);
                if base == actual {
                    self.operator_runtime.standalone_intent = None;
                    base = actual;
                }
                let same_slide = base.0 == actual_slide;
                let count = if same_slide {
                    operator_ppt_click_count(ppt)
                } else {
                    None
                };
                if direction > 0
                    && same_slide
                    && count == Some(0)
                    && self.operator_runtime.animation_conflict_logged == Some(actual_slide)
                {
                    // После неразрешённого конфликта не повторяем ожидание и не
                    // перескакиваем анимации. Явный выбор слайда остаётся доступен.
                    self.operator_runtime.nav_problem = Some("Шаг анимации не подтверждён");
                    jlog!(
                        "[OperatorRuntime] PPT_NAV_CONFLICT_HELD gen={} slide={actual_slide}",
                        self.operator_runtime.generation
                    );
                    return false;
                }
                if direction > 0 && !same_slide {
                    // Предыдущая цель ещё не достигнута. Не пропускаем её
                    // анимации, но сохраняем принятое нажатие до достижения.
                    return self.operator_runtime_enqueue_standalone(direction);
                }
                if direction > 0
                    && same_slide
                    && count == Some(0)
                    && self
                        .operator_runtime
                        .animation_expected_steps
                        .is_some_and(|steps| steps > 0)
                    && !self.operator_runtime.animation_settled
                {
                    // Сразу после входа на слайд PowerPoint может временно
                    // сообщить ClickCount=0, хотя XML-карта ожидает шаги.
                    // Не переходим на следующий слайд до ограниченной сверки.
                    if !self.operator_runtime_enqueue_standalone(direction) {
                        return false;
                    }
                    self.operator_runtime.animation_wait_slide = Some(actual_slide);
                    self.operator_runtime.animation_settle_at.get_or_insert(now);
                    self.operator_runtime.nav_problem = None;
                    jlog!(
                        "[OperatorRuntime] PPT_NAV_WAITING_ANIMATION_INFO gen={} slide={actual_slide} expected={:?} actual=0 pending={} source=runtime_click_zero",
                        self.operator_runtime.generation,
                        self.operator_runtime.animation_expected_steps,
                        self.operator_runtime.standalone_pending.len()
                    );
                    return true;
                }
                let target = if direction > 0 {
                    match (base.1, count) {
                        (Some(click), Some(count)) if click >= 0 && click < count => {
                            (base.0, Some(click + 1))
                        }
                        (Some(_), Some(_)) if ppt.total.is_none_or(|total| base.0 < total) => {
                            (base.0 + 1, Some(0))
                        }
                        (Some(_), None) => {
                            // ClickCount ещё не подтверждён. Не угадываем и не
                            // перескакиваем слайд; сохраняем нажатие и ждём
                            // общий ограниченный timeout, не продлевая его.
                            if !self.operator_runtime_enqueue_standalone(direction) {
                                return false;
                            }
                            self.operator_runtime
                                .standalone_wait_since
                                .get_or_insert(now);
                            self.operator_runtime.nav_problem = None;
                            jlog!(
                                "[OperatorRuntime] OPERATOR_NAV_INTENT_BLOCKED_PENDING reason=unknown_click_count"
                            );
                            return true;
                        }
                        (None, _) => {
                            if !self.operator_runtime_enqueue_standalone(direction) {
                                return false;
                            }
                            self.operator_runtime
                                .standalone_wait_since
                                .get_or_insert(now);
                            self.operator_runtime.nav_problem = None;
                            jlog!(
                                "[OperatorRuntime] OPERATOR_NAV_INTENT_BLOCKED_PENDING reason=unknown_click_state"
                            );
                            return true;
                        }
                        _ => return false,
                    }
                } else if base.1.is_some_and(|click| click > 0) {
                    (base.0, Some(base.1.unwrap_or(0) - 1))
                } else if base.0 > 1 {
                    (base.0 - 1, Some(-2))
                } else {
                    return false;
                };
                // Явное нажатие снимает прежнее подавление и начинает новую
                // корректно идентифицированную операцию.
                operator_ppt_clear_suppression(ppt);
                self.operator_runtime.error = None;
                self.operator_runtime.nav_problem = None;
                if self.operator_runtime.state == OperatorRuntimeState::Failed
                    && ppt.ready
                    && ppt.hwnd != 0
                {
                    self.operator_runtime.state = if self.operator_runtime.visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                }
                if !operator_ppt_queue_target(ppt, target, now) {
                    return false;
                }
                self.operator_runtime.standalone_intent = Some(target);
                self.operator_runtime.standalone_wait_since = None;
                self.operator_runtime.local_target = target;
                self.operator_runtime.catch_up = false;
                jlog!(
                    "[OperatorRuntime] OPERATOR_STANDALONE_NAVIGATION gen={} slide={} click={:?} actual={}/{:?} count={:?} expected={:?} settled={} pending={}",
                    self.operator_runtime.generation,
                    target.0,
                    target.1,
                    actual.0,
                    actual.1,
                    count,
                    self.operator_runtime.animation_expected_steps,
                    self.operator_runtime.animation_settled,
                    self.operator_runtime.standalone_pending.len()
                );
                true
            }
            MaterialKind::Pdf => {
                let Some(pdf) = self.operator_runtime.pdf.as_mut() else { return false };
                let Some(next) = pdf_page_step(pdf.page, pdf.total, direction) else {
                    return false;
                };
                pdf.page = next;
                pdf.requested = None;
                self.operator_runtime.local_target = (next, None);
                jlog!(
                    "[OperatorRuntime] OPERATOR_STANDALONE_NAVIGATION page={next}"
                );
                true
            }
            _ => false,
        }
    }

    pub(crate) fn operator_runtime_standalone_go_to(&mut self, slide: u32) -> bool {
        let Some(position) = self.operator_runtime_local_position() else {
            return false;
        };
        if slide == 0 {
            return false;
        }
        if let Some(total) = position.total {
            if slide > total {
                return false;
            }
        }
        let now = Instant::now();
        match position.kind {
            MaterialKind::PowerPoint => {
                let Some(ppt) = self.operator_runtime.ppt.as_mut() else { return false };
                operator_ppt_clear_suppression(ppt);
                // Явный абсолютный переход отменяет ожидание резервного Next;
                // поздний ответ не должен снимать новое намерение.
                self.operator_runtime.animation_fallback = None;
                operator_ppt_set_target(ppt, (slide, Some(0)), now);
                self.operator_runtime.standalone_intent = Some((slide, Some(0)));
                self.operator_runtime.standalone_pending.clear();
                self.operator_runtime.standalone_wait_since = None;
                self.operator_runtime.animation_wait_slide = None;
                self.operator_runtime.animation_settle_at = None;
                self.operator_runtime.local_target = (slide, Some(0));
                self.operator_runtime.error = None;
                self.operator_runtime.nav_problem = None;
                if self.operator_runtime.state == OperatorRuntimeState::Failed
                    && ppt.ready
                    && ppt.hwnd != 0
                {
                    self.operator_runtime.state = if self.operator_runtime.visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                }
                self.operator_runtime.catch_up = false;
                true
            }
            MaterialKind::Pdf => {
                let Some(pdf) = self.operator_runtime.pdf.as_mut() else { return false };
                pdf.page = slide;
                pdf.requested = None;
                self.operator_runtime.local_target = (slide, None);
                true
            }
            _ => false,
        }
    }

    fn operator_runtime_poll_pdf(&mut self) {
        let Some(pdf) = self.operator_runtime.pdf.as_mut() else { return };
        let gen = pdf.gen;
        for event in pdf.preview.poll() {
            match event {
                pdf_preview::PdfPreviewEvent::Opened {
                    generation,
                    request_id: _,
                    result,
                } if generation == gen => match result {
                    Ok((pages, width, height)) => {
                        pdf.total = Some(u32::try_from(pages).unwrap_or(u32::MAX).max(1));
                        pdf.page_size = (width > 0.0 && height > 0.0).then_some((width, height));
                        if self.operator_runtime.state != OperatorRuntimeState::Closing {
                            self.operator_runtime.state = if self.operator_runtime.visible {
                                OperatorRuntimeState::Visible
                            } else {
                                OperatorRuntimeState::Hidden
                            };
                        }
                        self.operator_runtime.error = None;
                    }
                    Err(error) => {
                        self.operator_runtime.state = OperatorRuntimeState::Failed;
                        self.operator_runtime.error = Some(error);
                    }
                },
                pdf_preview::PdfPreviewEvent::Rendered {
                    generation,
                    request_id,
                    result,
                    ..
                } if generation == gen => {
                    if pdf.last_render_request == Some(request_id) {
                        match result {
                            Ok(image) => {
                                pdf.rendered = Some((pdf.page, image));
                                pdf.texture = None;
                            }
                            Err(error) => {
                                self.operator_runtime.error =
                                    Some(format!("PDF: не удалось отрисовать страницу: {error}"));
                            }
                        }
                    }
                }
                pdf_preview::PdfPreviewEvent::Closed { generation, result, .. }
                    if generation == gen =>
                {
                    if self.operator_runtime.state != OperatorRuntimeState::Closing {
                        self.operator_runtime.state = OperatorRuntimeState::Failed;
                        self.operator_runtime.error = Some(match result {
                            Ok(()) => "PDF runtime закрыт".into(),
                            Err(error) => format!("PDF runtime: {error}"),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn operator_runtime_poll_image(&mut self) {
        let Some(image) = self.operator_runtime.image.as_mut() else { return };
        let Some(rx) = image.rx.as_ref() else { return };
        match rx.try_recv() {
            Ok(Ok(decoded)) => {
                image.decoded = Some(decoded);
                image.rx = None;
                image.texture = None;
                if self.operator_runtime.state != OperatorRuntimeState::Closing {
                    self.operator_runtime.state = if self.operator_runtime.visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                }
                self.operator_runtime.error = None;
            }
            Ok(Err(error)) => {
                image.rx = None;
                self.operator_runtime.state = OperatorRuntimeState::Failed;
                self.operator_runtime.error = Some(error);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                image.rx = None;
                self.operator_runtime.state = OperatorRuntimeState::Failed;
                self.operator_runtime.error =
                    Some("декодирование изображения завершилось без результата".into());
            }
        }
    }

    fn operator_runtime_poll_ppt(&mut self, now: Instant) {
        if self.operator_runtime.closing.is_some() {
            return;
        }
        let Some(ppt) = self.operator_runtime.ppt.as_mut() else { return };
        if let Some((target, waited_ms)) = operator_ppt_take_timeout(ppt, now) {
            // Тайм-аут навигации не означает недоступность окна. Подробности
            // остаются в журнале, пользователь видит короткую причину.
            self.operator_runtime.nav_problem = Some("Переход не выполнен");
            self.operator_runtime.error = Some(format!(
                "операторский переход {}/{:?} не завершился за {} с; повтор подавлен",
                target.slide,
                target.click,
                OPERATOR_PPT_REQUEST_TIMEOUT.as_secs()
            ));
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_TIMEOUT gen={} slide={} click={:?} waited_ms={}",
                ppt.gen,
                target.slide,
                target.click,
                waited_ms
            );
            return;
        }
        let outcome = operator_ppt_pump(ppt, &self.ppt.host, now);
        self.operator_runtime_apply_ppt_outcome(outcome);
    }

    fn operator_runtime_follow_group(&mut self, now: Instant) {
        let Some(active) = self.show_control.active() else { return };
        let Some(slide) = active.target_slide.index() else { return };
        let click = active.restore_click.or(active.target_click);
        let target = (slide, click);
        if self.operator_runtime.last_group_target == Some(target) {
            return;
        }
        self.operator_runtime.last_group_target = Some(target);
        let Some(material) = self.operator_runtime.material.as_ref() else { return };
        match material.kind {
            MaterialKind::PowerPoint => {
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    operator_ppt_set_target(ppt, target, now);
                    let reached = operator_ppt_matches(
                        ppt,
                        PptTarget { slide: target.0, click: target.1 }
                    );
                    if ppt.ready && ppt.hwnd != 0 && ppt.suppressed.is_none() {
                        self.operator_runtime.error = None;
                        self.operator_runtime.nav_problem = None;
                        if self.operator_runtime.state == OperatorRuntimeState::Failed {
                            self.operator_runtime.state = if self.operator_runtime.visible {
                                OperatorRuntimeState::Visible
                            } else {
                                OperatorRuntimeState::Hidden
                            };
                        }
                    }
                    self.operator_runtime.catch_up = !reached;
                    self.operator_runtime.catch_up_since = now;
                }
            }
            MaterialKind::Pdf => {
                if let Some(pdf) = self.operator_runtime.pdf.as_mut() {
                    pdf.page = slide.max(1);
                    pdf.requested = None;
                }
            }
            MaterialKind::Image | MaterialKind::Video | MaterialKind::Audio => {}
        }
    }

    fn operator_runtime_follow_video(&mut self, now: Instant) {
        let Some(status) = self.operator_runtime_group_video_status() else { return };
        // Позиция меняется каждый тик; повторный seek по ней создал бы
        // собственный дрейф. Синхронизируем только смену состояния и
        // первое подключение; дальнейшие Start/Pause/Resume идут командами.
        let state = (status.state, None);
        if self.operator_runtime.last_video_group == Some(state) {
            return;
        }
        self.operator_runtime.last_video_group = Some(state);
        let Some(video) = self.operator_runtime.video.as_mut() else { return };
        if video.phase == VideoPhase::Preparing {
            // Состояние применится после Ready, чтобы не перезапускать движок.
            video.desired_after_ready = Some((status.state, status.position));
            return;
        }
        operator_video_apply_state(video, status.state, status.position, now);
    }

    fn operator_runtime_group_video_status(&self) -> Option<VideoStatus> {
        let active = self.show_control.active()?;
        if active.kind != Some(MaterialKind::Video) {
            return None;
        }
        active
            .participants
            .values()
            .filter(|participant| participant.online)
            .find_map(|participant| {
                participant.video.status.as_ref().filter(|status| {
                    status.material_sha256.is_empty()
                        || status
                            .material_sha256
                            .eq_ignore_ascii_case(&active.material.sha256)
                })
                .cloned()
            })
    }

    fn operator_runtime_group_video_state(&self) -> Option<(VideoPhase, Option<f64>)> {
        self.operator_runtime_group_video_status()
            .map(|status| (status.state, status.position))
    }

    /// Применить атомарный снимок телеметрии. Снимок уже содержит slide,
    /// ClickIndex и ClickCount одного наблюдения, поэтому не смешивает Pos
    /// нового слайда с Click предыдущего.
    fn operator_runtime_apply_ppt_snapshot(
        &mut self,
        gen: u64,
        slide: usize,
        total: usize,
        click_index: Option<i32>,
        click_count: Option<i32>,
        now: Instant,
    ) -> bool {
        let slide = u32::try_from(slide).ok().filter(|slide| *slide > 0);
        let visible = self.operator_runtime.visible;
        let mut lost = false;
        let mut adopt_hwnd = None;
        if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
            if ppt.slide != slide {
                let previous = ppt.slide;
                ppt.previous_slide = previous;
                ppt.click = None;
                ppt.click_count = None;
                ppt.animation_slide = None;
                jlog!(
                    "[OperatorRuntime] OPERATOR_ANIMATION_STATE_INVALIDATED gen={} old_slide={:?} slide={:?} source=telemetry",
                    ppt.gen,
                    previous,
                    slide
                );
            }
            ppt.slide = slide;
            ppt.total = Some(u32::try_from(total).unwrap_or(u32::MAX).max(1));
            if click_index.is_some() || click_count.is_some() {
                ppt.click = click_index;
                ppt.click_count = click_count;
                ppt.animation_slide = slide;
                ppt.previous_slide = None;
            }
            let managed = self.ppt.host.managed_hwnd();
            if managed != 0
                && managed != ppt.hwnd
                && ppt::slideshow_window_valid(managed)
            {
                adopt_hwnd = Some(managed);
            }
            lost = ppt.hwnd != 0 && !ppt::slideshow_window_valid(ppt.hwnd);
            let state = if visible {
                OperatorRuntimeState::Visible
            } else {
                OperatorRuntimeState::Hidden
            };
            if !lost
                && ppt.hwnd != 0
                && ppt.suppressed.is_none()
                && self.operator_runtime.state != OperatorRuntimeState::Failed
            {
                self.operator_runtime.state = state;
            }
        }
        if let Some(hwnd) = adopt_hwnd {
            if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                ppt.hwnd = hwnd;
            }
            self.operator_runtime.visibility_pending = None;
            self.operator_runtime.visibility_pending_since = None;
            self.operator_runtime.visibility_failures = 0;
            self.operator_runtime.visibility_exhausted = false;
            self.operator_runtime.visibility_retry_at = None;
            self.operator_runtime.visibility_confirmed = None;
        }
        if self.operator_runtime.standalone {
            if let Some(slide) = slide {
                self.operator_runtime.local_target = (
                    slide,
                    self.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.click),
                );
            }
            self.operator_runtime.local_total =
                Some(u32::try_from(total).unwrap_or(u32::MAX).max(1));
            if self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                ppt.desired.is_none() && ppt.in_flight.is_none() && ppt.queued.is_empty()
            }) {
                self.operator_runtime.standalone_intent = None;
            }
            self.operator_runtime.nav_problem = None;
        }
        if lost {
            self.set_operator_window_lost(gen, "окно PowerPoint действительно потеряно");
        } else if !self.operator_runtime.standalone {
            self.operator_runtime_after_ppt_position(now);
        }
        !lost
    }

    pub(crate) fn operator_runtime_on_ppt_event(
        &mut self,
        gen: u64,
        event: &ppt::PptEvent,
    ) -> bool {
        if !self.operator_runtime.owns_ppt(gen) {
            return false;
        }
        if self.operator_runtime.closing.as_ref().is_some_and(|closing| {
            closing.generation == gen && closing.wait_ppt
        }) {
            match event {
                ppt::PptEvent::Closed => {
                    self.operator_runtime.closing = None;
                    self.operator_runtime.state = if self.cfg.operator_show_material {
                        OperatorRuntimeState::Idle
                    } else {
                        OperatorRuntimeState::Disabled
                    };
                    let _ = self.preview.rebind_document_for_active_show();
                    jlog!(
                        "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_CONFIRMED gen={gen}"
                    );
                    self.operator_runtime_open_pending_after_release();
                }
                ppt::PptEvent::CloseFailed(error) => {
                    self.operator_runtime.state = OperatorRuntimeState::Failed;
                    self.operator_runtime.error =
                        Some(format!("освобождение PowerPoint не подтверждено: {error}"));
                    jlog!(
                        "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_TIMEOUT gen={gen} reason={error}"
                    );
                }
                _ => {}
            }
            return true;
        }
        let now = Instant::now();
        if let ppt::PptEvent::NativeActionCompleted {
            request_id,
            action,
            executed,
            result,
        } = event
        {
            let matches = self.operator_runtime.ppt.as_mut().is_some_and(|ppt| {
                if ppt.native_action_inflight == Some((*request_id, *action)) {
                    ppt.native_action_inflight = None;
                    true
                } else {
                    false
                }
            });
            if matches {
                match result {
                    Ok(()) if *executed => {
                        jlog!(
                            "[OperatorRuntime] NATIVE_NAV_ACTION_EXECUTED gen={gen} request={request_id} action={action:?}"
                        );
                        self.operator_runtime.nav_problem = None;
                    }
                    Ok(()) => {
                        jlog!(
                            "[OperatorRuntime] NATIVE_NAV_LAST_SLIDE_PROTECTED gen={gen} request={request_id} action={action:?}"
                        );
                    }
                    Err(error) => {
                        self.operator_runtime.nav_problem =
                            Some("Прямое действие не выполнено");
                        jlog!(
                            "[OperatorRuntime] NATIVE_NAV_ACTION_FAILED gen={gen} request={request_id} action={action:?} reason={error}"
                        );
                    }
                }
            }
            return true;
        }
        match event {
            ppt::PptEvent::Telemetry {
                seq,
                slide,
                total,
                click_index,
                click_count,
            } => {
                if *seq <= self.operator_runtime.last_telemetry_seq {
                    return true;
                }
                self.operator_runtime.last_telemetry_seq = *seq;
                self.operator_runtime.telemetry_seen = true;
                self.operator_runtime_apply_ppt_snapshot(
                    gen,
                    *slide,
                    *total,
                    *click_index,
                    *click_count,
                    now,
                );
                let current = self.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.slide);
                self.operator_runtime_refresh_animation_metadata(current, now);
                let observed = self.operator_runtime.ppt.as_ref().and_then(|ppt| {
                    ppt.slide.map(|slide| (slide, operator_ppt_click(ppt)))
                });
                let baseline_changed = self
                    .operator_runtime
                    .native_action_wait_baseline
                    .zip(observed)
                    .is_some_and(|(baseline, observed)| baseline != observed);
                let wait_expired = self
                    .operator_runtime
                    .native_action_wait_since
                    .is_some_and(|since| now.saturating_duration_since(since) >= Duration::from_millis(2500));
                if self
                    .operator_runtime
                    .native_action_wait_seq
                    .is_some_and(|seq| self.operator_runtime.last_telemetry_seq > seq)
                    && (baseline_changed || wait_expired)
                {
                    self.operator_runtime_observe_native_action(now);
                }
            }
            ppt::PptEvent::Ready(total, hwnd) => {
                self.operator_runtime.last_telemetry_seq = 0;
                self.operator_runtime.telemetry_seen = false;
                self.operator_runtime.visibility_pending = None;
                self.operator_runtime.visibility_pending_since = None;
                self.operator_runtime.visibility_failures = 0;
                self.operator_runtime.visibility_exhausted = false;
                self.operator_runtime.visibility_retry_at = None;
                let visible = self.operator_runtime.visible;
                let state = if visible {
                    OperatorRuntimeState::Visible
                } else {
                    OperatorRuntimeState::Hidden
                };
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.hwnd = *hwnd;
                    ppt.total = Some((*total).max(1) as u32);
                    ppt.slide = Some(1);
                    ppt.click = Some(0);
                    ppt.click_count = None;
                    ppt.animation_slide = Some(1);
                    ppt.previous_slide = None;
                    ppt.ready = true;
                    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
                }
                if self.operator_runtime.standalone {
                    self.operator_runtime.local_target = (1, Some(0));
                    self.operator_runtime.local_total = Some((*total).max(1) as u32);
                    self.operator_runtime.standalone_intent = None;
                    self.operator_runtime.standalone_pending.clear();
                    self.operator_runtime.standalone_wait_since = None;
                    self.operator_runtime.animation_fallback = None;
                    self.operator_runtime.nav_problem = None;
                }
                if *hwnd == 0 {
                    // Документ и COM-слайд-шоу уже существуют; отсутствует
                    // только подтверждённый HWND. Это не потеря runtime:
                    // WindowChanged/ограниченная сверка могут подтвердить окно
                    // позже, а навигация через COM остаётся доступной.
                    self.operator_runtime.state = OperatorRuntimeState::Opening;
                    self.operator_runtime.error =
                        Some("PowerPoint не подтвердил HWND управляемого показа".into());
                    self.operator_runtime.visibility_retry_at =
                        Some(now + OPERATOR_VISIBILITY_RETRY);
                    jlog!(
                        "[OperatorRuntime] OPERATOR_WINDOW_PENDING gen={gen} reason=ready_without_hwnd"
                    );
                    return true;
                }
                self.operator_runtime.state = state;
                self.operator_runtime.error = None;
                // Однократная активация при явном открытии/включении опции.
                // Последующие слайды и позиции окно не активируют.
                self.operator_runtime.visibility_request_origin_user = false;
                self.operator_runtime_apply_visibility(true);
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    let target = self
                        .show_control
                        .active()
                        .and_then(|active| {
                            active
                                .target_slide
                                .index()
                                .map(|slide| (slide, active.restore_click.or(active.target_click)))
                        });
                    if let Some(target) = target {
                        operator_ppt_set_target(ppt, target, now);
                        self.operator_runtime.catch_up = !operator_ppt_matches(ppt, PptTarget {
                            slide: target.0,
                            click: target.1,
                        });
                        self.operator_runtime.catch_up_since = now;
                    }
                    let pump = operator_ppt_pump(ppt, &self.ppt.host, now);
                    if pump.suppressed || pump.error.is_some() {
                        self.operator_runtime.nav_problem = Some("Переход не выполнен");
                    }
                    if let Some(error) = pump.error {
                        self.operator_runtime.error = Some(error);
                    }
                    if pump.notice.is_some() {
                        self.operator_runtime.notice = pump.notice;
                    }
                }
                jlog!(
                    "[OperatorRuntime] OPERATOR_RUNTIME_READY gen={gen} hwnd={hwnd:#x} total={total}"
                );
            }
            ppt::PptEvent::Pos(slide, total) => {
                if self.operator_runtime.telemetry_seen {
                    return true;
                }
                let slide = u32::try_from(*slide).ok().filter(|slide| *slide > 0);
                let visible = self.operator_runtime.visible;
                let mut lost = false;
                let mut adopt_hwnd = None;
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    // FIX №6.5.1: Pos нового слайда не смешивается с Click
                    // предыдущего. До подтверждения Click нового слайда шаг
                    // и количество анимаций неизвестны.
                    if ppt.slide != slide {
                        let previous = ppt.slide;
                        ppt.previous_slide = previous;
                        ppt.click = None;
                        ppt.click_count = None;
                        ppt.animation_slide = None;
                        jlog!(
                            "[OperatorRuntime] OPERATOR_ANIMATION_STATE_INVALIDATED gen={} old_slide={:?} slide={:?}",
                            ppt.gen,
                            previous,
                            slide
                        );
                    }
                    ppt.slide = slide;
                    ppt.total = Some(u32::try_from(*total).unwrap_or(u32::MAX).max(1));
                    let managed = self.ppt.host.managed_hwnd();
                    if managed != 0
                        && managed != ppt.hwnd
                        && ppt::slideshow_window_valid(managed)
                    {
                        adopt_hwnd = Some(managed);
                    }
                    lost = ppt.hwnd != 0 && !ppt::slideshow_window_valid(ppt.hwnd);
                    let state = if visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                    if !lost
                        && ppt.hwnd != 0
                        && ppt.suppressed.is_none()
                        && self.operator_runtime.state != OperatorRuntimeState::Failed
                    {
                        self.operator_runtime.state = state;
                    }
                }
                if let Some(hwnd) = adopt_hwnd {
                    if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                        ppt.hwnd = hwnd;
                    }
                    self.operator_runtime.visibility_pending = None;
                    self.operator_runtime.visibility_pending_since = None;
                    self.operator_runtime.visibility_failures = 0;
                    self.operator_runtime.visibility_exhausted = false;
                    self.operator_runtime.visibility_retry_at = None;
                    self.operator_runtime.visibility_confirmed = None;
                }
                if self.operator_runtime.standalone {
                    if let Some(slide) = slide {
                        self.operator_runtime.local_target = (
                            slide,
                            self.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.click),
                        );
                    }
                    self.operator_runtime.local_total =
                        Some(u32::try_from(*total).unwrap_or(u32::MAX).max(1));
                    if self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                        ppt.desired.is_none()
                            && ppt.in_flight.is_none()
                            && ppt.queued.is_empty()
                    }) {
                        self.operator_runtime.standalone_intent = None;
                    }
                    self.operator_runtime.nav_problem = None;
                }
                if lost {
                    self.set_operator_window_lost(gen, "окно PowerPoint потеряно");
                } else if !self.operator_runtime.standalone {
                    self.operator_runtime_after_ppt_position(now);
                }
            }
            ppt::PptEvent::Click {
                slide,
                click_index,
                click_count,
            } => {
                if self.operator_runtime.telemetry_seen {
                    return true;
                }
                let slide = u32::try_from(*slide).ok().filter(|slide| *slide > 0);
                let mut stale_click = false;
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    // Без телеметрии (старые/тестовые источники) используем
                    // прежнюю защиту только для непосредственного предыдущего
                    // слайда. Номер слайда сам по себе не является порядком:
                    // переход 10 → 3 законен.
                    if ppt.slide != slide && ppt.previous_slide == slide {
                        stale_click = true;
                    }
                    if stale_click {
                        jlog!(
                            "[OperatorRuntime] OPERATOR_ANIMATION_STATE_INVALIDATED gen={} slide={:?} reason=late_click_sequence current={:?}",
                            ppt.gen,
                            slide,
                            ppt.slide
                        );
                    } else {
                        if ppt.slide != slide {
                            // Click пришёл раньше Pos нового слайда: старые
                            // данные не переносятся, но новые принимаются.
                            ppt.click = None;
                            ppt.click_count = None;
                            ppt.animation_slide = None;
                        }
                        ppt.slide = slide;
                        ppt.previous_slide = None;
                        ppt.click = *click_index;
                        ppt.click_count = *click_count;
                        ppt.animation_slide = slide;
                    }
                }
                if stale_click {
                    return true;
                }
                if self.operator_runtime.standalone {
                    if let Some(slide) = slide {
                        self.operator_runtime.local_target = (slide, *click_index);
                    }
                    if self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                        ppt.desired.is_none()
                            && ppt.in_flight.is_none()
                            && ppt.queued.is_empty()
                    }) {
                        self.operator_runtime.standalone_intent = None;
                    }
                    self.operator_runtime.nav_problem = None;
                } else {
                    self.operator_runtime_after_ppt_position(now);
                }
            }
            ppt::PptEvent::NextCompleted {
                request_id,
                executed,
                result,
            } => {
                let Some(fallback) = self
                    .operator_runtime
                    .animation_fallback
                    .filter(|fallback| fallback.request_id == *request_id)
                else {
                    jlog!(
                        "[OperatorRuntime] PPT_NAV_NEXT_STALE_RESULT gen={} request={request_id}",
                        self.operator_runtime.generation
                    );
                    return true;
                };
                self.operator_runtime.animation_fallback = None;
                self.operator_runtime.animation_wait_slide = None;
                self.operator_runtime.standalone_wait_since = None;
                self.operator_runtime.standalone_intent = None;
                if result.is_ok() && !*executed {
                    // Штатная блокировка последнего слайда: COM Next не
                    // вызывался. Снимаем только ведущие Next до Previous;
                    // Next после Previous не удаляем.
                    let cleared = self.drop_pending_next_boundary();
                    self.operator_runtime.nav_problem = None;
                    jlog!(
                        "[OperatorRuntime] PPT_NAV_NEXT_BLOCKED gen={} request={} slide={} cleared={cleared} executed=false action=hold_last_slide",
                        self.operator_runtime.generation,
                        fallback.request_id,
                        fallback.slide
                    );
                    return true;
                }
                match result {
                    Ok(()) => {
                        let consumed = if self.operator_runtime.standalone_pending.front() == Some(&1)
                        {
                            self.operator_runtime.standalone_pending.pop_front().is_some()
                        } else {
                            false
                        };
                        let slide_after = self
                            .operator_runtime
                            .ppt
                            .as_ref()
                            .and_then(|ppt| ppt.slide);
                        let click_after = self
                            .operator_runtime
                            .ppt
                            .as_ref()
                            .and_then(operator_ppt_click);
                        let count_after = self
                            .operator_runtime
                            .ppt
                            .as_ref()
                            .and_then(operator_ppt_click_count);
                        // Наблюдаемый прогресс — только смена слайда или
                        // ClickIndex. Новый seq/ClickCount сами по себе не
                        // доказывают воспроизведение следующего эффекта.
                        let changed = slide_after != Some(fallback.slide)
                            || click_after != fallback.click_before;
                        if changed {
                            self.operator_runtime.animation_conflict_logged = None;
                            self.operator_runtime.nav_problem = None;
                        } else {
                            // Шаг выполнен, но PowerPoint не дал наблюдаемого
                            // прогресса. Повторять Next вслепую нельзя: на
                            // последнем слайде это закрыло бы показ, на других —
                            // могло бы пропустить анимации.
                            self.operator_runtime.animation_conflict_logged =
                                Some(fallback.slide);
                            self.operator_runtime.animation_settled = false;
                            self.operator_runtime.standalone_pending.clear();
                            self.operator_runtime.nav_problem =
                                Some("Шаг анимации не подтверждён");
                        }
                        jlog!(
                            "[OperatorRuntime] PPT_NAV_NEXT_RESULT_APPLIED gen={} request={} slide={} consumed={consumed} changed={changed} before={:?}/{:?} after={:?}/{:?} seq_before={} pending_left={}",
                            self.operator_runtime.generation,
                            fallback.request_id,
                            fallback.slide,
                            fallback.click_before,
                            fallback.click_count_before,
                            click_after,
                            count_after,
                            fallback.telemetry_seq_before,
                            self.operator_runtime.standalone_pending.len()
                        );
                    }
                    Err(error) => {
                        // Ошибка уже выполненной/невыполненной команды не
                        // повторяется автоматически: неизвестно, успел ли
                        // PowerPoint сдвинуть шаг до ошибки.
                        self.operator_runtime.animation_conflict_logged =
                            Some(fallback.slide);
                        self.operator_runtime.animation_settled = false;
                        self.operator_runtime.standalone_pending.clear();
                        self.operator_runtime.nav_problem = Some("Переход не выполнен");
                        jlog!(
                            "[OperatorRuntime] PPT_NAV_NEXT_COMPLETED_ERROR gen={} request={} slide={} error={error} action=no_retry",
                            self.operator_runtime.generation,
                            fallback.request_id,
                            fallback.slide
                        );
                    }
                }
            }
            ppt::PptEvent::GotoCompleted {
                request_id,
                result,
            } => {
                let outcome = {
                    let Some(ppt) = self.operator_runtime.ppt.as_mut() else { return true };
                    operator_ppt_completed(ppt, *request_id, result, now)
                };
                self.operator_runtime_apply_ppt_outcome(outcome);
                if self.operator_runtime.state != OperatorRuntimeState::Failed
                    && self.operator_runtime.closing.is_none()
                {
                    let pump = {
                        let Some(ppt) = self.operator_runtime.ppt.as_mut() else {
                            return true;
                        };
                        operator_ppt_pump(ppt, &self.ppt.host, now)
                    };
                    self.operator_runtime_apply_ppt_outcome(pump);
                }
                if !self.operator_runtime.visible
                    && self.operator_runtime.state == OperatorRuntimeState::Hidden
                {
                    // PowerPoint может снова показать окно после Goto/Next.
                    // Не ждём следующего кадра: guard выполнит ограниченный
                    // повторный Hide, не создавая второй runtime.
                    self.operator_runtime.visibility_retry_at = Some(now);
                    self.operator_runtime.last_visibility_reassert = None;
                }
            }
            ppt::PptEvent::VisibilityConfirmed {
                request_id,
                generation,
                visible,
                result,
            } => {
                if *generation != gen
                    || self.operator_runtime.visibility_pending != Some((*request_id, *visible))
                {
                    return true;
                }
                self.operator_runtime.visibility_pending = None;
                self.operator_runtime.visibility_pending_since = None;
                match result {
                    Ok(()) => {
                        self.operator_runtime.visibility_confirmed = Some(*visible);
                        self.operator_runtime.visibility_target = Some(*visible);
                        self.operator_runtime.visibility_request_origin_user = false;
                        self.operator_runtime.visibility_failures = 0;
                        self.operator_runtime.visibility_exhausted = false;
                        self.operator_runtime.visibility_retry_at = None;
                        self.operator_runtime.last_visibility_reassert = Some(now);
                        if self.operator_runtime.state != OperatorRuntimeState::Closing
                            && self.operator_runtime.closing.is_none()
                        {
                            self.operator_runtime.state = if *visible {
                                OperatorRuntimeState::Visible
                            } else {
                                OperatorRuntimeState::Hidden
                            };
                        }
                        self.operator_runtime.error = None;
                        // Только фактическое подтверждение меняет рабочую
                        // подпись; постановка Hide/Show в очередь успехом не
                        // считается.
                        self.ui.status = if *visible {
                            "Окно оператора показано".into()
                        } else {
                            "Окно оператора скрыто".into()
                        };
                    }
                    Err(error) => {
                        // Ошибка одной операции Hide/Show не доказывает
                        // потерю документа. Сохраняем поколение, позицию и
                        // очередь, планируем ограниченную повторную сверку.
                        self.operator_runtime.error = Some(format!(
                            "видимость операторского окна не подтверждена: {error}"
                        ));
                        if !self.operator_runtime.visibility_request_origin_user {
                            self.operator_runtime.visibility_target = None;
                        }
                        self.operator_runtime.visibility_failures =
                            self.operator_runtime.visibility_failures.saturating_add(1);
                        let failures = self.operator_runtime.visibility_failures;
                        let backoff = visibility_backoff(failures);
                        self.operator_runtime.visibility_retry_at = Some(now + backoff);
                        self.operator_runtime.visibility_confirmed = None;
                        if failures >= OPERATOR_VISIBILITY_MAX_FAILURES {
                            self.operator_runtime.visibility_exhausted = true;
                            jlog!(
                                "[OperatorRuntime] OPERATOR_VISIBILITY_EXHAUSTED gen={gen} request={request_id} desired={} failures={failures} error={error}",
                                self.operator_runtime.visible
                            );
                        } else {
                            jlog!(
                                "[OperatorRuntime] OPERATOR_VISIBILITY_UNCONFIRMED gen={gen} request={request_id} desired={} failures={failures} backoff_ms={} error={error}",
                                self.operator_runtime.visible,
                                backoff.as_millis()
                            );
                        }
                    }
                }
                jlog!(
                    "[OperatorRuntime] OPERATOR_VISIBILITY_CONFIRMED gen={gen} request={request_id} visible={visible} ok={}",
                    result.is_ok()
                );
            }
            ppt::PptEvent::WindowChanged { old, hwnd } => {
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    // Новое окно не отменяет уже выполняемую навигационную
                    // COM-операцию и принятую очередь.
                    ppt.hwnd = *hwnd;
                }
                self.operator_runtime.visibility_pending = None;
                self.operator_runtime.visibility_pending_since = None;
                self.operator_runtime.visibility_failures = 0;
                self.operator_runtime.visibility_exhausted = false;
                self.operator_runtime.visibility_retry_at = None;
                self.operator_runtime.visibility_confirmed = None;
                if *hwnd != 0
                    && matches!(
                        self.operator_runtime.state,
                        OperatorRuntimeState::Failed | OperatorRuntimeState::Opening
                    )
                {
                    self.operator_runtime.state = if self.operator_runtime.visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                    self.operator_runtime.error = None;
                    self.operator_runtime.catch_up = true;
                    self.operator_runtime.catch_up_since = now;
                }
                self.operator_runtime.visibility_request_origin_user = false;
                self.operator_runtime_apply_visibility(false);
                jlog!(
                    "[OperatorRuntime] OPERATOR_WINDOW_RESTORED gen={gen} old={old:#x} hwnd={hwnd:#x}"
                );
            }
            ppt::PptEvent::Ended => {
                // Показ завершён, но документ может ещё освобождаться.
                // Новый материал не открываем до подтверждённого Closed.
                self.operator_runtime_begin_close("ppt_ended", now);
                self.operator_runtime.notice =
                    Some("PowerPoint завершил показ; окно можно открыть повторно".into());
                jlog!("[OperatorRuntime] OPERATOR_RUNTIME_CLOSED gen={gen} reason=ended");
            }
            ppt::PptEvent::Closed => {
                if self.operator_runtime.state != OperatorRuntimeState::Closing {
                    self.operator_runtime.state = OperatorRuntimeState::Idle;
                    self.operator_runtime.material = None;
                    self.operator_runtime.standalone = false;
                }
                self.operator_runtime.ppt = None;
                jlog!("[OperatorRuntime] OPERATOR_RUNTIME_CLOSED gen={gen} reason=closed");
            }
            ppt::PptEvent::Error(error) => {
                self.operator_runtime.error = Some(format!("PowerPoint: {error}"));
                if self
                    .operator_runtime
                    .ppt
                    .as_ref()
                    .is_some_and(|ppt| ppt.ready && ppt.hwnd != 0)
                {
                    // Ошибка отдельной команды не делает исправное окно
                    // недоступным. Подробности — в журнале.
                    self.operator_runtime.nav_problem = Some("Переход не выполнен");
                } else {
                    self.operator_runtime.state = OperatorRuntimeState::Failed;
                    jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED gen={gen} reason={error}");
                }
            }
            ppt::PptEvent::AnimationMetadata {
                request_id,
                slide,
                result,
            } => {
                self.operator_runtime_on_animation_metadata(
                    gen,
                    *request_id,
                    *slide,
                    result.clone(),
                );
            }
            _ => {}
        }
        true
    }

    fn operator_runtime_after_ppt_position(&mut self, now: Instant) {
        let active = self.show_control.active();
        let group_target = active.and_then(|active| {
            active
                .target_slide
                .index()
                .map(|slide| (slide, active.restore_click.or(active.target_click)))
        });
        let identity_ok = active.is_some_and(|active| {
            self.operator_runtime
                .material
                .as_ref()
                .is_some_and(|material| {
                    material.group_id == active.group_id
                        && material
                            .file
                            .sha256
                            .eq_ignore_ascii_case(&active.material.sha256)
                })
        });
        let chairman = self
            .show_control
            .control_source()
            != crate::show_coordinator::ControlSource::Operator;
        let follow_error = self.operator_runtime.error.is_some();
        let state_allows_intent = matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Visible | OperatorRuntimeState::Hidden
        );
        let mut intent = None;
        let mut blocked = false;
        let mut blocked_observed = None;
        let mut pump_outcome = PptPumpOutcome::default();
        let mut catch_up_resolved = false;
        if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
            if let Some(desired) = ppt.desired {
                if operator_ppt_matches(ppt, desired) {
                    ppt.desired = None;
                    if let Some(next) = ppt.queued.pop_front() {
                        ppt.desired = Some(next);
                    }
                }
            }
            if ppt.desired.is_none() && ppt.in_flight.is_none() {
                if let Some(next) = ppt.queued.pop_front() {
                    ppt.desired = Some(next);
                }
            }
            // Пользовательское действие отличается от подтверждения нашей
            // команды по времени и фактической позиции. В окне председателя
            // конфликтующее действие не распространяется на группу.
            let observed = ppt.slide.map(|slide| (slide, operator_ppt_click(ppt)));
            if observed.is_some() && observed != ppt.last_observed {
                ppt.last_observed = observed;
                ppt.observed_since = now;
            }
            let differs = match (observed, group_target) {
                (Some((slide, click)), Some((target, target_click))) => {
                    slide != target
                        || target_click.is_some_and(|target_click| click != Some(target_click))
                }
                _ => false,
            };
            if !differs && observed.is_some() {
                catch_up_resolved = true;
            }
            if let Some(pending) = ppt.pending_unknown {
                if ppt.click_count.is_some() {
                    ppt.pending_unknown = None;
                    ppt.unknown_since = None;
                    operator_ppt_clear_suppression(ppt);
                    operator_ppt_set_target(ppt, (pending.slide, pending.click), now);
                } else if ppt
                    .unknown_since
                    .is_some_and(|since| now.duration_since(since) >= OPERATOR_UNKNOWN_CLICK_WAIT)
                {
                    // Не угадываем и не перескакиваем. Цель сохраняется до
                    // подтверждения ClickCount; самостоятельное намерение
                    // заблокировано самим pending_unknown.
                    ppt.unknown_since = None;
                    self.operator_runtime.notice = Some(
                        "PowerPoint не подтвердил ClickCount; переход операторского окна отложен"
                            .into(),
                    );
                    jlog!(
                        "[OperatorRuntime] OPERATOR_NAV_UNKNOWN_CLICK target={}/{:?}",
                        pending.slide,
                        pending.click
                    );
                }
            }
            let catch_up = self.operator_runtime.catch_up && !catch_up_resolved;
            let candidate = operator_ppt_intent_candidate(
                ppt,
                group_target,
                catch_up,
                identity_ok,
                state_allows_intent,
                follow_error,
                now,
            );
            if let Some((slide, click)) = candidate {
                if chairman {
                    blocked = true;
                    blocked_observed = observed;
                } else {
                    intent = Some(PendingOperatorIntent {
                        group_id: active.map(|active| active.group_id).unwrap_or(0),
                        sha256: active
                            .map(|active| active.material.sha256.clone())
                            .unwrap_or_default(),
                        ppt_gen: ppt.gen,
                        group_target: group_target.unwrap_or((0, None)),
                        slide,
                        click,
                        click_count: ppt.click_count,
                    });
                    ppt.intent_sent_for = observed;
                }
            } else if !differs {
                ppt.intent_sent_for = None;
            }
            pump_outcome = operator_ppt_pump(ppt, &self.ppt.host, now);
        }
        if catch_up_resolved {
            self.operator_runtime.catch_up = false;
        }
        if let Some(intent) = intent {
            self.operator_runtime.pending_intent = Some(intent);
        }
        if blocked {
            let already_reasserted = self
                .operator_runtime
                .ppt
                .as_ref()
                .is_some_and(|ppt| ppt.blocked_position == blocked_observed);
            if !already_reasserted {
                self.operator_runtime.notice =
                    Some("Локальное действие не распространено: управляет председатель".into());
                jlog!("[OperatorRuntime] OPERATOR_NAV_BLOCKED_BY_CHAIRMAN");
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.blocked_notice_at = Some(now);
                    ppt.blocked_position = blocked_observed;
                    operator_ppt_clear_suppression(ppt);
                    if let Some((target, target_click)) = group_target {
                        operator_ppt_set_target(ppt, (target, target_click), now);
                    }
                }
            }
        } else if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
            // Вернулись к групповой позиции — следующее отклонение снова
            // может быть исправлено один раз.
            ppt.blocked_position = None;
        }
        self.operator_runtime_apply_ppt_outcome(pump_outcome);
    }

    fn operator_runtime_observe_native_action(&mut self, now: Instant) {
        self.operator_runtime.native_action_wait_seq = None;
        self.operator_runtime.native_action_wait_baseline = None;
        self.operator_runtime.native_action_wait_since = None;
        let Some((slide, click, click_count)) = self.operator_runtime.ppt.as_ref().and_then(|ppt| {
            ppt.slide.map(|slide| {
                (
                    slide,
                    operator_ppt_click(ppt),
                    operator_ppt_click_count(ppt),
                )
            })
        }) else {
            return;
        };
        let Some(active) = self.show_control.active() else {
            return;
        };
        if active.kind != Some(MaterialKind::PowerPoint) {
            return;
        }
        if self.operator_runtime.material.as_ref().is_none_or(|material| {
            material.group_id != active.group_id
                || !material.file.sha256.eq_ignore_ascii_case(&active.material.sha256)
        }) {
            return;
        }
        let mut next = || crate::ui_fleet::next_presentation_id();
        match self
            .show_control
            .observe_local_native_position(slide, click, click_count, now, &mut next)
        {
            Ok(plan) => {
                self.operator_runtime.pending_intent = None;
                self.dispatch_navigation_plan(plan);
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.intent_sent_for = Some((slide, click));
                    ppt.suppress_until = now;
                }
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_TELEMETRY_ECHO_SUPPRESSED slide={slide} click={click:?} count={click_count:?}"
                );
            }
            Err(error) => {
                jlog!(
                    "[OperatorRuntime] NATIVE_NAV_ECHO_REJECTED slide={slide} reason={error}"
                );
            }
        }
    }

    fn operator_runtime_apply_ppt_outcome(&mut self, outcome: PptPumpOutcome) {
        let window_ready = outcome.started
            && self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                ppt.ready && ppt.hwnd != 0 && ppt.suppressed.is_none()
            });
        if outcome.recovered || window_ready || outcome.started {
            self.operator_runtime.error = None;
            self.operator_runtime.nav_problem = None;
            if self.operator_runtime.state != OperatorRuntimeState::Closing
                && self.operator_runtime.closing.is_none()
            {
                self.operator_runtime.state = if self.operator_runtime.visible {
                    OperatorRuntimeState::Visible
                } else {
                    OperatorRuntimeState::Hidden
                };
            }
        } else if outcome.suppressed || outcome.error.is_some() {
            // Ошибка/подавление навигации не означает, что окно PowerPoint
            // недоступно. Показываем короткую причину, подробности — в журнале.
            self.operator_runtime.nav_problem = Some("Переход не выполнен");
        }
        if outcome.error.is_some() {
            self.operator_runtime.error = outcome.error;
        }
        if outcome.notice.is_some() {
            self.operator_runtime.notice = outcome.notice;
        }
    }

    fn operator_runtime_process_intent(&mut self, now: Instant) {
        let Some(intent) = self.operator_runtime.pending_intent.take() else { return };
        let Some(active) = self.show_control.active() else {
            self.operator_runtime.notice =
                Some("Локальное действие отменено: группа уже завершена".into());
            jlog!("[OperatorRuntime] OPERATOR_STALE_EVENT kind=nav_intent reason=no_group");
            return;
        };
        let current_target = active
            .target_slide
            .index()
            .map(|slide| (slide, active.restore_click.or(active.target_click)));
        if active.group_id != intent.group_id
            || !active
                .material
                .sha256
                .eq_ignore_ascii_case(&intent.sha256)
            || current_target != Some(intent.group_target)
            || !self.operator_runtime.owns_ppt(intent.ppt_gen)
            || self
                .operator_runtime
                .ppt
                .as_ref()
                .is_none_or(|ppt| ppt.gen != intent.ppt_gen || !ppt.ready)
        {
            self.operator_runtime.notice =
                Some("Локальное действие отменено: материал или поколение изменились".into());
            jlog!(
                "[OperatorRuntime] OPERATOR_STALE_EVENT kind=nav_intent group={} gen={}",
                intent.group_id,
                intent.ppt_gen
            );
            return;
        }
        if self.show_control.control_source() != crate::show_coordinator::ControlSource::Operator {
            self.operator_runtime.notice =
                Some("Локальное действие оператора не распространено: управляет председатель".into());
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_BLOCKED_BY_CHAIRMAN slide={} click={}",
                intent.slide,
                intent.click
            );
            if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                if let Some(target) = active.target_slide.index() {
                    operator_ppt_set_target(
                        ppt,
                        (target, active.restore_click.or(active.target_click)),
                        now,
                    );
                }
            }
            return;
        }
        let occupied = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
            ppt.pending_unknown.is_some()
                || ppt.in_flight.is_some()
                || !ppt.queued.is_empty()
                || !matches!(
                    self.operator_runtime.state,
                    OperatorRuntimeState::Visible | OperatorRuntimeState::Hidden
                )
        });
        if occupied {
            self.operator_runtime.notice =
                Some("Локальное действие отменено: операторское окно ещё занято".into());
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_INTENT_BLOCKED_PENDING slide={} click={}",
                intent.slide,
                intent.click
            );
            return;
        }
        let mut next = || crate::ui_fleet::next_presentation_id();
        match self.show_control.local_operator_click(
            intent.slide,
            intent.click,
            intent.click_count,
            now,
            &mut next,
        ) {
            Ok(plan) => {
                self.dispatch_navigation_plan(plan);
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
                    operator_ppt_clear_suppression(ppt);
                }
                self.operator_runtime.last_group_target = Some((intent.slide, Some(intent.click)));
                self.operator_runtime.catch_up = false;
                jlog!(
                    "[OperatorRuntime] OPERATOR_NAV_INTENT slide={} click={} count={:?}",
                    intent.slide,
                    intent.click,
                    intent.click_count
                );
            }
            Err(error) => {
                self.operator_runtime.notice = Some(format!(
                    "Локальное действие не распространено: {error}"
                ));
                jlog!(
                    "[OperatorRuntime] OPERATOR_NAV_ECHO_SUPPRESSED slide={} reason={error}",
                    intent.slide
                );
            }
        }
    }

    pub(crate) fn operator_runtime_on_video_event(&mut self, gen: u64, event: &video::VideoEvent) -> bool {
        if !self.operator_runtime.owns_video(gen) {
            return false;
        }
        if self.operator_runtime.closing.as_ref().is_some_and(|closing| {
            closing.video.as_ref().is_some_and(|video| video.gen == gen)
        }) {
            match event {
                video::VideoEvent::Closed => {
                    if let Some(closing) = self.operator_runtime.closing.as_mut() {
                        closing.confirmed = true;
                    }
                    jlog!(
                        "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_CONFIRMED gen={gen} source=video_closed"
                    );
                    self.operator_runtime_poll_release(Instant::now());
                }
                video::VideoEvent::Error(error) => {
                    jlog!(
                        "[OperatorRuntime] OPERATOR_RELEASE_STILL_PENDING gen={gen} reason=video_error {error}"
                    );
                }
                _ => {}
            }
            return true;
        }
        let visible = self.operator_runtime.visible;
        let Some(video) = self.operator_runtime.video.as_mut() else { return true };
        let mut closed = None;
        let mut failed = None;
        let mut mute_error = None;
        let mut space_intent = false;
        let mut seek_intent = None;
        match event {
            video::VideoEvent::Window(hwnd) => {
                video.hwnd = (*hwnd != 0).then_some(*hwnd);
                video.player.set_visible(visible);
            }
            video::VideoEvent::Ready(duration) => {
                video.duration = Some(*duration);
                video.phase = VideoPhase::Ready;
                video.player.set_visible(visible);
                let desired = video.desired_after_ready.take();
                if let Some((phase, position)) = desired {
                    operator_video_apply_state(video, phase, position, Instant::now());
                }
                // Явная команда, пришедшая во время подготовки, важнее
                // снимка состояния на момент открытия.
                if let Some(control) = video.pending_control.take() {
                    operator_video_control(video, control);
                }
                jlog!("[OperatorRuntime] OPERATOR_RUNTIME_READY gen={gen} format=video");
            }
            video::VideoEvent::Pos { pos, dur, playing } => {
                video.position = Some(*pos);
                video.duration = Some(*dur);
                video.phase = if *playing {
                    VideoPhase::Playing
                } else if video.phase == VideoPhase::Preparing || video.phase == VideoPhase::Ready {
                    VideoPhase::Ready
                } else {
                    VideoPhase::Paused
                };
            }
            video::VideoEvent::Ended => {
                video.phase = VideoPhase::Ended;
                video.position = Some(0.0);
            }
            video::VideoEvent::Stopped => {
                video.phase = VideoPhase::Stopped;
                video.position = Some(0.0);
            }
            video::VideoEvent::Mute {
                desired,
                confirmed,
                error,
            } => {
                video.muted_desired = *desired;
                video.muted_confirmed = *confirmed;
                if let Some(error) = error {
                    // Ошибка локального mute не завершает воспроизведение.
                    mute_error = Some(format!("локальный звук: {error}"));
                }
            }
            video::VideoEvent::KeySpace => {
                space_intent = true;
            }
            video::VideoEvent::KeySeek(delta) => {
                seek_intent = Some(*delta);
            }
            video::VideoEvent::Closed => {
                closed = Some("video_closed");
            }
            video::VideoEvent::Error(error) => {
                failed = Some(format!("видео оператора: {error}"));
            }
        }
        if matches!(event, video::VideoEvent::Ready(_))
            && self.operator_runtime.state != OperatorRuntimeState::Closing
        {
            self.operator_runtime.state = if visible {
                OperatorRuntimeState::Visible
            } else {
                OperatorRuntimeState::Hidden
            };
            self.operator_runtime.error = None;
        }
        if space_intent && failed.is_none() && closed.is_none() {
            self.operator_video_space_intent("video_window");
        }
        if let Some(delta) = seek_intent.filter(|_| failed.is_none() && closed.is_none()) {
            self.operator_video_seek_intent(delta, "video_window");
        }
        if let Some(error) = mute_error {
            self.operator_runtime.error = Some(error);
        }
        if let Some(error) = failed {
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some(error.clone());
            self.operator_runtime.video = None;
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED gen={gen} reason={error}");
        } else if let Some(reason) = closed {
            let standalone = self.operator_runtime.standalone;
            self.operator_runtime.video = None;
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            self.operator_runtime.closed_by_user = true;
            self.operator_runtime.material = None;
            self.operator_runtime.standalone = false;
            self.operator_runtime.notice = Some(if standalone {
                "Самостоятельный видеопоказ завершён".into()
            } else {
                "Окно видео закрыто; группа продолжает работу".into()
            });
            jlog!(
                "[OperatorRuntime] OPERATOR_RUNTIME_CLOSED gen={gen} reason={reason} standalone={standalone}"
            );
        }
        true
    }

    pub(crate) fn operator_runtime_video_control(&mut self, control: VideoControl) {
        if control == VideoControl::SetMuted(true) || control == VideoControl::SetMuted(false) {
            // Групповой mute Agent не меняет независимый локальный звук.
            return;
        }
        let Some(video) = self.operator_runtime.video.as_mut() else {
            return;
        };
        if video.phase == VideoPhase::Preparing {
            video.pending_control = Some(control);
            return;
        }
        operator_video_control(video, control);
    }

    pub(crate) fn operator_runtime_toggle_local_mute(&mut self) {
        self.cfg.operator_local_muted = !self.cfg.operator_local_muted;
        self.save_cfg();
        if let Some(video) = self.operator_runtime.video.as_mut() {
            video.muted_desired = self.cfg.operator_local_muted;
            video.player.set_muted(self.cfg.operator_local_muted);
        }
        self.operator_runtime.local_muted = self.cfg.operator_local_muted;
        jlog!(
            "[OperatorRuntime] OPERATOR_VIDEO_MUTE muted={}",
            self.cfg.operator_local_muted
        );
    }

    pub(crate) fn operator_runtime_status_text(&self) -> Option<String> {
        if !self.cfg.operator_show_material && self.operator_runtime.material.is_none() {
            return None;
        }
        if matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Idle | OperatorRuntimeState::Disabled
        ) && self.operator_runtime.material.is_none()
            && self.operator_runtime.closing.is_none()
            && self.operator_runtime.error.is_none()
            && self.operator_runtime.notice.is_none()
        {
            return None;
        }
        let state = self.operator_runtime.state;
        let mut text = format!("окно оператора: {}", state.label());
        if let Some(material) = &self.operator_runtime.material {
            text.push_str(&format!(" · {}", material.file.name));
        }
        if let Some(closing) = &self.operator_runtime.closing {
            text.push_str(&format!(" · {}", closing.reason));
        }
        if let Some(error) = &self.operator_runtime.error {
            text.push_str(&format!(" · {error}"));
        } else if let Some(notice) = &self.operator_runtime.notice {
            text.push_str(&format!(" · {notice}"));
        }
        Some(text)
    }

    pub(crate) fn operator_runtime_shutdown(&mut self) -> Vec<(&'static str, Receiver<()>)> {
        let mut done = Vec::new();
        if self.operator_runtime.has_backend() || self.operator_runtime.material.is_some() {
            self.operator_runtime_begin_close("shutdown", Instant::now());
        }
        self.operator_runtime.pending_open = None;
        if let Some(closing) = self.operator_runtime.closing.as_mut() {
            if let Some(receiver) = closing.done.take() {
                done.push((
                    match closing.kind {
                        MaterialKind::Pdf => "OperatorPdfRenderer",
                        MaterialKind::Video => "OperatorVideo",
                        _ => "OperatorRuntimeWorker",
                    },
                    receiver,
                ));
            }
        }
        self.operator_runtime.state = OperatorRuntimeState::Idle;
        done
    }

    /// Окно PDF/изображения. PowerPoint и видео используют собственные
    /// оконные runtime и здесь не рисуются.
    pub(crate) fn operator_runtime_material_window(&mut self, ctx: &egui::Context) {
        let Some(material) = self.operator_runtime.material.clone() else {
            if self.operator_runtime.viewport_open {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of("operator_material"),
                    egui::ViewportCommand::Close,
                );
                self.operator_runtime.viewport_open = false;
            }
            return;
        };
        if !matches!(material.kind, MaterialKind::Pdf | MaterialKind::Image) {
            return;
        }
        if matches!(
            self.operator_runtime.state,
            OperatorRuntimeState::Idle | OperatorRuntimeState::Closing | OperatorRuntimeState::Disabled
        ) {
            if self.operator_runtime.viewport_open {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of("operator_material"),
                    egui::ViewportCommand::Close,
                );
                self.operator_runtime.viewport_open = false;
            }
            return;
        }
        let visible = self.operator_runtime.visible
            && self.operator_runtime.state != OperatorRuntimeState::Hidden;
        let title = format!("Presentator — материал оператора: {}", material.file.name);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_min_inner_size(egui::vec2(480.0, 320.0))
            .with_resizable(true)
            .with_window_level(egui::WindowLevel::Normal)
            .with_visible(visible);
        if !self.operator_runtime.positioned {
            builder = builder.with_inner_size(egui::vec2(960.0, 600.0));
        }
        let mut user_close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("operator_material"),
            builder,
            |ctx, _| {
                if ctx.input(|input| input.viewport().close_requested()) {
                    user_close = true;
                    return;
                }
                // Клавиши приходят непосредственно в активный дочерний viewport.
                // Двойной обработки нет: главное окно получает только свои события.
                if self.cfg.keyboard {
                    if let Some(direction) = crate::ui::consume_presentation_arrow(ctx) {
                        let standalone = self.operator_runtime.standalone;
                        let before = self
                            .operator_runtime
                            .pdf
                            .as_ref()
                            .map_or(1, |pdf| pdf.page.max(1));
                        if direction < 0 {
                            self.presentation_prev();
                        } else {
                            self.presentation_next();
                        }
                        let page = self
                            .operator_runtime
                            .pdf
                            .as_ref()
                            .map_or(before, |pdf| pdf.page.max(1));
                        jlog!(
                            "[OperatorRuntime] OPERATOR_PDF_KEY_NAV source=viewport direction={direction} standalone={standalone} page={page}"
                        );
                    }
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(egui::Color32::BLACK))
                    .show(ctx, |ui| match material.kind {
                        MaterialKind::Pdf => self.operator_runtime_draw_pdf(ui),
                        MaterialKind::Image => self.operator_runtime_draw_image(ui),
                        _ => {}
                    });
            },
        );
        self.operator_runtime.positioned = true;
        self.operator_runtime.viewport_open = true;
        if user_close {
            let standalone = self.operator_runtime.standalone;
            if let Some(mut pdf) = self.operator_runtime.pdf.take() {
                let request = pdf.request_seq.wrapping_add(1).max(1);
                let _ = pdf.preview.close(pdf.gen, request);
            }
            self.operator_runtime.image = None;
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            self.operator_runtime.closed_by_user = true;
            self.operator_runtime.material = None;
            self.operator_runtime.standalone = false;
            self.operator_runtime.viewport_open = false;
            if standalone {
                self.ui.status = "Самостоятельный показ завершён".into();
            } else {
                self.ui.status = "Окно оператора закрыто; групповой показ продолжается".into();
            }
            jlog!(
                "[OperatorRuntime] OPERATOR_RUNTIME_CLOSED reason=user_close format=pdf_image standalone={standalone}"
            );
        }
    }

    fn operator_runtime_draw_pdf(&mut self, ui: &mut egui::Ui) {
        if !self.operator_runtime.visible {
            return;
        }
        let available = ui.available_size().max(egui::vec2(16.0, 16.0));
        let ppp = ui.ctx().pixels_per_point().max(1.0);
        let max_side = (ui.ctx().input(|input| input.max_texture_side) as u32).max(16);
        let quantize = |value: f32| -> u32 {
            let value = (value.round() as u32).clamp(16, max_side);
            (value / 32 * 32).max(32).min(max_side)
        };
        let (width, height) = (
            quantize(available.x * ppp),
            quantize(available.y * ppp),
        );
        let page = if self.operator_runtime.standalone {
            self.operator_runtime
                .pdf
                .as_ref()
                .map_or(1, |pdf| pdf.page.max(1))
        } else {
            self.show_control
                .active()
                .and_then(|active| active.target_slide.index())
                .unwrap_or(1)
        };
        let mut request = None;
        if let Some(pdf) = self.operator_runtime.pdf.as_mut() {
            pdf.page = page.max(1);
            if pdf.rendered.as_ref().is_none_or(|(rendered, _)| *rendered != pdf.page) {
                if pdf.requested != Some((pdf.page, width, height)) {
                    request = Some((pdf.page, width, height));
                }
            }
        }
        if let Some((page, width, height)) = request {
            self.operator_runtime_request_pdf_page(page, width, height);
        }
        let Some(pdf) = self.operator_runtime.pdf.as_mut() else { return };
        if pdf.texture.as_ref().is_none_or(|(rendered, _)| *rendered != page) {
            if let Some((rendered, image)) = pdf.rendered.as_ref().filter(|(rendered, _)| *rendered == page) {
                let texture = ui.ctx().load_texture(
                    format!("operator-pdf-{}-{rendered}", pdf.gen),
                    image.clone(),
                    egui::TextureOptions::LINEAR,
                );
                pdf.texture = Some((*rendered, texture));
            }
        }
        if let Some((_, texture)) = pdf.texture.as_ref() {
            let aspect = pdf
                .page_size
                .map(|(w, h)| (w / h).max(0.01) as f32)
                .unwrap_or(16.0 / 9.0);
            let size = fit_operator_size(available, aspect);
            ui.centered_and_justified(|ui| {
                ui.add(egui::Image::new((texture.id(), size)));
            });
        } else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new(if self.operator_runtime.visible {
                        "Подготовка страницы PDF…"
                    } else {
                        "PDF скрыт"
                    })
                    .color(egui::Color32::WHITE),
                );
            });
        }
    }

    fn operator_runtime_request_pdf_page(&mut self, page: u32, width: u32, height: u32) {
        let Some(material) = self.operator_runtime.material.clone() else { return };
        if material.kind != MaterialKind::Pdf {
            return;
        }
        let Some(pdf) = self.operator_runtime.pdf.as_mut() else { return };
        let request_id = pdf.request_seq.wrapping_add(1).max(1);
        pdf.request_seq = request_id;
        pdf.requested = Some((page, width, height));
        let key = crate::preview::PreviewKey::new(
            &material.file.sha256,
            page,
            crate::preview::PreviewSize::new(width.max(16), height.max(16)),
            OPERATOR_PDF_RENDER_VERSION,
        );
        let result = pdf.preview.render(
            pdf.gen,
            request_id,
            key,
            material.path.clone(),
            page.max(1) as usize - 1,
            width.max(16),
            height.max(16),
        );
        match result {
            Ok(()) => pdf.last_render_request = Some(request_id),
            Err(error) => {
                pdf.requested = None;
                self.operator_runtime.error = Some(format!("PDF: {error}"));
            }
        }
    }

    fn operator_runtime_draw_image(&mut self, ui: &mut egui::Ui) {
        if !self.operator_runtime.visible {
            return;
        }
        let available = ui.available_size().max(egui::vec2(16.0, 16.0));
        let Some(image) = self.operator_runtime.image.as_mut() else { return };
        let Some(decoded) = image.decoded.as_ref() else {
            ui.centered_and_justified(|ui| {
                ui.label(egui::RichText::new("Подготовка изображения…").color(egui::Color32::WHITE));
            });
            return;
        };
        if image.texture.as_ref().is_none_or(|(gen, _)| *gen != image.gen) {
            let texture = ui.ctx().load_texture(
                format!("operator-image-{}", image.gen),
                decoded.clone(),
                egui::TextureOptions::LINEAR,
            );
            image.texture = Some((image.gen, texture));
        }
        if let Some((_, texture)) = image.texture.as_ref() {
            let aspect = decoded.width() as f32 / decoded.height().max(1) as f32;
            let size = fit_operator_size(available, aspect);
            ui.centered_and_justified(|ui| {
                ui.add(egui::Image::new((texture.id(), size)));
            });
        }
    }
}

fn fit_operator_size(available: egui::Vec2, aspect: f32) -> egui::Vec2 {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        16.0 / 9.0
    };
    if available.x / available.y > aspect {
        egui::vec2(available.y * aspect, available.y)
    } else {
        egui::vec2(available.x, available.x / aspect)
    }
}

fn operator_ppt_click(ppt: &OperatorPpt) -> Option<i32> {
    ppt.click
        .filter(|_| ppt.animation_slide == ppt.slide)
}

fn operator_ppt_click_count(ppt: &OperatorPpt) -> Option<i32> {
    ppt.click_count
        .filter(|_| ppt.animation_slide == ppt.slide)
}

fn operator_ppt_matches(ppt: &OperatorPpt, target: PptTarget) -> bool {
    if ppt.slide != Some(target.slide) {
        return false;
    }
    match target.click {
        None => true,
        // -2 — служебное «после всех анимаций». PowerPoint не возвращает
        // отрицательный ClickIndex, поэтому успех определяется достижением
        // подтверждённого ClickCount, а не буквальным равенством -2.
        Some(-2) => match (operator_ppt_click(ppt), operator_ppt_click_count(ppt)) {
            (Some(click), Some(count)) => click >= count,
            _ => false,
        },
        Some(click) => operator_ppt_click(ppt) == Some(click),
    }
}

fn operator_ppt_intent_candidate(
    ppt: &OperatorPpt,
    group_target: Option<(u32, Option<i32>)>,
    catch_up: bool,
    identity_ok: bool,
    state_allows_intent: bool,
    follow_error: bool,
    now: Instant,
) -> Option<(u32, i32)> {
    let observed = ppt.slide.map(|slide| (slide, operator_ppt_click(ppt)));
    let differs = match (observed, group_target) {
        (Some((slide, click)), Some((target, target_click))) => {
            slide != target
                || target_click.is_some_and(|target_click| click != Some(target_click))
        }
        _ => false,
    };
    if !differs
        || !identity_ok
        || !state_allows_intent
        || !ppt.ready
        || catch_up
        || ppt.pending_unknown.is_some()
        || !ppt.queued.is_empty()
        || ppt.desired.is_some()
        || ppt.in_flight.is_some()
        || ppt.suppressed.is_some()
        || follow_error
        || ppt.intent_sent_for == observed
        || now < ppt.suppress_until
        || ppt.last_observed != observed
        || now.duration_since(ppt.observed_since) < OPERATOR_LOCAL_INTENT_STABLE
    {
        return None;
    }
    observed.and_then(|(slide, click)| click.map(|click| (slide, click)))
}

fn operator_ppt_clear_suppression(ppt: &mut OperatorPpt) {
    ppt.suppressed = None;
    ppt.no_progress = 0;
    ppt.retry_at = None;
    ppt.correction_started = None;
    ppt.last_forward_at = None;
    ppt.best_distance = None;
    ppt.corrections = 0;
}

fn operator_ppt_set_target(ppt: &mut OperatorPpt, target: (u32, Option<i32>), now: Instant) {
    let target = PptTarget {
        slide: target.0,
        click: target.1,
    };
    if let Some(suppressed) = &ppt.suppressed {
        if suppressed.target != target {
            operator_ppt_clear_suppression(ppt);
        } else {
            // Недостижимая цель не отправляется повторно без явного
            // восстановления/нового намерения.
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_CORRECTION_SUPPRESSED gen={} slide={} click={:?} age_ms={} reason={}",
                ppt.gen,
                suppressed.target.slide,
                suppressed.target.click,
                now.duration_since(suppressed.since).as_millis(),
                suppressed.reason
            );
            return;
        }
    }
    if ppt.desired == Some(target) && ppt.in_flight.is_none() && ppt.queued.is_empty() {
        return;
    }
    // Абсолютное намерение заменяет ещё не начатую очередь. Выполняемый
    // COM-вызов не отменяется состоянием: дождёмся его подтверждения.
    ppt.desired = None;
    ppt.queued.clear();
    ppt.pending_unknown = None;
    ppt.unknown_since = None;
    ppt.retry_at = None;
    ppt.no_progress = 0;
    ppt.correction_started = None;
    ppt.last_forward_at = None;
    ppt.best_distance = None;
    ppt.corrections = 0;
    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
    if let Some(flight) = ppt.in_flight.as_ref() {
        if flight.target == target {
            // Эта же операция уже выполняется; новая копия не нужна.
            return;
        }
    } else if operator_ppt_matches(ppt, target) {
        // Только при отсутствии выполняемой операции совпадение с фактической
        // позицией означает, что цель уже достигнута.
        return;
    }
    // Неизвестный ClickCount не даёт права угадывать число шагов или
    // перескакивать на следующий слайд. Ждём подтверждения ограниченно.
    let confirmed_click = operator_ppt_click(ppt);
    let confirmed_count = operator_ppt_click_count(ppt);
    if confirmed_count.is_none()
        && (target.click.is_some_and(|click| click > 0)
            || (confirmed_click.is_some()
                && ppt.slide.is_some_and(|slide| target.slide == slide.saturating_add(1))))
    {
        ppt.pending_unknown = Some(target);
        ppt.unknown_since = Some(now);
        return;
    }
    // Переход через границу одного слайда сохраняет подтверждённые шаги
    // текущего слайда, если PowerPoint уже сообщил ClickCount. Очередь
    // ограничена так же, как у Agent: переполнение не превращается в
    // абсолютный переход, пропускающий эффекты.
    if let (Some(current), Some(count), Some(current_click)) =
        (ppt.slide, confirmed_count, confirmed_click)
    {
        if target.slide == current.saturating_add(1)
            && target.click == Some(0)
            && current_click >= 0
            && current_click < count
        {
            for click in (current_click + 1)..=count {
                let step = PptTarget {
                    slide: current,
                    click: Some(click),
                };
                if step == target || operator_ppt_matches(ppt, step) {
                    continue;
                }
                if ppt.queued.len() >= OPERATOR_MAX_SEQUENCE {
                    jlog!(
                        "[OperatorRuntime] OPERATOR_NAV_SEQUENCE_OVERFLOW gen={} limit={} target={}/{:?}",
                        ppt.gen,
                        OPERATOR_MAX_SEQUENCE,
                        target.slide,
                        target.click
                    );
                    return;
                }
                ppt.queued.push_back(step);
            }
        }
    }
    if !operator_ppt_matches(ppt, target) {
        if ppt.queued.len() >= OPERATOR_MAX_SEQUENCE {
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_SEQUENCE_OVERFLOW gen={} limit={} target={}/{:?} action=final_rejected",
                ppt.gen,
                OPERATOR_MAX_SEQUENCE,
                target.slide,
                target.click
            );
        } else {
            ppt.queued.push_back(target);
        }
    }
    if ppt.desired.is_none() {
        ppt.desired = ppt.queued.pop_front();
    }
}

/// Добавить последовательную цель, не очищая уже принятую очередь. Нужно для
/// быстрых Next самостоятельного показа: A→B→C не должны терять B.
fn operator_ppt_queue_target(ppt: &mut OperatorPpt, target: (u32, Option<i32>), now: Instant) -> bool {
    let target = PptTarget {
        slide: target.0,
        click: target.1,
    };
    // Совпадение с фактической позицией отменяет новое действие только в
    // полностью спокойном состоянии. Если уже есть выполняемая или принятая
    // операция, повторное посещение позиции является законным намерением.
    if ppt.desired.is_none() && ppt.queued.is_empty() {
        if let Some(flight) = ppt.in_flight.as_ref() {
            if flight.target == target {
                return true;
            }
        } else if operator_ppt_matches(ppt, target) {
            return true;
        }
    }
    if ppt.queued.len() >= OPERATOR_MAX_SEQUENCE {
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_SEQUENCE_OVERFLOW gen={} limit={} target={}/{:?}",
            ppt.gen,
            OPERATOR_MAX_SEQUENCE,
            target.slide,
            target.click
        );
        return false;
    }
    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
    ppt.queued.push_back(target);
    if ppt.desired.is_none() {
        ppt.desired = ppt.queued.pop_front();
    }
    true
}

fn operator_ppt_take_timeout(
    ppt: &mut OperatorPpt,
    now: Instant,
) -> Option<(PptTarget, u128)> {
    let flight = ppt.in_flight.as_mut()?;
    if flight.timed_out || now < flight.deadline {
        return None;
    }
    flight.timed_out = true;
    ppt.desired = None;
    ppt.queued.clear();
    ppt.suppressed = Some(PptSuppression {
        target: flight.target,
        reason: "COM-переход не завершился за отведённое время".into(),
        since: now,
    });
    Some((
        flight.target,
        now.duration_since(flight.started_at).as_millis(),
    ))
}

fn operator_ppt_pump(
    ppt: &mut OperatorPpt,
    host: &ppt::Host,
    now: Instant,
) -> PptPumpOutcome {
    let gen = ppt.gen;
    operator_ppt_pump_with(
        ppt,
        |target, request_id| match target.click {
            Some(click) => host.goto_click_checked(
                gen,
                request_id,
                target.slide as usize,
                click,
                false,
            ),
            None => host.goto_checked(gen, request_id, target.slide as usize),
        },
        now,
    )
}

/// Та же очередь, но отправка команды вынесена в замыкание. Это позволяет
/// детерминированно проверять фактическую последовательность вызовов backend.
fn operator_ppt_pump_with(
    ppt: &mut OperatorPpt,
    mut send: impl FnMut(PptTarget, u64) -> Result<(), String>,
    now: Instant,
) -> PptPumpOutcome {
    let mut outcome = PptPumpOutcome::default();
    if ppt.in_flight.is_some() || ppt.suppressed.is_some() {
        return outcome;
    }
    if ppt.retry_at.is_some_and(|retry| now < retry) {
        return outcome;
    }
    if ppt.desired.is_some_and(|target| operator_ppt_matches(ppt, target)) {
        ppt.desired = None;
        ppt.no_progress = 0;
    }
    if ppt.desired.is_none() {
        if let Some(next) = ppt.queued.pop_front() {
            ppt.desired = Some(next);
        }
    }
    let Some(target) = ppt.desired else { return outcome };
    // Не сбрасываем лучшую достигнутую позицию при повторной сверке: иначе
    // колебание 1→2→1→2 снова выглядело бы движением вперёд.
    if let Some(distance) = operator_ppt_goal_distance(ppt, target) {
        ppt.best_distance = Some(ppt.best_distance.map_or(distance, |best| best.min(distance)));
    }
    let request_id = ppt.request_seq.wrapping_add(1).max(1);
    ppt.request_seq = request_id;
    // Позиция, которую вернёт COM после этой команды, является эхом, а не
    // самостоятельным действием оператора.
    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
    let result = send(target, request_id);
    match result {
        Ok(()) => {
            ppt.retry_at = None;
            outcome.started = true;
            ppt.in_flight = Some(OperatorPptFlight {
                request_id,
                target,
                started_position: (ppt.slide, ppt.click),
                started_at: now,
                deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
                timed_out: false,
            });
            jlog!(
                "[OperatorRuntime] OPERATOR_POSITION_UPDATED gen={} slide={} click={:?} request={request_id}",
                ppt.gen,
                target.slide,
                target.click
            );
        }
        Err(reason) => {
            ppt.desired = None;
            ppt.queued.clear();
            ppt.suppressed = Some(PptSuppression {
                target,
                reason: reason.clone(),
                since: now,
            });
            outcome.suppressed = true;
            outcome.error = Some(format!("операторский переход: {reason}"));
            outcome.notice = Some("Операторский переход подавлен после ошибки COM".into());
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_CORRECTION_SUPPRESSED gen={} slide={} click={:?} reason={reason}",
                ppt.gen,
                target.slide,
                target.click
            );
        }
    }
    outcome
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PptProgress {
    Reached,
    Forward,
    Unchanged,
    Backward,
}

/// Направленный прогресс относительно стартовой позиции операции. Простое
/// изменение позиции не считается приближением к цели: колебание 1→2→1→2
/// должно исчерпывать общий бюджет коррекций.
fn operator_ppt_goal_distance(ppt: &OperatorPpt, target: PptTarget) -> Option<i64> {
    let current_slide = ppt.slide?;
    let slide_distance =
        (i64::from(current_slide) - i64::from(target.slide)).abs();
    if slide_distance > 0 {
        // Слайд важнее шага: расстояние по слайдам не должно перекрываться
        // небольшим изменением ClickIndex.
        return Some(slide_distance.saturating_mul(1_000_000));
    }
    match (target.click, operator_ppt_click(ppt)) {
        (Some(target_click), Some(current_click)) => {
            Some((i64::from(target_click) - i64::from(current_click)).abs())
        }
        _ => Some(0),
    }
}

fn operator_ppt_progress(ppt: &mut OperatorPpt, flight: &OperatorPptFlight) -> PptProgress {
    if operator_ppt_matches(ppt, flight.target) {
        return PptProgress::Reached;
    }
    let Some(distance) = operator_ppt_goal_distance(ppt, flight.target) else {
        return PptProgress::Unchanged;
    };
    let best = ppt.best_distance.unwrap_or_else(|| {
        // Первый расчёт после отправки команды: стартовая позиция операции.
        let (slide, click) = flight.started_position;
        slide.map_or(distance, |slide| {
            let slide_distance =
                (i64::from(slide) - i64::from(flight.target.slide)).abs();
            if slide_distance > 0 {
                slide_distance.saturating_mul(1_000_000)
            } else {
                match (flight.target.click, click) {
                    (Some(target_click), Some(start_click)) => {
                        (i64::from(target_click) - i64::from(start_click)).abs()
                    }
                    _ => distance,
                }
            }
        })
    });
    if distance < best {
        ppt.best_distance = Some(distance);
        PptProgress::Forward
    } else if distance > best {
        PptProgress::Backward
    } else {
        PptProgress::Unchanged
    }
}

fn operator_ppt_completed(
    ppt: &mut OperatorPpt,
    request_id: u64,
    result: &Result<(), String>,
    now: Instant,
) -> PptPumpOutcome {
    let mut outcome = PptPumpOutcome::default();
    let Some(flight) = ppt.in_flight.as_ref().filter(|flight| {
        flight.request_id == request_id
    }).copied() else {
        return outcome;
    };
    ppt.in_flight = None;
    if let Err(error) = result {
        if flight.timed_out {
            // Поздняя ошибка уже истёкшей операции не отменяет новое явное
            // намерение, принятое после timeout. Старый runtime и очередь
            // остаются под наблюдением; новый запрос не отправляется вслепую.
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_LATE_ERROR gen={} slide={} click={:?} request={request_id} reason={error}",
                ppt.gen,
                flight.target.slide,
                flight.target.click
            );
            outcome.error = Some(format!(
                "поздняя ошибка предыдущего перехода PowerPoint: {error}"
            ));
            return outcome;
        }
        ppt.desired = None;
        ppt.queued.clear();
        ppt.retry_at = None;
        ppt.suppressed = Some(PptSuppression {
            target: flight.target,
            reason: error.clone(),
            since: now,
        });
        outcome.suppressed = true;
        outcome.error = Some(format!("переход PowerPoint: {error}"));
        outcome.notice = Some("Операторский переход подавлен после ошибки COM".into());
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_CORRECTION_SUPPRESSED gen={} slide={} click={:?} reason={error}",
            ppt.gen,
            flight.target.slide,
            flight.target.click
        );
        return outcome;
    }
    let reached = operator_ppt_matches(ppt, flight.target);
    if reached {
        ppt.no_progress = 0;
        ppt.retry_at = None;
        ppt.correction_started = None;
        ppt.last_forward_at = None;
        ppt.best_distance = None;
        ppt.corrections = 0;
        if ppt
            .suppressed
            .as_ref()
            .is_some_and(|suppressed| suppressed.target == flight.target)
        {
            operator_ppt_clear_suppression(ppt);
            outcome.recovered = true;
            jlog!(
                "[OperatorRuntime] OPERATOR_NAV_RECOVERED gen={} slide={} click={:?}",
                ppt.gen,
                flight.target.slide,
                flight.target.click
            );
        }
        return outcome;
    }
    let progress = operator_ppt_progress(ppt, &flight);
    if progress == PptProgress::Forward {
        ppt.no_progress = 0;
        ppt.retry_at = None;
        ppt.last_forward_at = Some(now);
        return outcome;
    }
    if flight.timed_out {
        // После timeout недостижимая команда не повторяется; подавление
        // снимается только достижением цели или явным восстановлением.
        return outcome;
    }
    // Успешный GotoCompleted сам по себе не доказывает достижение цели.
    // Движение в противоположном направлении и колебание позиции не
    // сбрасывают защиту.
    ppt.no_progress = ppt.no_progress.saturating_add(1);
    ppt.corrections = ppt.corrections.saturating_add(1);
    let started = *ppt.correction_started.get_or_insert(now);
    let baseline = ppt.last_forward_at.unwrap_or(flight.started_at);
    if progress == PptProgress::Backward {
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_DIRECTION_MISMATCH gen={} slide={}/{:?} target={}/{:?}",
            ppt.gen,
            ppt.slide.map_or(0, |slide| slide),
            operator_ppt_click(ppt),
            flight.target.slide,
            flight.target.click
        );
    }
    let over_budget = ppt.no_progress >= OPERATOR_PPT_MAX_NO_PROGRESS
        || ppt.corrections >= OPERATOR_PPT_MAX_CORRECTIONS
        || now.saturating_duration_since(baseline) >= OPERATOR_PPT_CORRECTION_BUDGET;
    if over_budget {
        ppt.desired = None;
        ppt.queued.clear();
        ppt.retry_at = None;
        ppt.suppressed = Some(PptSuppression {
            target: flight.target,
            reason: if progress == PptProgress::Backward {
                "позиция уходит от цели; циклические коррекции остановлены".into()
            } else {
                "нет фактического прогресса после COM-перехода".into()
            },
            since: now,
        });
        outcome.suppressed = true;
        outcome.error = Some(format!(
            "операторский переход {}/{:?} не приблизился к цели после {} коррекций; повтор подавлен",
            flight.target.slide,
            flight.target.click,
            ppt.corrections
        ));
        outcome.notice =
            Some("Операторское окно не достигло цели; повторные коррекции остановлены".into());
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_NO_PROGRESS gen={} slide={} click={:?} attempts={} corrections={} elapsed_ms={}",
            ppt.gen,
            flight.target.slide,
            flight.target.click,
            ppt.no_progress,
            ppt.corrections,
            now.saturating_duration_since(started).as_millis()
        );
    } else {
        // Ограниченная повторная сверка: не чаще, чем раз в RETRY_DELAY.
        ppt.retry_at = Some(now + OPERATOR_PPT_RETRY_DELAY);
        outcome.notice = Some("Позиция PowerPoint не подтвердила шаг; выполняется повторная сверка".into());
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_NO_PROGRESS_RETRY gen={} slide={} click={:?} attempt={} correction={}",
            ppt.gen,
            flight.target.slide,
            flight.target.click,
            ppt.no_progress,
            ppt.corrections
        );
    }
    outcome
}

fn operator_video_control(video: &mut OperatorVideo, control: VideoControl) {
    match control {
        VideoControl::Start => video.player.play(),
        VideoControl::Pause => video.player.pause(),
        VideoControl::Resume => video.player.resume(),
        VideoControl::Stop => video.player.stop(),
        VideoControl::Restart => video.player.restart(),
        VideoControl::SetMuted(_) => {}
        VideoControl::Seek(position) => video.player.seek_to(position),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_arrow_edge_ignores_hold_and_detects_new_press() {
        assert_eq!(
            physical_arrow_edge(false, true, (false, false)).0,
            Some(ppt::NavAction::Next)
        );
        assert_eq!(
            physical_arrow_edge(false, true, (false, true)).0,
            None,
            "удержание и автоповтор не создают новую команду"
        );
        assert_eq!(
            physical_arrow_edge(true, false, (false, false)).0,
            Some(ppt::NavAction::Previous)
        );
        assert_eq!(
            physical_arrow_edge(false, true, (false, false)).1,
            (false, true)
        );
    }

    fn ppt_flow(slide: u32, click: i32, count: Option<i32>) -> OperatorPpt {
        OperatorPpt {
            gen: 1,
            hwnd: 0,
            total: Some(10),
            slide: Some(slide),
            click: Some(click),
            click_count: count,
            ready: true,
            desired: None,
            queued: VecDeque::new(),
            pending_unknown: None,
            unknown_since: None,
            in_flight: None,
            request_seq: 0,
            no_progress: 0,
            retry_at: None,
            animation_slide: Some(slide),
            previous_slide: None,
            correction_started: None,
            last_forward_at: None,
            best_distance: None,
            corrections: 0,
            suppressed: None,
            path: PathBuf::from("C:\\deck.pptx"),
            doc_name: "deck.pptx".into(),
            suppress_until: Instant::now(),
            last_observed: Some((slide, Some(click))),
            observed_since: Instant::now(),
            blocked_notice_at: None,
            blocked_position: None,
            intent_sent_for: None,
        native_action_inflight: None,
        }
    }

    #[test]
    fn operator_config_defaults_to_disabled_and_muted_audio() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(!cfg.operator_show_material);
        assert!(cfg.operator_local_muted);
        assert!(!cfg.operator_auto_open);
        let old: Config = serde_json::from_str(r#"{"operator_auto_open":true}"#).unwrap();
        assert!(!old.operator_show_material, "старое окно оператора не включает материал");
        let ignored: Config =
            serde_json::from_str(r#"{"operator_show_material":true,"operator_local_muted":false}"#)
                .unwrap();
        assert!(
            !ignored.operator_show_material,
            "опция операторского материала не восстанавливается при новом запуске"
        );
        assert!(!ignored.operator_local_muted, "независимый звук сохраняется");
        let mut session = Config::default();
        session.operator_show_material = true;
        let json = serde_json::to_string(&session).unwrap();
        assert!(!json.contains("operator_show_material"));
    }

    #[test]
    fn operator_runtime_new_keeps_independent_audio_flag() {
        assert!(OperatorRuntime::new(true).local_muted);
        assert!(!OperatorRuntime::new(false).local_muted);
    }

    #[test]
    fn operator_button_distinguishes_hidden_closed_and_visible() {
        let mut runtime = OperatorRuntime::default();
        runtime.state = OperatorRuntimeState::Visible;
        assert_eq!(runtime.button_label(), "Скрыть");
        runtime.state = OperatorRuntimeState::Hidden;
        assert_eq!(runtime.button_label(), "Показать");
        runtime.state = OperatorRuntimeState::Idle;
        runtime.closed_by_user = true;
        assert_eq!(runtime.button_label(), "Открыть у оператора");
        runtime.state = OperatorRuntimeState::Failed;
        assert_eq!(runtime.button_label(), "Восстановить");
    }

    #[test]
    fn animation_prefetch_window_uses_xml_map_and_current_slide() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 20);
        let mut analysis = crate::pptx_analysis::PptxAnalysis {
            slide_count: 20,
            ..Default::default()
        };
        for slide in 1..=20u32 {
            let mut info = crate::pptx_analysis::SlideAnimationInfo {
                slide,
                estimated_steps: Some(0),
                confidence: crate::pptx_analysis::AnimationConfidence::NoSequentialAnimations,
                ..Default::default()
            };
            if slide == 10 {
                info.estimated_steps = Some(4);
                info.confidence = crate::pptx_analysis::AnimationConfidence::Estimated;
            }
            analysis.slide_animations.insert(slide, info);
        }
        app.pptx_analysis.set_ready(
            1,
            PathBuf::from("C:\\standalone.pptx"),
            &"a".repeat(64),
            analysis,
        );
        app.operator_runtime_refresh_animation_metadata(Some(10), Instant::now());
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(4));
        assert!(
            app.operator_runtime.animation_prefetched.is_empty(),
            "переиспользование XML-карты не выдаётся за COM-уточнение"
        );
        assert_eq!(
            animation_prefetch_order(10, 20, &std::collections::BTreeSet::new()),
            vec![10, 9, 11, 8, 12, 7, 13]
        );
        let requested: std::collections::BTreeSet<u32> = (7..=13).collect();
        assert!(
            animation_prefetch_order(10, 20, &requested).is_empty(),
            "повторно весь диапазон не запрашивается"
        );
        assert_eq!(
            animation_prefetch_order(11, 20, &requested),
            vec![14],
            "при сдвиге окна запрашивается только новый слайд"
        );
        assert_eq!(
            animation_prefetch_order(1, 20, &std::collections::BTreeSet::new()),
            vec![1, 2, 3, 4],
            "граница первого слайда"
        );
        assert_eq!(
            animation_prefetch_order(20, 20, &std::collections::BTreeSet::new()),
            vec![20, 19, 18, 17],
            "граница последнего слайда"
        );
        assert!(!app.operator_runtime.animation_settled);
    }

    #[test]
    fn pdf_page_step_respects_both_edges_and_unknown_total() {
        assert_eq!(pdf_page_step(1, Some(3), -1), None);
        assert_eq!(pdf_page_step(1, Some(3), 1), Some(2));
        assert_eq!(pdf_page_step(3, Some(3), 1), None);
        assert_eq!(pdf_page_step(3, Some(3), -1), Some(2));
        assert_eq!(pdf_page_step(2, None, 1), Some(3));
        assert_eq!(pdf_page_step(2, None, -1), Some(1));
    }

    #[test]
    fn visibility_button_uses_confirmed_state_and_backoff_is_bounded() {
        let mut runtime = OperatorRuntime::default();
        runtime.ppt = Some(ppt_flow(1, 0, Some(2)));
        assert_eq!(visibility_backoff(1), Duration::from_millis(400));
        assert_eq!(visibility_backoff(2), Duration::from_millis(800));
        assert_eq!(visibility_backoff(8), OPERATOR_VISIBILITY_MAX_BACKOFF);
        runtime.visibility_confirmed = Some(true);
        assert_eq!(runtime.button_label(), "Скрыть");
        runtime.visibility_confirmed = Some(false);
        assert_eq!(runtime.button_label(), "Показать");
        runtime.visibility_confirmed = None;
        runtime.visibility_target = Some(false);
        assert_eq!(
            runtime.button_label(),
            "Скрыть",
            "ошибка Hide не превращает кнопку в Показать"
        );
        runtime.visibility_pending = Some((3, false));
        assert_eq!(runtime.button_label(), "Скрыть…");
        runtime.visibility_pending = Some((4, true));
        assert_eq!(runtime.button_label(), "Показать…");
    }

    #[test]
    fn failed_automatic_show_does_not_offer_show_for_visible_window() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        app.operator_runtime.visible = true;
        app.operator_runtime.visibility_target = Some(true);
        app.operator_runtime.visibility_request_origin_user = false;
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_pending = Some((1, true));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 1,
                generation: 40,
                visible: true,
                result: Err("HWND не подтверждён".into()),
            }
        ));
        assert_eq!(app.operator_runtime.visibility_target, None);
        assert_eq!(
            app.operator_runtime.button_label(),
            "Скрыть",
            "неподтверждённый автоматический Show не выдаётся за фактический"
        );
    }

    #[test]
    fn repeated_visibility_failures_exhaust_without_fake_button_state() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.visibility_target = Some(false);
        app.operator_runtime.visibility_request_origin_user = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        for request in 1..=OPERATOR_VISIBILITY_MAX_FAILURES {
            app.operator_runtime.visibility_pending = Some((u64::from(request), false));
            assert!(app.operator_runtime_on_ppt_event(
                40,
                &ppt::PptEvent::VisibilityConfirmed {
                    request_id: u64::from(request),
                    generation: 40,
                    visible: false,
                    result: Err("HWND не подтверждён".into()),
                }
            ));
        }
        assert!(app.operator_runtime.visibility_exhausted);
        assert_eq!(
            app.operator_runtime.button_label(),
            "Скрыть",
            "подпись не подтверждает несостоявшееся скрытие"
        );
        assert_ne!(app.operator_runtime.state, OperatorRuntimeState::Failed);
        assert!(app.operator_runtime.ppt.is_some(), "runtime сохранён");
        assert!(
            app.operator_runtime.visibility_retry_at.is_some(),
            "отложенная сверка не теряется"
        );
    }

    #[test]
    fn operator_ppt_cross_slide_target_keeps_known_animation_steps() {
        let mut ppt = ppt_flow(5, 0, Some(4));
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 5, click: Some(1) }));
        let queued: Vec<(u32, Option<i32>)> = ppt
            .queued
            .iter()
            .map(|target| (target.slide, target.click))
            .collect();
        assert_eq!(
            queued,
            vec![
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
            ],
            "локальный операторский PowerPoint не перескакивает шаги знакомого слайда"
        );
    }

    #[test]
    fn operator_ppt_unknown_count_does_not_invent_animation_steps() {
        let mut ppt = ppt_flow(5, 0, None);
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert_eq!(ppt.desired, None, "неизвестный ClickCount не перескакивает слайд");
        assert!(ppt.queued.is_empty(), "неизвестный ClickCount не превращается в шаги");
        assert_eq!(
            ppt.pending_unknown,
            Some(PptTarget { slide: 6, click: Some(0) }),
            "цель сохраняется до подтверждения ClickCount"
        );
    }

    #[test]
    fn operator_ppt_absolute_target_replaces_pending_steps() {
        let mut ppt = ppt_flow(5, 0, Some(4));
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert!(ppt.desired.is_some());
        assert_eq!(ppt.queued.len(), 4);
        operator_ppt_set_target(&mut ppt, (8, None), Instant::now());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 8, click: None }));
        assert!(
            ppt.queued.is_empty(),
            "явная новая цель не проигрывает старую последовательность"
        );
    }

    #[test]
    fn operator_runtime_ignores_stale_generations() {
        let mut runtime = OperatorRuntime::default();
        runtime.ppt = Some(ppt_flow(5, 0, Some(4)));
        runtime.ppt.as_mut().unwrap().gen = 100;
        assert!(runtime.owns_ppt(100));
        assert!(!runtime.owns_ppt(99));
        runtime.video = Some(OperatorVideo {
            gen: 200,
            player: video::mock_for_tests(),
            hwnd: None,
            phase: VideoPhase::Preparing,
            position: None,
            duration: None,
            desired_after_ready: None,
            pending_control: None,
            muted_desired: true,
            muted_confirmed: None,
        });
        assert!(runtime.owns_video(200));
        assert!(!runtime.owns_video(199));
        assert!(
            !runtime.owns_ppt(200) && !runtime.owns_video(100),
            "поколения разных форматов не смешиваются"
        );
    }

    #[test]
    fn operator_image_and_pdf_fit_preserve_aspect_and_do_not_stretch() {
        let wide = fit_operator_size(egui::vec2(400.0, 400.0), 16.0 / 9.0);
        assert!((wide.x / wide.y - 16.0 / 9.0).abs() < 0.001);
        assert!(wide.x <= 400.0 && wide.y <= 400.0);
        let tall = fit_operator_size(egui::vec2(400.0, 200.0), 1.0 / 2.0);
        assert!((tall.x / tall.y - 0.5).abs() < 0.001);
        assert!(tall.x <= 400.0 && tall.y <= 200.0);
    }

    #[test]
    fn ppt_com_busy_tracks_runtime_ownership_not_standalone_position() {
        let mut runtime = OperatorRuntime::default();
        assert!(!runtime.ppt_com_busy());
        let file = FileMeta {
            sha256: "a".repeat(64),
            size: 1,
            name: "deck.pptx".into(),
        };
        runtime.material = Some(OperatorMaterial {
            group_id: 7,
            standalone: false,
            kind: MaterialKind::PowerPoint,
            file: file.clone(),
            path: PathBuf::from("C:\\deck.pptx"),
            total_hint: Some(10),
        });
        runtime.standalone = false;
        assert!(runtime.ppt_com_busy(), "групповой PPTX владеет COM");
        runtime.material = None;
        runtime.pending_open = Some(PendingOpen {
            material: OperatorMaterial {
                group_id: 7,
                standalone: false,
                kind: MaterialKind::PowerPoint,
                file,
                path: PathBuf::from("C:\\deck.pptx"),
                total_hint: Some(10),
            },
            visible: true,
            foreground: false,
            requested_at: Instant::now(),
        });
        assert!(runtime.ppt_com_busy(), "Preparing PPTX защищает COM");
        runtime.pending_open = None;
        runtime.closing = Some(OperatorClosing {
            generation: 1,
            kind: MaterialKind::PowerPoint,
            started: Instant::now(),
            deadline: Instant::now(),
            done: None,
            wait_ppt: true,
            reason: "close".into(),
            path: Some(PathBuf::from("C:\\deck.pptx")),
            doc_name: "deck.pptx".into(),
            pdf: None,
            video: None,
            confirmed: false,
        });
        assert!(runtime.ppt_com_busy(), "незавершённое закрытие защищает COM");
        runtime.closing.as_mut().unwrap().confirmed = true;
        assert!(!runtime.ppt_com_busy());
    }

    #[test]
    fn operator_is_never_a_fleet_participant_or_local_target() {
        use crate::show_coordinator::{ParticipantSeed, ShowCoordinator};
        let mut coordinator = ShowCoordinator::default();
        coordinator.start(
            1,
            crate::fleet::protocol::FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "deck.pptx".into(),
            },
            vec![ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: false,
                raster_show: true,
                chairman_ack: false,
            }],
        );
        let active = coordinator.active().unwrap();
        assert_eq!(active.participants.len(), 1);
        assert!(active.participants.contains_key("agent-a"));
        assert!(
            active
                .participants
                .keys()
                .all(|agent_id| agent_id != "controller-operator"
                    && agent_id != crate::show_coordinator::LOCAL_TARGET),
            "операторский runtime не является демонстрационным участником"
        );
    }

    #[test]
    fn ppt_success_without_position_change_is_bounded_and_suppressed() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        for attempt in 1..=OPERATOR_PPT_MAX_NO_PROGRESS {
            let target = PptTarget { slide: 5, click: Some(attempt as i32) };
            ppt.desired = Some(target);
            ppt.in_flight = Some(OperatorPptFlight {
                request_id: attempt as u64,
                target,
                started_position: (Some(5), Some(0)),
                started_at: now,
                deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
                timed_out: false,
            });
            let outcome = operator_ppt_completed(
                &mut ppt,
                attempt as u64,
                &Ok(()),
                now + Duration::from_millis(attempt as u64 * 10),
            );
            if attempt < OPERATOR_PPT_MAX_NO_PROGRESS {
                assert!(!outcome.suppressed);
                assert_eq!(ppt.no_progress, attempt);
                assert!(ppt.retry_at.is_some());
            } else {
                assert!(outcome.suppressed);
                assert!(outcome.error.is_some());
                assert!(ppt.suppressed.is_some());
                assert!(ppt.desired.is_none());
                assert!(ppt.queued.is_empty());
                assert!(ppt.retry_at.is_none());
            }
        }
        assert_eq!(ppt.slide, Some(5), "позиция не была придумана");
        assert_eq!(ppt.click, Some(0));
    }

    #[test]
    fn navigation_suppression_keeps_window_usable_and_shows_short_problem() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        app.operator_runtime_apply_ppt_outcome(PptPumpOutcome {
            suppressed: true,
            error: Some("COM technical detail".into()),
            notice: Some("internal notice Some(-2)".into()),
            recovered: false,
            started: false,
        });
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        assert_eq!(
            app.operator_runtime.user_problem(),
            Some("Переход не выполнен")
        );
        assert_eq!(
            app.operator_runtime.error.as_deref(),
            Some("COM technical detail"),
            "подробности остаются для журнала/диагностики"
        );
    }

    #[test]
    fn previous_slide_after_all_animations_is_reached_at_click_count() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 3, Some(3));
        let target = PptTarget { slide: 5, click: Some(-2) };
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 70,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        let outcome = operator_ppt_completed(&mut ppt, 70, &Ok(()), now);
        assert!(!outcome.suppressed);
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.no_progress, 0);
        assert!(operator_ppt_matches(&ppt, target));
    }

    #[test]
    fn ppt_partial_progress_does_not_count_as_no_progress() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.desired = Some(PptTarget { slide: 5, click: Some(3) });
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 7,
            target: PptTarget { slide: 5, click: Some(3) },
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        ppt.click = Some(2);
        ppt.animation_slide = Some(5);
        let outcome = operator_ppt_completed(&mut ppt, 7, &Ok(()), now);
        assert!(!outcome.suppressed);
        assert_eq!(ppt.no_progress, 0);
        assert!(ppt.retry_at.is_none());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 5, click: Some(3) }));
    }

    #[test]
    fn ppt_reaching_target_clears_suppression_and_recovers() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(1) };
        ppt.suppressed = Some(PptSuppression {
            target,
            reason: "timeout".into(),
            since: now,
        });
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 9,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: true,
        });
        ppt.click = Some(1);
        ppt.animation_slide = Some(5);
        let outcome = operator_ppt_completed(&mut ppt, 9, &Ok(()), now);
        assert!(outcome.recovered);
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.no_progress, 0);
    }

    #[test]
    fn stale_ppt_completion_is_ignored() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 10,
            target: PptTarget { slide: 5, click: Some(1) },
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        let outcome = operator_ppt_completed(&mut ppt, 99, &Ok(()), now);
        assert!(!outcome.suppressed && !outcome.recovered);
        assert!(ppt.in_flight.is_some(), "старое подтверждение не завершает новую операцию");
        assert_eq!(ppt.no_progress, 0);
    }

    #[test]
    fn ppt_timeout_suppresses_unreachable_target_and_keeps_explicit_recovery() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(1) };
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 11,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + Duration::from_millis(1),
            timed_out: false,
        });
        assert_eq!(
            operator_ppt_take_timeout(&mut ppt, now + Duration::from_secs(5)),
            Some((target, 5000))
        );
        assert!(ppt.suppressed.is_some());
        assert!(ppt.desired.is_none());
        assert!(operator_ppt_take_timeout(&mut ppt, now + Duration::from_secs(6)).is_none());
        // Позднее завершение без прогресса не запускает новую серию.
        let outcome = operator_ppt_completed(
            &mut ppt,
            11,
            &Ok(()),
            now + Duration::from_secs(7),
        );
        assert!(!outcome.suppressed);
        assert!(ppt.suppressed.is_some());
    }

    #[test]
    fn stable_local_intent_is_processed_without_new_telemetry() {
        use crate::show_coordinator::ParticipantSeed;
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let file = FileMeta {
            sha256: "a".repeat(64),
            size: 1,
            name: "deck.pptx".into(),
        };
        app.show_control.start(
            7,
            file.clone(),
            vec![ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            }],
        );
        let now = Instant::now();
        let mut flow = ppt_flow(2, 0, Some(2));
        flow.gen = 50;
        flow.ready = true;
        flow.last_observed = Some((2, Some(0)));
        flow.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE - Duration::from_millis(50);
        flow.suppress_until = now - Duration::from_millis(1);
        flow.intent_sent_for = None;
        app.operator_runtime.material = Some(OperatorMaterial {
            group_id: 7,
            standalone: false,
            kind: MaterialKind::PowerPoint,
            file,
            path: PathBuf::from("C:\\deck.pptx"),
            total_hint: Some(10),
        });
        app.operator_runtime.ppt = Some(flow);
        app.ppt.host.test_set_current_generation(50);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_confirmed = Some(true);
        app.operator_runtime.error = None;
        app.operator_runtime.catch_up = false;
        app.operator_runtime_tick(now);
        assert_eq!(
            app.show_control
                .active()
                .and_then(|active| active.target_slide.index()),
            Some(2),
            "истечение стабильности без нового Pos распространяет намерение"
        );
    }

    #[test]
    fn pending_unknown_and_catch_up_block_false_navigation_intent() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.slide = Some(4);
        ppt.click = Some(0);
        ppt.animation_slide = Some(4);
        ppt.pending_unknown = Some(PptTarget { slide: 6, click: Some(0) });
        ppt.last_observed = Some((4, Some(0)));
        ppt.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE;
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                false,
                true,
                true,
                false,
                now,
            ),
            None,
            "pending_unknown запрещает самостоятельное намерение"
        );
        ppt.pending_unknown = None;
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                true,
                true,
                true,
                false,
                now,
            ),
            None,
            "догон групповой цели запрещает самостоятельное намерение"
        );
        ppt.suppressed = Some(PptSuppression {
            target: PptTarget { slide: 6, click: None },
            reason: "no progress".into(),
            since: now,
        });
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                false,
                true,
                true,
                false,
                now,
            ),
            None,
            "подавленная цель не становится намерением"
        );
    }

    #[test]
    fn stable_operator_action_becomes_intent_only_after_catch_up() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.slide = Some(6);
        ppt.click = Some(0);
        ppt.animation_slide = Some(6);
        ppt.last_observed = Some((6, Some(0)));
        ppt.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE;
        ppt.suppress_until = now - Duration::from_millis(1);
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((5, Some(2))),
                false,
                true,
                true,
                false,
                now,
            ),
            Some((6, 0))
        );
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((5, Some(2))),
                false,
                false,
                true,
                false,
                now,
            ),
            None,
            "чужой материал/поколение блокирует намерение"
        );
    }

    fn closing_ppt(gen: u64) -> OperatorClosing {
        OperatorClosing {
            generation: gen,
            kind: MaterialKind::PowerPoint,
            started: Instant::now(),
            deadline: Instant::now() + OPERATOR_RELEASE_TIMEOUT,
            done: None,
            wait_ppt: true,
            reason: "test".into(),
            path: Some(PathBuf::from("C:\\deck.pptx")),
            doc_name: "deck.pptx".into(),
            pdf: None,
            video: None,
            confirmed: false,
        }
    }

    #[test]
    fn repeated_pos_does_not_reset_suppressed_failed_state() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let mut flow = ppt_flow(5, 0, Some(4));
        flow.gen = 300;
        flow.suppressed = Some(PptSuppression {
            target: PptTarget { slide: 5, click: Some(1) },
            reason: "no progress".into(),
            since: Instant::now(),
        });
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        assert!(app.operator_runtime_on_ppt_event(300, &ppt::PptEvent::Pos(5, 10)));
        assert_eq!(
            app.operator_runtime.state,
            OperatorRuntimeState::Failed,
            "одинаковый Pos не снимает защиту от недостижимой цели"
        );
    }

    #[test]
    fn ppt_close_confirmation_releases_only_matching_generation() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        app.operator_runtime.closing = Some(closing_ppt(100));
        assert!(app.operator_runtime_on_ppt_event(100, &ppt::PptEvent::Closed));
        assert!(app.operator_runtime.closing.is_none());
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Idle);

        app.operator_runtime.closing = Some(closing_ppt(200));
        assert!(!app.operator_runtime_on_ppt_event(100, &ppt::PptEvent::Closed));
        assert_eq!(
            app.operator_runtime
                .closing
                .as_ref()
                .map(|closing| closing.generation),
            Some(200),
            "старое CloseCompleted не закрывает новое поколение"
        );
    }

    #[test]
    fn fast_a_b_c_d_opens_only_latest_material_after_release() {
        use crate::show_coordinator::ParticipantSeed;
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let dir = std::env::temp_dir().join(format!(
            "presentator_fix65_{}_{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png = [
            0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut items = Vec::new();
        for (index, name) in ["a.png", "b.png", "c.png", "d.png"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, png).unwrap();
            let item = Item {
                id: 600 + index as u64,
                name: (*name).into(),
                kind: KIND_IMAGE.into(),
                src: path,
                pdf: None,
                pages: 1,
                status: Status::Ready,
                slides: None,
                repeat: false,
                linked: Vec::new(),
            };
            items.push(item);
        }
        app.session.items = items;
        for index in 0..4 {
            let item = &app.session.items[index];
            let sha = format!("{:064x}", index + 1);
            app.material_identity
                .seed(item.id, &item.src, &sha, png.len() as u64);
        }
        for index in 0..4 {
            let item = &app.session.items[index];
            let file = FileMeta {
                sha256: format!("{:064x}", index + 1),
                size: png.len() as u64,
                name: item.name.clone(),
            };
            app.recovery_material_item_id = Some(item.id);
            app.show_control.start(
                (index + 1) as u64,
                file,
                vec![ParticipantSeed {
                    agent_id: format!("agent-{index}"),
                    session_id: 1,
                    show_id: (index + 1) as u64,
                    slide_sync: true,
                    chairman_control: false,
                    raster_show: true,
                    chairman_ack: false,
                }],
            );
            app.operator_runtime_open_current(false);
        }
        // Пока A ещё Closing, B и C не должны открыться; ожидает только D.
        assert_eq!(
            app.operator_runtime
                .pending_open
                .as_ref()
                .map(|pending| pending.material.file.name.as_str()),
            Some("d.png")
        );
        assert!(app.operator_runtime.closing.is_some());
        app.operator_runtime_tick(Instant::now());
        assert!(app.operator_runtime.closing.is_none());
        assert_eq!(
            app.operator_runtime
                .material
                .as_ref()
                .map(|material| material.file.name.as_str()),
            Some("d.png"),
            "промежуточные B/C не открываются"
        );
    }

    fn image_item(app: &mut App, id: u64) -> u64 {
        let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/3.0/image_1920x1080.png");
        let sha = crate::fleet::transfer::sha256_file_cancellable(
            &src,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let size = std::fs::metadata(&src).unwrap().len();
        app.session.items.push(Item {
            id,
            name: "standalone.png".into(),
            kind: KIND_IMAGE.into(),
            src: src.clone(),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.material_identity.seed(id, &src, &sha, size);
        id
    }

    #[test]
    fn standalone_show_opens_without_fleet_group_and_closes_cleanly() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let item = image_item(&mut app, 901);
        assert!(app.show_control.active().is_none());
        assert!(app.operator_runtime_open_standalone(item));
        assert!(app.show_control.active().is_none(), "фиктивная группа не создана");
        assert!(app.operator_runtime.standalone);
        let material = app.operator_runtime.material.as_ref().unwrap();
        assert_eq!(material.group_id, 0);
        assert!(material.standalone);
        assert_eq!(material.kind, MaterialKind::Image);
        let position = app.operator_runtime_local_position().unwrap();
        assert_eq!((position.slide, position.total), (1, Some(1)));
        assert!(!app.operator_runtime_standalone_nav(1), "у изображения нет страниц");
        app.operator_runtime_toggle_visibility();
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);
        app.operator_runtime_toggle_visibility();
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        app.operator_runtime_close_material("test_close");
        assert!(app.operator_runtime.is_closing());
        app.operator_runtime_tick(Instant::now());
        assert!(!app.operator_runtime.is_closing());
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Idle);
    }

    #[test]
    fn no_agents_without_option_is_rejected_with_clear_status() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = false;
        let item = image_item(&mut app, 902);
        app.fleet_start_presentation(item);
        assert!(app.operator_runtime.material.is_none());
        assert!(app.show_control.active().is_none());
        assert!(
            app.ui.status.contains("Запускать материал у оператора"),
            "{}",
            app.ui.status
        );
    }

    #[test]
    fn no_agents_with_option_starts_only_standalone_runtime() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let item = image_item(&mut app, 903);
        app.fleet_start_presentation(item);
        assert!(app.show_control.active().is_none());
        assert!(app.operator_runtime.standalone);
        assert_eq!(
            app.operator_runtime.material.as_ref().map(|material| material.kind),
            Some(MaterialKind::Image)
        );
        assert_eq!(
            app.show_control.retired().count(),
            0,
            "у самостоятельного показа нет retired-записей группы"
        );
    }

    #[test]
    fn pos_slide_change_invalidates_animation_binding_and_late_click_is_ignored() {
        let mut app = crate::commands::flow_tests::test_app();
        let mut flow = ppt_flow(1, 0, Some(4));
        flow.gen = 10;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        assert!(app.operator_runtime_on_ppt_event(10, &ppt::PptEvent::Pos(2, 6)));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2));
        assert_eq!(ppt.click, None, "Click старого слайда не переносится");
        assert_eq!(ppt.click_count, None);
        assert_eq!(ppt.animation_slide, None);
        assert!(app.operator_runtime_on_ppt_event(
            10,
            &ppt::PptEvent::Click {
                slide: 1,
                click_index: Some(3),
                click_count: Some(3),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2), "запоздавший Click не откатывает слайд");
        assert_eq!(ppt.click, None);
        assert!(app.operator_runtime_on_ppt_event(
            10,
            &ppt::PptEvent::Click {
                slide: 2,
                click_index: Some(0),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.click, Some(0));
        assert_eq!(ppt.click_count, Some(2));
        assert_eq!(ppt.animation_slide, Some(2));
    }

    #[test]
    fn click_before_pos_binds_click_to_the_new_slide() {
        let mut app = crate::commands::flow_tests::test_app();
        let mut flow = ppt_flow(1, 0, Some(0));
        flow.gen = 11;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        assert!(app.operator_runtime_on_ppt_event(
            11,
            &ppt::PptEvent::Click {
                slide: 2,
                click_index: Some(0),
                click_count: Some(3),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2));
        assert_eq!(ppt.animation_slide, Some(2));
        assert!(app.operator_runtime_on_ppt_event(11, &ppt::PptEvent::Pos(2, 3)));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.click, Some(0));
        assert_eq!(ppt.click_count, Some(3));
    }

    #[test]
    fn oscillating_position_does_not_reset_total_correction_budget() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(4) };
        let mut request = 100u64;
        for step in 0..40 {
            let click = if step % 2 == 0 { 1 } else { 2 };
            ppt.click = Some(click);
            ppt.animation_slide = Some(5);
            request += 1;
            ppt.in_flight = Some(OperatorPptFlight {
                request_id: request,
                target,
                started_position: (Some(5), Some(0)),
                started_at: now,
                deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
                timed_out: false,
            });
            let outcome = operator_ppt_completed(&mut ppt, request, &Ok(()), now);
            if outcome.suppressed {
                break;
            }
        }
        assert!(ppt.suppressed.is_some(), "циклические коррекции ограничены");
        assert!(
            ppt.corrections > 0,
            "колебание 1-2-1 не считается прогрессом"
        );
        assert!(ppt.correction_started.is_some());
    }

    #[test]
    fn operator_sequence_is_bounded_and_overflow_is_diagnosable() {
        let mut ppt = ppt_flow(1, 0, Some(100));
        operator_ppt_set_target(&mut ppt, (2, Some(0)), Instant::now());
        assert!(ppt.queued.len() <= OPERATOR_MAX_SEQUENCE);
        assert!(
            ppt.desired.is_some() || ppt.queued.len() == OPERATOR_MAX_SEQUENCE,
            "конечная цель не теряется молча"
        );
    }

    #[test]
    fn stale_visibility_confirmation_does_not_change_new_request() {
        let mut app = crate::commands::flow_tests::test_app();
        let mut flow = ppt_flow(1, 0, None);
        flow.gen = 20;
        flow.hwnd = 0x1234;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_pending = Some((5, false));
        assert!(app.operator_runtime_on_ppt_event(
            20,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 4,
                generation: 20,
                visible: false,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        assert_eq!(app.operator_runtime.visibility_pending, Some((5, false)));
        assert!(app.operator_runtime_on_ppt_event(
            20,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 5,
                generation: 20,
                visible: false,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);
        assert_eq!(app.operator_runtime.visibility_confirmed, Some(false));
    }

    fn set_animation_steps(app: &mut App, slide: u32, steps: u32, total: u32) {
        let mut analysis = crate::pptx_analysis::PptxAnalysis {
            slide_count: total as usize,
            ..Default::default()
        };
        analysis.slide_animations.insert(
            slide,
            crate::pptx_analysis::SlideAnimationInfo {
                slide,
                estimated_steps: Some(steps),
                confidence: crate::pptx_analysis::AnimationConfidence::Estimated,
                ..Default::default()
            },
        );
        app.pptx_analysis.set_ready(
            1,
            PathBuf::from("C:\\standalone.pptx"),
            &"a".repeat(64),
            analysis,
        );
        app.refresh_animation_metadata_for_test(slide);
    }

    fn complete_com(slide: u32, steps: u32) -> ppt::PptAnimationMetadata {
        ppt::PptAnimationMetadata {
            slide,
            main_sequence_count: Some(steps),
            on_page_click: Some(steps),
            effects_read: steps,
            effects_total: steps,
            classification_complete: true,
            ..Default::default()
        }
    }

    fn partial_com(slide: u32, total: u32, read: u32) -> ppt::PptAnimationMetadata {
        ppt::PptAnimationMetadata {
            slide,
            main_sequence_count: Some(total),
            effects_read: read,
            effects_total: total,
            effects_unread: total.saturating_sub(read),
            classification_complete: false,
            ..Default::default()
        }
    }

    fn inject_com(
        app: &mut App,
        request_id: u64,
        slide: u32,
        result: Result<ppt::PptAnimationMetadata, String>,
    ) -> bool {
        app.operator_runtime.animation_com_inflight = Some((request_id, slide));
        app.operator_runtime_on_animation_metadata(40, request_id, slide, result)
    }

    fn standalone_ppt_app(slide: u32, click: i32, count: Option<i32>, total: u32) -> App {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        app.operator_runtime.standalone = true;
        app.operator_runtime.material = Some(OperatorMaterial {
            group_id: 0,
            standalone: true,
            kind: MaterialKind::PowerPoint,
            file: FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "standalone.pptx".into(),
            },
            path: PathBuf::from("C:\\standalone.pptx"),
            total_hint: Some(total),
        });
        app.operator_runtime.ppt = Some(ppt_flow(slide, click, count));
        app.operator_runtime.ppt.as_mut().unwrap().gen = 40;
        app.operator_runtime.ppt.as_mut().unwrap().total = Some(total);
        app.operator_runtime.ppt.as_mut().unwrap().hwnd = 0x1234;
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.local_total = Some(total);
        app
    }

    fn pump_call(ppt: &mut OperatorPpt, now: Instant) -> Option<(u32, Option<i32>)> {
        let mut call = None;
        let outcome = operator_ppt_pump_with(
            ppt,
            |target, _| {
                call = Some((target.slide, target.click));
                Ok(())
            },
            now,
        );
        assert!(!outcome.suppressed, "тестовый backend не отказывает");
        call
    }

    /// Завершить текущий вызов тестового backend и переместить фактическую
    /// позицию в его цель, как это сделал бы PowerPoint.
    fn finish_pump_call(
        ppt: &mut OperatorPpt,
        now: Instant,
        click_count: Option<i32>,
    ) -> Option<(u32, Option<i32>)> {
        let flight = ppt.in_flight.as_ref().copied()?;
        ppt.slide = Some(flight.target.slide);
        ppt.animation_slide = ppt.slide;
        ppt.click = match flight.target.click {
            Some(-2) => click_count.or(Some(0)),
            Some(click) if click >= 0 => Some(click),
            _ => Some(0),
        };
        ppt.click_count = click_count;
        ppt.previous_slide = None;
        let outcome = operator_ppt_completed(ppt, flight.request_id, &Ok(()), now);
        assert!(!outcome.suppressed, "тестовый переход достигает цели");
        Some((flight.target.slide, flight.target.click))
    }

    fn drain_backend_calls(app: &mut App, now: Instant) -> Vec<(u32, Option<i32>)> {
        let mut calls = Vec::new();
        loop {
            app.operator_runtime_process_standalone_pending(now);
            let slide = app
                .operator_runtime
                .ppt
                .as_ref()
                .and_then(|ppt| ppt.slide);
            let Some(call) = app
                .operator_runtime
                .ppt
                .as_mut()
                .and_then(|ppt| pump_call(ppt, now))
            else {
                break;
            };
            calls.push(call);
            // При входе на следующий слайд ClickCount относится уже к нему.
            // Для проверки перехода через несколько слайдов задаём 0 анимаций.
            let count = if call.0 != slide.unwrap_or(call.0) {
                Some(0)
            } else {
                app.operator_runtime
                    .ppt
                    .as_ref()
                    .and_then(|ppt| ppt.click_count)
            };
            finish_pump_call(app.operator_runtime.ppt.as_mut().unwrap(), now, count);
        }
        calls
    }

    #[test]
    fn five_fast_next_keep_all_animation_steps_and_reach_next_slide() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        for _ in 0..5 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        let mut targets = Vec::new();
        if let Some(target) = ppt.desired {
            targets.push((target.slide, target.click));
        }
        targets.extend(ppt.queued.iter().map(|target| (target.slide, target.click)));
        assert_eq!(
            targets,
            vec![
                (1, Some(1)),
                (1, Some(2)),
                (1, Some(3)),
                (1, Some(4)),
                (2, Some(0)),
            ],
            "быстрые Next не теряют принятые шаги"
        );
    }

    #[test]
    fn animation_zero_is_rechecked_before_crossing_slide() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 4, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "временный ноль не отправляет переход на следующий слайд"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(5));
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(4);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.animation_settled = true;
        for _ in 0..4 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0))
            ],
            "после подтверждения шагов очередь продолжается без пропуска"
        );
    }

    #[test]
    fn xml_steps_survive_partial_com_zero() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 3, 1))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(app.operator_runtime.animation_metadata_known);
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            None,
            "частичный COM-результат не выдаётся за подтверждённый ноль"
        );
    }

    #[test]
    fn complete_com_steps_refine_xml_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 3))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(3));
        assert!(app.operator_runtime.animation_metadata_known);
    }

    #[test]
    fn complete_com_zero_refines_xml_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 0))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(0));
        assert!(app.operator_runtime.animation_settled);
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(0)
        );
    }

    #[test]
    fn incomplete_com_does_not_overwrite_complete_cache() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com.insert(5, complete_com(5, 3));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 2, 1))
        ));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(3),
            "полный результат сохраняется"
        );
    }

    #[test]
    fn complete_com_replaces_incomplete_result() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com.insert(5, partial_com(5, 3, 1));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 4))
        ));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(4)
        );
    }

    #[test]
    fn partial_com_without_xml_keeps_metadata_unknown() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_slide = None;
        app.refresh_animation_metadata_for_test(5);
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(1));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 3, 1))
        ));
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(
            app.operator_runtime.animation_expected_steps,
            Some(1),
            "неполный COM не превращается в подтверждённый ноль"
        );
    }

    #[test]
    fn com_error_keeps_xml_metadata() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Err("COM unavailable".into())
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn com_error_without_xml_keeps_unknown_state() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_slide = None;
        app.refresh_animation_metadata_for_test(5);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Err("COM unavailable".into())
        ));
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(1));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn metadata_for_other_slide_does_not_change_current_expectation() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            6,
            Ok(complete_com(6, 9))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&6)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(9)
        );
    }

    #[test]
    fn animation_metadata_routed_through_operator_event_schedules_next_window_slide() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com_seq = 1;
        app.operator_runtime.animation_com_inflight = Some((1, 5));
        app.operator_runtime.animation_com_requested.insert(5);
        let event = ppt::PptEvent::AnimationMetadata {
            request_id: 1,
            slide: 5,
            result: Ok(ppt::PptAnimationMetadata {
                slide: 5,
                main_sequence_count: Some(4),
                on_page_click: Some(4),
                effects_read: 4,
                effects_total: 4,
                classification_complete: true,
                ..Default::default()
            }),
        };
        assert!(
            app.operator_runtime_on_ppt_event(40, &event),
            "событие должно пройти через общий маршрут операторского runtime"
        );
        assert!(
            app.operator_runtime.animation_com_inflight.is_some()
                || app
                    .operator_runtime
                    .animation_com_requested
                    .iter()
                    .any(|slide| *slide == 4 || *slide == 6),
            "после первого результата должен быть запланирован следующий слайд"
        );
        assert_eq!(
            app.operator_runtime.animation_com.get(&5).map(|m| m.on_page_click),
            Some(Some(4))
        );
    }

    #[test]
    fn persistent_animation_conflict_is_bounded() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 4, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        let now = Instant::now() + Duration::from_millis(1000);
        app.operator_runtime_process_standalone_pending(now);
        let calls = drain_backend_calls(&mut app, now);
        assert!(
            calls.is_empty(),
            "неразрешённый конфликт не должен переходить на следующий слайд"
        );
        assert_eq!(
            app.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.slide),
            Some(5),
            "фактический текущий слайд сохраняется"
        );
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert!(
            !app.operator_runtime.animation_settled,
            "timeout не является доказательством завершения анимаций"
        );
        assert!(
            app.operator_runtime.standalone_pending.is_empty(),
            "автоматическое повторение прекращается"
        );
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
    }

    #[test]
    fn conflicting_zero_is_not_settled_by_elapsed_time() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 2, 10);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(!app.operator_runtime.animation_settled);
        // Новая телеметрия и истёкшие 150/900 мс сами по себе не подтверждают
        // наличие/отсутствие шагов.
        app.operator_runtime.last_telemetry_seq = 2;
        app.operator_runtime.animation_entry_seq = 0;
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime_refresh_animation_metadata(Some(5), Instant::now());
        assert!(
            !app.operator_runtime.animation_settled,
            "истечение времени не означает достоверность"
        );
        app.operator_runtime.ppt.as_mut().unwrap().click_count = Some(2);
        app.operator_runtime_refresh_animation_metadata(Some(5), Instant::now());
        assert!(
            app.operator_runtime.animation_settled,
            "фактический ClickCount > 0 подтверждает шаги"
        );
    }

    #[test]
    fn cached_com_steps_take_priority_over_xml_on_reentry() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 1, 10);
        app.operator_runtime.animation_com.insert(
            5,
            complete_com(5, 3),
        );
        app.operator_runtime.animation_slide = None;
        app.operator_runtime.animation_expected_steps = None;
        app.refresh_animation_metadata_for_test(5);
        assert_eq!(
            app.operator_runtime.animation_expected_steps,
            Some(3),
            "повторный вход использует уточнённую COM-карту, а не XML-оценку"
        );
    }

    #[test]
    fn stale_animation_metadata_does_not_change_current_session() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com_inflight = Some((7, 5));
        let stale = ppt::PptAnimationMetadata {
            slide: 5,
            on_page_click: Some(9),
            ..Default::default()
        };
        assert!(!app.operator_runtime_on_animation_metadata(41, 7, 5, Ok(stale)));
        assert_eq!(app.operator_runtime.animation_com_inflight, Some((7, 5)));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn closing_runtime_drops_pending_navigation_before_com_closed() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_wait_since = Some(Instant::now());
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_fallback = Some(OperatorNextFallback {
            request_id: 9,
            slide: 5,
            click_before: Some(0),
            click_count_before: Some(0),
            telemetry_seq_before: 0,
            started_at: Instant::now(),
        });
        app.operator_runtime_begin_close("test", Instant::now());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert!(app.operator_runtime.standalone_wait_since.is_none());
        assert!(app.operator_runtime.animation_wait_slide.is_none());
        assert!(app.operator_runtime.animation_fallback.is_none());
    }

    #[test]
    fn animation_wait_uses_sequential_fallback_without_busy_loop() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 2, 10);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(!app.operator_runtime.animation_settled);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let before = Instant::now();
        app.operator_runtime_process_standalone_pending(before);
        assert!(
            before.elapsed() < Duration::from_millis(100),
            "обработка ожидания не должна зацикливаться"
        );
        let fallback = app
            .operator_runtime
            .animation_fallback
            .expect("резервный Next отправлен и ждёт подтверждения");
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            1,
            "постановка в канал ещё не потребляет нажатие"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, None);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            0,
            "фактическое завершение COM потребляет одно нажатие"
        );
        assert_eq!(app.operator_runtime.nav_problem, None);
    }


    #[test]
    fn unknown_animation_metadata_falls_back_to_sequential_next_not_goto() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        app.operator_runtime.animation_metadata_known = false;
        app.operator_runtime.animation_expected_steps = Some(1);
        app.operator_runtime.animation_settled = false;
        assert!(app.operator_runtime_standalone_nav(1));
        app.operator_runtime.animation_slide = Some(5);
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "неизвестные метаданные не превращаются в GotoSlide"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(5));
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(
            Instant::now() + Duration::from_millis(1000),
        );
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "безопасный резерв использует последовательный Next"
        );
        let fallback = app
            .operator_runtime
            .animation_fallback
            .expect("неизвестные метаданные дают один безопасный Next");
        assert_eq!(app.operator_runtime.standalone_pending.len(), 1);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.standalone_pending.is_empty());
    }

    #[test]
    fn next_channel_acceptance_is_not_completion() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            1,
            "успешная отправка в канал не потребляет нажатие"
        );
        assert!(
            app.operator_runtime.animation_fallback.is_some(),
            "ожидается фактический NextCompleted"
        );
    }

    #[test]
    fn next_completed_error_never_consumes_or_retries() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Err("COM failure".into()),
            }
        ));
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(app.operator_runtime.nav_problem, Some("Переход не выполнен"));
        app.operator_runtime_process_standalone_pending(now + Duration::from_secs(1));
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "ошибка не порождает автоматический повтор"
        );
    }

    #[test]
    fn next_completed_without_progress_holds_instead_of_repeating() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
        app.operator_runtime_process_standalone_pending(now + Duration::from_secs(1));
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "без наблюдаемого прогресса следующий Next автоматически не отправляется"
        );
    }

    #[test]
    fn stale_next_completed_does_not_change_current_request() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id + 1,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(
            app.operator_runtime.animation_fallback.map(|f| f.request_id),
            Some(fallback.request_id),
            "запоздавший ответ другого запроса не снимает ожидание"
        );
        assert_eq!(app.operator_runtime.standalone_pending.len(), 1);
    }

    #[test]
    fn next_fallback_timeout_does_not_resend() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        assert!(app.operator_runtime.animation_fallback.is_some());
        app.operator_runtime_process_standalone_pending(
            now + OPERATOR_PPT_REQUEST_TIMEOUT + Duration::from_millis(1),
        );
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Результат шага не подтверждён")
        );
        app.operator_runtime_process_standalone_pending(
            now + OPERATOR_PPT_REQUEST_TIMEOUT + Duration::from_secs(1),
        );
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "timeout не повторяет потенциально выполненный Next"
        );
    }

    #[test]
    fn last_slide_animation_step_is_not_blocked_by_temporary_zero() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 10);
        set_animation_steps(&mut app, 10, 2, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(10));
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now + Duration::from_millis(1000));
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert_eq!(fallback.slide, 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(10);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.standalone_pending.len(), 0);
        assert_eq!(app.operator_runtime.nav_problem, None);
        // Второй шаг идёт через обычную абсолютную цель, а после последнего
        // шага Next не отправляется и показ не закрывается.
        assert!(app.operator_runtime_standalone_nav(1));
        let calls = drain_backend_calls(&mut app, now);
        assert_eq!(calls, vec![(10, Some(2))]);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(2);
            ppt.click_count = Some(2);
        }
        assert!(
            !app.operator_runtime_standalone_nav(1),
            "после завершённых анимаций последнего слайда показ не закрывается"
        );
    }


    #[test]
    fn blocked_next_is_not_reported_as_progress_or_error() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_pending.push_back(-1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: false,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert_eq!(
            app.operator_runtime.standalone_pending.iter().copied().collect::<Vec<_>>(),
            vec![-1],
            "заблокированный Next снимает только Next, Previous сохраняется"
        );
        assert_eq!(app.operator_runtime.nav_problem, None);
        assert_eq!(app.operator_runtime.animation_conflict_logged, None);
        // Штатная блокировка не мешает предыдущему шагу.
        app.operator_runtime_process_standalone_pending(now);
        let calls = drain_backend_calls(&mut app, now);
        assert_eq!(calls, vec![(4, Some(-2))]);
    }

    #[test]
    fn blocked_next_drops_only_leading_next_before_previous() {
        for (input, expected, removed) in [
            (vec![1, 1, -1, 1], vec![-1, 1], 2),
            (vec![1, -1, 1], vec![-1, 1], 1),
            (vec![1, -1, -1, 1], vec![-1, -1, 1], 1),
            (vec![-1, 1], vec![-1, 1], 0),
            (vec![1, 1, 1], Vec::<i32>::new(), 3),
            (Vec::<i32>::new(), Vec::<i32>::new(), 0),
        ] {
            let mut app = standalone_ppt_app(5, 0, Some(0), 10);
            for direction in input {
                app.operator_runtime.standalone_pending.push_back(direction);
            }
            let actual_removed = app.drop_pending_next_boundary();
            assert_eq!(actual_removed, removed);
            assert_eq!(
                app.operator_runtime
                    .standalone_pending
                    .iter()
                    .copied()
                    .collect::<Vec<_>>(),
                expected,
                "порядок Next после Previous сохраняется"
            );
        }
    }

    #[test]
    fn new_telemetry_sequence_alone_is_not_animation_progress() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        app.operator_runtime.last_telemetry_seq += 1;
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = fallback.click_before;
            ppt.click_count = fallback.click_count_before;
            ppt.slide = Some(fallback.slide);
        }
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
    }

    #[test]
    fn delayed_telemetry_after_next_completion_reopens_control() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        let seq = app.operator_runtime.last_telemetry_seq + 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq,
                slide: 5,
                total: 10,
                click_index: Some(1),
                click_count: Some(2),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, None);
        assert!(app.operator_runtime.animation_settled);
        assert!(
            app.operator_runtime_standalone_nav(1),
            "после запоздавшей телеметрии управление продолжается"
        );
    }

    #[test]
    fn next_completed_from_previous_generation_is_ignored() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        app.operator_runtime.ppt.as_mut().unwrap().gen = 41;
        assert!(!app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(
            app.operator_runtime.animation_fallback.is_some(),
            "ответ старой сессии не меняет новое поколение"
        );
        app.operator_runtime_begin_close("test", Instant::now());
        assert!(app.operator_runtime.animation_fallback.is_none());
    }

    #[test]
    fn five_six_seven_fast_next_keep_every_intent() {
        for presses in [5usize, 6, 7] {
            let mut app = standalone_ppt_app(5, 0, Some(4), 10);
            for _ in 0..presses {
                assert!(
                    app.operator_runtime_standalone_nav(1),
                    "{presses} быстрых Next: нажатие принято"
                );
            }
            let calls = drain_backend_calls(&mut app, Instant::now());
            let expected = match presses {
                5 => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                ],
                6 => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                    (7, Some(0)),
                ],
                _ => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                    (7, Some(0)),
                    (8, Some(0)),
                ],
            };
            assert_eq!(calls, expected, "{presses} быстрых Next доставлены по порядку");
        }
    }

    #[test]
    fn eight_next_cross_two_animation_slides_without_losing_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(4), 10);
        for _ in 0..8 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let mut calls = Vec::new();
        let now = Instant::now();
        loop {
            app.operator_runtime_process_standalone_pending(now);
            let Some(call) = app
                .operator_runtime
                .ppt
                .as_mut()
                .and_then(|ppt| pump_call(ppt, now))
            else {
                break;
            };
            calls.push(call);
            let count = match call.0 {
                6 => Some(2),
                7 => Some(0),
                _ => Some(4),
            };
            finish_pump_call(app.operator_runtime.ppt.as_mut().unwrap(), now, count);
        }
        assert_eq!(
            calls,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
                (6, Some(1)),
                (6, Some(2)),
                (7, Some(0)),
            ],
            "восемь Next проходят два анимационных слайда по одному шагу"
        );
    }

    #[test]
    fn unknown_click_count_keeps_all_pending_intents_in_order() {
        let mut app = standalone_ppt_app(1, 0, None, 10);
        for _ in 0..3 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        assert_eq!(app.operator_runtime.standalone_pending.len(), 3);
        assert!(app.operator_runtime.ppt.as_ref().unwrap().desired.is_none());
        // ClickCount приходит позже: все три нажатия выполняются от одного
        // фактического состояния, без угадывания и без потери.
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(1);
        }
        app.operator_runtime_process_standalone_pending(Instant::now());
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(1)), (1, Some(2)), (2, Some(0))],
            "неизвестный ClickCount не превращается в ноль и не теряет нажатия"
        );
    }

    #[test]
    fn next_previous_next_and_repeated_positions_reach_backend_in_order() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(-1));
        assert!(app.operator_runtime_standalone_nav(1));
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(1)), (1, Some(0)), (1, Some(1))],
            "повторное посещение позиции не является дубликатом"
        );

        let mut app = standalone_ppt_app(1, 1, Some(2), 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(-1));
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(2)), (2, Some(0)), (1, Some(-2))],
            "Next/Next/Previous сохраняет направление и конечную цель"
        );
    }

    #[test]
    fn queue_target_keeps_repeat_while_another_move_is_in_flight() {
        let now = Instant::now();
        let mut ppt = ppt_flow(1, 1, Some(2));
        ppt.gen = 40;
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 1,
            target: PptTarget { slide: 1, click: Some(2) },
            started_position: (Some(1), Some(1)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        assert!(operator_ppt_queue_target(&mut ppt, (1, Some(1)), now));
        assert_eq!(
            ppt.desired,
            Some(PptTarget { slide: 1, click: Some(1) }),
            "совпадение с текущей позицией не отменяет возврат после in-flight"
        );
        assert!(pump_call(&mut ppt, now).is_none(), "второй COM-вызов не отправлен");
        finish_pump_call(&mut ppt, now, Some(2));
        assert_eq!(pump_call(&mut ppt, now), Some((1, Some(1))));
    }

    #[test]
    fn timed_out_in_flight_is_not_cleared_by_new_intent_and_late_error_is_isolated() {
        let now = Instant::now();
        let mut ppt = ppt_flow(1, 0, Some(2));
        ppt.gen = 40;
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 9,
            target: PptTarget { slide: 1, click: Some(1) },
            started_position: (Some(1), Some(0)),
            started_at: now,
            deadline: now,
            timed_out: true,
        });
        assert!(operator_ppt_queue_target(&mut ppt, (1, Some(2)), now));
        assert!(pump_call(&mut ppt, now).is_none(), "timeout не завершает COM-вызов");
        assert_eq!(ppt.in_flight.as_ref().map(|flight| flight.request_id), Some(9));
        let outcome = operator_ppt_completed(&mut ppt, 9, &Err("late".into()), now);
        assert!(!outcome.suppressed, "поздняя ошибка не подавляет новую цель");
        assert_eq!(ppt.desired, Some(PptTarget { slide: 1, click: Some(2) }));
        assert_eq!(pump_call(&mut ppt, now), Some((1, Some(2))));
    }

    #[test]
    fn visibility_error_keeps_runtime_and_hidden_navigation_does_not_show_window() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.desired = Some(PptTarget { slide: 1, click: Some(1) });
            ppt.queued.push_back(PptTarget { slide: 1, click: Some(2) });
        }
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        app.operator_runtime.visibility_pending = Some((7, false));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 7,
                generation: 40,
                visible: false,
                result: Err("временная ошибка COM".into()),
            }
        ));
        let runtime = &app.operator_runtime;
        assert_eq!(runtime.state, OperatorRuntimeState::Hidden, "runtime не потерян");
        assert_eq!(runtime.ppt.as_ref().unwrap().hwnd, 0x1234);
        assert_eq!(
            runtime.ppt.as_ref().unwrap().desired,
            Some(PptTarget { slide: 1, click: Some(1) }),
            "очередь сохранена"
        );
        assert_eq!(
            runtime.ppt.as_ref().unwrap().queued.len(),
            1,
            "принятая последовательность сохранена"
        );
        assert!(runtime.visibility_retry_at.is_some(), "назначена повторная сверка");
        assert!(runtime.user_problem().is_none(), "нет текста о недоступном окне");

        // Навигация в Hidden не меняет политику видимости. В тестовой среде
        // нет настоящего HWND, поэтому дальше проверяется только политика.
        app.operator_runtime.ppt.as_mut().unwrap().hwnd = 0;
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 1,
                slide: 1,
                total: 10,
                click_index: Some(3),
                click_count: Some(4),
            }
        ));
        assert!(!app.operator_runtime.visible);
        assert!(app.operator_runtime.visibility_policy_hidden);
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);

        app.operator_runtime.state = OperatorRuntimeState::Failed;
        app.operator_runtime.error = Some("окно потеряно".into());
        assert!(
            app.operator_runtime.user_problem().is_none(),
            "Failed не выводит длинное сообщение в рабочую строку"
        );
    }

    #[test]
    fn standalone_material_change_preserves_hidden_policy() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        let path = std::env::temp_dir().join(format!(
            "presentator_hidden_change_{}.pptx",
            crate::net::unique_prefix()
        ));
        std::fs::write(&path, b"stub").unwrap();
        let id = app.session.next_id;
        app.session.next_id += 1;
        app.session.items.push(Item {
            id,
            name: "next.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 3,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let sha = crate::fleet::transfer::sha256_file_cancellable(
            &path,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        app.material_identity.seed(id, &path, &sha, 4);
        assert!(app.operator_runtime_open_standalone(id));
        let pending = app
            .operator_runtime
            .pending_open
            .as_ref()
            .expect("смена материала ждёт освобождения прежнего runtime");
        assert!(!pending.visible, "Hidden сохраняется при смене материала");
        assert!(!pending.foreground, "скрытый материал не забирает фокус");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn explicit_next_after_suppression_starts_new_operation() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.suppressed = Some(PptSuppression {
                target: PptTarget { slide: 1, click: Some(1) },
                reason: "no progress".into(),
                since: Instant::now(),
            });
            ppt.corrections = OPERATOR_PPT_MAX_CORRECTIONS;
        }
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        assert!(app.operator_runtime_standalone_nav(1));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.corrections, 0);
        assert_eq!(
            ppt.desired,
            Some(PptTarget { slide: 1, click: Some(1) })
        );
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
    }

    #[test]
    fn unknown_click_count_waits_and_does_not_jump_to_next_slide() {
        let mut app = standalone_ppt_app(1, 0, None, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.desired.is_none() && ppt.queued.is_empty());
        assert_eq!(ppt.slide, Some(1));
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(0);
            ppt.animation_slide = Some(1);
        }
        // Проверяем именно подтверждение ClickCount: метаданные шагов уже
        // известны и не должны удерживать переход.
        app.operator_runtime.animation_sha = Some("a".repeat(64));
        app.operator_runtime.animation_slide = Some(1);
        app.operator_runtime.animation_metadata_known = true;
        app.operator_runtime.animation_expected_steps = Some(0);
        app.operator_runtime.animation_settled = true;
        app.operator_runtime_tick(Instant::now());
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.desired.is_some());
        let target = ppt.desired.unwrap();
        assert_eq!(target.slide, 2, "после подтверждения ClickCount");
        assert_eq!(target.click, Some(0));
    }

    #[test]
    fn telemetry_order_allows_10_to_3_and_rejects_late_click_10() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 10);
        app.operator_runtime.ppt.as_mut().unwrap().animation_slide = Some(10);
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 100,
                slide: 10,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 200,
                slide: 3,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert_eq!(app.operator_runtime.ppt.as_ref().unwrap().slide, Some(3));
        // Поздний снимок слайда 10 имеет старый seq, хотя номер слайда
        // больше текущего.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 150,
                slide: 10,
                total: 10,
                click_index: Some(2),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(3));
        assert_eq!(ppt.click, Some(0));

        // Обратный законный переход 3 → 10 принимается по seq, а старый
        // снимок слайда 3 после него уже не меняет состояние.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 300,
                slide: 10,
                total: 10,
                click_index: Some(1),
                click_count: Some(2),
            }
        ));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 250,
                slide: 3,
                total: 10,
                click_index: Some(2),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(10));
        assert_eq!(ppt.click, Some(1));
        assert_eq!(ppt.click_count, Some(2));
        // Дублированный seq не применяется повторно.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 300,
                slide: 1,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert_eq!(app.operator_runtime.ppt.as_ref().unwrap().slide, Some(10));
        // При наличии снимков отдельные Pos/Click не меняют состояние.
        assert!(app.operator_runtime_on_ppt_event(40, &ppt::PptEvent::Pos(4, 10)));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Click {
                slide: 4,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(10));
        assert_eq!(ppt.click, Some(1));
    }

    #[test]
    fn explicit_restore_keeps_unconfirmed_worker_under_control() {
        let mut app = crate::commands::flow_tests::test_app();
        app.cfg.operator_show_material = true;
        let (tx, rx) = channel::<()>();
        app.operator_runtime.closing = Some(OperatorClosing {
            generation: 30,
            kind: MaterialKind::Pdf,
            started: Instant::now(),
            deadline: Instant::now() + OPERATOR_RELEASE_TIMEOUT,
            done: Some(rx),
            wait_ppt: false,
            reason: "test".into(),
            path: None,
            doc_name: String::new(),
            pdf: None,
            video: None,
            confirmed: false,
        });
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        app.operator_runtime_restore_lost();
        assert!(app.operator_runtime.is_closing(), "closing не потерян");
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Closing);
        assert!(
            app.operator_runtime
                .notice
                .as_deref()
                .is_some_and(|notice| notice.contains("не подтверждено")),
            "причина восстановления видна"
        );
        tx.send(()).unwrap();
        app.operator_runtime_tick(Instant::now());
        assert!(!app.operator_runtime.is_closing(), "позднее подтверждение принято");
    }

    #[test]
    fn release_poll_distinguishes_confirmation_timeout_and_worker_loss() {
        let now = Instant::now();
        assert_eq!(
            operator_release_poll(None, false, now + Duration::from_secs(1), now),
            ReleasePoll::Confirmed,
            "изображение не имеет отдельного worker"
        );
        assert_eq!(
            operator_release_poll(None, true, now + Duration::from_secs(1), now),
            ReleasePoll::Pending
        );
        assert!(matches!(
            operator_release_poll(None, true, now, now + Duration::from_secs(1)),
            ReleasePoll::Failed(_)
        ));
        let (tx, rx) = channel::<()>();
        tx.send(()).unwrap();
        assert_eq!(
            operator_release_poll(Some(&rx), false, now, now),
            ReleasePoll::Confirmed
        );
        let (tx, rx) = channel::<()>();
        drop(tx);
        assert!(matches!(
            operator_release_poll(Some(&rx), false, now + Duration::from_secs(1), now),
            ReleasePoll::Failed(_)
        ));
    }
}

fn operator_video_apply_state(
    video: &mut OperatorVideo,
    phase: VideoPhase,
    position: Option<f64>,
    _now: Instant,
) {
    match phase {
        VideoPhase::Playing => {
            if let Some(position) = position.filter(|position| position.is_finite() && *position > 0.5) {
                video.player.seek_to(position);
            }
            video.player.play();
        }
        VideoPhase::Paused => {
            if let Some(position) = position.filter(|position| position.is_finite()) {
                video.player.seek_to(position);
            }
            video.player.pause();
        }
        VideoPhase::Stopped => {
            video.player.stop();
        }
        VideoPhase::Ended => {
            video.player.stop();
        }
        VideoPhase::Ready | VideoPhase::Preparing | _ => {}
    }
}

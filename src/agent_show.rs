use super::*;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use fleet::AgentHandle;
use material::{DisplayMode, MaterialKind};
use fleet::protocol::{
    ChairmanAuthorityAck, ChairmanAuthorityState, ChairmanNavigationEvent, ChairmanVideoCommand,
    ChairmanMediaCommand,
    ChairmanVideoControl, FileMeta, MediaControl, MediaObjectStatus, MediaPlaybackState,
    PresentationCommand, PresentationFocus, PresentationPhase, PresentationStatus, SceneKind,
    SceneState,
};
use fleet::raster::{RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};

/// Space в окне показа не является Toggle: действие выводится из фактической
/// фазы, поэтому при неоднозначном состоянии команда не отправляется.
pub(crate) fn video_space_action(
    phase: crate::fleet::protocol::VideoPhase
) -> Option<ChairmanVideoControl> {
    use crate::fleet::protocol::VideoPhase;
    match phase {
        VideoPhase::Playing => Some(ChairmanVideoControl::Pause),
        VideoPhase::Paused => Some(ChairmanVideoControl::Resume),
        VideoPhase::Ready | VideoPhase::Stopped | VideoPhase::Ended => {
            Some(ChairmanVideoControl::Start)
        }
        _ => None
    }
}

const GOTO_CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
/// Ранняя видеокоманда ждёт создания/готовности VideoRuntime ограниченное
/// время. Она не выполняется вслепую и не теряет номер операции.
const VIDEO_COMMAND_WAIT: Duration = Duration::from_secs(8);
/// Позиция воспроизведения публикуется не чаще этого интервала. События
/// состояния и Seek публикуются сразу.
const VIDEO_POSITION_PUBLISH_INTERVAL: Duration = Duration::from_millis(350);
/// Передача PNG может быть заметно дольше COM-перехода. Ожидание не считается
/// завершённым переходом, а по истечении срока остаётся ручная синхронизация.
const RASTER_GOTO_TIMEOUT: Duration = Duration::from_secs(30);
const RASTER_RETRY_INTERVAL: Duration = Duration::from_millis(500);

/// После неудачного запуска сцена остаётся только если она уже была показана
/// (или её удерживает сцена/председатель). Иначе фон не выдумываем: основное
/// окно Agent должно вернуться.
fn keep_background_after_failure(keep_stage: bool, scene: bool, stage_ready: bool) -> bool {
    keep_stage || scene || stage_ready
}

enum AgentShowEvent {
    Ppt(u64, ppt::PptEvent),
    Esc,
}

struct AgentPresentation {
    operation_id: u64,
    show_id: u64,
    /// Локальное монотонное поколение показного runtime. Не зависит от сетевого
    /// `show_id`, который Controller может начать заново после перезапуска.
    com_gen: u64,
    kind: MaterialKind,
    display_mode: DisplayMode,
    file: FileMeta,
    path: Option<PathBuf>,
    phase: PptPhase,
    hwnd: isize,
    opened: Instant,
    open_started: bool,
    closing: bool,
    close_posted: bool,
    close_operation: u64,
    pinned: bool,
    pdf_release: Option<Receiver<()>>,
    image_release: Option<Receiver<()>>,
    raster_release: Option<Receiver<()>>,
    video_release: Option<Receiver<()>>,
    /// Монотонная защита сетевых VideoControl от повторов и старых операций.
    video_last_operation: u64,
    /// Последняя команда, фактически переданная VideoRuntime. Показывает
    /// Controller, что Seek/Start принят движком, а не только очередью.
    video_applied_operation: u64,
    /// Последняя именно перемотка. Pause/Resume/Mute её не перезаписывают,
    /// поэтому подтверждение Seek не теряется из-за соседней команды.
    video_seek_operation: u64,
    /// 6.6.4: монотонная защита прямых Native-действий.
    native_action_last_operation: u64,
    /// Ошибка открытия/закрытия. Показ с ошибкой не освобождает файл до
    /// подтверждённого `Closed`.
    failure: Option<String>,
}

impl AgentPresentation {
    fn new(operation_id: u64, show_id: u64, com_gen: u64, kind: MaterialKind, file: FileMeta, pinned: bool) -> Self {
        Self::with_mode(operation_id, show_id, com_gen, kind, DisplayMode::Native, file, pinned)
    }

    fn with_mode(
        operation_id: u64,
        show_id: u64,
        com_gen: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        pinned: bool,
    ) -> Self {
        Self {
            operation_id,
            show_id,
            com_gen,
            kind,
            display_mode,
            file,
            path: None,
            phase: PptPhase::PreparingBackground,
            hwnd: 0,
            opened: Instant::now(),
            open_started: false,
            closing: false,
            close_posted: false,
            close_operation: 0,
            pinned,
            pdf_release: None,
            image_release: None,
            raster_release: None,
            video_release: None,
            video_last_operation: 0,
            video_applied_operation: 0,
            video_seek_operation: 0,
            native_action_last_operation: 0,
            failure: None,
        }
    }

    fn is_raster(&self) -> bool {
        self.display_mode == DisplayMode::Raster
    }
}

/// Полный контекст Raster-команды, сохраняемый в очереди до освобождения
/// предыдущего показа. Исходный PPTX в Raster не открывается.
#[derive(Clone)]
struct RasterOpenSpec {
    profile: String,
    export_version: u32,
    initial_slide: u32,
    total: Option<u32>,
    resolver: fleet::agent::RasterResolver,
}

/// Open, ожидающий подтверждённого освобождения предыдущего показа.
struct QueuedOpen {
    operation_id: u64,
    show_id: u64,
    kind: MaterialKind,
    display_mode: DisplayMode,
    file: FileMeta,
    resolve: Receiver<Result<PathBuf, String>>,
    pinned: bool,
    raster: Option<RasterOpenSpec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GotoRequest {
    operation_id: u64,
    show_id: u64,
    slide: u32,
    /// 6.7.2: абсолютный шаг анимации; None — обычный GoToSlide.
    click: Option<i32>,
    /// 7.6.4.4: абсолютная коррекция, без последовательных Next.
    absolute: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GotoFlight {
    request: GotoRequest,
    /// Внутренний id COM-вызова (не Controller operation_id).
    request_id: u64,
    com_gen: u64,
    /// Фактический ClickIndex в момент отправки COM-шага. Нужен, чтобы
    /// отличить продолжение последовательности от повторного шага без прогресса.
    started_click: Option<i32>,
    deadline: Instant,
}

/// Верхняя граница последовательных намерений, ожидающих выполнения.
/// Очередь не является безразмерной: при переполнении новое намерение
/// отклоняется с диагностируемой ошибкой, а уже принятые шаги сохраняются.
/// Молчаливое превращение переполнения в абсолютный переход запрещено.
const MAX_GOTO_SEQUENCE: usize = 32;

/// Последовательные Next/Previous, которые ещё не были отправлены в COM.
/// Отдельная очередь нужна потому, что новая цель другого слайда не должна
/// заменять обязательные промежуточные шаги предыдущего слайда.
#[derive(Default)]
struct GotoSequence {
    queue: VecDeque<GotoRequest>,
}

impl GotoSequence {
    fn clear(&mut self) {
        self.queue.clear();
    }

    fn len(&self) -> usize {
        self.queue.len()
    }

    fn contains(&self, request: GotoRequest) -> bool {
        self.queue.iter().any(|queued| *queued == request)
    }

    /// `true` — намерение принято; `false` — очередь переполнена.
    fn push(&mut self, request: GotoRequest) -> bool {
        if self.queue.len() >= MAX_GOTO_SEQUENCE {
            return false;
        }
        self.queue.push_back(request);
        true
    }

    fn pop(&mut self) -> Option<GotoRequest> {
        self.queue.pop_front()
    }

    fn retain_show(&mut self, show_id: u64) {
        self.queue.retain(|request| request.show_id == show_id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GotoAccept {
    Accepted,
    Duplicate,
    Overflow,
}

/// 6.7.6 FIX: `ClickCount` текущего слайда нельзя применять к команде,
/// адресованной другому слайду. Для нового слайда диапазон проверяется в COM
/// worker после фактического `GotoSlide` по его собственному `ClickCount`.
fn click_target_allowed(
    current_slide: Option<u32>,
    click_count: Option<i32>,
    target_slide: u32,
    click_index: i32
) -> bool {
    if click_index < -2 {
        return false;
    }
    if click_index < 0 || current_slide != Some(target_slide) {
        return true;
    }
    click_count.map_or(true, |count| click_index <= count)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenDecision {
    /// Повторная команда: физическое состояние уже соответствует.
    Existing,
    /// Новый показ можно начинать (предыдущий при необходимости уйдёт в finishing).
    Start,
    /// Дождаться подтверждённого закрытия текущего/предыдущего показа.
    Queue,
    /// Тот же operation_id повторно использован с другим материалом.
    Conflict,
    Rejected,
}

#[cfg(test)]
fn open_decision(
    current: Option<&AgentPresentation>,
    finishing: Option<&AgentPresentation>,
    queued: Option<&QueuedOpen>,
    operation_id: u64,
    file: &FileMeta,
    stopping: bool,
) -> OpenDecision {
    open_decision_mode(
        current,
        finishing,
        queued,
        operation_id,
        DisplayMode::Native,
        file,
        stopping,
    )
}

fn open_decision_mode(
    current: Option<&AgentPresentation>,
    finishing: Option<&AgentPresentation>,
    queued: Option<&QueuedOpen>,
    operation_id: u64,
    display_mode: DisplayMode,
    file: &FileMeta,
    stopping: bool,
) -> OpenDecision {
    if stopping {
        return OpenDecision::Rejected;
    }
    let same_request = |candidate: &FileMeta, candidate_mode: DisplayMode| {
        same_material(candidate, file) && candidate_mode == display_mode
    };
    let conflict = |op: u64, candidate: &FileMeta, candidate_mode: DisplayMode| {
        op == operation_id && !same_request(candidate, candidate_mode)
    };
    if current.is_some_and(|c| conflict(c.operation_id, &c.file, c.display_mode))
        || finishing.is_some_and(|f| conflict(f.operation_id, &f.file, f.display_mode))
        || queued.is_some_and(|q| conflict(q.operation_id, &q.file, q.display_mode))
    {
        return OpenDecision::Conflict;
    }
    if let Some(current) = current {
        if current.closing {
            if current.operation_id == operation_id && same_request(&current.file, current.display_mode) {
                return OpenDecision::Existing;
            }
            return OpenDecision::Queue;
        }
        if same_request(&current.file, current.display_mode) {
            return OpenDecision::Existing;
        }
        return OpenDecision::Start;
    }
    if let Some(finishing) = finishing {
        if finishing.operation_id == operation_id && same_request(&finishing.file, finishing.display_mode) {
            return OpenDecision::Existing;
        }
        return OpenDecision::Queue;
    }
    if let Some(queued) = queued {
        if same_request(&queued.file, queued.display_mode) {
            return OpenDecision::Existing;
        }
        return OpenDecision::Queue;
    }
    OpenDecision::Start
}

fn same_material(a: &FileMeta, b: &FileMeta) -> bool {
    a.sha256.eq_ignore_ascii_case(&b.sha256)
        && a.size == b.size
        && std::path::Path::new(&a.name)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            == std::path::Path::new(&b.name)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// Количество слайдов для проверки GoTo относится только к текущему Raster
/// runtime этого show_id. Для нового материала в очереди нельзя использовать
/// total предыдущего runtime.
fn raster_navigation_total(
    current: Option<&AgentPresentation>,
    raster_total: Option<u32>,
    status_total: Option<u32>,
    show_id: u64,
) -> Option<u32> {
    current
        .filter(|current| current.show_id == show_id && current.is_raster() && !current.closing)
        .and_then(|_| raster_total.or(status_total))
}

/// Результат доставки сцены. `Accepted` не равен `Applied`: при закрытии
/// прежнего материала сцена ещё не может считаться фактически показанной.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SceneApply {
    Accepted,
    IgnoredStale,
}

#[derive(Clone, Debug)]
struct PendingSceneAck {
    operation_id: u64,
    scene: SceneState,
}

#[derive(Clone, Debug)]
struct PendingVideoCommand {
    operation_id: u64,
    show_id: u64,
    control: crate::fleet::protocol::VideoControl,
    deadline: Instant,
}

pub(crate) struct AgentShow {
    host: ppt::Host,
    pdf: Option<agent_pdf::PdfRuntime>,
    image: Option<agent_image::ImageRuntime>,
    raster: Option<agent_raster::RasterRuntime>,
    video: Option<agent_video::VideoRuntime>,
    /// 6.6.3: команда видео, пришедшая до готовности VideoRuntime. Хранится
    /// только последнее намерение и только ограниченное время.
    pending_video_command: Option<PendingVideoCommand>,
    /// 6.6.4: Mute хранится отдельно от Start/Seek, чтобы ранние независимые
    /// намерения не заменяли друг друга.
    pending_video_mute: Option<PendingVideoCommand>,
    /// Последняя опубликованная позиция и время публикации. Нужны для
    /// ограниченной телеметрии без спама сетью.
    video_position_published: Option<f64>,
    video_position_published_at: Instant,
    rx: Receiver<AgentShowEvent>,
    cache: Option<fleet::transfer::SharedCache>,
    current: Option<AgentPresentation>,
    /// Предыдущий показ, который ещё не подтвердил освобождение ресурсов.
    finishing: Option<AgentPresentation>,
    queued_open: Option<QueuedOpen>,
    resolving: Option<(u64, Receiver<Result<PathBuf, String>>)>,
    /// Текущая ближайшая цель. Более новые последовательные намерения
    /// сохраняются в `goto_sequence`, пока предыдущее не подтверждено.
    desired_goto: Option<GotoRequest>,
    goto_in_flight: Option<GotoFlight>,
    /// Ограниченная очередь последовательных Next/Previous. Абсолютный
    /// переход, смена материала и Close очищают её целиком.
    goto_sequence: GotoSequence,
    /// Авторизованная сессия последней принятой команды. Смена сессии
    /// отбрасывает старые последовательные намерения до reconnect.
    last_command_session: u64,
    /// Raster не использует COM-переход: ожидание проверяется по фактически
    /// показанному кадру и ограниченному таймеру повторных resolve.
    raster_wait_slide: Option<u32>,
    raster_retry_at: Instant,
    raster_wait_deadline: Instant,
    /// Освобождения прежних показов, которые нельзя потерять при слиянии watch.
    releases: Vec<PresentationStatus>,
    com_seq: u64,
    /// Внутренний идентификатор COM-вызова перехода. Он отличается от
    /// Controller operation_id, чтобы поздний GotoCompleted одного шага не
    /// подтвердил следующий шаг последовательности.
    goto_request_seq: u64,
    /// 6.6.4: подтверждение прямого Native-действия текущего поколения.
    native_action_inflight: Option<(u64, u64)>,
    status: PresentationStatus,
    dirty: bool,
    stopping: bool,
    stage_visible: bool,
    stage_sent: bool,
    stage_top: Option<bool>,
    bg: Option<background::Background>,
    bg_shown: bool,
    bg_tx: Sender<Result<background::Frames, String>>,
    bg_rx: Receiver<Result<background::Frames, String>>,
    bg_loading: bool,
    bg_attempted: bool,
    main_hwnd: isize,
    main_minimized: bool,
    activate_seq: u64,
    activation_in_flight: Option<u64>,
    /// Последняя Close сохраняется до освобождения и предыдущего, и нового показа.
    last_close_operation: u64,
    focus_polled: Instant,
    /// Ограничение частоты проверки порядка окон/TopMost.
    window_guard_at: Instant,
    esc_at: Option<Instant>,
    /// Право председателя действует только для точного show/SHA/epoch.
    chairman_authority: Option<ChairmanAuthorityState>,
    chairman_baseline: Option<u32>,
    chairman_baseline_click: Option<i32>,
    chairman_sequence: u64,
    /// Позиция, полученная выполнением GoToSlide Controller, не является
    /// самостоятельной навигацией председателя.
    chairman_suppress_slide: Option<u32>,
    /// Последний успешно выполненный GoTo Controller для этого runtime.
    chairman_last_goto: u64,
    /// Ограниченное накопление: хранится только последняя позиция.
    chairman_pending: Option<ChairmanNavigationEvent>,
    chairman_receipt: u64,
    chairman_ack: Option<ChairmanAuthorityAck>,
    /// Отдельная последовательность команд видео; не смешивается с навигацией.
    chairman_video_sequence: u64,
    /// Команда, введённая в окне показа. Agent передаёт её Controller, который
    /// проверяет полномочия и выполняет групповую операцию.
    chairman_video_action: Option<ChairmanVideoControl>,
    /// 6.7.3: подтверждённый список встроенных медиа текущего слайда.
    media: Option<Vec<ppt::Media>>,
    media_slide: Option<u32>,
    media_error: Option<String>,
    /// Последняя подтверждённая операция встроенного медиа (для статуса).
    chairman_media_sequence: u64,
    media_last_operation: u64,
    media_polled: Instant,
    /// 8.11: сцена без открытого материала (фон/таймер/часы).
    scene: Option<SceneState>,
    scene_received: Instant,
    /// Последняя принятая ревизия сцены. Не понижается при открытии материала,
    /// поэтому запоздавшая SceneCommand не закрывает новый показ.
    scene_revision: u64,
    /// Подтверждение applied откладывается до фактического освобождения
    /// прежнего материала и готовности сцены.
    pending_scene_ack: Option<PendingSceneAck>,
    /// Локально закрытая фоновая сцена, о которой нужно сообщить Controller.
    scene_closed_notice: Option<(u64, SceneState)>,
    /// Локальная карта анимаций, построенная по собственному проверенному
    /// PPTX Agent. Не передаётся как телеметрия и не заменяет ClickCount.
    animation_analysis: Option<std::sync::Arc<crate::pptx_analysis::PptxAnalysis>>,
    animation_analysis_rx: Option<Receiver<(String, Result<crate::pptx_analysis::PptxAnalysis, String>)>>,
    animation_analysis_sha: Option<String>,
    /// Независимое COM-уточнение соседних слайдов (source=com_metadata).
    animation_com: BTreeMap<u32, ppt::PptAnimationMetadata>,
    animation_com_requested: std::collections::BTreeSet<u32>,
    animation_com_inflight: Option<(u64, u32)>,
    animation_com_seq: u64,
    /// Последняя ревизия синхронизации для диагностики окна ±3.
    animation_window_sha: Option<String>,
    /// Удалённый Close/сцена оставляют фон; локальный Escape возвращает
    /// управляющее окно Agent.
    keep_stage_after_close: bool,
}

impl AgentShow {
    /// Применить состояние сцены. Активный материал штатно закрывается, новый
    /// runtime не создаётся; show_id для сцены не требуется.
    pub(crate) fn apply_scene(
        &mut self,
        operation_id: u64,
        scene: SceneState,
    ) -> Result<SceneApply, String> {
        if scene.kind == SceneKind::Timer && scene.timer.is_none() {
            return Err("для таймера не переданы параметры".into());
        }
        if scene.revision == 0 {
            return Err("нулевая ревизия сцены".into());
        }
        // Устаревшая и повторная команда не трогает новый материал. Это
        // важнее идемпотентности: после Open сцена уже не является целью.
        if scene.revision <= self.scene_revision {
            jlog!(
                "[AgentShow] SCENE_STALE_IGNORED operation={operation_id} revision={} last={}",
                scene.revision,
                self.scene_revision
            );
            return Ok(SceneApply::IgnoredStale);
        }
        self.scene_revision = scene.revision;
        if let Some(current) = self.current.as_ref() {
            let show_id = current.show_id;
            self.close(operation_id, show_id);
        }
        if let Some(queued) = self.queued_open.take() {
            self.unpin_file(&queued.file, queued.pinned);
            self.push_released(operation_id, queued.show_id, queued.file, None);
        }
        self.scene = Some(scene.clone());
        self.scene_received = Instant::now();
        self.pending_scene_ack = Some(PendingSceneAck {
            operation_id,
            scene,
        });
        self.scene_closed_notice = None;
        self.esc_at = None;
        self.keep_stage_after_close = true;
        self.stage_visible = true;
        self.stage_sent = false;
        self.bg_attempted = false;
        self.dirty = true;
        jlog!(
            "[AgentShow] SCENE_APPLY operation={operation_id} kind={:?} revision={}",
            self.scene.as_ref().map(|scene| scene.kind),
            self.scene_revision
        );
        Ok(SceneApply::Accepted)
    }

    /// Подтверждение applied только после освобождения прежнего материала и
    /// появления окна сцены. Внутренний флаг сам по себе не считается
    /// доказательством физической видимости.
    pub(crate) fn take_scene_ack(&mut self) -> Option<(u64, SceneState)> {
        let ack = self.pending_scene_ack.as_ref()?;
        if self.current.is_some()
            || self.finishing.is_some()
            || self.queued_open.is_some()
            || !self.stage_visible
            || !ppt::stage_window_ready()
        {
            return None;
        }
        if self.scene.as_ref().map(|scene| scene.revision) != Some(ack.operation_id) {
            self.pending_scene_ack = None;
            return None;
        }
        let ack = self.pending_scene_ack.take()?;
        Some((ack.operation_id, ack.scene))
    }

    pub(crate) fn scene_state(&self) -> Option<SceneState> {
        self.scene.clone()
    }

    /// Самостоятельный фон без материала и без часов/таймера. Именно его
    /// закрывают двойной Escape и двойной щелчок.
    fn background_scene_active(&self) -> bool {
        self.stage_visible
            && self.current.is_none()
            && self.finishing.is_none()
            && self.queued_open.is_none()
            && self.scene.as_ref().is_none_or(|scene| scene.kind == SceneKind::Background)
    }

    /// Забрать уведомление о локальном закрытии фона для Controller.
    pub(crate) fn take_scene_closed_notice(&mut self) -> Option<(u64, SceneState)> {
        self.scene_closed_notice.take()
    }

    /// Единый путь закрытия самостоятельного фона: двойной Escape и двойной
    /// щелчок. Материал и часы/таймер сюда не попадают.
    fn close_background_scene(&mut self) {
        if !self.background_scene_active() {
            return;
        }
        let revision = self.scene_revision.max(1);
        let scene = self.scene.clone().unwrap_or(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision,
        });
        self.scene_closed_notice = Some((revision, scene));
        self.pending_scene_ack = None;
        self.scene = None;
        self.keep_stage_after_close = false;
        self.clear_stage();
        self.dirty = true;
        jlog!("[AgentShow] BACKGROUND_CLOSED_LOCAL revision={revision}");
    }

    /// Сцена фактически активна: материал освобождён и окно сцены видимо.
    /// Используется для честного SceneStatus после reconnect.
    pub(crate) fn scene_ready_for_ack(&self) -> bool {
        self.scene.is_some()
            && self.current.is_none()
            && self.finishing.is_none()
            && self.queued_open.is_none()
            && self.stage_visible
            && ppt::stage_window_ready()
    }
}

impl AgentShow {
    /// Применить новую доставку права. Подтверждение отправляется только после
    /// проверки точного Native runtime и установки базовой позиции.
    pub(crate) fn apply_chairman_update(
        &mut self,
        receipt: u64,
        authority: Option<ChairmanAuthorityState>
    ) {
        if receipt == self.chairman_receipt {
            return;
        }
        self.chairman_receipt = receipt;
        if authority.is_some() && self.chairman_authority == authority {
            // Повторная доставка того же поколения: сохраняем базовую позицию
            // и ещё не отправленный самостоятельный переход, но подтверждаем
            // получение заново.
            let state = authority.expect("checked");
            if self.chairman_runtime_matches(&state) {
                self.chairman_ack = Some(ChairmanAuthorityAck {
                    state: Some(state),
                    applied: true,
                    slide: self.chairman_ack_slide(),
                    sequence: self.chairman_sequence,
                    error: None
                });
            } else {
                self.chairman_authority = None;
                self.chairman_baseline = None;
                self.chairman_baseline_click = None;
                self.chairman_ack = Some(ChairmanAuthorityAck {
                    state: Some(state),
                    applied: false,
                    slide: self.chairman_ack_slide(),
                    sequence: 0,
                    error: Some("runtime больше не совпадает с полномочиями".into())
                });
            }
            return;
        }
        self.chairman_authority = None;
        self.chairman_baseline = None;
        self.chairman_baseline_click = None;
        self.chairman_sequence = 0;
        self.chairman_suppress_slide = None;
        self.chairman_last_goto = 0;
        self.chairman_pending = None;
        self.chairman_video_sequence = 0;
        self.chairman_media_sequence = 0;
        match authority {
            None => {
                self.chairman_ack = Some(ChairmanAuthorityAck {
                    state: None,
                    applied: true,
                    slide: self.chairman_ack_slide(),
                    sequence: 0,
                    error: None
                });
            }
            Some(state) => {
                if self.chairman_runtime_matches(&state) {
                    let is_video = self.current.as_ref().is_some_and(|current| {
                        current.kind == MaterialKind::Video
                    });
                    let slide = (!is_video).then_some(self.status.current_slide).flatten();
                    self.chairman_baseline = slide;
                    self.chairman_baseline_click = self.status.click_index;
                    self.chairman_authority = Some(state.clone());
                    self.chairman_ack = Some(ChairmanAuthorityAck {
                        state: Some(state),
                        applied: true,
                        slide,
                        sequence: 0,
                        error: None
                    });
                } else {
                    self.chairman_ack = Some(ChairmanAuthorityAck {
                        state: Some(state),
                        applied: false,
                        slide: self.chairman_ack_slide(),
                        sequence: 0,
                        error: Some(
                            "runtime кандидата ещё не подтверждён на этом show/SHA".into()
                        )
                    });
                }
            }
        }
    }

    /// Соединение потеряно: локальное право больше не действует, ack не шлём.
    pub(crate) fn clear_chairman_authority(&mut self) {
        self.chairman_authority = None;
        self.chairman_baseline = None;
        self.chairman_baseline_click = None;
        self.chairman_sequence = 0;
        self.chairman_suppress_slide = None;
        self.chairman_last_goto = 0;
        self.chairman_pending = None;
        self.chairman_ack = None;
        self.chairman_receipt = 0;
        self.chairman_video_sequence = 0;
        self.chairman_media_sequence = 0;
    }

    pub(crate) fn take_chairman_ack(&mut self) -> Option<ChairmanAuthorityAck> {
        self.chairman_ack.take()
    }

    /// Последняя ещё не отправленная позиция. Новое изменение заменяет её.
    pub(crate) fn chairman_navigation(&self) -> Option<ChairmanNavigationEvent> {
        self.chairman_pending.clone()
    }

    /// Очистить только после того, как событие принято сетевой очередью.
    pub(crate) fn confirm_chairman_navigation(&mut self, sequence: u64) {
        if self
            .chairman_pending
            .as_ref()
            .is_some_and(|event| event.sequence == sequence)
        {
            self.chairman_pending = None;
        }
    }

    fn chairman_ack_slide(&self) -> Option<u32> {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.kind == MaterialKind::Video)
        {
            None
        } else {
            self.chairman_baseline.or(self.status.current_slide)
        }
    }

    fn chairman_runtime_matches(&self, authority: &ChairmanAuthorityState) -> bool {
        let Some(current) = self.current.as_ref() else { return false };
        let identity = !current.closing
            && current.show_id == authority.show_id
            && current.file.sha256.eq_ignore_ascii_case(&authority.presentation_sha256)
            && self.status.phase == PresentationPhase::Shown
            && self.status.show_id == authority.show_id
            && self
                .status
                .file
                .as_ref()
                .is_some_and(|file| file.sha256.eq_ignore_ascii_case(&authority.presentation_sha256));
        if !identity {
            return false;
        }
        if current.kind == MaterialKind::Video {
            self.status.video.as_ref().is_some_and(|video| {
                !matches!(
                    video.state,
                    crate::fleet::protocol::VideoPhase::Failed
                        | crate::fleet::protocol::VideoPhase::Closing
                        | crate::fleet::protocol::VideoPhase::Closed
                )
            })
        } else {
            current.display_mode == DisplayMode::Native
        }
    }

    /// Действующие полномочия относятся именно к текущему подтверждённому видео.
    pub(crate) fn chairman_video_ready(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.kind == MaterialKind::Video)
            && self
                .chairman_authority
                .as_ref()
                .is_some_and(|authority| self.chairman_runtime_matches(authority))
    }

    /// Команда, введённая клавишей в окне показа. Забирается ровно один раз.
    pub(crate) fn take_chairman_video_action(&mut self) -> Option<ChairmanVideoControl> {
        self.chairman_video_action.take()
    }

    /// Следующее намерение председателя. Controller проверит epoch/sequence.
    pub(crate) fn chairman_video_command(
        &mut self,
        control: ChairmanVideoControl
    ) -> Result<ChairmanVideoCommand, String> {
        if !self.chairman_video_ready() {
            return Err("нет действующих полномочий председателя видео".into());
        }
        let authority = self
            .chairman_authority
            .as_ref()
            .expect("checked")
            .clone();
        self.chairman_video_sequence = self.chairman_video_sequence.saturating_add(1).max(1);
        Ok(ChairmanVideoCommand {
            show_id: authority.show_id,
            presentation_sha256: authority.presentation_sha256,
            authority_epoch: authority.authority_epoch,
            sequence: self.chairman_video_sequence,
            control
        })
    }

    /// 6.7.4: председатель может управлять встроенным медиа текущего слайда,
    /// если Native runtime и список медиа подтверждены.
    pub(crate) fn chairman_media_ready(&self) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.kind == MaterialKind::PowerPoint
                && current.display_mode == DisplayMode::Native
                && !current.closing
        }) && self
            .chairman_authority
            .as_ref()
            .is_some_and(|authority| self.chairman_runtime_matches(authority))
            && self
                .status
                .media
                .as_ref()
                .is_some_and(|media| !media.is_empty())
    }

    /// Только явное действие панели. Изменения Player.State и `status.media`
    /// не вызывают этот метод и не создают групповое намерение.
    pub(crate) fn chairman_media_command(
        &mut self,
        shape_id: i32,
        control: MediaControl
    ) -> Result<ChairmanMediaCommand, String> {
        if !self.chairman_media_ready() {
            return Err("нет действующих полномочий или подтверждённого медиа".into());
        }
        let authority = self
            .chairman_authority
            .as_ref()
            .expect("checked")
            .clone();
        let slide = self
            .status
            .current_slide
            .ok_or("текущий слайд не подтверждён")?;
        let known = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.iter().any(|item| item.shape_id == shape_id));
        if !known {
            return Err("выбранный медиаобъект отсутствует на текущем слайде".into());
        }
        self.chairman_media_sequence = self.chairman_media_sequence.saturating_add(1).max(1);
        Ok(ChairmanMediaCommand {
            show_id: authority.show_id,
            presentation_sha256: authority.presentation_sha256,
            slide,
            shape_id,
            authority_epoch: authority.authority_epoch,
            sequence: self.chairman_media_sequence,
            control
        })
    }

    fn observe_chairman_position(&mut self, current: Option<u32>) {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.kind == MaterialKind::Video)
        {
            self.chairman_baseline = None;
            self.chairman_baseline_click = None;
            return;
        }
        let Some(authority) = self.chairman_authority.clone() else {
            self.chairman_baseline = None;
            self.chairman_baseline_click = None;
            return;
        };
        if !self.chairman_runtime_matches(&authority) {
            self.chairman_baseline = None;
            self.chairman_baseline_click = None;
            return;
        }
        let Some(current) = current else {
            self.chairman_baseline = None;
            self.chairman_baseline_click = None;
            return;
        };
        if self.desired_goto.is_some() || self.goto_in_flight.is_some() {
            // Результат команды Controller не является самостоятельным выбором.
            self.chairman_baseline = Some(current);
            self.chairman_baseline_click = self.status.click_index;
            return;
        }
        if self.chairman_suppress_slide == Some(current) {
            self.chairman_suppress_slide = None;
            self.chairman_baseline = Some(current);
            self.chairman_baseline_click = self.status.click_index;
            return;
        }
        if self
            .chairman_suppress_slide
            .is_some_and(|suppressed| suppressed != current)
        {
            self.chairman_suppress_slide = None;
        }
        let click = self.status.click_index;
        match self.chairman_baseline {
            None => {
                self.chairman_baseline = Some(current);
                self.chairman_baseline_click = click;
            }
            Some(previous)
                if previous != current || self.chairman_baseline_click != click =>
            {
                self.chairman_sequence = self.chairman_sequence.saturating_add(1).max(1);
                self.chairman_baseline = Some(current);
                self.chairman_baseline_click = click;
                // Последняя позиция заменяет ещё не отправленную.
                self.chairman_pending = Some(ChairmanNavigationEvent {
                    show_id: authority.show_id,
                    presentation_sha256: authority.presentation_sha256,
                    slide: current,
                    click_index: click.filter(|click| *click >= 0),
                    click_count: self.status.click_count.filter(|count| *count >= 0),
                    authority_epoch: authority.authority_epoch,
                    sequence: self.chairman_sequence,
                    goto_operation_id: self.chairman_last_goto,
                });
            }
            Some(_) => {}
        }
    }

    /// Сбросить состояние к Idle, сохранив монотонную версию. Иначе Controller
    /// отбросит подтверждённый Idle как устаревший и группа останется Closing.
    fn reset_status_preserving_seq(&mut self) {
        let state_seq = self.status.state_seq;
        self.status = PresentationStatus::idle();
        self.status.state_seq = state_seq;
        self.media = None;
        self.media_slide = None;
        self.media_error = None;
        self.media_last_operation = 0;
    }

    pub(crate) fn new(main_hwnd: isize, cache: Option<fleet::transfer::SharedCache>) -> Self {
        let (tx, rx) = channel();
        let event_tx = tx.clone();
        let host = ppt::Host::new(move |gen, event| {
            let _ = event_tx.send(AgentShowEvent::Ppt(gen, event));
        });
        let esc_tx = tx.clone();
        ppt::install_esc_hook(move || {
            let _ = esc_tx.send(AgentShowEvent::Esc);
        });
        let (bg_tx, bg_rx) = channel();
        Self {
            host,
            pdf: None,
            image: None,
            raster: None,
            video: None,
            pending_video_command: None,
            pending_video_mute: None,
            video_position_published: None,
            video_position_published_at: Instant::now(),
            rx,
            cache,
            current: None,
            finishing: None,
            queued_open: None,
            resolving: None,
            desired_goto: None,
            goto_in_flight: None,
            goto_sequence: GotoSequence::default(),
            last_command_session: 0,
            raster_wait_slide: None,
            raster_retry_at: Instant::now(),
            raster_wait_deadline: Instant::now(),
            releases: Vec::new(),
            com_seq: 0,
            goto_request_seq: 0,
            native_action_inflight: None,
            status: PresentationStatus::idle(),
            dirty: true,
            stopping: false,
            stage_visible: false,
            stage_sent: false,
            stage_top: None,
            bg: None,
            bg_shown: false,
            bg_tx,
            bg_rx,
            bg_loading: false,
            bg_attempted: false,
            main_hwnd,
            main_minimized: false,
            activate_seq: 0,
            activation_in_flight: None,
            last_close_operation: 0,
            focus_polled: Instant::now(),
            window_guard_at: Instant::now(),
            esc_at: None,
            chairman_authority: None,
            chairman_baseline: None,
            chairman_baseline_click: None,
            chairman_sequence: 0,
            chairman_suppress_slide: None,
            chairman_last_goto: 0,
            chairman_pending: None,
            chairman_receipt: 0,
            chairman_ack: None,
            chairman_video_sequence: 0,
            chairman_media_sequence: 0,
            chairman_video_action: None,
            media: None,
            media_slide: None,
            media_error: None,
            media_last_operation: 0,
            media_polled: Instant::now(),
            scene: None,
            scene_received: Instant::now(),
            scene_revision: 0,
            pending_scene_ack: None,
            scene_closed_notice: None,
            animation_analysis: None,
            animation_analysis_rx: None,
            animation_analysis_sha: None,
            animation_com: BTreeMap::new(),
            animation_com_requested: std::collections::BTreeSet::new(),
            animation_com_inflight: None,
            animation_com_seq: 0,
            animation_window_sha: None,
            keep_stage_after_close: false,
        }
    }

    fn next_com_gen(&mut self) -> u64 {
        self.com_seq = self.com_seq.wrapping_add(1).max(1);
        self.com_seq
    }

    fn pin_file(&self, file: &FileMeta) -> bool {
        let Some(cache) = &self.cache else { return false };
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.pin(&file.sha256);
        true
    }

    fn unpin_file(&self, file: &FileMeta, pinned: bool) {
        if !pinned {
            return;
        }
        if let Some(cache) = &self.cache {
            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.unpin(&file.sha256);
        }
    }

    pub(crate) fn status(&self) -> &PresentationStatus {
        &self.status
    }

    pub(crate) fn is_active(&self) -> bool {
        self.current.is_some()
            || self.finishing.is_some()
            || self.queued_open.is_some()
            || self.status.phase.is_active()
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        let dirty = std::mem::take(&mut self.dirty);
        if dirty {
            self.status.state_seq = self.status.state_seq.wrapping_add(1).max(1);
        }
        dirty
    }

    /// Освобождения, которые нужно отправить отдельными сообщениями: watch
    /// хранит только последнее состояние и иначе потерял бы закрытие A при B.
    pub(crate) fn take_released(&mut self) -> Vec<PresentationStatus> {
        std::mem::take(&mut self.releases)
    }

    /// Вернуть неотправленные подтверждения, если соединения ещё нет.
    pub(crate) fn restore_released(&mut self, mut released: Vec<PresentationStatus>) {
        released.append(&mut self.releases);
        self.releases = released;
    }

    fn push_released(&mut self, operation_id: u64, show_id: u64, file: FileMeta, failure: Option<String>) {
        let mut status = PresentationStatus::idle();
        status.operation_id = operation_id;
        status.show_id = show_id;
        status.file = Some(file);
        if let Some(error) = failure {
            status.phase = PresentationPhase::Failed;
            status.error = Some(error);
        }
        self.releases.push(status);
    }

    fn push_released_absent(&mut self, operation_id: u64, show_id: u64) {
        let mut status = PresentationStatus::idle();
        status.operation_id = operation_id;
        status.show_id = show_id;
        self.releases.push(status);
    }

    pub(crate) fn handle(&mut self, session_id: u64, command: PresentationCommand, agent: &AgentHandle) {
        // Команда сохраняет сессию до точки принятия: переподключение между
        // извлечением из очереди и исполнением не должно запустить старую команду.
        if !fleet::agent::presentation_command_session_ok(session_id, agent.current_session()) {
            jlog!(
                "[AgentShow] STALE_COMMAND_REJECTED session={session_id} current={} operation={}",
                agent.current_session(),
                command.operation_id()
            );
            return;
        }
        self.observe_command_session(session_id);
        match command {
            PresentationCommand::Open { operation_id, show_id, file } => {
                self.open(operation_id, show_id, file, agent);
            }
            PresentationCommand::OpenRaster {
                operation_id,
                show_id,
                file,
                slide,
                total_slides,
                profile,
                export_version,
            } => {
                self.open_raster(
                    operation_id,
                    show_id,
                    file,
                    slide,
                    total_slides,
                    profile,
                    export_version,
                    agent,
                );
            }
            PresentationCommand::Close { operation_id, show_id } => self.close(operation_id, show_id),
            PresentationCommand::GoToSlide { operation_id, show_id, slide_number } => {
                self.go_to_slide(session_id, operation_id, show_id, slide_number, agent)
            }
            PresentationCommand::GoToClick {
                operation_id,
                show_id,
                slide_number,
                click_index,
                absolute
            } => self.go_to_click(
                session_id,
                operation_id,
                show_id,
                slide_number,
                click_index,
                absolute,
                agent
            ),
            PresentationCommand::NativeAction {
                operation_id,
                show_id,
                action
            } => self.native_action(session_id, operation_id, show_id, action, agent),
            PresentationCommand::MediaControl {
                operation_id,
                show_id,
                presentation_sha256,
                slide_number,
                shape_id,
                control
            } => self.media_control(
                session_id,
                operation_id,
                show_id,
                &presentation_sha256,
                slide_number,
                shape_id,
                control,
                agent
            ),
            PresentationCommand::VideoControl { operation_id, show_id, control } => {
                self.video_control(session_id, operation_id, show_id, control, agent)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide_number: u32,
        shape_id: i32,
        control: MediaControl,
        agent: &AgentHandle
    ) {
        let Some(current) = self.current.as_ref() else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "медиа не открыто".into()
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
            || current.show_id != show_id
            || current.closing
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда не относится к текущему Native PowerPoint".into()
            );
            return;
        }
        if !current
            .file
            .sha256
            .eq_ignore_ascii_case(presentation_sha256)
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда относится к другому материалу".into()
            );
            return;
        }
        if self.status.current_slide != Some(slide_number) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "слайд медиа уже изменился".into()
            );
            return;
        }
        if operation_id == 0 || operation_id <= self.media_last_operation {
            jlog!(
                "[AgentShow] MEDIA_STALE operation={operation_id} last={} show={show_id}",
                self.media_last_operation
            );
            return;
        }
        let Some(media) = self.media.as_ref() else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "список медиа текущего слайда не подтверждён".into()
            );
            return;
        };
        if !media.iter().any(|item| item.id == shape_id) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "медиаобъект отсутствует на текущем слайде".into()
            );
            return;
        }
        self.media_last_operation = operation_id;
        match self.host.media_checked(
            current.com_gen,
            operation_id,
            slide_number as usize,
            shape_id,
            control
        ) {
            Ok(()) => {
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] MEDIA_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?}"
                );
            }
            Err(error) => {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        }
    }

    fn video_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: crate::fleet::protocol::VideoControl,
        agent: &AgentHandle
    ) {
        let Some(current) = self.current.as_ref() else {
            agent.reject_presentation(session_id, operation_id, show_id, "видео не открыто".into());
            return;
        };
        if current.kind != MaterialKind::Video || current.show_id != show_id || current.closing {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к текущему видео".into());
            return;
        }
        if operation_id == 0 {
            agent.reject_presentation(session_id, operation_id, show_id, "нулевой идентификатор операции".into());
            return;
        }
        // Монотонная история операций видео: повтор и любая более старая команда
        // не должны менять уже более новое намерение. Хранится только последний
        // номер — этого достаточно для строго возрастающих operation_id.
        if operation_id <= current.video_last_operation {
            jlog!(
                "[AgentShow] VIDEO_STALE_COMMAND operation={operation_id} last={} show={show_id}",
                current.video_last_operation
            );
            return;
        }
        let is_mute = matches!(control, crate::fleet::protocol::VideoControl::SetMuted(_));
        // Более новая команда отменяет не применённое раннее намерение того же
        // вида. Mute и Start/Seek хранятся раздельно и не вытесняют друг друга.
        if is_mute {
            if self
                .pending_video_mute
                .as_ref()
                .is_some_and(|pending| pending.operation_id < operation_id)
            {
                self.pending_video_mute = None;
            }
        } else if self
            .pending_video_command
            .as_ref()
            .is_some_and(|pending| pending.operation_id < operation_id)
        {
            self.pending_video_command = None;
        }
        let runtime_state = self.video.as_ref().map(|video| video.status().state);
        let unavailable = runtime_state.is_some_and(|state| {
            matches!(
                state,
                agent_video::VideoRuntimeState::Closing
                    | agent_video::VideoRuntimeState::Closed
                    | agent_video::VideoRuntimeState::Failed
            )
        });
        if unavailable {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "VideoRuntime уже закрывается или завершился ошибкой".into(),
            );
            return;
        }
        // Команда может прийти сразу после Open, пока VideoRuntime ещё
        // создаётся/готовится. Не терять номер операции и не выполнять команду
        // вслепую: сохраняется одно последнее ограниченное намерение.
        if runtime_state.is_none() || runtime_state == Some(agent_video::VideoRuntimeState::Preparing) {
            self.current.as_mut().expect("current checked").video_last_operation = operation_id;
            let pending = PendingVideoCommand {
                operation_id,
                show_id,
                control,
                deadline: Instant::now() + VIDEO_COMMAND_WAIT,
            };
            if is_mute {
                self.pending_video_mute = Some(pending);
            } else {
                self.pending_video_command = Some(pending);
            }
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.error = None;
            self.dirty = true;
            jlog!(
                "[AgentShow] VIDEO_COMMAND_PENDING operation={operation_id} show={show_id} control={control:?} state={runtime_state:?} independent_mute={is_mute}"
            );
            return;
        }
        self.current.as_mut().expect("current checked").video_last_operation = operation_id;
        let command = Self::map_video_command(control, operation_id);
        match self.video_command(command) {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.video_applied_operation = operation_id;
                    if matches!(control, crate::fleet::protocol::VideoControl::Seek(_)) {
                        current.video_seek_operation = operation_id;
                    }
                }
                let seek_operation_id = self
                    .current
                    .as_ref()
                    .map_or(0, |current| current.video_seek_operation);
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                if let Some(video) = self.video.as_ref() {
                    self.status.video = Some(Self::video_protocol_status(
                        video.status(),
                        operation_id,
                        seek_operation_id,
                        show_id,
                    ));
                }
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_APPLIED operation={operation_id} show={show_id} control={control:?} source=runtime"
                );
            }
            Err(error) => {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        }
    }

    fn go_to_slide(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        agent: &AgentHandle,
    ) {
        let target = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
            .map(|current| (current.kind, current.display_mode))
            .or_else(|| {
                self.queued_open
                    .as_ref()
                    .filter(|queued| queued.show_id == show_id)
                    .map(|queued| (queued.kind, queued.display_mode))
            });
        let Some((kind, display_mode)) = target else {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к активному показу".into());
            return;
        };
        if display_mode == DisplayMode::Raster {
            self.go_to_raster(session_id, operation_id, show_id, slide_number, agent);
            return;
        }
        if !kind.supports_navigation() {
            agent.reject_presentation(session_id, operation_id, show_id, "формат не поддерживает навигацию по позициям".into());
            return;
        }
        if slide_number == 0 || self.status.total_slides.is_some_and(|total| slide_number > total) {
            agent.reject_presentation(session_id, operation_id, show_id, format!("номер {} вне допустимого диапазона", if kind == MaterialKind::Pdf { "страницы" } else { "слайда" }));
            return;
        }
        let request = GotoRequest { operation_id, show_id, slide: slide_number, click: None, absolute: false };
        if self.desired_goto == Some(request) || self.goto_in_flight.is_some_and(|flight| flight.request == request) {
            return;
        }
        // Обычный GoToSlide — абсолютный переход: незавершённые
        // последовательные шаги больше не являются обязательными.
        self.reset_sequence();
        self.desired_goto = Some(request);
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.error = None;
        self.dirty = true;
        jlog!("[AgentShow] GOTO_ACCEPTED operation={operation_id} show={show_id} slide={slide_number}");
    }

    fn go_to_click(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        click_index: i32,
        absolute: bool,
        agent: &AgentHandle
    ) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
        else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда не относится к активному показу".into()
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "шаги анимации поддерживает только Native PowerPoint".into()
            );
            return;
        }
        if slide_number == 0
            || self
                .status
                .total_slides
                .is_some_and(|total| slide_number > total)
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("номер слайда {slide_number} вне допустимого диапазона")
            );
            return;
        }
        if !click_target_allowed(
            self.status.current_slide,
            self.status.click_count,
            slide_number,
            click_index
        ) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "недопустимый шаг анимации".into()
            );
            return;
        }
        let request = GotoRequest {
            operation_id,
            show_id,
            slide: slide_number,
            click: Some(click_index),
            absolute
        };
        match self.accept_goto_request(request) {
            GotoAccept::Accepted => {}
            GotoAccept::Duplicate | GotoAccept::Overflow => return,
        }
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.error = None;
        self.dirty = true;
        jlog!(
            "[AgentShow] GOTO_CLICK_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} click={click_index} queue={}",
            self.goto_sequence.len()
        );
    }

    /// 6.6.4: прямое последовательное действие Native PowerPoint. Не строится
    /// цель по ClickIndex и не выполняется абсолютный переход.
    fn native_action(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle
    ) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
        else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда не относится к активному показу".into()
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "прямое действие доступно только Native PowerPoint".into()
            );
            return;
        }
        if operation_id == 0 || operation_id <= current.native_action_last_operation {
            jlog!(
                "[AgentShow] NATIVE_NAV_DUPLICATE_IGNORED operation={operation_id} last={} show={show_id}",
                current.native_action_last_operation
            );
            return;
        }
        let gen = current.com_gen;
        let request_id = self.next_goto_request_id();
        let nav = match action {
            crate::fleet::protocol::NativeAction::Next => ppt::NavAction::Next,
            crate::fleet::protocol::NativeAction::Previous => ppt::NavAction::Previous,
        };
        match self.host.native_action(gen, request_id, nav) {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.native_action_last_operation = operation_id;
                }
                self.native_action_inflight = Some((request_id, operation_id));
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] NATIVE_NAV_ACTION_DISPATCHED operation={operation_id} show={show_id} gen={gen} request={request_id} action={action:?}"
                );
            }
            Err(error) => {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        }
    }

    fn go_to_raster(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        agent: &AgentHandle,
    ) {
        self.reset_sequence();
        if slide_number == 0 {
            agent.reject_presentation(session_id, operation_id, show_id, "номер слайда не задан".into());
            return;
        }
        let total = raster_navigation_total(
            self.current.as_ref(),
            self.raster.as_ref().and_then(agent_raster::RasterRuntime::total),
            self.status.total_slides,
            show_id,
        );
        if total.is_some_and(|total| slide_number > total) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("номер {slide_number} вне допустимого диапазона"),
            );
            return;
        }
        if self.current.as_ref().is_none_or(|current| current.show_id != show_id || current.closing) {
            // Open ещё в очереди: цель будет применена после создания runtime.
            self.desired_goto = Some(GotoRequest { operation_id, show_id, slide: slide_number, click: None, absolute: false });
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.error = Some(format!("Raster: ожидается открытие показа для слайда {slide_number}"));
            self.dirty = true;
            return;
        }
        let Some(raster) = self.raster.as_mut() else {
            agent.reject_presentation(session_id, operation_id, show_id, "Raster runtime не запущен".into());
            return;
        };
        // Ручная синхронизация с уже показанным слайдом подтверждает факт
        // отображения и не должна ждать нового PNG.
        if raster.shown() == Some(slide_number) {
            // Отменяем возможный более новый целевой слайд: оператор явно
            // синхронизирует показ на уже отображённом кадре.
            let _ = raster.request(slide_number);
            self.raster_wait_slide = None;
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.current_slide = Some(slide_number);
            self.status.total_slides = raster.total().or(total);
            self.status.display_mode = DisplayMode::Raster;
            self.status.error = None;
            self.dirty = true;
            jlog!(
                "[AgentShow] RASTER_CONFIRMED operation={operation_id} show={show_id} slide={slide_number}"
            );
            return;
        }
        if let Err(error) = raster.request(slide_number) {
            agent.reject_presentation(session_id, operation_id, show_id, error);
            return;
        }
        let now = Instant::now();
        self.raster_wait_slide = Some(slide_number);
        self.raster_retry_at = now + RASTER_RETRY_INTERVAL;
        self.raster_wait_deadline = now + RASTER_GOTO_TIMEOUT;
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.display_mode = DisplayMode::Raster;
        self.status.error = Some(format!("Raster: ожидается изображение слайда {slide_number}"));
        self.dirty = true;
        jlog!("[AgentShow] RASTER_GOTO operation={operation_id} show={show_id} slide={slide_number}");
    }

    fn open(&mut self, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        // Новый материал не наследует незавершённую последовательность
        // предыдущего показа и ранние команды прежнего видео.
        self.reset_sequence();
        self.native_action_inflight = None;
        self.pending_video_command = None;
        self.pending_video_mute = None;
        self.video_position_published = None;
        // Материал заменяет сцену Agent; фон/таймер/часы больше не являются
        // актуальной целью.
        self.scene = None;
        self.pending_scene_ack = None;
        self.scene_closed_notice = None;
        self.esc_at = None;
        self.keep_stage_after_close = false;
        self.stage_visible = true;
        jlog!(
            "[AgentShow] STAGE_HANDOFF_BEGIN show={show_id} file={} kind={:?}",
            file.name,
            MaterialKind::from_name(&file.name)
        );
        match MaterialKind::from_name(&file.name) {
            Some(MaterialKind::PowerPoint) => self.open_powerpoint(operation_id, show_id, file, agent),
            Some(MaterialKind::Pdf) => self.open_pdf(operation_id, show_id, file, agent),
            Some(MaterialKind::Image) => self.open_image(operation_id, show_id, file, agent),
            Some(MaterialKind::Video) => self.open_video(operation_id, show_id, file, agent),
            Some(kind) => self.reject_new(
                operation_id,
                show_id,
                file,
                format!("удалённый показ формата «{}» пока не реализован", kind.label()),
            ),
            None => self.reject_new(operation_id, show_id, file, "неизвестный формат материала".into()),
        }
    }

    fn open_powerpoint(&mut self, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        self.open_material(MaterialKind::PowerPoint, operation_id, show_id, file, agent);
    }

    fn open_pdf(&mut self, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        self.open_material(MaterialKind::Pdf, operation_id, show_id, file, agent);
    }

    fn open_image(&mut self, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        self.open_material(MaterialKind::Image, operation_id, show_id, file, agent);
    }

    fn open_video(&mut self, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        self.open_material(MaterialKind::Video, operation_id, show_id, file, agent);
    }

    fn open_raster(
        &mut self,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        slide: u32,
        total_slides: u32,
        profile: String,
        export_version: u32,
        agent: &AgentHandle,
    ) {
        self.scene = None;
        self.pending_scene_ack = None;
        self.scene_closed_notice = None;
        self.esc_at = None;
        self.native_action_inflight = None;
        self.pending_video_command = None;
        self.pending_video_mute = None;
        self.video_position_published = None;
        self.keep_stage_after_close = false;
        self.stage_visible = true;
        if MaterialKind::from_name(&file.name) != Some(MaterialKind::PowerPoint) {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                "Raster доступен только для PowerPoint".into(),
            );
            return;
        }
        let decision = open_decision_mode(
            self.current.as_ref(),
            self.finishing.as_ref(),
            self.queued_open.as_ref(),
            operation_id,
            DisplayMode::Raster,
            &file,
            self.stopping,
        );
        match decision {
            OpenDecision::Existing => {
                self.ack_existing(operation_id, show_id, file, DisplayMode::Raster);
                return;
            }
            OpenDecision::Conflict => {
                self.reject_new_mode(
                    operation_id,
                    show_id,
                    file,
                    DisplayMode::Raster,
                    "operation_id уже использован с другим материалом или способом показа".into(),
                );
                return;
            }
            OpenDecision::Rejected => {
                self.reject_new_mode(
                    operation_id,
                    show_id,
                    file,
                    DisplayMode::Raster,
                    "показная подсистема Agent останавливается".into(),
                );
                return;
            }
            OpenDecision::Start | OpenDecision::Queue => {}
        }
        if show_id == 0 || operation_id == 0 {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                "нулевой идентификатор операции показа".into(),
            );
            return;
        }
        if profile != RASTER_PROFILE_1920X1080 || export_version != RASTER_EXPORT_VERSION {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                format!("Raster-профиль или версия экспорта не поддерживаются ({profile}, v{export_version})"),
            );
            return;
        }
        if total_slides == 0 || slide == 0 || slide > total_slides {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                "Raster содержит некорректную начальную позицию".into(),
            );
            return;
        }
        let manifest_total = self.cache.as_ref().and_then(|cache| {
            let cache = cache.lock().unwrap_or_else(|error| error.into_inner());
            cache
                .raster_manifest(&file.sha256, &profile, export_version)
                .map(|manifest| manifest.total_slides)
        });
        let total = Some(manifest_total.unwrap_or(total_slides));
        let spec = RasterOpenSpec {
            profile,
            export_version,
            initial_slide: slide,
            total,
            resolver: agent.raster_resolver(),
        };
        let (_never_tx, never_rx) = channel();
        match decision {
            OpenDecision::Start => {
                self.begin_raster_open(operation_id, show_id, file, spec)
            }
            OpenDecision::Queue => self.queue_raster_open(operation_id, show_id, file, spec, never_rx),
            _ => unreachable!(),
        }
    }

    fn open_material(&mut self, kind: MaterialKind, operation_id: u64, show_id: u64, file: FileMeta, agent: &AgentHandle) {
        let decision = open_decision_mode(
            self.current.as_ref(),
            self.finishing.as_ref(),
            self.queued_open.as_ref(),
            operation_id,
            DisplayMode::Native,
            &file,
            self.stopping,
        );
        match decision {
            OpenDecision::Existing => {
                self.ack_existing(operation_id, show_id, file, DisplayMode::Native);
                return;
            }
            OpenDecision::Conflict => {
                self.reject_new(
                    operation_id,
                    show_id,
                    file,
                    "operation_id уже использован с другим материалом".into(),
                );
                return;
            }
            OpenDecision::Rejected => {
                self.reject_new(
                    operation_id,
                    show_id,
                    file,
                    "показная подсистема Agent останавливается".into(),
                );
                return;
            }
            OpenDecision::Start | OpenDecision::Queue => {}
        }
        if show_id == 0 || operation_id == 0 {
            self.reject_new(operation_id, show_id, file, "нулевой идентификатор операции показа".into());
            return;
        }
        // Файл удерживается с момента принятия команды, а не только после
        // запуска runtime: иначе очистка кэша могла бы удалить материал между
        // проверкой SHA-256 и фактическим открытием.
        let pinned = self.pin_file(&file);
        let resolve = agent.resolve_material(file.clone());
        match decision {
            OpenDecision::Start => self.begin_open(operation_id, show_id, kind, file, resolve, pinned),
            OpenDecision::Queue => self.queue_open(operation_id, show_id, kind, file, resolve, pinned),
            _ => unreachable!(),
        }
    }

    fn ack_existing(&mut self, operation_id: u64, show_id: u64, file: FileMeta, display_mode: DisplayMode) {
        self.reset_goto();
        let matches = |candidate: &FileMeta| same_material(candidate, &file);
        let target_queued = self
            .queued_open
            .as_ref()
            .is_some_and(|q| q.operation_id == operation_id && matches(&q.file) && q.display_mode == display_mode);
        let target_current = !target_queued
            && self
                .current
                .as_ref()
                .is_some_and(|c| c.operation_id == operation_id && matches(&c.file) && c.display_mode == display_mode);
        let target_finishing = !target_queued
            && !target_current
            && self
                .finishing
                .as_ref()
                .is_some_and(|f| f.operation_id == operation_id && matches(&f.file) && f.display_mode == display_mode);
        let by_material_current = !target_queued
            && !target_current
            && !target_finishing
            && self.current.as_ref().is_some_and(|c| {
                !c.closing && matches(&c.file) && c.display_mode == display_mode
            });
        let by_material_finishing = !target_queued
            && !target_current
            && !target_finishing
            && !by_material_current
            && self
                .finishing
                .as_ref()
                .is_some_and(|f| matches(&f.file) && f.display_mode == display_mode);
        let by_material_queued = !target_queued
            && !target_current
            && !target_finishing
            && !by_material_current
            && !by_material_finishing
            && self
                .queued_open
                .as_ref()
                .is_some_and(|q| matches(&q.file) && q.display_mode == display_mode);

        if target_queued || by_material_queued {
            if let Some(q) = self.queued_open.as_mut() {
                q.operation_id = operation_id;
                q.show_id = show_id;
            }
        } else if target_current || by_material_current {
            if let Some(current) = self.current.as_mut() {
                current.operation_id = operation_id;
                current.show_id = show_id;
            }
        } else if target_finishing || by_material_finishing {
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.operation_id = operation_id;
                finishing.show_id = show_id;
            }
        }

        // Статус описывает либо текущий, либо (если его нет) завершающийся показ.
        let status_target = if self.current.is_some() {
            target_current || by_material_current
        } else if self.finishing.is_some() {
            target_finishing || by_material_finishing
        } else {
            false
        };
        if status_target {
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.file = Some(file);
            self.status.display_mode = display_mode;
            self.dirty = true;
            jlog!("[AgentShow] REPEAT_OPEN_ACK operation={operation_id} show={show_id}");
        } else {
            self.dirty = true;
        }
    }

    /// Отклонить новую команду, не выдавая фактическое состояние другого
    /// показа за её результат. Controller увидит неподтверждённую операцию.
    fn reject_new(&mut self, operation_id: u64, show_id: u64, file: FileMeta, error: String) {
        self.reject_new_mode(operation_id, show_id, file, DisplayMode::Native, error);
    }

    fn reject_new_mode(
        &mut self,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        display_mode: DisplayMode,
        error: String,
    ) {
        jlog!("[AgentShow] OPEN_REJECTED operation={operation_id} show={show_id} reason={error}");
        let busy = self.current.is_some() || self.finishing.is_some() || self.queued_open.is_some();
        if busy {
            // Отказ B не должен подменять фактическое состояние A, но B
            // получает собственное подтверждение ошибки.
            self.push_released(operation_id, show_id, file, Some(error));
        } else {
            self.reset_status_preserving_seq();
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.file = Some(file);
            self.status.phase = PresentationPhase::Failed;
            self.status.focus = PresentationFocus::NotApplicable;
            self.status.display_mode = display_mode;
            self.status.error = Some(error);
        }
        self.dirty = true;
    }

    fn begin_open(
        &mut self,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        self.reset_goto();
        if self.current.is_none() && self.finishing.is_none() {
            self.last_close_operation = 0;
        }
        if self.current.is_some() {
            self.retire_current();
        }
        let com_gen = self.next_com_gen();
        let current = AgentPresentation::new(operation_id, show_id, com_gen, kind, file.clone(), pinned);
        self.current = Some(current);
        self.resolving = Some((com_gen, resolve));
        self.reset_status_preserving_seq();
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.file = Some(file);
        self.status.phase = PresentationPhase::Preparing;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.error = None;
        self.stage_visible = true;
        self.stage_sent = false;
        self.stage_top = None;
        self.bg_shown = false;
        self.bg_attempted = false;
        self.dirty = true;
        jlog!("[AgentShow] OPEN_ACCEPTED operation={operation_id} show={show_id} com_gen={com_gen}");
    }

    fn begin_raster_open(
        &mut self,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        spec: RasterOpenSpec,
    ) {
        let pending = self
            .desired_goto
            .take()
            .filter(|request| request.show_id == show_id);
        if self.current.is_none() && self.finishing.is_none() {
            self.last_close_operation = 0;
        }
        if self.current.is_some() {
            self.retire_current();
        }
        let com_gen = self.next_com_gen();
        let initial = pending.map_or(spec.initial_slide, |request| request.slide);
        let runtime = agent_raster::RasterRuntime::new(
            com_gen,
            &file,
            spec.profile.clone(),
            spec.export_version,
            initial,
            spec.total,
            spec.resolver,
            self.cache.clone(),
        );
        let runtime = match runtime {
            Ok(runtime) => runtime,
            Err(error) => {
                self.clear_stage();
                self.reset_status_preserving_seq();
                self.status.operation_id = pending.map_or(operation_id, |request| request.operation_id);
                self.status.show_id = show_id;
                self.status.file = Some(file);
                self.status.phase = PresentationPhase::Failed;
                self.status.focus = PresentationFocus::NotApplicable;
                self.status.display_mode = DisplayMode::Raster;
                self.status.error = Some(format!("Raster не запущен: {error}"));
                self.dirty = true;
                jlog!("[AgentShow] RASTER_OPEN_FAILED show={show_id} reason={error}");
                return;
            }
        };
        let total = runtime.total();
        let mut current = AgentPresentation::with_mode(
            operation_id,
            show_id,
            com_gen,
            MaterialKind::PowerPoint,
            DisplayMode::Raster,
            file.clone(),
            false,
        );
        current.open_started = true;
        current.phase = PptPhase::Shown;
        self.current = Some(current);
        self.raster = Some(runtime);
        self.reset_status_preserving_seq();
        self.status.operation_id = pending.map_or(operation_id, |request| request.operation_id);
        self.status.show_id = show_id;
        self.status.file = Some(file);
        self.status.phase = PresentationPhase::Starting;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.display_mode = DisplayMode::Raster;
        self.status.total_slides = total;
        self.status.error = Some(format!("Raster: готовится слайд {initial}"));
        self.stage_visible = true;
        self.stage_sent = false;
        self.stage_top = None;
        self.bg_shown = false;
        self.bg_attempted = false;
        let now = Instant::now();
        self.raster_wait_slide = Some(initial);
        self.raster_retry_at = now + RASTER_RETRY_INTERVAL;
        self.raster_wait_deadline = now + RASTER_GOTO_TIMEOUT;
        self.dirty = true;
        jlog!(
            "[AgentShow] RASTER_OPEN operation={} show={} com_gen={} slide={} profile={} v{}",
            self.status.operation_id,
            show_id,
            com_gen,
            initial,
            spec.profile,
            RASTER_EXPORT_VERSION
        );
    }

    /// Убрать текущий показ с экрана до начала следующего. Пока runtime не
    /// подтвердит освобождение, объект остаётся в `finishing` и удерживает кэш.
    fn retire_current(&mut self) {
        let Some(mut old) = self.current.take() else { return };
        self.resolving = None;
        if old.open_started || old.hwnd != 0 {
            old.closing = true;
            old.close_posted = false;
            if self.finishing.is_none() {
                self.finishing = Some(old);
                self.close_finishing();
            } else {
                // Инвариант: пока есть finishing, новый COM-показ не стартует.
                jlog!(
                    "[AgentShow] RETIRE_WITHOUT_TRACKING show={} (предыдущий показ уже закрывается)",
                    old.show_id
                );
                self.unpin_file(&old.file, old.pinned);
            }
        } else {
            self.unpin_file(&old.file, old.pinned);
        }
    }

    fn queue_open(
        &mut self,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        self.queue_open_mode(
            operation_id,
            show_id,
            kind,
            DisplayMode::Native,
            file,
            resolve,
            pinned,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_open_mode(
        &mut self,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
        raster: Option<RasterOpenSpec>,
    ) {
        if let Some(old) = self.queued_open.take() {
            self.unpin_file(&old.file, old.pinned);
        }
        if self.current.is_none() && self.finishing.is_none() {
            if display_mode == DisplayMode::Raster {
                if let Some(spec) = raster {
                    self.begin_raster_open(operation_id, show_id, file, spec);
                } else {
                    self.reject_new_mode(operation_id, show_id, file, display_mode, "Raster-контекст потерян".into());
                }
            } else {
                self.begin_open(operation_id, show_id, kind, file, resolve, pinned);
            }
            return;
        }
        self.queued_open = Some(QueuedOpen {
            operation_id,
            show_id,
            kind,
            display_mode,
            file,
            resolve,
            pinned,
            raster,
        });
        self.dirty = true;
        jlog!("[AgentShow] OPEN_QUEUED operation={operation_id} show={show_id} mode={display_mode:?}");
    }

    fn queue_raster_open(
        &mut self,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        spec: RasterOpenSpec,
        resolve: Receiver<Result<PathBuf, String>>,
    ) {
        self.queue_open_mode(
            operation_id,
            show_id,
            MaterialKind::PowerPoint,
            DisplayMode::Raster,
            file,
            resolve,
            false,
            Some(spec),
        );
    }

    /// Начать отложенный Open только после подтверждённого освобождения.
    fn promote_queued(&mut self) {
        if self.stopping || self.current.is_some() || self.finishing.is_some() {
            return;
        }
        let Some(queued) = self.queued_open.take() else { return };
        if queued.display_mode == DisplayMode::Raster {
            let Some(spec) = queued.raster else {
                self.reject_new_mode(
                    queued.operation_id,
                    queued.show_id,
                    queued.file,
                    DisplayMode::Raster,
                    "Raster-контекст потерян".into(),
                );
                return;
            };
            self.begin_raster_open(queued.operation_id, queued.show_id, queued.file, spec);
            return;
        }
        self.last_close_operation = 0;
        self.reset_goto();
        let com_gen = self.next_com_gen();
        let mut current = AgentPresentation::new(
            queued.operation_id,
            queued.show_id,
            com_gen,
            queued.kind,
            queued.file.clone(),
            queued.pinned,
        );
        current.opened = Instant::now();
        self.current = Some(current);
        self.resolving = Some((com_gen, queued.resolve));
        self.reset_status_preserving_seq();
        self.status.operation_id = queued.operation_id;
        self.status.show_id = queued.show_id;
        self.status.file = Some(queued.file);
        self.status.phase = PresentationPhase::Preparing;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.error = None;
        self.stage_visible = true;
        self.stage_sent = false;
        self.stage_top = None;
        self.bg_shown = false;
        self.bg_attempted = false;
        self.dirty = true;
        jlog!(
            "[AgentShow] OPEN_PROMOTED operation={} show={} com_gen={com_gen}",
            self.status.operation_id,
            self.status.show_id
        );
    }

    fn close(&mut self, operation_id: u64, show_id: u64) {
        self.dirty = true;
        // Удалённое завершение оставляет Agent на фоне.
        self.keep_stage_after_close = true;
        if show_id == 0 {
            self.reset_goto();
            self.last_close_operation = operation_id;
            if let Some(queued) = self.queued_open.take() {
                self.unpin_file(&queued.file, queued.pinned);
            }
            if let Some(current) = self.current.as_ref() {
                let show = current.show_id;
                self.begin_close(operation_id, show);
            }
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
            }
            self.close_finishing();
            return;
        }
        let queued_matches = self.queued_open.as_ref().is_some_and(|q| q.show_id == show_id);
        if queued_matches {
            self.reset_goto_for_show(show_id);
            self.last_close_operation = operation_id;
            if let Some(queued) = self.queued_open.take() {
                self.unpin_file(&queued.file, queued.pinned);
                // B отменена до COM Open: подтверждение нужно независимо от
                // того, что A ещё освобождается и останется в finishing.
                self.push_released(operation_id, show_id, queued.file, None);
            }
            if self.current.is_none() && self.finishing.is_none() {
                self.reset_status_preserving_seq();
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
            }
            return;
        }
        let current_matches = self.current.as_ref().is_some_and(|c| c.show_id == show_id);
        if current_matches {
            self.reset_goto();
            self.begin_close(operation_id, show_id);
            return;
        }
        let finishing_matches = self.finishing.as_ref().is_some_and(|f| f.show_id == show_id);
        if finishing_matches {
            self.reset_goto_for_show(show_id);
            self.last_close_operation = operation_id;
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
                if self.current.is_none() {
                    self.status.operation_id = operation_id;
                    self.status.show_id = finishing.show_id;
                    self.status.phase = PresentationPhase::Closing;
                    self.status.error = None;
                }
            }
            self.close_finishing();
            return;
        }
        if self.current.is_none() && self.finishing.is_none() && self.queued_open.is_none() {
            // Идемпотентный повтор Close: ресурсов уже нет.
            self.reset_status_preserving_seq();
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
        } else {
            // Закрывается отсутствующий старый show_id при активном другом:
            // подтверждаем отсутствие отдельно и не трогаем текущий материал.
            jlog!(
                "[AgentShow] CLOSE_ABSENT show={show_id} operation={operation_id} current={}",
                self.current.as_ref().map_or(0, |current| current.show_id)
            );
            self.push_released_absent(operation_id, show_id);
            self.dirty = true;
        }
    }

    pub(crate) fn close_local(&mut self) {
        self.reset_goto();
        // Локальный Escape — намеренный выход к управляющему окну Agent.
        self.keep_stage_after_close = false;
        if let Some(queued) = self.queued_open.take() {
            self.unpin_file(&queued.file, queued.pinned);
        }
        if let Some(current) = self.current.as_ref() {
            let (op, show) = (current.operation_id, current.show_id);
            self.begin_close(op, show);
        } else if self.finishing.is_some() {
            self.last_close_operation = self.finishing.as_ref().map_or(0, |finishing| finishing.operation_id);
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
            }
            self.close_finishing();
        } else if self.background_scene_active() {
            self.close_background_scene();
        }
    }

    fn begin_close(&mut self, operation_id: u64, show_id: u64) {
        let Some(current) = self.current.as_mut() else { return };
        self.resolving = None;
        self.last_close_operation = operation_id;
        current.closing = true;
        current.close_operation = operation_id;
        let net_show = current.show_id;
        let open_started = current.open_started;
        let kind = current.kind;
        let display_mode = current.display_mode;
        if kind == MaterialKind::Video {
            self.pending_video_command = None;
        self.pending_video_mute = None;
        }
        let need_post = open_started && !current.close_posted;
        if need_post {
            current.close_posted = true;
        }
        self.status.phase = PresentationPhase::Closing;
        self.status.operation_id = operation_id;
        self.status.show_id = net_show;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.display_mode = display_mode;
        self.status.error = None;
        if kind == MaterialKind::Video {
            let video = self.status.video.get_or_insert_with(|| crate::fleet::protocol::VideoStatus {
                generation: current.com_gen,
                operation_id: current.video_applied_operation,
                seek_operation_id: current.video_seek_operation,
                show_id: current.show_id,
                material_sha256: current.file.sha256.clone(),
                state: crate::fleet::protocol::VideoPhase::Closing,
                duration: None,
                position: None,
                muted_desired: false,
                muted_confirmed: None,
                mute_error: None,
                playback_error: None,
            });
            video.state = crate::fleet::protocol::VideoPhase::Closing;
        }
        self.dirty = true;
        if need_post {
            if display_mode == DisplayMode::Raster {
                self.stop_current_raster();
            } else {
                match kind {
                    MaterialKind::PowerPoint => self.host.close(),
                    MaterialKind::Pdf => self.stop_current_pdf(),
                    MaterialKind::Image => self.stop_current_image(),
                    MaterialKind::Video => self.stop_current_video(),
                    _ => {}
                }
            }
        } else if !open_started {
            self.finish_current();
        }
        jlog!("[AgentShow] CLOSE_REQUESTED show={show_id} operation={operation_id}");
    }

    fn close_finishing(&mut self) {
        let Some(finishing) = self.finishing.as_mut() else { return };
        let need_post = finishing.open_started && !finishing.close_posted;
        let kind = finishing.kind;
        let display_mode = finishing.display_mode;
        if need_post {
            finishing.close_posted = true;
        }
        let release_now = !finishing.open_started;
        self.dirty = true;
        if need_post {
            if display_mode == DisplayMode::Raster {
                self.stop_finishing_raster();
            } else {
                match kind {
                    MaterialKind::PowerPoint => self.host.close(),
                    MaterialKind::Pdf => self.stop_finishing_pdf(),
                    MaterialKind::Image => self.stop_finishing_image(),
                    MaterialKind::Video => self.stop_finishing_video(),
                    _ => {}
                }
            }
        } else if release_now {
            self.release_finishing();
        }
    }

    fn stop_current_pdf(&mut self) {
        let done = self.pdf.take().and_then(|mut pdf| pdf.stop_async());
        if let Some(current) = self.current.as_mut().filter(|current| current.kind == MaterialKind::Pdf) {
            current.pdf_release = done;
        }
        if self.current.as_ref().is_some_and(|current| current.pdf_release.is_none()) {
            // Runtime не запускался (или уже освобождён): ждать нечего.
            self.finish_current();
        }
    }

    fn stop_finishing_pdf(&mut self) {
        let done = self.pdf.take().and_then(|mut pdf| pdf.stop_async());
        if let Some(finishing) = self.finishing.as_mut().filter(|finishing| finishing.kind == MaterialKind::Pdf) {
            finishing.pdf_release = done;
        }
        if self.finishing.as_ref().is_some_and(|finishing| finishing.pdf_release.is_none()) {
            self.release_finishing();
        }
    }

    fn stop_current_image(&mut self) {
        let done = self.image.take().and_then(|mut image| image.stop_async());
        if let Some(current) = self.current.as_mut().filter(|current| current.kind == MaterialKind::Image) {
            current.image_release = done;
        }
        if self.current.as_ref().is_some_and(|current| current.image_release.is_none()) {
            self.finish_current();
        }
    }

    fn stop_finishing_image(&mut self) {
        let done = self.image.take().and_then(|mut image| image.stop_async());
        if let Some(finishing) = self.finishing.as_mut().filter(|finishing| finishing.kind == MaterialKind::Image) {
            finishing.image_release = done;
        }
        if self.finishing.as_ref().is_some_and(|finishing| finishing.image_release.is_none()) {
            self.release_finishing();
        }
    }

    fn stop_current_video(&mut self) {
        let done = self.video.take().and_then(|video| video.stop_async());
        if let Some(current) = self.current.as_mut().filter(|current| current.kind == MaterialKind::Video) {
            current.video_release = done;
        }
        if self.current.as_ref().is_some_and(|current| current.video_release.is_none()) {
            self.finish_current();
        }
    }

    fn stop_finishing_video(&mut self) {
        let done = self.video.take().and_then(|video| video.stop_async());
        if let Some(finishing) = self.finishing.as_mut().filter(|finishing| finishing.kind == MaterialKind::Video) {
            finishing.video_release = done;
        }
        if self.finishing.as_ref().is_some_and(|finishing| finishing.video_release.is_none()) {
            self.release_finishing();
        }
    }

    fn stop_current_raster(&mut self) {
        let done = self.raster.take().and_then(|mut raster| raster.stop_async());
        if let Some(current) = self.current.as_mut().filter(|current| current.is_raster()) {
            current.raster_release = done;
        }
        if self.current.as_ref().is_some_and(|current| current.raster_release.is_none()) {
            self.finish_current();
        }
    }

    fn stop_finishing_raster(&mut self) {
        let done = self.raster.take().and_then(|mut raster| raster.stop_async());
        if let Some(finishing) = self.finishing.as_mut().filter(|finishing| finishing.is_raster()) {
            finishing.raster_release = done;
        }
        if self.finishing.as_ref().is_some_and(|finishing| finishing.raster_release.is_none()) {
            self.release_finishing();
        }
    }

    fn poll_pdf_release(&mut self) {
        let current_done = self.current.as_mut().and_then(|current| {
            let done = current.pdf_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if current.failure.is_none() {
                        current.failure = Some("подтверждение освобождения PDF потеряно; ресурсы остаются удержанными".into());
                    }
                    Some(false)
                }
            }
        });
        match current_done {
            Some(true) => self.finish_current(),
            Some(false) => {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = self.current.as_ref().and_then(|current| current.failure.clone());
                self.dirty = true;
            }
            None => {}
        }
        let finishing_done = self.finishing.as_mut().and_then(|finishing| {
            let done = finishing.pdf_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if finishing.failure.is_none() {
                        finishing.failure = Some("подтверждение освобождения предыдущего PDF потеряно".into());
                    }
                    Some(false)
                }
            }
        });
        match finishing_done {
            Some(true) => self.release_finishing(),
            Some(false) => self.dirty = true,
            None => {}
        }
    }

    fn poll_image_release(&mut self) {
        let current_done = self.current.as_mut().and_then(|current| {
            let done = current.image_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if current.failure.is_none() {
                        current.failure = Some("подтверждение освобождения изображения потеряно; ресурсы остаются удержанными".into());
                    }
                    Some(false)
                }
            }
        });
        match current_done {
            Some(true) => self.finish_current(),
            Some(false) => {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = self.current.as_ref().and_then(|current| current.failure.clone());
                self.dirty = true;
            }
            None => {}
        }
        let finishing_done = self.finishing.as_mut().and_then(|finishing| {
            let done = finishing.image_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if finishing.failure.is_none() {
                        finishing.failure = Some("подтверждение освобождения предыдущего изображения потеряно".into());
                    }
                    Some(false)
                }
            }
        });
        match finishing_done {
            Some(true) => self.release_finishing(),
            Some(false) => self.dirty = true,
            None => {}
        }
    }

    fn poll_raster_release(&mut self) {
        let current_done = self.current.as_mut().and_then(|current| {
            let done = current.raster_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if current.failure.is_none() {
                        current.failure = Some(
                            "подтверждение освобождения Raster потеряно; ресурсы остаются удержанными".into(),
                        );
                    }
                    Some(false)
                }
            }
        });
        match current_done {
            Some(true) => self.finish_current(),
            Some(false) => {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = self.current.as_ref().and_then(|current| current.failure.clone());
                self.dirty = true;
            }
            None => {}
        }
        let finishing_done = self.finishing.as_mut().and_then(|finishing| {
            let done = finishing.raster_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if finishing.failure.is_none() {
                        finishing.failure =
                            Some("подтверждение освобождения предыдущего Raster потеряно".into());
                    }
                    Some(false)
                }
            }
        });
        match finishing_done {
            Some(true) => self.release_finishing(),
            Some(false) => self.dirty = true,
            None => {}
        }
    }

    fn poll_video_release(&mut self) {
        let current_done = self.current.as_mut().and_then(|current| {
            let done = current.video_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if current.failure.is_none() {
                        current.failure = Some(
                            "подтверждение освобождения видео потеряно; ресурсы остаются удержанными".into(),
                        );
                    }
                    Some(false)
                }
            }
        });
        match current_done {
            Some(true) => self.finish_current(),
            Some(false) => {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = self.current.as_ref().and_then(|current| current.failure.clone());
                self.dirty = true;
            }
            None => {}
        }
        let finishing_done = self.finishing.as_mut().and_then(|finishing| {
            let done = finishing.video_release.as_ref()?.try_recv();
            match done {
                Ok(()) => Some(true),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if finishing.failure.is_none() {
                        finishing.failure =
                            Some("подтверждение освобождения предыдущего видео потеряно".into());
                    }
                    Some(false)
                }
            }
        });
        match finishing_done {
            Some(true) => self.release_finishing(),
            Some(false) => self.dirty = true,
            None => {}
        }
    }

    /// Освободить ресурсы текущего показа. Вызывается только после
    /// подтверждённого `Closed`/PDF release (или если runtime не запускался).
    fn finish_current(&mut self) {
        let Some(old) = self.current.take() else { return };
        if old.kind == MaterialKind::Video {
            self.video = None;
            self.pending_video_command = None;
        self.pending_video_mute = None;
            self.video_position_published = None;
        }
        self.resolving = None;
        self.unpin_file(&old.file, old.pinned);
        if self.keep_stage_after_close || self.scene.is_some() {
            self.clear_material_keep_stage();
        } else {
            self.clear_stage();
        }
        let finishing = self.finishing.as_ref().map(|finishing| {
            (
                finishing.operation_id,
                finishing.show_id,
                finishing.file.clone(),
                finishing.failure.clone(),
            )
        });
        if let Some((operation_id, show_id, file, failure)) = finishing {
            self.reset_status_preserving_seq();
            self.status.operation_id = if self.last_close_operation != 0 {
                self.last_close_operation
            } else {
                operation_id
            };
            self.status.show_id = show_id;
            self.status.file = Some(file);
            self.status.phase = if failure.is_some() {
                PresentationPhase::Failed
            } else {
                PresentationPhase::Closing
            };
            self.status.error = failure;
        } else {
            self.reset_status_preserving_seq();
            self.status.operation_id = if old.close_operation != 0 {
                old.close_operation
            } else {
                old.operation_id
            };
            self.status.show_id = old.show_id;
            self.status.file = Some(old.file.clone());
        }
        self.dirty = true;
        jlog!("[AgentShow] IDLE show={}", old.show_id);
    }

    fn release_finishing(&mut self) {
        let Some(old) = self.finishing.take() else { return };
        if old.kind == MaterialKind::Video {
            self.video = None;
        }
        self.unpin_file(&old.file, old.pinned);
        jlog!("[AgentShow] PREVIOUS_RELEASED show={}", old.show_id);
        self.push_released(
            if old.close_operation != 0 { old.close_operation } else { old.operation_id },
            old.show_id,
            old.file.clone(),
            old.failure.clone(),
        );
        if self.current.is_none() {
            // Неудачный запуск сохраняет уже показанный фон до подтверждённого
            // освобождения runtime, иначе Agent останется на рабочем столе.
            let failed_background = old.failure.is_some()
                && self.stage_visible
                && ppt::stage_window_ready();
            if keep_background_after_failure(
                self.keep_stage_after_close,
                self.scene.is_some(),
                failed_background,
            ) {
                self.clear_material_keep_stage();
            } else {
                self.clear_stage();
            }
            self.reset_status_preserving_seq();
            self.status.operation_id = if self.last_close_operation != 0 {
                self.last_close_operation
            } else {
                old.operation_id
            };
            self.status.show_id = old.show_id;
            self.status.file = Some(old.file);
            if let Some(error) = old.failure {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = Some(error);
            }
        }
        self.dirty = true;
    }

    fn reset_goto(&mut self) {
        self.desired_goto = None;
        self.goto_sequence.clear();
        // Выполняющийся COM-вызов завершается только событием GotoCompleted.
    }

    fn reset_goto_for_show(&mut self, show_id: u64) {
        if self.desired_goto.is_some_and(|request| request.show_id == show_id) {
            self.desired_goto = None;
        }
        self.goto_sequence.retain_show(show_id);
    }

    fn reset_sequence(&mut self) {
        self.goto_sequence.clear();
    }

    fn observe_command_session(&mut self, session_id: u64) {
        if self.last_command_session != 0 && self.last_command_session != session_id {
            // Reconnect не должен доигрывать очередь прежней сессии. Новая
            // команда Controller снова задаст актуальную цель.
            self.reset_goto();
            jlog!(
                "[AgentShow] GROUP_SEQUENCE_CANCELLED session={session_id} previous={} reason=session_changed",
                self.last_command_session
            );
        }
        self.last_command_session = session_id;
    }

    /// Принять цель перехода, сохранив обязательные последовательные шаги.
    /// Вызывается после проверки show/slide/click; здесь только порядок.
    fn accept_goto_request(&mut self, request: GotoRequest) -> GotoAccept {
        if self.desired_goto == Some(request)
            || self
                .goto_in_flight
                .is_some_and(|flight| flight.request == request)
            || self.goto_sequence.contains(request)
        {
            return GotoAccept::Duplicate;
        }
        if request.absolute {
            // Явная абсолютная коррекция отменяет незавершённую
            // последовательность и не заставляет Agent проигрывать её.
            self.reset_sequence();
            self.desired_goto = Some(request);
            return GotoAccept::Accepted;
        }
        if self.desired_goto.is_none() && self.goto_in_flight.is_none() {
            self.desired_goto = Some(request);
            return GotoAccept::Accepted;
        }
        if self.goto_sequence.push(request) {
            jlog!(
                "[AgentShow] GROUP_SEQUENCE_QUEUED show={} operation={} slide={} click={:?} depth={}",
                request.show_id,
                request.operation_id,
                request.slide,
                request.click,
                self.goto_sequence.len()
            );
            GotoAccept::Accepted
        } else {
            // Переполнение не превращается в абсолютный переход. Принятые
            // шаги сохраняются, новое намерение отклоняется с причиной.
            self.status.error = Some(format!(
                "очередь последовательной навигации переполнена ({} шагов); шаг {}/{:?} не принят",
                MAX_GOTO_SEQUENCE,
                request.slide,
                request.click
            ));
            self.dirty = true;
            jlog!(
                "[AgentShow] GROUP_SEQUENCE_OVERFLOW show={} slide={} click={:?} limit={MAX_GOTO_SEQUENCE}",
                request.show_id,
                request.slide,
                request.click
            );
            GotoAccept::Overflow
        }
    }

    fn clear_stage(&mut self) {
        self.reset_goto();
        self.raster_wait_slide = None;
        self.status.current_slide = None;
        self.status.total_slides = None;
        self.status.click_index = None;
        self.status.click_count = None;
        self.stage_visible = false;
        self.stage_sent = false;
        self.stage_top = None;
        self.bg = None;
        self.bg_shown = false;
        self.bg_attempted = false;
        self.esc_at = None;
    }

    /// Материал освобождён, но окно сцены Agent остаётся: после Close Agent
    /// показывает фон, а не рабочий стол или управляющее окно.
    fn clear_material_keep_stage(&mut self) {
        self.reset_goto();
        self.raster_wait_slide = None;
        self.status.current_slide = None;
        self.status.total_slides = None;
        self.status.click_index = None;
        self.status.click_count = None;
        self.esc_at = None;
        self.stage_visible = true;
    }

    fn fail_current(&mut self, error: String) {
        let Some(mut current) = self.current.take() else { return };
        self.pending_video_command = None;
        self.pending_video_mute = None;
        self.video_position_published = None;
        jlog!("[AgentShow] FAILED show={} reason={error}", current.show_id);
        self.resolving = None;
        let stage_ready = self.stage_sent && ppt::stage_window_ready();
        if keep_background_after_failure(self.keep_stage_after_close, self.scene.is_some(), stage_ready) {
            // Ошибка открытия не выбрасывает Agent на рабочий стол:
            // если сцена уже была показана, остаётся настроенный фон.
            self.clear_material_keep_stage();
        } else {
            self.clear_stage();
        }
        let display_mode = current.display_mode;
        self.reset_status_preserving_seq();
        self.status.operation_id = current.operation_id;
        self.status.show_id = current.show_id;
        self.status.file = Some(current.file.clone());
        self.status.phase = PresentationPhase::Failed;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.display_mode = display_mode;
        self.status.error = Some(error.clone());
        if current.open_started && self.finishing.is_none() {
            // Не освобождаем файл и кэш, пока закрытие не подтверждено.
            current.closing = true;
            current.close_posted = false;
            current.failure = Some(error);
            self.finishing = Some(current);
            self.close_finishing();
        } else {
            self.unpin_file(&current.file, current.pinned);
        }
        self.dirty = true;
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.bg_rx.try_recv() {
            self.bg_loading = false;
            match result {
                Ok(frames) => self.bg = Some(background::Background::new(ctx, frames)),
                Err(error) => {
                    jlog!("[AgentShow] BACKGROUND_LOAD_FAILED reason={error}");
                }
            }
        }
        self.poll_resolve();
        self.poll_animation_analysis();
        self.poll_media_status();
        while let Ok(event) = self.rx.try_recv() {
            match event {
                AgentShowEvent::Ppt(gen, event) => self.ppt_event(gen, event),
                AgentShowEvent::Esc => self.esc(),
            }
        }
        self.poll_pdf(ctx);
        self.poll_image(ctx);
        self.poll_raster(ctx);
        self.poll_video();
        self.poll_pdf_release();
        self.poll_image_release();
        self.poll_raster_release();
        self.poll_video_release();
        self.promote_queued();
        if !self.stopping {
            self.tick(ctx);
        }
        self.stage_window(ctx);
        self.hold_show_windows(ctx);
        ppt::grab_esc(self.current.is_some() || self.background_scene_active());
        if self.current.is_some()
            || self.finishing.is_some()
            || self.queued_open.is_some()
            || self.stage_visible
        {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn poll_resolve(&mut self) {
        let Some((com_gen, rx)) = &self.resolving else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("проверка материала прервана".into()),
        };
        if self
            .current
            .as_ref()
            .is_none_or(|current| current.com_gen != *com_gen || current.closing)
        {
            self.resolving = None;
            return;
        }
        self.resolving = None;
        match result {
            Ok(path) => {
                if let Some(current) = self.current.as_mut() {
                    current.path = Some(path);
                    current.opened = Instant::now();
                    current.phase = PptPhase::PreparingBackground;
                }
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn poll_pdf(&mut self, ctx: &egui::Context) {
        let Some(gen) = self.current.as_ref().filter(|current| current.kind == MaterialKind::Pdf)
            .map(|current| current.com_gen) else { return };
        let Some(mut pdf) = self.pdf.take() else { return };
        let events = pdf.poll(ctx, gen);
        self.pdf = Some(pdf);
        for event in events {
            match event {
                agent_pdf::PdfEvent::PageCount(pages) => {
                    let result = self.pdf.as_mut().expect("PDF runtime").position.set_total(pages);
                    match result {
                        Ok(total) => {
                            self.status.total_slides = Some(total);
                            jlog!("[AgentShow] PDF_PAGE_COUNT show={} pages={total}", self.status.show_id);
                            self.status.error = None;
                            self.dirty = true;
                        }
                        Err(error) if self.pdf.as_ref().is_some_and(|pdf| pdf.position.shown().is_none()) => {
                            self.fail_current(error);
                            return;
                        }
                        Err(error) => {
                            self.status.error = Some(error);
                            self.dirty = true;
                        }
                    }
                }
                agent_pdf::PdfEvent::Failed { page, error } => {
                    let desired = self.pdf.as_ref().map(|pdf| pdf.position.desired().saturating_sub(1) as usize);
                    let shown = self.pdf.as_ref().and_then(|pdf| pdf.position.shown());
                    if shown.is_none() && page.is_none_or(|page| Some(page) == desired) {
                        self.fail_current(format!("PDF: {error}"));
                        return;
                    }
                    if page.is_some_and(|page| Some(page) == desired) {
                        self.status.error = Some(format!("страница не отображена: {error}"));
                        self.dirty = true;
                    }
                }
            }
        }
    }

    fn pdf_target_matches(&self, gen: u64) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.com_gen == gen && current.kind == MaterialKind::Pdf && !current.closing
        })
    }

    fn pdf_presented(&mut self, gen: u64, page: usize, texture: egui::TextureHandle) {
        if !ppt::stage_window_ready() || !self.pdf_target_matches(gen) {
            return;
        }
        let Some(confirmed) = self.pdf.as_mut().and_then(|pdf| pdf.confirm_presented(page, texture)) else { return };
        self.status.current_slide = Some(confirmed);
        self.status.click_index = None;
        self.status.click_count = None;
        self.status.phase = PresentationPhase::Shown;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.error = None;
        if self.desired_goto.is_some_and(|request| request.show_id == self.status.show_id && request.slide == confirmed) {
            if let Some(request) = self.desired_goto.take() {
                self.status.operation_id = request.operation_id;
            }
        }
        self.dirty = true;
        jlog!("[AgentShow] PDF_PRESENTED show={gen} page={confirmed}");
    }

    fn image_target_matches(&self, gen: u64) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.com_gen == gen && current.kind == MaterialKind::Image && !current.closing
        })
    }

    fn raster_target_matches(&self, gen: u64) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.com_gen == gen && current.is_raster() && !current.closing
        })
    }

    fn poll_raster(&mut self, ctx: &egui::Context) {
        let Some(gen) = self
            .current
            .as_ref()
            .filter(|current| current.is_raster())
            .map(|current| current.com_gen)
        else {
            return;
        };
        let Some(mut raster) = self.raster.take() else { return };
        let events = raster.poll(ctx, gen);
        self.raster = Some(raster);
        for event in events {
            match event {
                agent_raster::RasterEvent::Ready { total } => {
                    if self.status.total_slides != Some(total) {
                        self.status.total_slides = Some(total);
                        self.dirty = true;
                    }
                }
                agent_raster::RasterEvent::Failed { slide, error } => {
                    let text = format!("Raster: слайд {slide} не готов: {error}");
                    if self.status.error.as_deref() != Some(text.as_str()) {
                        self.status.error = Some(text);
                        self.dirty = true;
                    }
                }
            }
        }
    }

    fn raster_presented(&mut self, gen: u64, slide: u32, texture: egui::TextureHandle) {
        if !ppt::stage_window_ready() || !self.raster_target_matches(gen) {
            return;
        }
        let Some(confirmed) = self
            .raster
            .as_mut()
            .and_then(|raster| raster.confirm_presented(slide, texture))
        else {
            return;
        };
        self.raster_wait_slide = None;
        self.status.current_slide = Some(confirmed);
        self.status.click_index = None;
        self.status.click_count = None;
        if let Some(total) = self.raster.as_ref().and_then(agent_raster::RasterRuntime::total) {
            self.status.total_slides = Some(total);
        }
        self.status.phase = PresentationPhase::Shown;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.display_mode = DisplayMode::Raster;
        self.status.error = None;
        self.dirty = true;
        jlog!("[AgentShow] RASTER_PRESENTED show={gen} slide={confirmed}");
    }

    fn poll_image(&mut self, ctx: &egui::Context) {
        let Some(gen) = self.current.as_ref().filter(|current| current.kind == MaterialKind::Image)
            .map(|current| current.com_gen) else { return };
        let Some(mut image) = self.image.take() else { return };
        let events = image.poll(ctx, gen);
        self.image = Some(image);
        for event in events {
            match event {
                agent_image::ImageEvent::Ready => {
                    self.status.total_slides = None;
                    self.status.current_slide = None;
                    self.status.error = None;
                    self.dirty = true;
                }
                agent_image::ImageEvent::Failed(error) => {
                    if self.status.phase != PresentationPhase::Shown {
                        self.fail_current(format!("изображение: {error}"));
                        return;
                    }
                    self.status.error = Some(format!("изображение: {error}"));
                    self.dirty = true;
                }
            }
        }
    }

    fn start_image(&mut self, gen: u64, ctx: &egui::Context) {
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        let max_side = ctx.input(|i| i.max_texture_side).min(8192).max(1) as u32;
        match agent_image::ImageRuntime::new(gen, path, max_side) {
            Ok(runtime) => {
                current.open_started = true;
                self.image = Some(runtime);
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                jlog!("[AgentShow] IMAGE_OPEN show={gen}");
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn video_protocol_status(
        status: &agent_video::VideoRuntimeStatus,
        operation_id: u64,
        seek_operation_id: u64,
        show_id: u64
    ) -> crate::fleet::protocol::VideoStatus {
        use agent_video::VideoRuntimeState as S;
        use crate::fleet::protocol::VideoPhase as P;
        crate::fleet::protocol::VideoStatus {
            generation: status.generation,
            operation_id,
            seek_operation_id,
            show_id,
            material_sha256: status.material_sha256.clone(),
            state: match status.state {
                S::Preparing => P::Preparing,
                S::Ready => P::Ready,
                S::Playing => P::Playing,
                S::Paused => P::Paused,
                S::Stopped => P::Stopped,
                S::Ended => P::Ended,
                S::Closing => P::Closing,
                S::Closed => P::Closed,
                S::Failed => P::Failed,
            },
            duration: status.duration,
            position: status.position,
            muted_desired: status.muted_desired,
            muted_confirmed: status.muted_confirmed,
            mute_error: status.mute_error.clone(),
            playback_error: status.error.clone(),
        }
    }

    fn start_video(&mut self, gen: u64) {
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        let rect = display::target("").map(|monitor| monitor.rect);
        match agent_video::VideoRuntime::new(
            gen,
            &current.file.sha256,
            path,
            rect,
            false
        ) {
            Ok(runtime) => {
                current.open_started = true;
                let operation_id = current.video_applied_operation;
                let seek_operation_id = current.video_seek_operation;
                let show_id = current.show_id;
                self.status.video = Some(Self::video_protocol_status(
                    runtime.status(),
                    operation_id,
                    seek_operation_id,
                    show_id,
                ));
                self.video = Some(runtime);
                self.video_position_published = None;
                self.video_position_published_at = Instant::now();
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                jlog!("[AgentShow] VIDEO_OPEN show={gen}");
            }
            Err(error) => self.fail_current(format!("Видео не запущено: {error}")),
        }
    }

    fn poll_media_status(&mut self) {
        if self.media_polled.elapsed() < Duration::from_millis(500) {
            return;
        }
        let active = self.current.as_ref().is_some_and(|current| {
            current.kind == MaterialKind::PowerPoint
                && current.display_mode == DisplayMode::Native
                && !current.closing
        }) && self.status.phase == PresentationPhase::Shown
            && self.status.current_slide.is_some();
        if active {
            self.media_polled = Instant::now();
            self.host.media_poll();
        }
    }

    fn poll_video(&mut self) {
        let Some(gen) = self.current.as_ref().filter(|current| current.kind == MaterialKind::Video)
            .map(|current| current.com_gen) else { return };
        let Some(mut runtime) = self.video.take() else {
            self.expire_pending_video_command();
            self.expire_pending_video_mute();
            return;
        };
        let events = runtime.poll();
        let runtime_status = runtime.status().clone();
        let (applied_operation, seek_operation_id, show_id) = self
            .current
            .as_ref()
            .filter(|current| current.kind == MaterialKind::Video && current.com_gen == gen)
            .map(|current| {
                (
                    current.video_applied_operation,
                    current.video_seek_operation,
                    current.show_id,
                )
            })
            .unwrap_or((0, 0, 0));
        if let Some(current) = self.current.as_mut().filter(|current| {
            current.kind == MaterialKind::Video && current.com_gen == gen
        }) {
            current.hwnd = runtime_status.hwnd.unwrap_or(0);
        }
        self.status.video = Some(Self::video_protocol_status(
            &runtime_status,
            applied_operation,
            seek_operation_id,
            show_id,
        ));
        self.video = Some(runtime);
        for event in events {
            match event {
                agent_video::VideoRuntimeEvent::State(state) => {
                    use agent_video::VideoRuntimeState as S;
                    match state {
                        S::Ready => {
                            if self.status.phase != PresentationPhase::Shown {
                                self.status.phase = PresentationPhase::Shown;
                                self.status.focus = PresentationFocus::NotApplicable;
                                self.status.error = None;
                                self.dirty = true;
                                jlog!("[AgentShow] VIDEO_READY show={gen}");
                            }
                        }
                        S::Playing => {
                            self.status.phase = PresentationPhase::Shown;
                            self.status.error = None;
                            self.dirty = true;
                            jlog!("[AgentShow] VIDEO_PLAYING show={gen}");
                        }
                        S::Paused => {
                            self.status.phase = PresentationPhase::Shown;
                            self.status.error = None;
                            self.dirty = true;
                            jlog!("[AgentShow] VIDEO_PAUSED show={gen}");
                        }
                        S::Stopped => {
                            self.status.phase = PresentationPhase::Shown;
                            self.status.error = None;
                            self.dirty = true;
                            jlog!("[AgentShow] VIDEO_STOPPED show={gen}");
                        }
                        S::Ended => {
                            self.status.phase = PresentationPhase::Shown;
                            self.status.error = None;
                            self.dirty = true;
                            jlog!("[AgentShow] VIDEO_ENDED show={gen}");
                        }
                        S::Failed => {
                            let error = runtime_status.error.clone().unwrap_or_else(|| "видео завершилось ошибкой".into());
                            self.fail_current(format!("Видео: {error}"));
                            return;
                        }
                        S::Closed => {
                            if self.current.as_ref().is_some_and(|current| current.closing) {
                                self.finish_current();
                            } else {
                                self.fail_current("видео закрыто без команды".into());
                            }
                            return;
                        }
                        S::Preparing | S::Closing => {}
                    }
                }
                agent_video::VideoRuntimeEvent::Mute { confirmed, error, .. } => {
                    if let Some(error) = error {
                        self.status.error = Some(format!("Видео, звук: {error}"));
                    } else if confirmed.is_some() {
                        self.status.error = None;
                    }
                    self.dirty = true;
                }
                agent_video::VideoRuntimeEvent::Closed => {
                    if self.current.as_ref().is_some_and(|current| current.closing) {
                        self.finish_current();
                    } else {
                        self.fail_current("видео закрыто без команды".into());
                    }
                    return;
                }
            }
        }
        self.publish_video_position_if_due();
        self.expire_pending_video_command();
        self.expire_pending_video_mute();
        self.apply_pending_video_mute();
        self.apply_pending_video_command();
    }

    /// Ограниченная публикация текущей позиции. Состояния и принятые команды
    /// помечают статус dirty сразу; обычное воспроизведение — не чаще 350 мс.
    fn publish_video_position_if_due(&mut self) {
        let Some(video) = self.video.as_ref() else { return };
        let status = video.status();
        let Some(position) = status.position.filter(|position| position.is_finite()) else {
            return;
        };
        let now = Instant::now();
        let changed = self
            .video_position_published
            .is_none_or(|published| (published - position).abs() > 0.05);
        let playing = status.state == agent_video::VideoRuntimeState::Playing;
        let due = now.saturating_duration_since(self.video_position_published_at)
            >= VIDEO_POSITION_PUBLISH_INTERVAL;
        if changed && (!playing || due) || playing && due {
            self.video_position_published = Some(position);
            self.video_position_published_at = now;
            self.dirty = true;
        }
    }

    /// Применить одну раннюю команду после готовности VideoRuntime. Команда
    /// проверяется тем же движком; ошибка публикуется как состояние, а не
    /// выдаётся за выполненную.
    fn apply_pending_video_command(&mut self) {
        let Some(pending) = self.pending_video_command.as_ref().cloned() else {
            return;
        };
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.kind == MaterialKind::Video && current.show_id == pending.show_id)
        else {
            self.pending_video_command = None;
            return;
        };
        let Some(state) = self.video.as_ref().map(|video| video.status().state) else {
            return;
        };
        if state == agent_video::VideoRuntimeState::Preparing {
            return;
        }
        self.pending_video_command = None;
        let command = Self::map_video_command(pending.control, pending.operation_id);
        let show_id = current.show_id;
        match self.video_command(command) {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.video_applied_operation = pending.operation_id;
                    if matches!(
                        pending.control,
                        crate::fleet::protocol::VideoControl::Seek(_)
                    ) {
                        current.video_seek_operation = pending.operation_id;
                    }
                }
                let seek_operation_id = self
                    .current
                    .as_ref()
                    .map_or(0, |current| current.video_seek_operation);
                self.status.operation_id = pending.operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                if let Some(video) = self.video.as_ref() {
                    self.status.video = Some(Self::video_protocol_status(
                        video.status(),
                        pending.operation_id,
                        seek_operation_id,
                        show_id,
                    ));
                }
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_APPLIED operation={} show={} control={:?} source=pending",
                    pending.operation_id,
                    show_id,
                    pending.control
                );
            }
            Err(error) => {
                self.status.operation_id = pending.operation_id;
                self.status.error = Some(format!("видео: {error}"));
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_FAILED operation={} show={} control={:?} reason={error}",
                    pending.operation_id,
                    show_id,
                    pending.control
                );
            }
        }
    }

    /// Ранний Mute не заменяется ранним Start/Seek и применяется первым.
    fn apply_pending_video_mute(&mut self) {
        let Some(pending) = self.pending_video_mute.as_ref().cloned() else {
            return;
        };
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.kind == MaterialKind::Video && current.show_id == pending.show_id)
        else {
            self.pending_video_mute = None;
            return;
        };
        let Some(state) = self.video.as_ref().map(|video| video.status().state) else {
            return;
        };
        if state == agent_video::VideoRuntimeState::Preparing {
            return;
        }
        self.pending_video_mute = None;
        let show_id = current.show_id;
        match self.video_command(Self::map_video_command(pending.control, pending.operation_id)) {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.video_applied_operation = pending.operation_id;
                }
                let seek_operation_id = self
                    .current
                    .as_ref()
                    .map_or(0, |current| current.video_seek_operation);
                self.status.operation_id = pending.operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                if let Some(video) = self.video.as_ref() {
                    self.status.video = Some(Self::video_protocol_status(
                        video.status(),
                        pending.operation_id,
                        seek_operation_id,
                        show_id,
                    ));
                }
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_APPLIED operation={} show={} control={:?} source=pending_mute",
                    pending.operation_id,
                    show_id,
                    pending.control
                );
            }
            Err(error) => {
                self.status.operation_id = pending.operation_id;
                self.status.error = Some(format!("видео: {error}"));
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_FAILED operation={} show={} control={:?} reason={error}",
                    pending.operation_id,
                    show_id,
                    pending.control
                );
            }
        }
    }

    fn expire_pending_video_command(&mut self) {
        let Some(pending) = self.pending_video_command.as_ref() else {
            return;
        };
        if Instant::now() < pending.deadline {
            return;
        }
        let operation_id = pending.operation_id;
        let control = pending.control;
        self.pending_video_command = None;
        self.status.operation_id = operation_id;
        self.status.error = Some(format!(
            "видео не успело подготовиться для команды {control:?}"
        ));
        self.dirty = true;
        jlog!(
            "[AgentShow] VIDEO_COMMAND_PENDING_TIMEOUT operation={operation_id} control={control:?}"
        );
    }

    fn expire_pending_video_mute(&mut self) {
        let Some(pending) = self.pending_video_mute.as_ref() else {
            return;
        };
        if Instant::now() < pending.deadline {
            return;
        }
        let operation_id = pending.operation_id;
        self.pending_video_mute = None;
        self.status.operation_id = operation_id;
        self.status.error = Some("видео не успело подготовиться для команды Mute".into());
        self.dirty = true;
        jlog!(
            "[AgentShow] VIDEO_COMMAND_PENDING_TIMEOUT operation={operation_id} control=SetMuted"
        );
    }

    fn map_video_command(
        control: crate::fleet::protocol::VideoControl,
        operation_id: u64
    ) -> agent_video::VideoCommand {
        match control {
            crate::fleet::protocol::VideoControl::Start => agent_video::VideoCommand::Start,
            crate::fleet::protocol::VideoControl::Pause => agent_video::VideoCommand::Pause,
            crate::fleet::protocol::VideoControl::Resume => agent_video::VideoCommand::Resume,
            crate::fleet::protocol::VideoControl::Stop => agent_video::VideoCommand::Stop,
            crate::fleet::protocol::VideoControl::Restart => {
                agent_video::VideoCommand::Restart { operation_id }
            }
            crate::fleet::protocol::VideoControl::SetMuted(muted) => {
                agent_video::VideoCommand::SetMuted(muted)
            }
            crate::fleet::protocol::VideoControl::Seek(position) => {
                agent_video::VideoCommand::Seek { operation_id, position }
            }
        }
    }

    /// Локальный контракт команд 6.4.1. Сетевые сообщения появятся в 6.4.2.
    #[allow(dead_code)]
    pub(crate) fn video_command(&mut self, command: agent_video::VideoCommand) -> Result<(), String> {
        if self.current.as_ref().is_none_or(|current| current.kind != MaterialKind::Video) {
            return Err("видео не является активным материалом".into());
        }
        let video = self.video.as_mut().ok_or_else(|| "VideoRuntime не запущен".to_string())?;
        match command {
            agent_video::VideoCommand::Start => video.start(),
            agent_video::VideoCommand::Pause => video.pause(),
            agent_video::VideoCommand::Resume => video.resume(),
            agent_video::VideoCommand::Stop => video.stop(),
            agent_video::VideoCommand::Restart { operation_id } => video.restart(operation_id),
            agent_video::VideoCommand::SetMuted(muted) => video.set_muted(muted),
            agent_video::VideoCommand::Seek { operation_id, position } => {
                video.seek(operation_id, position)
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn video_status(&self) -> Option<agent_video::VideoRuntimeStatus> {
        self.video.as_ref().map(|video| video.status().clone())
    }

    fn image_presented(&mut self, gen: u64, _texture: egui::TextureHandle) {
        if !ppt::stage_window_ready() || !self.image_target_matches(gen) {
            return;
        }
        if self.status.phase == PresentationPhase::Shown {
            return;
        }
        self.status.phase = PresentationPhase::Shown;
        self.status.focus = PresentationFocus::NotApplicable;
        self.status.current_slide = None;
        self.status.total_slides = None;
        self.status.click_index = None;
        self.status.click_count = None;
        self.status.error = None;
        self.dirty = true;
        jlog!("[AgentShow] IMAGE_PRESENTED show={gen}");
    }

    fn start_pdf(&mut self, gen: u64) {
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        match agent_pdf::PdfRuntime::new(gen, path) {
            Ok(runtime) => {
                current.open_started = true;
                self.pdf = Some(runtime);
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                jlog!("[AgentShow] PDF_OPEN show={gen}");
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let Some(current) = self.current.as_ref() else { return };
        if current.kind == MaterialKind::Video {
            // Новый VideoRuntime не стартует, пока не подтверждено освобождение
            // предыдущего показа: иначе два движка/окна пересекаются.
            if self.finishing.is_some() {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            let gen = current.com_gen;
            if !current.open_started {
                self.start_video(gen);
            }
            return;
        }
        if current.is_raster() {
            self.tick_raster(ctx);
            return;
        }
        if self.finishing.is_some() {
            // Предыдущий показ ещё не подтвердил освобождение ресурсов.
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if current.closing || current.path.is_none() {
            return;
        }
        let gen = current.com_gen;
        if current.kind == MaterialKind::Pdf {
            self.start_pdf(gen);
            self.poll_goto();
            return;
        }
        if current.kind == MaterialKind::Image {
            self.start_image(gen, ctx);
            return;
        }
        let opened = current.opened;
        let phase = current.phase;
        let hwnd = current.hwnd;
        let target = display::target("");
        let background_ready = self.stage_visible
            && self.stage_sent
            && ppt::stage_window_ready()
            && (self.bg_shown
                || (self.bg.is_none() && self.bg_attempted && !self.bg_loading && opened.elapsed() >= Duration::from_millis(900)));
        let minimize_needed = target.as_ref().is_some_and(|m| display::window_on(self.main_hwnd, m.rect));
        let input = LaunchInput {
            now: Instant::now(),
            opened,
            background_ready,
            minimize_needed,
            main_minimized: self.main_minimized && ppt::main_window_minimized(self.main_hwnd),
            slideshow_ready: ppt::slideshow_window_valid(hwnd),
            focus_ok: matches!(ppt::probe_focus(hwnd, false), ppt::FocusProbe::Focused),
            background_hold_ok: opened.elapsed() >= SWITCH_BG,
        };
        match launch_step(phase, input) {
            LaunchStep::Wait(ms) => ctx.request_repaint_after(Duration::from_millis(ms)),
            LaunchStep::Idle => {
                self.poll_focus();
                self.poll_goto();
            }
            LaunchStep::RequestMinimize => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(true));
                self.main_minimized = true;
                self.set_phase(gen, PptPhase::WaitingMainWindow(Instant::now()));
            }
            LaunchStep::StartPowerPoint => self.start_powerpoint(gen),
            LaunchStep::PositionSlideshow => {
                if hwnd == 0 {
                    self.fail_current("нет HWND окна показа".into());
                    return;
                }
                if let Some(monitor) = target {
                    display::fit_hwnd(hwnd, monitor.rect, 0);
                }
                ppt::hide_slideshow(hwnd);
                ppt::set_show_hwnd(hwnd);
                self.set_phase(gen, PptPhase::Revealing(Instant::now()));
            }
            LaunchStep::Reveal => {
                let rect = target.map(|m| m.rect);
                match self.host.reveal_windows(gen, hwnd, rect) {
                    Ok(()) => {
                        jlog!("[AgentShow] SHOWN show={gen} hwnd={hwnd:#x} focus=pending");
                        self.status.phase = PresentationPhase::Shown;
                        self.status.focus = PresentationFocus::Unknown;
                        self.dirty = true;
                        self.request_activation(gen);
                    }
                    Err(error) => {
                        let since = match phase {
                            PptPhase::Revealing(since) | PptPhase::RestoreReveal(since) => Some(since),
                            _ => None,
                        };
                        match since.and_then(|since| reveal_retry_delay(since.elapsed())) {
                            Some(delay) => {
                                jlog!(
                                    "[AgentShow] REVEAL_RETRY show={gen} hwnd={hwnd:#x} reason={error}"
                                );
                                ctx.request_repaint_after(delay);
                            }
                            None => {
                                self.fail_current(format!("окно показа не подтверждено: {error}"))
                            }
                        }
                    }
                }
            }
            LaunchStep::ActivateFocus => {
                ppt::request_focus(hwnd);
                let since = match phase {
                    PptPhase::ActivatingFocus { since, .. } => since,
                    _ => Instant::now(),
                };
                let next = Instant::now() + FOCUS_RETRY;
                self.set_phase(gen, PptPhase::ActivatingFocus { since, next });
            }
            LaunchStep::ConfirmFocus => {
                self.set_phase(gen, PptPhase::Shown);
                self.status.phase = PresentationPhase::Shown;
                self.status.focus = PresentationFocus::Confirmed;
                jlog!("[AgentShow] FOCUS_CONFIRMED show={gen}");
                self.status.error = None;
                self.dirty = true;
            }
            LaunchStep::ComActivationTimeout => {
                self.set_phase(gen, PptPhase::Shown);
                self.status.phase = PresentationPhase::Shown;
                self.status.focus = PresentationFocus::Unconfirmed;
                self.status.error = Some("Показ виден, но COM-активация и клавиатурный фокус не подтверждены".into());
                self.dirty = true;
            }
            LaunchStep::Fail(reason) => {
                if matches!(phase, PptPhase::ActivatingFocus { .. }) && hwnd != 0 {
                    self.set_phase(gen, PptPhase::Shown);
                    self.status.phase = PresentationPhase::Shown;
                    self.status.focus = PresentationFocus::Unconfirmed;
                    self.status.error = Some(format!("Показ виден; {reason}"));
                    self.dirty = true;
                } else {
                    self.fail_current(reason.into());
                }
            }
        }
    }

    fn tick_raster(&mut self, ctx: &egui::Context) {
        let Some(current) = self.current.as_ref().filter(|current| current.is_raster()) else {
            return;
        };
        let gen = current.com_gen;
        if current.closing {
            return;
        }
        if current.phase != PptPhase::Shown {
            self.set_phase(gen, PptPhase::Shown);
        }
        let now = Instant::now();
        if let Some(wait) = self.raster_wait_slide {
            let shown = self.raster.as_ref().and_then(agent_raster::RasterRuntime::shown);
            if shown == Some(wait) {
                self.raster_wait_slide = None;
            } else if now >= self.raster_wait_deadline {
                let text = format!(
                    "Raster: слайд {wait} не подготовлен за {} с; повторите синхронизацию",
                    RASTER_GOTO_TIMEOUT.as_secs()
                );
                if self.status.error.as_deref() != Some(text.as_str()) {
                    self.status.error = Some(text);
                    self.dirty = true;
                }
                self.raster_wait_slide = None;
            } else if now >= self.raster_retry_at {
                if let Some(raster) = self.raster.as_mut() {
                    let _ = raster.request(wait);
                }
                self.raster_retry_at = now + RASTER_RETRY_INTERVAL;
            }
        }
        // poll() уже запрашивает общий repaint, пока показ активен; это
        // ограничивает ожидание и не создаёт COM-вызовов.
        ctx.request_repaint_after(Duration::from_millis(40));
    }

    fn start_powerpoint(&mut self, gen: u64) {
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        let sha256 = current.file.sha256.clone();
        let monitor = display::target("").map(|m| m.device).unwrap_or_default();
        match self.host.open_identified(gen, &path, false, &monitor, None, 0, &sha256) {
            Ok(()) => {
                current.open_started = true;
                current.phase = PptPhase::PreparingPowerPoint;
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                self.start_animation_analysis(&sha256, &path);
                jlog!("[AgentShow] COM_OPEN show={gen}");
            }
            Err(error) => self.fail_current(format!("PowerPoint не запущен: {error}")),
        }
    }

    fn request_activation(&mut self, gen: u64) {
        if self.activation_in_flight.is_some() {
            self.set_phase(gen, PptPhase::Shown);
            self.status.focus = PresentationFocus::Unconfirmed;
            self.status.error = Some("Показ виден, но предыдущая COM-активация ещё выполняется".into());
            self.dirty = true;
            return;
        }
        self.activate_seq = self.activate_seq.wrapping_add(1).max(1);
        let request_id = self.activate_seq;
        match self.host.activate(gen, request_id) {
            Ok(()) => {
                self.activation_in_flight = Some(request_id);
                self.set_phase(gen, PptPhase::WaitingComActivation { request_id, since: Instant::now() });
            }
            Err(_) => {
                let now = Instant::now();
                self.set_phase(gen, PptPhase::ActivatingFocus { since: now, next: now });
            }
        }
    }

    fn set_phase(&mut self, gen: u64, phase: PptPhase) {
        if let Some(current) = self.current.as_mut().filter(|current| current.com_gen == gen && !current.closing) {
            current.phase = phase;
        }
    }

    fn ppt_event(&mut self, gen: u64, event: ppt::PptEvent) {
        match event {
            ppt::PptEvent::ActivateCompleted { request_id, result } => {
                if self.activation_in_flight == Some(request_id) {
                    self.activation_in_flight = None;
                }
                let pending = self.current.as_ref().is_some_and(|current| {
                    current.com_gen == gen
                        && matches!(current.phase, PptPhase::WaitingComActivation { request_id: pending, .. } if pending == request_id)
                });
                if pending {
                    let _ = result;
                    let now = Instant::now();
                    self.set_phase(gen, PptPhase::ActivatingFocus { since: now, next: now });
                }
                return;
            }
            ppt::PptEvent::GotoCompleted { request_id, result } => {
                self.goto_completed(gen, request_id, result);
                return;
            }
            ppt::PptEvent::NativeActionCompleted {
                request_id,
                action,
                executed,
                result,
            } => {
                self.native_action_completed(gen, request_id, action, executed, result);
                return;
            }
            ppt::PptEvent::AnimationMetadata {
                request_id,
                slide,
                result,
            } => {
                self.on_animation_metadata(gen, request_id, slide, result);
                return;
            }
            _ => {}
        }
        let current_match = self.current.as_ref().is_some_and(|current| current.com_gen == gen);
        let finishing_match = self.finishing.as_ref().is_some_and(|finishing| finishing.com_gen == gen);
        if !current_match && !finishing_match {
            return;
        }
        if matches!(&event, ppt::PptEvent::Error(_) | ppt::PptEvent::Closed)
            && self.goto_in_flight.is_some_and(|flight| flight.com_gen == gen)
        {
            self.goto_in_flight = None;
        }
        match event {
            ppt::PptEvent::WindowChanged { old, hwnd } => {
                if let Some(current) = self.current.as_mut().filter(|current| {
                    current.com_gen == gen && !current.closing
                }) {
                    current.hwnd = hwnd;
                    ppt::set_show_hwnd(hwnd);
                    self.dirty = true;
                    jlog!(
                        "[AgentShow] PPT_HWND_REPLACED gen={gen} old_hwnd={old:#x} hwnd={hwnd:#x} show={}",
                        current.show_id
                    );
                }
            }
            ppt::PptEvent::Ready(total, hwnd) => {
                if let Some(current) = self.current.as_mut().filter(|current| current.com_gen == gen) {
                    current.hwnd = hwnd;
                    self.status.total_slides = u32::try_from(total).ok();
                    self.dirty = true;
                    if current.closing {
                        return;
                    }
                } else {
                    return;
                }
                ppt::set_show_hwnd(hwnd);
                ppt::hide_slideshow(hwnd);
                self.set_phase(gen, PptPhase::WaitingSlideshow(Instant::now()));
            }
            ppt::PptEvent::Ended => {
                if current_match {
                    let close = self
                        .current
                        .as_ref()
                        .filter(|current| !current.closing && current.open_started)
                        .map(|current| (current.operation_id, current.show_id));
                    if let Some((operation_id, show_id)) = close {
                        self.begin_close(operation_id, show_id);
                    } else if self
                        .current
                        .as_ref()
                        .is_some_and(|current| current.closing && current.open_started && !current.close_posted)
                    {
                        if let Some(current) = self.current.as_mut() {
                            current.close_posted = true;
                        }
                        self.host.close();
                    }
                } else if finishing_match {
                    if let Some(finishing) = self.finishing.as_mut() {
                        finishing.close_posted = false;
                    }
                    self.close_finishing();
                }
            }
            ppt::PptEvent::Closed => {
                if current_match {
                    // Закрытие, инициированное пользователем в PowerPoint,
                    // тоже требует подтверждения и освобождения ресурсов.
                    self.finish_current();
                } else if finishing_match {
                    self.release_finishing();
                }
            }
            ppt::PptEvent::CloseFailed(error) => {
                if current_match {
                    self.resolving = None;
                    if let Some(current) = self.current.as_mut() {
                        current.closing = true;
                        current.close_posted = false;
                        if current.failure.is_none() {
                            current.failure = Some(format!("закрытие не подтверждено: {error}"));
                        }
                    }
                    self.status.phase = PresentationPhase::Failed;
                    self.status.focus = PresentationFocus::NotApplicable;
                    self.status.error = Some(format!("закрытие не подтверждено: {error}"));
                    self.dirty = true;
                    jlog!("[AgentShow] CLOSE_FAILED show={} reason={error}", self.status.show_id);
                } else if finishing_match {
                    if let Some(finishing) = self.finishing.as_mut() {
                        finishing.close_posted = false;
                        if finishing.failure.is_none() {
                            finishing.failure = Some(format!("закрытие не подтверждено: {error}"));
                        }
                    }
                    if self.current.is_none() {
                        self.status.phase = PresentationPhase::Failed;
                        self.status.focus = PresentationFocus::NotApplicable;
                        self.status.error = Some(format!("закрытие не подтверждено: {error}"));
                    }
                    self.dirty = true;
                    jlog!("[AgentShow] PREVIOUS_CLOSE_FAILED reason={error}");
                }
            }
            ppt::PptEvent::Error(error) => {
                if current_match {
                    if self.current.as_ref().is_some_and(|current| current.closing) {
                        jlog!("[AgentShow] CLOSE_ERROR_IGNORED show={gen} reason={error}");
                    } else {
                        self.fail_current(error);
                    }
                }
            }
            ppt::PptEvent::Pos(current, total) => self.update_position(gen, current, total),
            ppt::PptEvent::Click {
                slide,
                click_index,
                click_count
            } => self.update_click(gen, slide, click_index, click_count),
            ppt::PptEvent::Media(slide, media) => {
                if self.current.as_ref().is_some_and(|current| {
                    current.com_gen == gen
                        && current.kind == MaterialKind::PowerPoint
                        && current.display_mode == DisplayMode::Native
                        && !current.closing
                }) {
                    self.media = Some(media);
                    self.media_slide = u32::try_from(slide).ok();
                    self.media_error = None;
                    self.refresh_media_status();
                    self.dirty = true;
                }
            }
            ppt::PptEvent::MediaError(slide, error) => {
                if self.current.as_ref().is_some_and(|current| {
                    current.com_gen == gen
                        && current.kind == MaterialKind::PowerPoint
                        && current.display_mode == DisplayMode::Native
                }) {
                    self.media = None;
                    self.media_slide = u32::try_from(slide).ok();
                    self.media_error = Some(error);
                    self.refresh_media_status();
                    self.dirty = true;
                }
            }
            ppt::PptEvent::MediaCompleted { request_id, result } => {
                let current_match = self
                    .current
                    .as_ref()
                    .is_some_and(|current| current.com_gen == gen && !current.closing);
                if current_match {
                    self.status.operation_id = request_id;
                    self.status.error = result.err();
                    self.dirty = true;
                }
            }
            ppt::PptEvent::Telemetry { .. }
            | ppt::PptEvent::Slide(_)
            | ppt::PptEvent::Zoom(_)
            | ppt::PptEvent::ZoomFailed(_)
            | ppt::PptEvent::ActivateCompleted { .. }
            | ppt::PptEvent::VisibilityConfirmed { .. }
            | ppt::PptEvent::GotoCompleted { .. }
            | ppt::PptEvent::NextCompleted { .. }
            | ppt::PptEvent::NativeActionCompleted { .. }
            | ppt::PptEvent::AnimationMetadata { .. }
            | ppt::PptEvent::PreviewOpened { .. }
            | ppt::PptEvent::PreviewExported { .. }
            | ppt::PptEvent::PreviewClosed { .. } => {}
        }
    }

    fn update_position(&mut self, gen: u64, current: usize, total: usize) {
        // Позиция закрывающегося прежнего runtime не относится к действующему
        // показу и не должна создавать событие председателя.
        if !self
            .current
            .as_ref()
            .is_some_and(|current| current.com_gen == gen && !current.closing)
        {
            return;
        }
        let current = u32::try_from(current).ok().filter(|current| *current > 0);
        let total = u32::try_from(total).ok().filter(|total| *total > 0);
        let first_position = self.status.current_slide.is_none() && current.is_some();
        let changed = self.status.current_slide != current || self.status.total_slides != total;
        if first_position {
            jlog!(
                "[AgentShow] STAGE_HANDOFF_COMPLETE gen={gen} slide={current:?} top={:?} visible={}",
                self.stage_top,
                self.stage_visible
            );
        }
        if self.status.current_slide != current {
            // Старый шаг и медиа не относятся к новому слайду.
            self.status.click_index = None;
            self.status.click_count = None;
            self.clear_media();
        }
        self.status.current_slide = current;
        self.status.total_slides = total;
        if changed || self.goto_in_flight.is_none() {
            self.dirty = true;
        }
        self.observe_chairman_position(current);
        if self.goto_in_flight.is_none() {
            self.pump_sequence();
        }
    }

    fn update_click(
        &mut self,
        gen: u64,
        slide: usize,
        click_index: Option<i32>,
        click_count: Option<i32>
    ) {
        let Some(current) = self.current.as_ref() else { return };
        if current.com_gen != gen || current.closing {
            return;
        }
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != crate::material::DisplayMode::Native
        {
            return;
        }
        let slide = u32::try_from(slide).ok().filter(|slide| *slide > 0);
        let changed = self.status.current_slide != slide
            || self.status.click_index != click_index
            || self.status.click_count != click_count;
        if let Some(slide) = slide {
            if self.status.current_slide != Some(slide) {
                self.clear_media();
            }
            self.status.current_slide = Some(slide);
        }
        self.status.click_index = click_index;
        self.status.click_count = click_count;
        if changed {
            self.dirty = true;
            jlog!(
                "[AgentShow] CLICK_POSITION show={} slide={:?} index={:?} count={:?}",
                self.status.show_id,
                self.status.current_slide,
                click_index,
                click_count
            );
        }
        self.observe_chairman_position(self.status.current_slide);
        self.schedule_agent_animation_prefetch();
        if self.goto_in_flight.is_none() {
            self.pump_sequence();
        }
    }

    /// Запустить одноразовый безопасный XML-анализ собственного проверенного
    /// PPTX Agent. Тяжёлая работа выполняется в отдельном потоке и не задерживает
    /// подтверждение передачи или открытие показа.
    fn start_animation_analysis(&mut self, sha256: &str, path: &Path) {
        if self.animation_analysis_sha.as_deref() == Some(sha256) {
            jlog!(
                "[AgentShow] AGENT_ANIMATION_ANALYSIS_CACHE_HIT sha={}",
                &sha256[..sha256.len().min(12)]
            );
            return;
        }
        let sha = sha256.to_ascii_lowercase();
        let path = path.to_path_buf();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = crate::pptx_analysis::analyze_pptx(&path);
            let _ = tx.send((sha, result));
        });
        self.animation_analysis = None;
        self.animation_analysis_sha = Some(sha256.to_ascii_lowercase());
        self.animation_analysis_rx = Some(rx);
        self.animation_com.clear();
        self.animation_com_requested.clear();
        self.animation_com_inflight = None;
        self.animation_window_sha = None;
        jlog!(
            "[AgentShow] AGENT_ANIMATION_ANALYSIS_STARTED sha={}",
            &sha256[..sha256.len().min(12)]
        );
    }

    fn poll_animation_analysis(&mut self) {
        let Some(rx) = self.animation_analysis_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok((sha, result)) => {
                self.animation_analysis_rx = None;
                let current_sha = self
                    .current
                    .as_ref()
                    .map(|current| current.file.sha256.to_ascii_lowercase());
                if current_sha.as_deref() != Some(sha.as_str())
                    && self.animation_analysis_sha.as_deref() != Some(sha.as_str())
                {
                    jlog!(
                        "[AgentShow] AGENT_ANIMATION_ANALYSIS_STALE sha={}",
                        &sha[..sha.len().min(12)]
                    );
                    return;
                }
                match result {
                    Ok(analysis) => {
                        jlog!(
                            "[AgentShow] AGENT_ANIMATION_ANALYSIS_READY sha={} slides={} animations={}",
                            &sha[..sha.len().min(12)],
                            analysis.slide_count,
                            analysis.animation_slides.len()
                        );
                        self.animation_analysis =
                            Some(std::sync::Arc::new(analysis));
                        self.schedule_agent_animation_prefetch();
                    }
                    Err(error) => {
                        jlog!(
                            "[AgentShow] AGENT_ANIMATION_ANALYSIS_UNAVAILABLE sha={} error={error}",
                            &sha[..sha.len().min(12)]
                        );
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.animation_analysis_rx = None;
                jlog!("[AgentShow] AGENT_ANIMATION_ANALYSIS_WORKER_DOWN");
            }
        }
    }

    /// Один низкоприоритетный COM-запрос из окна ±3 через существующий worker.
    /// Полноэкранный режим, Z-order и текущий слайд не меняются.
    fn schedule_agent_animation_prefetch(&mut self) {
        if self.animation_com_inflight.is_some() {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
            || current.closing
            || current.com_gen == 0
        {
            return;
        }
        let Some(slide) = self.status.current_slide else { return };
        let total = self
            .status
            .total_slides
            .or_else(|| self.animation_analysis.as_ref().map(|map| map.slide_count as u32))
            .unwrap_or(slide);
        if total == 0 {
            return;
        }
        let first = slide.saturating_sub(3).max(1);
        let last = slide.saturating_add(3).min(total);
        let mut window: Vec<u32> = (first..=last).collect();
        window.sort_by_key(|candidate| candidate.abs_diff(slide));
        let Some(candidate) = window
            .into_iter()
            .find(|candidate| !self.animation_com_requested.contains(candidate))
        else {
            return;
        };
        let request_id = self.animation_com_seq.saturating_add(1);
        match self
            .host
            .animation_metadata(current.com_gen, request_id, candidate)
        {
            Ok(()) => {
                self.animation_com_seq = request_id;
                self.animation_com_requested.insert(candidate);
                self.animation_com_inflight = Some((request_id, candidate));
                jlog!(
                    "[AgentShow] AGENT_ANIMATION_PREFETCH_STARTED slide={candidate} current={slide} source=com_metadata request={request_id}"
                );
            }
            Err(error) => {
                self.animation_com_requested.insert(candidate);
                jlog!(
                    "[AgentShow] AGENT_ANIMATION_PREFETCH_UNAVAILABLE slide={candidate} source=com_metadata error={error}"
                );
            }
        }
    }

    fn on_animation_metadata(
        &mut self,
        gen: u64,
        request_id: u64,
        slide: u32,
        result: Result<ppt::PptAnimationMetadata, String>,
    ) {
        if self.animation_com_inflight != Some((request_id, slide))
            || self
                .current
                .as_ref()
                .is_none_or(|current| current.com_gen != gen)
        {
            jlog!(
                "[AgentShow] AGENT_ANIMATION_PREFETCH_STALE gen={gen} request={request_id} slide={slide}"
            );
            return;
        }
        self.animation_com_inflight = None;
        match result {
            Ok(metadata) => {
                let com_steps = metadata.estimated_navigation_steps();
                let xml_steps = self
                    .animation_analysis
                    .as_ref()
                    .and_then(|analysis| analysis.slide_animation(slide))
                    .and_then(|info| info.navigation_steps());
                if let (Some(xml), Some(com)) = (xml_steps, com_steps) {
                    if xml != com {
                        jlog!(
                            "[AgentShow] AGENT_ANIMATION_METADATA_CONFLICT slide={slide} xml={xml} com_metadata={com} action=keep_runtime_final"
                        );
                    }
                }
                let previous_complete = self
                    .animation_com
                    .get(&slide)
                    .and_then(|metadata| metadata.estimated_navigation_steps())
                    .is_some();
                if com_steps.is_none() && previous_complete {
                    jlog!(
                        "[AgentShow] AGENT_ANIMATION_METADATA_KEPT slide={slide} reason=incomplete_com read={}/{} unread={} action=keep_previous",
                        metadata.effects_read,
                        metadata.effects_total,
                        metadata.effects_unread
                    );
                } else {
                    self.animation_com.insert(slide, metadata.clone());
                }
                jlog!(
                    "[AgentShow] AGENT_ANIMATION_PREFETCH_COMPLETED slide={slide} source=com_metadata steps={com_steps:?} read={}/{} complete={}",
                    metadata.effects_read,
                    metadata.effects_total,
                    metadata.classification_complete
                );
            }
            Err(error) => {
                jlog!(
                    "[AgentShow] AGENT_ANIMATION_PREFETCH_UNAVAILABLE slide={slide} source=com_metadata error={error}"
                );
            }
        }
        self.schedule_agent_animation_prefetch();
    }

    fn media_protocol_list(media: &[ppt::Media]) -> Vec<MediaObjectStatus> {
        media
            .iter()
            .map(|item| MediaObjectStatus {
                shape_id: item.id,
                name: item.name.clone(),
                video: item.video,
                state: item.state_known.then_some(match item.state {
                    0 => MediaPlaybackState::Playing,
                    1 => MediaPlaybackState::Paused,
                    2 => MediaPlaybackState::Stopped,
                    _ => MediaPlaybackState::NotStarted
                }),
                position: item.pos_known.then_some(item.pos),
                duration: item.dur_known.then_some(item.dur),
                rect: item.rect
            })
            .collect()
    }

    fn refresh_media_status(&mut self) {
        let native_ppt = self.current.as_ref().is_some_and(|current| {
            current.kind == MaterialKind::PowerPoint
                && current.display_mode == DisplayMode::Native
                && !current.closing
        }) && self.media_slide == self.status.current_slide;
        self.status.media = if native_ppt {
            self.media.as_ref().map(|media| Self::media_protocol_list(media))
        } else {
            None
        };
    }

    fn clear_media(&mut self) {
        self.media = None;
        self.media_slide = None;
        self.media_error = None;
        self.status.media = None;
    }

    fn goto_matches_status(&self, request: &GotoRequest) -> bool {
        if self.status.current_slide != Some(request.slide) {
            return false;
        }
        match request.click {
            None => true,
            Some(-2) => {
                self.status.click_index.is_some()
                    && self.status.click_index == self.status.click_count
            }
            Some(click) => self.status.click_index == Some(click)
        }
    }

    fn next_goto_request_id(&mut self) -> u64 {
        self.goto_request_seq = self.goto_request_seq.wrapping_add(1).max(1);
        self.goto_request_seq
    }

    fn native_action_completed(
        &mut self,
        gen: u64,
        request_id: u64,
        action: ppt::NavAction,
        executed: bool,
        result: Result<(), String>
    ) {
        let Some((pending_request, operation_id)) = self.native_action_inflight else {
            return;
        };
        if pending_request != request_id
            || self.current.as_ref().is_none_or(|current| current.com_gen != gen)
        {
            jlog!(
                "[AgentShow] NATIVE_NAV_ACTION_COMPLETION_STALE gen={gen} request={request_id} action={action:?}"
            );
            return;
        }
        self.native_action_inflight = None;
        match result {
            Ok(()) if executed => {
                jlog!(
                    "[AgentShow] NATIVE_NAV_ACTION_EXECUTED operation={operation_id} gen={gen} request={request_id} action={action:?}"
                );
            }
            Ok(()) => {
                jlog!(
                    "[AgentShow] NATIVE_NAV_LAST_SLIDE_PROTECTED operation={operation_id} gen={gen} request={request_id} action={action:?}"
                );
                self.status.error = None;
                self.dirty = true;
            }
            Err(error) => {
                self.status.error = Some(format!("Native-действие: {error}"));
                self.dirty = true;
                jlog!(
                    "[AgentShow] NATIVE_NAV_ACTION_FAILED operation={operation_id} gen={gen} request={request_id} action={action:?} reason={error}"
                );
            }
        }
    }

    fn goto_completed(&mut self, gen: u64, request_id: u64, result: Result<(), String>) {
        if !self.goto_in_flight.is_some_and(|flight| {
            flight.com_gen == gen && flight.request_id == request_id
        }) {
            return;
        }
        let Some(flight) = self.goto_in_flight.take() else { return };
        let pending = flight.request;
        let current = self.current.as_ref().filter(|current| {
            current.com_gen == gen && current.show_id == pending.show_id && !current.closing
        });
        if current.is_none() {
            return;
        }
        let succeeded = result.is_ok();
        let failed = result.is_err();
        let matches = self.goto_matches_status(&pending);
        // Новая команда, пришедшая во время выполнения старой, имеет приоритет.
        // Старый GotoCompleted не должен менять её статус, ошибку или
        // продолжение последовательности.
        let newer_pending = self
            .desired_goto
            .is_some_and(|request| request != pending);
        if !newer_pending {
            self.status.operation_id = pending.operation_id;
        }
        // Один COM-вызов выполняет один последовательный шаг. Если цель была
        // дальше, продолжаем её тем же конечным GotoRequest только после
        // завершения предыдущего вызова, сохраняя порядок авторских анимаций.
        let target_in_range = pending
            .click
            .zip(self.status.click_count)
            .is_none_or(|(target, count)| target < 0 || count < 0 || target <= count);
        let no_progress = succeeded
            && !pending.absolute
            && pending.click.is_some_and(|click| click >= 0)
            && self.status.current_slide == Some(pending.slide)
            && flight.started_click.is_some()
            && self.status.click_index == flight.started_click;
        let continuation = if succeeded
            && !matches
            && !pending.absolute
            && target_in_range
            && !no_progress
            && !newer_pending
            && matches!(
                (pending.click, self.status.current_slide, self.status.click_index),
                (Some(target), Some(slide), Some(actual))
                    if slide == pending.slide && target >= 0 && actual >= 0 && target != actual
            )
        {
            Some(pending)
        } else {
            None
        };
        if let Some(request) = continuation {
            // Конечная цель не заменяется промежуточным шагом: COM worker сам
            // выполняет ровно один Next/Previous на основе фактического шага.
            self.desired_goto = Some(request);
            self.status.error = None;
            jlog!(
                "[AgentShow] ANIMATION_SEQUENCE_CONTINUED show={} operation={} slide={} actual={:?} target={:?}",
                pending.show_id,
                pending.operation_id,
                pending.slide,
                self.status.click_index,
                pending.click
            );
        } else if no_progress && !newer_pending {
            self.status.error = Some(
                "шаг анимации не изменил ClickIndex; последовательность остановлена без абсолютного перехода"
                    .into(),
            );
            jlog!(
                "[AgentShow] ANIMATION_SEQUENCE_NO_PROGRESS show={} operation={} slide={} actual={:?} target={:?}",
                pending.show_id,
                pending.operation_id,
                pending.slide,
                self.status.click_index,
                pending.click
            );
        }
        if self.desired_goto.is_none() && !no_progress {
            self.status.error = match result {
                Err(error) => Some(format!("переход PowerPoint не выполнен: {error}")),
                Ok(()) if matches => None,
                Ok(()) => Some("COM-переход завершён, но фактическая позиция не подтверждена".into()),
            };
        }
        if matches && !newer_pending {
            // Результат команды Controller не становится самостоятельной
            // навигацией председателя.
            if succeeded {
                self.chairman_last_goto = pending.operation_id;
            }
            self.chairman_suppress_slide = Some(pending.slide);
            self.chairman_baseline = Some(pending.slide);
            self.chairman_baseline_click = self.status.click_index;
            jlog!(
                "[AgentShow] ANIMATION_SEQUENCE_COMPLETED show={} operation={} slide={} click={:?}",
                pending.show_id,
                pending.operation_id,
                pending.slide,
                self.status.click_index
            );
        }
        if self.desired_goto == Some(pending) && self.goto_matches_status(&pending) {
            self.desired_goto = None;
        }
        // Следующий обязательный шаг отправляется только после подтверждения
        // фактической позиции предыдущего. При ошибке или отсутствии прогресса
        // очередь очищается: продолжать её от неизвестной позиции нельзя.
        if failed || no_progress {
            if !self.goto_sequence.queue.is_empty() {
                jlog!(
                    "[AgentShow] GROUP_SEQUENCE_CANCELLED show={} operation={} reason={}",
                    pending.show_id,
                    pending.operation_id,
                    if failed { "com_error" } else { "no_progress" }
                );
            }
            self.goto_sequence.clear();
        } else if succeeded && matches {
            // Только подтверждённая фактическая позиция открывает следующий
            // обязательный шаг. При отставании Pos/Click очередь подхватится
            // в update_position/update_click.
            self.pump_sequence();
        }
        self.dirty = true;
    }

    /// Следующая цель последовательности выдаётся только после того, как
    /// фактическое состояние подтвердило предыдущую. Уже достигнутые шаги
    /// снимаются без повторного COM-вызова.
    fn pump_sequence(&mut self) {
        if self.goto_in_flight.is_some() || self.desired_goto.is_some() {
            return;
        }
        let Some(current) = self.current.as_ref().filter(|current| !current.closing) else {
            self.goto_sequence.clear();
            return;
        };
        while let Some(front) = self.goto_sequence.queue.front().copied() {
            if front.show_id != current.show_id {
                self.goto_sequence.pop();
                continue;
            }
            if self.goto_matches_status(&front) {
                self.goto_sequence.pop();
                continue;
            }
            self.goto_sequence.pop();
            self.desired_goto = Some(front);
            jlog!(
                "[AgentShow] GROUP_SEQUENCE_CONTINUED show={} operation={} slide={} click={:?} remaining={}",
                front.show_id,
                front.operation_id,
                front.slide,
                front.click,
                self.goto_sequence.len()
            );
            break;
        }
    }

    fn poll_goto(&mut self) {
        let now = Instant::now();
        if let Some(flight) = self.goto_in_flight {
            let pending = flight.request;
            if now >= flight.deadline && self.desired_goto.is_none() && self.status.error.is_none() {
                let current = self.current.as_ref().is_some_and(|current| {
                    current.com_gen == flight.com_gen && current.show_id == pending.show_id && !current.closing
                });
                if current {
                    self.status.operation_id = pending.operation_id;
                    self.status.error = Some("фактический переход PowerPoint не подтверждён; COM-вызов ещё выполняется".into());
                    self.dirty = true;
                }
            }
            return;
        }
        if self.desired_goto.is_none() {
            self.pump_sequence();
        }
        let Some(request) = self.desired_goto else { return };
        let com_request_id = self.next_goto_request_id();
        let Some(current) = self.current.as_ref() else { return };
        if current.kind == MaterialKind::Pdf {
            if current.closing || self.status.phase != PresentationPhase::Shown || current.show_id != request.show_id {
                return;
            }
            if self.status.current_slide == Some(request.slide) {
                self.desired_goto = None;
                self.status.operation_id = request.operation_id;
                self.status.error = None;
                self.dirty = true;
                return;
            }
            let result = self.pdf.as_mut().map_or(Err("PDF runtime недоступен".into()), |pdf| pdf.request(request.slide));
            self.status.operation_id = request.operation_id;
            match result {
                Ok(()) => self.status.error = None,
                Err(error) => {
                    self.desired_goto = None;
                    self.status.error = Some(error);
                }
            }
            self.dirty = true;
            return;
        }
        if current.closing || current.phase != PptPhase::Shown || current.show_id != request.show_id {
            return;
        }
        // Не пропускаем GoToSlide при совпадении номера: после ухода за
        // последний слайд PowerPoint остаётся в State=Done/BlackScreen, хотя
        // последняя известная позиция может быть равна целевой. Ручная
        // синхронизация должна принудительно восстановить нормальный показ.
        self.desired_goto = None;
        let result = match request.click {
            Some(click) => self.host.goto_click_checked(
                current.com_gen,
                com_request_id,
                request.slide as usize,
                click,
                request.absolute
            ),
            None => self.host.goto_checked(
                current.com_gen,
                com_request_id,
                request.slide as usize
            )
        };
        match result {
            Ok(()) => {
                self.goto_in_flight = Some(GotoFlight {
                    request,
                    request_id: com_request_id,
                    com_gen: current.com_gen,
                    started_click: self.status.click_index,
                    deadline: now + GOTO_CONFIRM_TIMEOUT,
                });
                self.status.operation_id = request.operation_id;
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] GOTO_POSTED operation={} show={} slide={} com_gen={}",
                    request.operation_id, request.show_id, request.slide, current.com_gen
                );
            }
            Err(error) => {
                self.status.operation_id = request.operation_id;
                self.status.error = Some(format!("переход не поставлен: {error}"));
                self.dirty = true;
            }
        }
    }

    fn poll_focus(&mut self) {
        if self.focus_polled.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.focus_polled = Instant::now();
        let Some(current) = self.current.as_ref().filter(|current| current.phase == PptPhase::Shown) else { return };
        let focused = matches!(ppt::probe_focus(current.hwnd, false), ppt::FocusProbe::Focused);
        let focus = if focused { PresentationFocus::Confirmed } else { PresentationFocus::Unconfirmed };
        if self.status.focus != focus {
            self.status.focus = focus;
            self.status.error = (!focused).then(|| "Показ виден, но клавиатурный фокус не подтверждён".into());
            self.dirty = true;
        }
    }

    fn esc(&mut self) {
        if self.esc_at.is_some_and(|at| at.elapsed() <= DOUBLE_ESC) {
            self.esc_at = None;
            self.close_local();
        } else {
            self.esc_at = Some(Instant::now());
        }
    }

    /// HWND текущего либо ещё освобождающегося видео этого AgentShow. Проверка
    /// процесса/класса не даёт устаревшему значению удерживать сцену.
    fn live_video_hwnd(&self) -> Option<isize> {
        video::first_valid_window(
            self.current
                .iter()
                .chain(self.finishing.iter())
                .filter(|presentation| presentation.kind == MaterialKind::Video)
                .map(|presentation| presentation.hwnd),
            video::own_window_valid
        )
    }

    /// Удержать показ поверх обычных окон и убрать с экрана основное окно
    /// Agent. Проверки редкие (500 мс): при нормальном порядке ничего не
    /// отправляется, при нарушении — один SetWindowPos/ Minimize.
    fn hold_show_windows(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if now < self.window_guard_at {
            return;
        }
        self.window_guard_at = now + Duration::from_millis(500);
        let Some(current) = self.current.as_ref() else {
            // Сцена без материала (фон/таймер/часы) также занимает экран.
            if self.stage_visible {
                if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Minimized(true),
                    );
                    self.main_minimized = true;
                }
                return;
            }
            // Основное окно возвращаем только после фактического завершения
            // показа и всех ожидающих/закрывающихся runtime, а не по одному
            // признаку stage_visible.
            if self.main_minimized
                && self.finishing.is_none()
                && self.queued_open.is_none()
                && !self.stage_visible
            {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::ROOT,
                    egui::ViewportCommand::Minimized(false),
                );
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::ROOT,
                    egui::ViewportCommand::Focus,
                );
                self.main_minimized = false;
            }
            return;
        };
        if current.closing {
            return;
        }
        // Основное окно Agent не должно перекрывать показ. Минимизация уже
        // используется существующим PPT-launch и не останавливает event loop.
        if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(true),
            );
            self.main_minimized = true;
        }
        // Видеопоток единолично владеет парой video/stage, пока HWND жив.
        // 500-мс guard не должен конкурировать с ним даже при смене материала.
        if self.live_video_hwnd().is_some() {
            return;
        }
        match current.kind {
            MaterialKind::Pdf | MaterialKind::Image if !current.is_raster() => {
                // Сцена уже AlwaysOnTop; повторная дешёвая проверка закрывает
                // случай, когда порядок окон был нарушен извне.
                ppt::stage_topmost(true);
            }
            _ if current.is_raster() => {
                ppt::stage_topmost(true);
            }
            MaterialKind::PowerPoint if current.phase == PptPhase::Shown && current.hwnd != 0 => {
                // Окно проверяется по PID и классу; чужие PowerPoint не трогаем.
                // Невидимое/сменившееся окно не ошибка — повторим на следующем тике.
                let _ = ppt::hold_slideshow_topmost(current.hwnd, self.host.powerpoint_pid());
            }
            _ => {}
        }
    }

    fn stage_window(&mut self, ctx: &egui::Context) {
        fn focus_needed(sent: bool, previous_top: Option<bool>, top: bool) -> bool {
            top && (!sent || previous_top != Some(true))
        }

        if !self.stage_visible {
            return;
        }
        if self.bg.is_none() && !self.bg_attempted {
            self.bg_loading = true;
            self.bg_attempted = true;
            let tx = self.bg_tx.clone();
            let max_side = ctx.input(|i| i.max_texture_side) as u32;
            std::thread::spawn(move || {
                // Каждый Agent использует собственный настроенный фон;
                // при его отсутствии load() сам берёт стандартный Presentator.
                let _ = tx.send(background::load(max_side));
            });
        }
        // Сцена остаётся AlwaysOnTop также под Native PowerPoint. Иначе при
        // появлении slideshow уровень окна меняется Normal↔AlwaysOnTop, и при
        // видимой панели задач фон успевает мигнуть. PowerPoint поднимается
        // отдельно существующим hold_slideshow_topmost и остаётся выше сцены.
        let normal_top = true;
        let video_hwnd = self.live_video_hwnd();
        let video_active = video_hwnd.is_some();
        let top = video::stage_on_top(normal_top, video_hwnd);
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1920.0, 1080.0));
        let builder = egui::ViewportBuilder::default()
            .with_title(ppt::STAGE_TITLE)
            .with_icon(app_icon())
            .with_position(egui::Pos2::ZERO)
            .with_inner_size(monitor + egui::vec2(0.0, 1.0))
            .with_decorations(false)
            .with_window_level(if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal });
        let sent = self.stage_sent;
        let previous_top = self.stage_top;
        if sent && previous_top != Some(top) {
            let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
            jlog!(
                "[AgentShow] STAGE_ZORDER_CHANGED gen={gen} top={top} previous={previous_top:?} video={video_active}"
            );
        }
        // Двойной щелчок закрывает только самостоятельный фон; активный
        // материал, часы и таймер сохраняют прежнее поведение.
        let background_close_allowed = self.background_scene_active();
        let mut background_double_click = false;
        let mut close = false;
        let bg = self.bg.as_ref().map(background::Background::texture);
        let pdf_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Pdf)
            .map(|current| current.com_gen);
        if let Some(gen) = pdf_gen {
            let ppp = ctx.pixels_per_point();
            let max_side = ctx.input(|i| i.max_texture_side).min(16384) as f32;
            let width = (monitor.x * ppp).round().clamp(16.0, max_side) as u32;
            let height = (monitor.y * ppp).round().clamp(16.0, max_side) as u32;
            if let Some(pdf) = self.pdf.as_mut() {
                pdf.want(width, height, gen);
            }
        }
        let pdf_view = pdf_gen.and_then(|gen| self.pdf.as_ref().and_then(|pdf| pdf.texture(gen)));
        let image_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Image)
            .map(|current| current.com_gen);
        let image_view = image_gen.and_then(|_| self.image.as_ref().and_then(agent_image::ImageRuntime::texture).cloned());
        let raster_gen = self.current.as_ref().filter(|current| current.is_raster())
            .map(|current| current.com_gen);
        let raster_view = raster_gen.and_then(|_| {
            self.raster
                .as_ref()
                .and_then(agent_raster::RasterRuntime::texture)
        });
        let scene = self.scene.clone();
        let scene_extra = self.scene_received.elapsed().as_millis() as u64;
        let scene_timer = scene.as_ref().and_then(|scene| {
            if scene.kind != SceneKind::Timer {
                return None;
            }
            scene.timer.as_ref().map(|timer| crate::net::TimerInfo {
                countdown: timer.countdown,
                total: timer.total,
                elapsed: timer.elapsed_ms + if timer.running { scene_extra } else { 0 },
                running: timer.running,
            })
        });
        let mut scene_repaint = None;
        let mut presented = None;
        let mut presented_image = None;
        let mut presented_raster = None;
        let pdf_nav_state = self.pdf.as_ref().map(|pdf| (pdf.position.desired(), pdf.position.total()));
        let mut local_pdf_page = None;
        let mut bg_drawn = false;
        // Видеоокно Agent не активируется, поэтому клавиши приходят в окно
        // показа. Управление доступно только действующему председателю.
        let video_chair = self.chairman_video_ready();
        let video_phase = self.status.video.as_ref().map(|video| video.state);
        let mut video_action = None;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("agent-stage"), builder, |ctx, _| {
            if (!sent || previous_top != Some(top)) && !video_active {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }));
            }
            if focus_needed(sent, previous_top, top) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
                jlog!("[AgentShow] STAGE_FOCUS_REQUESTED show={gen} previous_top={previous_top:?}");
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            if video_chair {
                if let Some(phase) = video_phase {
                    video_action = ctx.input_mut(|input| {
                        if input.consume_key(egui::Modifiers::NONE, egui::Key::Space) {
                            video_space_action(phase)
                        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::S) {
                            Some(ChairmanVideoControl::Stop)
                        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::R) {
                            Some(ChairmanVideoControl::Restart)
                        } else {
                            None
                        }
                    });
                }
            }
            if let Some((desired, total)) = pdf_nav_state {
                local_pdf_page = ctx.input(|i| {
                    if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown) {
                        total.map_or(Some(desired.saturating_add(1)), |total| {
                            (desired < total).then_some(desired + 1)
                        })
                    } else if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp) {
                        (desired > 1).then_some(desired - 1)
                    } else if i.key_pressed(egui::Key::Home) {
                        (desired > 1).then_some(1)
                    } else if i.key_pressed(egui::Key::End) {
                        total.filter(|total| desired < *total)
                    } else {
                        None
                    }
                });
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx, |ui| {
                let rect = ui.max_rect();
                if let Some(texture) = &image_view {
                    let size = texture.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                    ui.painter().image(
                        texture.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    presented_image = Some(texture.clone());
                } else if let Some((slide, texture, desired)) = &raster_view {
                    let size = texture.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                    ui.painter().image(
                        texture.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    if *desired {
                        presented_raster = Some((*slide, texture.clone()));
                    }
                } else if let Some((page, texture, desired)) = &pdf_view {
                    let size = texture.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                    ui.painter().image(
                        texture.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    if *desired {
                        presented = Some((*page, texture.clone()));
                    }
                } else {
                    // Сцена без материала: пользовательский фон рисуется
                    // первым, часы/таймер — поверх него. Чёрная сцена остаётся
                    // только безопасным fallback при отсутствии фона.
                    if let Some(texture) = bg {
                        let size = texture.size_vec2();
                        let scale = (rect.width() / size.x).max(rect.height() / size.y);
                        let image_rect =
                            egui::Rect::from_center_size(rect.center(), size * scale);
                        ui.painter().with_clip_rect(rect).image(
                            texture.id(),
                            image_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        bg_drawn = true;
                    } else {
                        ui.painter().rect_filled(rect, 0.0, STAGE_BG);
                    }
                    if let Some(timer) = &scene_timer {
                        scene_repaint =
                            crate::screen::draw_timer(ui.painter(), rect, timer);
                    } else if scene
                        .as_ref()
                        .is_some_and(|scene| scene.kind == SceneKind::Clock)
                    {
                        scene_repaint = Some(crate::screen::draw_clock(ui.painter(), rect));
                    }
                }
                if background_close_allowed {
                    let response = ui.interact(
                        rect,
                        ui.id().with("agent-background-close"),
                        egui::Sense::click()
                    );
                    if response.double_clicked() {
                        background_double_click = true;
                    }
                }
            });
        });
        self.stage_sent = true;
        self.stage_top = Some(top);
        if let Some(delay) = scene_repaint {
            ctx.request_repaint_after(delay);
        }
        if video_action.is_some() {
            self.chairman_video_action = video_action;
        }
        self.bg_shown |= bg_drawn;
        if !video_active {
            ppt::stage_topmost(top);
        }
        if let Some(monitor) = display::target("") {
            display::fit_hwnd(ppt::own_stage_window(), monitor.rect, 1);
        }
        if let (Some(gen), Some(texture)) = (image_gen, presented_image) {
            self.image_presented(gen, texture);
        }
        if let (Some(gen), Some((page, texture))) = (pdf_gen, presented) {
            self.pdf_presented(gen, page, texture);
        }
        if let (Some(gen), Some((slide, texture))) = (raster_gen, presented_raster) {
            self.raster_presented(gen, slide, texture);
        }
        if let Some(page) = local_pdf_page {
            if self.status.phase == PresentationPhase::Shown
                && self.current.as_ref().is_some_and(|current| !current.closing)
            {
                self.reset_goto();
                if let Some(pdf) = self.pdf.as_mut() {
                    if pdf.request(page).is_ok() {
                        self.status.error = None;
                        self.dirty = true;
                    }
                }
            }
        }
        if close {
            self.close_local();
        } else if background_double_click {
            self.close_background_scene();
        }
    }

    /// Тестовый локальный цикл видео без egui-окна/сцены.
    #[cfg(test)]
    pub(crate) fn poll_video_test(&mut self) {
        self.poll_resolve();
        self.poll_video();
        self.poll_video_release();
        self.promote_queued();
        self.tick(&egui::Context::default());
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.stopping = true;
        self.reset_goto();
        self.resolving = None;
        if let Some(queued) = self.queued_open.take() {
            self.unpin_file(&queued.file, queued.pinned);
        }
        if self.current.is_some() {
            let (operation_id, show_id) = self
                .current
                .as_ref()
                .map(|current| (current.operation_id, current.show_id))
                .unwrap_or((0, 0));
            self.begin_close(operation_id, show_id);
        } else if self.finishing.is_some() {
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
            }
            self.close_finishing();
        }
        self.stage_visible = false;
        ppt::grab_esc(false);
        ppt::install_esc_hook(|| {});
        let mut pending = Vec::new();
        if let Some(done) = self.host.stop_async() {
            pending.push(done);
        }
        if let Some(mut pdf) = self.pdf.take() {
            if let Some(done) = pdf.stop_async() {
                pending.push(done);
            }
        }
        if let Some(mut image) = self.image.take() {
            if let Some(done) = image.stop_async() {
                pending.push(done);
            }
        }
        if let Some(mut raster) = self.raster.take() {
            if let Some(done) = raster.stop_async() {
                pending.push(done);
            }
        }
        if let Some(video) = self.video.take() {
            if let Some(done) = video.stop_async() {
                pending.push(done);
            }
        }
        for presentation in [&mut self.current, &mut self.finishing] {
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.pdf_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.image_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.raster_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.video_release.take()) {
                pending.push(done);
            }
        }
        match pending.len() {
            0 => None,
            1 => pending.pop(),
            _ => {
                let (tx, rx) = channel();
                let _ = std::thread::Builder::new().name("agent-show-shutdown".into()).spawn(move || {
                    for done in pending {
                        if done.recv().is_err() {
                            return;
                        }
                    }
                    let _ = tx.send(());
                });
                Some(rx)
            }
        }
    }
}

impl Drop for AgentShow {
    fn drop(&mut self) {
        ppt::grab_esc(false);
        ppt::install_esc_hook(|| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, sha: char) -> FileMeta {
        FileMeta { sha256: sha.to_string().repeat(64), size: 42, name: name.into() }
    }

    fn current(operation_id: u64, show_id: u64, file: FileMeta) -> AgentPresentation {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        AgentPresentation::new(operation_id, show_id, show_id, kind, file, false)
    }

    fn empty_show() -> AgentShow {
        AgentShow::new(0, None)
    }

    fn dummy_resolve() -> Receiver<Result<PathBuf, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Ok(PathBuf::from("C:\\agent-cache\\deck.pptx")));
        rx
    }

    #[test]
    fn agent_animation_analysis_is_bound_to_verified_sha() {
        let mut show = empty_show();
        let file = file("agent-map.pptx", 'a');
        let sha = file.sha256.clone();
        show.current = Some(AgentPresentation::new(
            1,
            10,
            1,
            MaterialKind::PowerPoint,
            file,
            false,
        ));
        show.animation_analysis_sha = Some(sha.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        show.animation_analysis_rx = Some(rx);
        let analysis = crate::pptx_analysis::PptxAnalysis {
            slide_count: 4,
            animation_slides: [2u32].into_iter().collect(),
            ..Default::default()
        };
        tx.send((sha.clone(), Ok(analysis))).unwrap();
        show.poll_animation_analysis();
        let ready = show.animation_analysis.as_ref().expect("карта принята");
        assert_eq!(ready.slide_count, 4);
        assert!(ready.animation_slides.contains(&2));

        // Запоздавший анализ другого SHA не заменяет текущую карту.
        let (tx, rx) = std::sync::mpsc::channel();
        show.animation_analysis_rx = Some(rx);
        tx.send((
            "b".repeat(64),
            Ok(crate::pptx_analysis::PptxAnalysis {
                slide_count: 99,
                ..Default::default()
            }),
        ))
        .unwrap();
        show.poll_animation_analysis();
        assert_eq!(show.animation_analysis.as_ref().unwrap().slide_count, 4);
    }

    fn test_open(show: &mut AgentShow, operation_id: u64, show_id: u64, file: FileMeta) {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        show.begin_open(operation_id, show_id, kind, file, dummy_resolve(), false);
    }

    fn test_queue(show: &mut AgentShow, operation_id: u64, show_id: u64, file: FileMeta) {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        show.queue_open(operation_id, show_id, kind, file, dummy_resolve(), false);
    }

    #[test]
    fn failed_launch_keeps_only_already_shown_background() {
        assert!(keep_background_after_failure(false, false, true));
        assert!(!keep_background_after_failure(false, false, false), "сцену не выдумываем");
        assert!(keep_background_after_failure(true, false, false));
        assert!(keep_background_after_failure(false, true, false));
    }

    #[test]
    fn background_requires_two_escape_and_normal_interval() {
        let mut show = empty_show();
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 7,
        });
        show.scene_revision = 7;
        show.stage_visible = true;
        show.esc();
        assert!(show.stage_visible, "одно нажатие не закрывает фон");
        show.esc();
        assert!(!show.stage_visible, "второе нажатие закрывает фон");
        assert!(show.scene.is_none());
        assert!(!show.keep_stage_after_close);
        assert!(show.scene_closed_notice.is_some(), "нужно уведомить Controller");
        assert!(show.esc_at.is_none());

        let mut late = empty_show();
        late.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 8,
        });
        late.stage_visible = true;
        late.esc();
        late.esc_at = Some(Instant::now() - DOUBLE_ESC - Duration::from_millis(1));
        late.esc();
        assert!(late.stage_visible, "позднее второе нажатие начинает новый отсчёт");
    }

    #[test]
    fn background_double_click_uses_same_close_path_and_clock_stays() {
        let mut show = empty_show();
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 9,
        });
        show.scene_revision = 9;
        show.stage_visible = true;
        show.close_background_scene();
        assert!(!show.stage_visible);
        assert!(show.scene_closed_notice.take().is_some());

        // Фон после удалённого Close может не иметь SceneState — это тот же
        // самостоятельный фон для двойного Escape/щелчка.
        let mut plain = empty_show();
        plain.stage_visible = true;
        plain.esc();
        plain.esc();
        assert!(!plain.stage_visible);
        assert!(plain.scene_closed_notice.take().is_some());

        let mut clock = empty_show();
        clock.scene = Some(SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 10,
        });
        clock.scene_revision = 10;
        clock.stage_visible = true;
        assert!(!clock.background_scene_active());
        clock.esc();
        clock.esc();
        assert!(clock.stage_visible, "часы не закрываются двойным Escape");
        assert!(clock.scene.is_some());

        let timer = crate::fleet::protocol::SceneTimer {
            countdown: false,
            total: 10,
            elapsed_ms: 0,
            running: false,
            revision: 11,
        };
        clock.scene = Some(SceneState {
            kind: SceneKind::Timer,
            timer: Some(timer),
            revision: 11,
        });
        clock.scene_revision = 11;
        clock.esc_at = None;
        clock.esc();
        clock.esc();
        assert!(clock.stage_visible, "таймер сохраняет прежнее поведение");
    }

    #[test]
    fn active_material_escape_keeps_existing_close_path() {
        let mut show = empty_show();
        let mut active = current(1, 10, file("a.pdf", 'a'));
        active.open_started = true;
        show.current = Some(active);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.stage_visible = true;
        show.esc();
        show.esc();
        assert!(show.scene_closed_notice.is_none(), "это не фон без материала");
        assert!(
            show.current.as_ref().is_none_or(|current| current.closing),
            "активный материал проходит прежний close_local"
        );
    }

    #[test]
    fn new_scene_or_material_resets_background_escape_sequence() {
        let mut show = empty_show();
        show.stage_visible = true;
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 12,
        });
        show.scene_revision = 12;
        show.esc();
        assert!(show.esc_at.is_some());
        show.apply_scene(
            13,
            SceneState {
                kind: SceneKind::Background,
                timer: None,
                revision: 13,
            },
        )
        .unwrap();
        assert!(show.esc_at.is_none(), "новая сцена сбрасывает ожидание");
    }

    #[test]
    fn scene_timer_without_parameters_is_rejected_without_changing_scene() {
        let mut show = empty_show();
        let result = show.apply_scene(1, SceneState {
            kind: SceneKind::Timer,
            timer: None,
            revision: 1,
        });
        assert!(result.is_err());
        assert!(show.scene_state().is_none());
        assert!(!show.stage_visible);
    }

    #[test]
    fn scene_ack_waits_for_material_release_and_stage_survives_close() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        let scene = SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 21,
        };
        show.apply_scene(2, scene).unwrap();
        assert!(show.pending_scene_ack.is_some());
        assert!(
            show.take_scene_ack().is_none(),
            "applied нельзя подтверждать, пока материал ещё освобождается"
        );
        show.stage_visible = false;
        show.clear_material_keep_stage();
        assert!(show.stage_visible, "Close оставляет сцену/фон, а не рабочий стол");
    }

    #[test]
    fn stale_or_repeated_scene_revision_does_not_close_new_material() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        show.scene_revision = 10;
        let stale = show
            .apply_scene(
                2,
                SceneState {
                    kind: SceneKind::Background,
                    timer: None,
                    revision: 9,
                },
            )
            .unwrap();
        assert_eq!(stale, SceneApply::IgnoredStale);
        assert!(
            show.current.as_ref().is_some_and(|current| !current.closing),
            "устаревшая сцена не закрывает новый материал"
        );
        assert!(show.scene_state().is_none());

        // Уже применённая ревизия идемпотентна и не сбрасывает таймер.
        show.current = None;
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 7_000,
            running: true,
            revision: 11,
        };
        show.apply_scene(
            3,
            SceneState {
                kind: SceneKind::Timer,
                timer: Some(timer.clone()),
                revision: 11,
            },
        )
        .unwrap();
        let received = show.scene_received;
        let repeated = show
            .apply_scene(
                4,
                SceneState {
                    kind: SceneKind::Timer,
                    timer: Some(timer),
                    revision: 11,
                },
            )
            .unwrap();
        assert_eq!(repeated, SceneApply::IgnoredStale);
        assert_eq!(show.scene_received, received, "повтор не сбрасывает отсчёт");
    }

    #[test]
    fn scene_command_closes_current_material_before_showing_scene() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        show.apply_scene(2, SceneState { kind: SceneKind::Background, timer: None, revision: 2 })
            .unwrap();
        assert!(show.scene_state().is_some());
        assert!(
            show.current.is_none()
                || show.current.as_ref().is_some_and(|current| current.closing)
        );
        assert!(show.stage_visible);
    }

    #[test]
    fn clock_and_timer_reload_agent_configured_background() {
        let mut show = empty_show();
        show.bg_attempted = true;
        show.apply_scene(
            1,
            SceneState {
                kind: SceneKind::Clock,
                timer: None,
                revision: 1,
            },
        )
        .unwrap();
        assert!(!show.bg_attempted, "часы заново запрашивают фон Agent");
        show.bg_attempted = true;
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 0,
            running: false,
            revision: 2,
        };
        show.apply_scene(
            2,
            SceneState {
                kind: SceneKind::Timer,
                timer: Some(timer),
                revision: 2,
            },
        )
        .unwrap();
        assert!(!show.bg_attempted, "таймер использует тот же фон Agent");
        assert!(show.stage_visible);
    }

    #[test]
    fn scene_background_timer_and_clock_are_independent_of_material() {
        let mut show = empty_show();
        assert!(show.scene_state().is_none());
        show.apply_scene(1, SceneState { kind: SceneKind::Background, timer: None, revision: 1 })
            .unwrap();
        assert!(show.stage_visible);
        assert_eq!(show.scene_state().unwrap().kind, SceneKind::Background);
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 0,
            running: false,
            revision: 2,
        };
        show.apply_scene(2, SceneState {
            kind: SceneKind::Timer,
            timer: Some(timer.clone()),
            revision: 2,
        }).unwrap();
        assert_eq!(show.scene_state().unwrap().timer, Some(timer));
        show.apply_scene(3, SceneState { kind: SceneKind::Clock, timer: None, revision: 3 })
            .unwrap();
        assert_eq!(show.scene_state().unwrap().kind, SceneKind::Clock);
        assert!(show.current.is_none());
    }

    #[test]
    fn accepted_open_is_not_shown_and_repeat_does_not_start_another_open() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(None, None, None, 1, &file("a.pptx", 'a'), false), OpenDecision::Start);
        assert_eq!(open_decision(Some(&a), None, None, 1, &file("a.pptx", 'a'), false), OpenDecision::Existing);
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("a.pptx", 'a'), false), OpenDecision::Existing);
        let status = PresentationStatus::idle();
        assert_eq!(status.phase, PresentationPhase::Idle);
        assert_ne!(PresentationPhase::Preparing, PresentationPhase::Shown);
    }

    #[test]
    fn native_and_raster_modes_are_distinct_for_the_same_powerpoint() {
        let native = current(1, 10, file("a.pptx", 'a'));
        let file = file("a.pptx", 'a');
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 2, DisplayMode::Raster, &file, false),
            OpenDecision::Start,
            "смена Native->Raster того же файла требует нового runtime"
        );
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 1, DisplayMode::Raster, &file, false),
            OpenDecision::Conflict,
            "тот же operation_id не может сменить способ показа"
        );
        let mut raster = current(2, 20, file.clone());
        raster.display_mode = DisplayMode::Raster;
        assert_eq!(
            open_decision_mode(Some(&raster), None, None, 3, DisplayMode::Raster, &file, false),
            OpenDecision::Existing
        );
        assert_eq!(
            open_decision_mode(Some(&raster), None, None, 4, DisplayMode::Native, &file, false),
            OpenDecision::Start
        );
    }

    #[test]
    fn queued_new_raster_does_not_reuse_previous_runtime_total() {
        let mut old = current(1, 10, file("a.pptx", 'a'));
        old.display_mode = DisplayMode::Raster;
        assert_eq!(raster_navigation_total(Some(&old), Some(3), Some(3), 10), Some(3));
        assert_eq!(
            raster_navigation_total(Some(&old), Some(3), Some(3), 20),
            None,
            "новый материал в очереди не проверяется по total старого runtime"
        );
        old.closing = true;
        assert_eq!(raster_navigation_total(Some(&old), Some(3), Some(3), 10), None);
        assert_eq!(raster_navigation_total(None, Some(3), Some(3), 20), None);
    }

    #[test]
    fn replacement_requires_matching_identity_including_extension() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("b.pptx", 'b'), false), OpenDecision::Start);
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("a.ppsx", 'a'), false), OpenDecision::Start);
    }

    #[test]
    fn reused_operation_id_with_another_material_is_not_an_idempotent_repeat() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(Some(&a), None, None, 1, &file("b.pptx", 'b'), false), OpenDecision::Conflict);
        let mut show = empty_show();
        show.current = Some(a);
        show.reject_new(1, 99, file("b.pptx", 'b'), "conflict".into());
        assert!(show.current.is_some(), "конфликт не должен вытеснять уже показанный материал");
    }

    #[test]
    fn video_controls_are_bound_to_show_and_bounded_operation_history() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, commands) = agent_video::test_runtime(20, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();

        show.video_control(1, 5, 10, crate::fleet::protocol::VideoControl::Start, &agent);
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        show.video_control(1, 5, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start"],
            "повторная доставка той же operation_id не исполняется"
        );
        show.video_control(1, 4, 10, crate::fleet::protocol::VideoControl::Stop, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start"],
            "старая operation_id после новой не исполняется"
        );
        show.video_control(1, 6, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["start", "pause"]);
        show.video_control(1, 7, 11, crate::fleet::protocol::VideoControl::Stop, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start", "pause"],
            "команда другого show_id отклоняется"
        );
        show.video_control(1, 8, 10, crate::fleet::protocol::VideoControl::Seek(5.0), &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start", "pause", "seek"],
            "Seek проходит до видеодвижка"
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(8),
            "Agent публикует operation_id применённой перемотки"
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.seek_operation_id),
            Some(8)
        );
        show.video_control(1, 9, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(9)
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.seek_operation_id),
            Some(8),
            "Pause после Seek не стирает идентичность перемотки"
        );
    }

    #[test]
    fn native_action_command_is_direct_and_deduplicated() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
        );
        agent.stop();
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("deck.pptx", 'a')));
        show.current.as_mut().unwrap().phase = PptPhase::Shown;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.host.test_set_current_generation(10);
        show.host.test_allow_native_action();

        show.native_action(
            1,
            5,
            10,
            crate::fleet::protocol::NativeAction::Next,
            &agent,
        );
        assert_eq!(show.status.operation_id, 5);
        assert_eq!(
            show.current
                .as_ref()
                .map(|current| current.native_action_last_operation),
            Some(5)
        );
        assert!(show.native_action_inflight.is_some());

        // Повтор operation_id не создаёт вторую команду.
        let request = show.native_action_inflight;
        show.native_action(
            1,
            5,
            10,
            crate::fleet::protocol::NativeAction::Next,
            &agent,
        );
        assert_eq!(show.native_action_inflight, request);

        show.native_action(
            1,
            6,
            10,
            crate::fleet::protocol::NativeAction::Previous,
            &agent,
        );
        assert_eq!(show.status.operation_id, 6);
        assert_eq!(
            show.current
                .as_ref()
                .map(|current| current.native_action_last_operation),
            Some(6)
        );
    }

    #[test]
    fn early_video_command_waits_for_runtime_and_applies_once() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.video_control(
            1,
            7,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        let pending = show.pending_video_command.as_ref().expect("ранняя команда сохранена");
        assert_eq!(pending.operation_id, 7);
        assert_eq!(show.status.video, None, "до runtime команда не выдана за применённую");

        let (runtime, events, commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
        assert!(show.pending_video_command.is_none());
        let video = show.status.video.as_ref().expect("статус видео");
        assert_eq!(video.operation_id, 7);
        assert_eq!(video.state, crate::fleet::protocol::VideoPhase::Ready);
        assert_eq!(video.show_id, 10);

        // Повторная доставка той же операции не запускает видео второй раз.
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        show.video_control(
            1,
            7,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
    }

    #[test]
    fn early_mute_and_start_are_independent_intents() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.video_control(
            1,
            5,
            10,
            crate::fleet::protocol::VideoControl::SetMuted(true),
            &agent,
        );
        show.video_control(
            1,
            6,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        assert!(show.pending_video_mute.is_some(), "Mute сохранён отдельно");
        assert!(show.pending_video_command.is_some(), "Start сохранён отдельно");

        let (runtime, events, commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["mute", "start"]);
        assert!(show.pending_video_mute.is_none());
        assert!(show.pending_video_command.is_none());
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(6)
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.muted_desired),
            Some(true)
        );
    }

    #[test]
    fn video_playing_position_is_published_only_after_interval() {
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, _commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        events.send(video::VideoEvent::Pos { pos: 2.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        assert_eq!(
            show.video_status().unwrap().state,
            agent_video::VideoRuntimeState::Playing
        );

        show.dirty = false;
        show.video_position_published = Some(2.0);
        show.video_position_published_at = Instant::now();
        events.send(video::VideoEvent::Pos { pos: 3.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        assert!(
            !show.dirty,
            "в пределах интервала позиция не публикуется повторно"
        );

        show.dirty = false;
        show.video_position_published_at =
            Instant::now() - VIDEO_POSITION_PUBLISH_INTERVAL - Duration::from_millis(5);
        show.poll_video();
        assert!(show.dirty, "по истечении интервала позиция обновляется");
        assert_eq!(show.video_position_published, Some(3.0));
    }

    #[test]
    fn new_video_waits_for_previous_runtime_release() {
        let mut show = empty_show();
        let mut old = current(1, 9, file("old.pptx", 'b'));
        old.open_started = true;
        old.closing = true;
        show.finishing = Some(old);
        let mut new = current(2, 10, file("clip.mp4", 'a'));
        new.path = Some(PathBuf::from("C:\\agent-cache\\clip.mp4"));
        show.current = Some(new);
        show.tick(&egui::Context::default());
        assert!(show.video.is_none(), "видео не стартует до освобождения прежнего runtime");
        assert!(!show.current.as_ref().unwrap().open_started);
    }

    #[test]
    fn stopping_rejects_new_open() {
        assert_eq!(open_decision(None, None, None, 1, &file("a.pptx", 'a'), true), OpenDecision::Rejected);
    }

    #[test]
    fn close_during_preparing_finishes_without_com_and_repeat_is_safe() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 2);
        show.close(3, 10);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3);
    }

    #[test]
    fn close_before_raster_worker_start_finishes_without_runtime() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Raster;
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

    #[test]
    fn lost_raster_release_is_not_reported_as_closed() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Raster;
        presentation.raster_release = Some(rx);
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;
        show.poll_raster_release();
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.current.is_some(), "неподтверждённый runtime не освобождается");
        assert!(show.status.error.as_deref().unwrap_or("").contains("Raster"));
    }

    #[test]
    fn window_changed_updates_only_matching_runtime_hwnd() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.hwnd = 401;
        presentation.phase = PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.ppt_event(
            10,
            ppt::PptEvent::WindowChanged {
                old: 401,
                hwnd: 402,
            },
        );
        assert_eq!(show.current.as_ref().unwrap().hwnd, 402);
        show.ppt_event(
            11,
            ppt::PptEvent::WindowChanged {
                old: 402,
                hwnd: 403,
            },
        );
        assert_eq!(
            show.current.as_ref().unwrap().hwnd,
            402,
            "чужое поколение не меняет HWND текущего runtime"
        );
    }

    #[test]
    fn close_during_start_waits_for_actual_closed_event() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.open_started = true;
        presentation.phase = PptPhase::PreparingPowerPoint;
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Starting;
        show.close(2, 10);
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        assert!(show.current.is_some());
        show.close(3, 10);
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        assert_eq!(show.status.operation_id, 3, "повторный Close подтверждает новую операцию");
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3);
    }

    #[test]
    fn stale_generation_cannot_change_or_fail_replacement() {
        let mut show = empty_show();
        let mut presentation = current(2, 20, file("b.pptx", 'b'));
        presentation.phase = PptPhase::PreparingPowerPoint;
        show.current = Some(presentation);
        show.status.operation_id = 2;
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Starting;
        show.ppt_event(10, ppt::PptEvent::Ready(3, 123));
        show.ppt_event(10, ppt::PptEvent::Error("old failure".into()));
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(20));
        assert_eq!(show.current.as_ref().map(|c| c.hwnd), Some(0));
        assert_eq!(show.status.phase, PresentationPhase::Starting);
    }

    #[test]
    fn launch_longer_than_diagnostic_timeout_is_still_running() {
        let now = Instant::now();
        let input = LaunchInput {
            now,
            opened: now - Duration::from_secs(7),
            background_ready: true,
            minimize_needed: false,
            main_minimized: true,
            slideshow_ready: false,
            focus_ok: false,
            background_hold_ok: true,
        };
        assert_eq!(launch_step(PptPhase::PreparingPowerPoint, input), LaunchStep::Wait(250));
    }

    #[test]
    fn unfinished_com_activation_is_not_retried_or_misreported_as_focused() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.phase = PptPhase::Revealing(Instant::now());
        show.current = Some(presentation);
        show.activation_in_flight = Some(77);
        show.status.phase = PresentationPhase::Shown;
        show.request_activation(10);
        assert_eq!(show.status.focus, PresentationFocus::Unconfirmed);
        assert_eq!(show.current.as_ref().map(|c| c.phase), Some(PptPhase::Shown));
        show.ppt_event(10, ppt::PptEvent::ActivateCompleted { request_id: 77, result: Ok(()) });
        assert_eq!(show.activation_in_flight, None);
        assert_eq!(show.current.as_ref().map(|c| c.phase), Some(PptPhase::Shown));
    }

    #[test]
    fn close_failure_keeps_resources_and_does_not_start_queued_replacement() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        show.current = Some(a);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.close(2, 10);
        test_queue(&mut show, 3, 11, file("b.pptx", 'b'));
        assert!(show.queued_open.is_some());

        show.ppt_event(10, ppt::PptEvent::CloseFailed("PowerPoint занят".into()));
        assert!(show.current.is_some(), "при ошибке закрытия показ не освобождён");
        assert!(show.finishing.is_none());
        assert!(show.queued_open.is_some(), "B не должен стартовать до подтверждённого закрытия A");
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.is_active(), "незавершённое закрытие блокирует очистку кэша");

        show.close(4, 10);
        assert!(show.current.as_ref().is_some_and(|c| c.close_posted));
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        assert!(show.status.phase == PresentationPhase::Idle);
        // Отложенный B начинает подготовку только после подтверждения.
        show.promote_queued();
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn closing_a_blocks_open_until_closed_and_repeat_open_is_idempotent() {
        let mut show = empty_show();
        let mut a = current(5, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.closing = true;
        show.current = Some(a);
        show.status.operation_id = 5;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;

        // Повторный Open той же операции — идемпотентен.
        let decision = open_decision(
            show.current.as_ref(),
            show.finishing.as_ref(),
            show.queued_open.as_ref(),
            5,
            &file("a.pptx", 'a'),
            false,
        );
        assert_eq!(decision, OpenDecision::Existing);

        // Новая операция того же материала ждёт закрытия.
        test_queue(&mut show, 6, 11, file("a.pptx", 'a'));
        assert!(show.queued_open.is_some());
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        show.promote_queued();
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11), "Open A после Closing перезапускает A");
    }

    #[test]
    fn replacement_tracks_previous_show_until_confirmed_closed() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.file = file("a.pptx", 'a');
        show.current = Some(a);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;

        test_open(&mut show, 2, 11, file("b.pptx", 'b'));
        assert!(show.finishing.is_some(), "A остаётся учтённым до подтверждённого закрытия");
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert!(show.is_active());
        // B не запускается COM, пока A не освобождён.
        assert!(!show.current.as_ref().unwrap().open_started);

        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.finishing.is_none());
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn closing_preparing_replacement_keeps_previous_closing_state() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.closing = true;
        a.close_operation = 1;
        show.finishing = Some(a);
        show.current = Some(current(2, 11, file("b.pptx", 'b')));
        show.status.operation_id = 2;
        show.status.show_id = 11;
        show.status.phase = PresentationPhase::Preparing;

        show.close(3, 11);
        assert!(show.current.is_none(), "B без COM можно снять сразу");
        assert!(show.finishing.is_some(), "ресурсы A не освобождаются закрытием B");
        assert_eq!(show.status.phase, PresentationPhase::Closing, "нельзя показывать ложный Idle");
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3, "Close B подтверждается после полного освобождения A");
    }

    #[test]
    fn controller_restart_with_new_ids_replaces_old_material_safely() {
        let mut show = empty_show();
        let mut a = current(5, 10, file("a.pptx", 'a'));
        a.open_started = true;
        show.current = Some(a);
        show.status.operation_id = 5;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.com_seq = 10;
        // Новый Controller после перезапуска использует практически уникальные
        // идентификаторы; A и B — разные материалы.
        let new_operation = 1_795_979_000_000_001u64;
        let new_show = new_operation + 1;
        test_open(&mut show, new_operation, new_show, file("b.pptx", 'b'));
        assert_eq!(show.finishing.as_ref().map(|p| p.show_id), Some(10));
        assert_eq!(show.current.as_ref().map(|p| p.show_id), Some(new_show));
        assert!(show.current.as_ref().is_some_and(|p| p.com_gen > 10));
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.finishing.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn local_com_generation_is_monotonic_when_network_show_id_restarts() {
        let mut show = empty_show();
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        let first = show.current.as_ref().unwrap().com_gen;
        show.close(2, 10);
        test_open(&mut show, 3, 10, file("b.pptx", 'b'));
        let second = show.current.as_ref().unwrap().com_gen;
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
        assert_ne!(first, second, "локальное поколение COM не должно повторяться");
        assert!(second > first);
    }

    #[test]
    fn idle_after_close_keeps_monotonic_state_sequence() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.phase = PresentationPhase::Shown;
        show.status.show_id = 10;
        show.status.state_seq = 7;
        show.finish_current();
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert!(show.take_dirty());
        assert_eq!(
            show.status.state_seq, 8,
            "Idle не должен откатывать версию состояния"
        );
    }

    #[test]
    fn actual_slide_is_not_invented_and_state_sequence_is_monotonic() {
        let mut show = empty_show();
        assert_eq!(show.status.current_slide, None);
        show.status.state_seq = 9;
        assert!(show.take_dirty());
        assert_eq!(show.status.state_seq, 10);
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.update_position(10, 3, 12);
        assert_eq!(show.status.current_slide, Some(3));
        assert_eq!(show.status.total_slides, Some(12));
    }

    #[test]
    fn goto_confirmation_requires_actual_target_and_explicit_com_completion() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.update_position(10, 4, 10);
        assert!(show.goto_in_flight.is_some());
        show.update_position(10, 5, 10);
        assert!(show.goto_in_flight.is_some(), "позиция не отменяет выполняющийся COM-вызов");
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.status.operation_id, 44);
        assert_eq!(show.status.error, None);
    }

    #[test]
    fn animation_target_continues_one_step_after_partial_goto() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(0);
        show.status.click_count = Some(3);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(2),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.status.click_index = Some(1);
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(
            show.desired_goto.map(|request| request.click),
            Some(Some(2)),
            "промежуточный шаг не заменяет конечную цель 2"
        );
        assert!(show.status.error.is_none());
    }

    #[test]
    fn animation_sequence_preserves_final_target_until_click_4() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_count = Some(4);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        for actual in 1..=4 {
            show.goto_in_flight = Some(GotoFlight {
                request_id: 44,
                request,
                com_gen: 10,
                started_click: Some(actual - 1),
                deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
            });
            show.status.click_index = Some(actual);
            show.goto_completed(10, 44, Ok(()));
            if actual < 4 {
                assert_eq!(
                    show.desired_goto.map(|request| request.click),
                    Some(Some(4)),
                    "конечная цель 4 сохраняется после шага {actual}"
                );
                assert!(show.status.error.is_none());
            }
        }
        assert_eq!(show.desired_goto, None, "цель 4 достигнута и подтверждена");
        assert!(show.status.error.is_none());
    }

    #[test]
    fn old_sequence_does_not_overwrite_newer_agent_command() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(1);
        show.status.click_count = Some(4);
        let old = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        let newer = GotoRequest {
            operation_id: 45,
            show_id: 10,
            slide: 2,
            click: Some(0),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: 44,
            request: old,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.desired_goto = Some(newer);
        show.status.operation_id = 45;
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(
            show.desired_goto,
            Some(newer),
            "старое продолжение не перезаписывает новую команду"
        );
        assert_eq!(show.status.operation_id, 45);
    }

    /// Детерминированный тестовый COM backend: фиксирует фактические вызовы
    /// `step_plan`, а не только конечную позицию. Он не является физическим
    /// воспроизведением анимации PowerPoint.
    struct RecordingStepBackend {
        slide: usize,
        click: Option<i32>,
        count: Option<i32>,
        calls: Vec<ppt::StepPlan>,
        request_ids: Vec<u64>,
    }

    impl RecordingStepBackend {
        fn new(slide: usize, click: i32, count: i32) -> Self {
            Self {
                slide,
                click: Some(click),
                count: Some(count),
                calls: Vec::new(),
                request_ids: Vec::new(),
            }
        }

        fn apply(&mut self, request: GotoRequest) -> Result<(), String> {
            if request.slide as usize != self.slide {
                // Новый слайд: у него собственный подтверждённый ClickCount.
                self.count = Some(2);
            }
            let plan = ppt::step_plan(
                self.slide,
                self.click,
                self.count,
                request.slide as usize,
                request.click.unwrap_or(0)
            );
            self.calls.push(plan);
            match plan {
                ppt::StepPlan::Noop => {}
                ppt::StepPlan::Next(steps) => {
                    self.click = self.click.map(|click| click + steps as i32);
                }
                ppt::StepPlan::Previous(steps) => {
                    self.click = self.click.map(|click| click - steps as i32);
                }
                ppt::StepPlan::GotoSlide { slide } => {
                    self.slide = slide;
                    self.click = Some(0);
                    self.count = Some(2);
                }
                ppt::StepPlan::GotoSlideClick { slide, click } => {
                    self.slide = slide;
                    self.click = Some(click);
                    self.count = Some(2);
                }
                ppt::StepPlan::GotoClick(click) => {
                    self.click = Some(click);
                }
                ppt::StepPlan::Invalid => {
                    return Err("тестовый backend отклонил шаг".into());
                }
            }
            Ok(())
        }
    }

    fn five_rapid_next_commands() -> Vec<crate::show_coordinator::SlideCommand> {
        use crate::show_coordinator::{ParticipantSeed, ShowCoordinator};
        let material = file("a.pptx", 'a');
        let mut coordinator = ShowCoordinator::default();
        coordinator.start(
            1,
            material.clone(),
            vec![ParticipantSeed {
                agent_id: "a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: false,
                raster_show: true,
                chairman_ack: false,
            }]
        );
        coordinator.update_slide_animation_capability("a", true);
        coordinator.update_absolute_click_capability("a", false);
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.operation_id = 100;
        status.show_id = 10;
        status.phase = PresentationPhase::Shown;
        status.file = Some(material);
        status.current_slide = Some(5);
        status.total_slides = Some(10);
        status.click_index = Some(0);
        status.click_count = Some(4);
        status.state_seq = 1;
        coordinator.on_status("a", &status, Instant::now());
        let mut operation = 1000;
        let mut commands = Vec::new();
        for _ in 0..5 {
            let plan = coordinator
                .next(Instant::now(), &mut || {
                    operation += 1;
                    operation
                })
                .expect("Next должен быть допустим");
            commands.extend(plan.commands);
        }
        commands
    }

    #[test]
    fn controller_five_rapid_next_preserve_animation_steps_before_next_slide() {
        let commands = five_rapid_next_commands();
        assert_eq!(commands.len(), 5, "каждый быстрый Next доставлен отдельно");
        let sequence: Vec<(u32, Option<i32>)> = commands
            .iter()
            .map(|command| command.position.index().unwrap())
            .zip(commands.iter().map(|command| command.click_index))
            .collect();
        assert_eq!(
            sequence,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
            ],
            "Controller не должен превращать пять Next в один переход на слайд 6"
        );

        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.total_slides = Some(10);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let mut backend = RecordingStepBackend::new(5, 0, 4);
        // Все команды приходят раньше, чем Agent успевает выполнить первую:
        // именно этот сценарий терял анимации до FIX №6.5.
        for command in &commands {
            let request = GotoRequest {
                operation_id: command.operation_id,
                show_id: command.show_id,
                slide: command.position.index().unwrap(),
                click: command.click_index,
                absolute: command.absolute_click,
            };
            assert_eq!(
                show.accept_goto_request(request),
                GotoAccept::Accepted,
                "намерение оператора должно быть принято"
            );
        }
        let mut guard = 0;
        while show.desired_goto.is_some() || show.goto_in_flight.is_some() || show.goto_sequence.len() > 0 {
            guard += 1;
            assert!(guard < 100, "последовательность не должна зависнуть");
            if show.goto_in_flight.is_none() {
                let request = show.desired_goto.take().expect("есть следующая цель");
                let request_id = show.next_goto_request_id();
                backend.request_ids.push(request_id);
                let started = show.status.click_index;
                backend.apply(request).expect("тестовый COM шаг");
                show.status.current_slide = Some(backend.slide as u32);
                show.status.click_index = backend.click;
                show.status.click_count = backend.count;
                show.goto_in_flight = Some(GotoFlight {
                    request,
                    request_id,
                    com_gen: 10,
                    started_click: started,
                    deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
                });
                show.goto_completed(10, request_id, Ok(()));
            }
        }
        assert_eq!(
            backend.calls,
            vec![
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::GotoSlide { slide: 6 },
            ],
            "фактическая последовательность: четыре шага слайда 5, затем слайд 6"
        );
        let mut unique = backend.request_ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            backend.request_ids.len(),
            "каждый COM-вызов имеет отдельный внутренний request_id"
        );
        assert_eq!(backend.slide, 6);
        assert_eq!(backend.click, Some(0));
        assert_eq!(show.status.current_slide, Some(6));
        assert_eq!(show.status.click_index, Some(0));
        assert!(show.status.error.is_none());
    }

    #[test]
    fn absolute_transition_cancels_pending_sequence() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let sequential = |operation_id, click| GotoRequest {
            operation_id,
            show_id: 10,
            slide: 5,
            click: Some(click),
            absolute: false,
        };
        assert_eq!(show.accept_goto_request(sequential(1, 1)), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(sequential(2, 2)), GotoAccept::Accepted);
        assert_eq!(show.goto_sequence.len(), 1);
        let absolute = GotoRequest {
            operation_id: 3,
            show_id: 10,
            slide: 8,
            click: Some(1),
            absolute: true,
        };
        assert_eq!(show.accept_goto_request(absolute), GotoAccept::Accepted);
        assert_eq!(show.desired_goto, Some(absolute));
        assert_eq!(
            show.goto_sequence.len(),
            0,
            "явный переход отменяет незавершённую последовательность"
        );
    }

    #[test]
    fn reconnect_session_clears_unconfirmed_sequence_without_replay() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        show.observe_command_session(1);
        let first = GotoRequest { operation_id: 1, show_id: 10, slide: 5, click: Some(1), absolute: false };
        let second = GotoRequest { operation_id: 2, show_id: 10, slide: 5, click: Some(2), absolute: false };
        assert_eq!(show.accept_goto_request(first), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(second), GotoAccept::Accepted);
        assert!(show.desired_goto.is_some());
        assert_eq!(show.goto_sequence.len(), 1);
        show.observe_command_session(2);
        assert_eq!(show.desired_goto, None);
        assert_eq!(show.goto_sequence.len(), 0, "старая очередь не повторяется после reconnect");
        assert_eq!(show.last_command_session, 2);
    }

    #[test]
    fn sequence_queue_overflow_is_reported_and_not_converted_to_absolute() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let first = GotoRequest { operation_id: 1, show_id: 10, slide: 5, click: Some(1), absolute: false };
        assert_eq!(show.accept_goto_request(first), GotoAccept::Accepted);
        for n in 0..MAX_GOTO_SEQUENCE {
            let request = GotoRequest {
                operation_id: 10 + n as u64,
                show_id: 10,
                slide: 5,
                click: Some(1 + (n as i32 % 3)),
                absolute: false,
            };
            assert_eq!(show.accept_goto_request(request), GotoAccept::Accepted);
        }
        let overflow = GotoRequest { operation_id: 999, show_id: 10, slide: 6, click: Some(0), absolute: false };
        assert_eq!(show.accept_goto_request(overflow), GotoAccept::Overflow);
        assert_eq!(show.goto_sequence.len(), MAX_GOTO_SEQUENCE);
        assert_eq!(show.desired_goto, Some(first));
        assert!(show
            .status
            .error
            .as_deref()
            .is_some_and(|error| error.contains("переполнена")));
        assert!(
            show.goto_sequence.queue.iter().all(|request| !request.absolute),
            "переполнение не создаёт абсолютный переход"
        );
    }

    #[test]
    fn slow_and_fast_native_agents_keep_independent_sequences() {
        let commands = five_rapid_next_commands();
        let mut fast = RecordingStepBackend::new(5, 0, 4);
        let mut slow = RecordingStepBackend::new(5, 0, 4);
        let mut fast_show = empty_show();
        let mut slow_show = empty_show();
        for show in [&mut fast_show, &mut slow_show] {
            let mut presentation = current(10, 10, file("a.pptx", 'a'));
            presentation.phase = crate::PptPhase::Shown;
            show.current = Some(presentation);
            show.status.show_id = 10;
            show.status.phase = PresentationPhase::Shown;
            show.status.current_slide = Some(5);
            show.status.click_index = Some(0);
            show.status.click_count = Some(4);
        }
        for show in [&mut fast_show, &mut slow_show] {
            for command in &commands {
                show.accept_goto_request(GotoRequest {
                    operation_id: command.operation_id,
                    show_id: command.show_id,
                    slide: command.position.index().unwrap(),
                    click: command.click_index,
                    absolute: command.absolute_click,
                });
            }
        }
        // Быстрый Agent выполняет всю очередь; медленный остаётся на первом
        // шаге, но не откатывает и не блокирует уже выполненный быстрый.
        for _ in 0..5 {
            let request = fast_show.desired_goto.take().unwrap();
            fast.apply(request).unwrap();
            fast_show.status.current_slide = Some(fast.slide as u32);
            fast_show.status.click_index = fast.click;
            fast_show.status.click_count = fast.count;
            fast_show.goto_in_flight = None;
            fast_show.pump_sequence();
        }
        slow.apply(slow_show.desired_goto.take().unwrap()).unwrap();
        assert_eq!(fast.slide, 6);
        assert_eq!(fast.click, Some(0));
        assert_eq!(slow.slide, 5);
        assert_eq!(slow.click, Some(1));
        assert_eq!(fast_show.goto_sequence.len(), 0);
        assert_eq!(slow_show.goto_sequence.len(), 4);
    }

    #[test]
    fn animation_sequence_stops_after_no_progress_without_absolute_jump() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(1);
        show.status.click_count = Some(4);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: Some(1),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(show.desired_goto, None);
        assert!(show
            .status
            .error
            .as_deref()
            .is_some_and(|error| error.contains("не изменил ClickIndex")));
    }

    #[test]
    fn stage673_media_status_does_not_turn_unknown_into_zero() {
        let known = ppt::Media {
            id: 4,
            name: "clip".into(),
            video: true,
            state: 0,
            state_known: true,
            pos: 3,
            pos_known: true,
            dur: 10,
            dur_known: true,
            rect: [0.0, 0.0, 1.0, 1.0]
        };
        let unknown = ppt::Media {
            id: 5,
            name: "sound".into(),
            video: false,
            state: 3,
            state_known: false,
            pos: 0,
            pos_known: false,
            dur: 0,
            dur_known: false,
            rect: [0.0, 0.0, 0.0, 0.0]
        };
        let mapped = AgentShow::media_protocol_list(&[known, unknown]);
        assert_eq!(mapped[0].state, Some(crate::fleet::protocol::MediaPlaybackState::Playing));
        assert_eq!(mapped[0].position, Some(3));
        assert_eq!(mapped[0].duration, Some(10));
        assert_eq!(mapped[1].state, None);
        assert_eq!(mapped[1].position, None);
        assert_eq!(mapped[1].duration, None);
    }

    #[test]
    fn stage672_click_status_matches_absolute_step_without_fake_zero() {
        let mut show = empty_show();
        let file = file("deck.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.update_click(10, 2, Some(1), Some(3));
        assert_eq!(show.status.current_slide, Some(2));
        assert_eq!(show.status.click_index, Some(1));
        assert_eq!(show.status.click_count, Some(3));
        let request = GotoRequest {
            operation_id: 7,
            show_id: 10,
            slide: 2,
            click: Some(1), absolute: false };
        assert!(show.goto_matches_status(&request));
        let wrong = GotoRequest {
            click: Some(2),
            ..request };
        assert!(!show.goto_matches_status(&wrong));
        let after_all = GotoRequest {
            click: Some(-2),
            ..request };
        assert!(!show.goto_matches_status(&after_all));
        show.update_click(10, 2, Some(3), Some(3));
        assert!(show.goto_matches_status(&after_all));
        // Служебное отрицательное значение не превращается в шаг 0.
        show.update_click(10, 2, None, Some(3));
        assert_eq!(show.status.click_index, None);
        assert!(!show.goto_matches_status(&GotoRequest {
            click: Some(0),
            ..request }));
    }

    #[test]
    fn stage644_video_space_is_absolute_and_never_toggle() {
        use crate::fleet::protocol::{ChairmanVideoControl, VideoPhase};
        assert_eq!(
            video_space_action(VideoPhase::Playing),
            Some(ChairmanVideoControl::Pause)
        );
        assert_eq!(
            video_space_action(VideoPhase::Paused),
            Some(ChairmanVideoControl::Resume)
        );
        for phase in [
            VideoPhase::Ready,
            VideoPhase::Stopped,
            VideoPhase::Ended
        ] {
            assert_eq!(
                video_space_action(phase),
                Some(ChairmanVideoControl::Start)
            );
        }
        for phase in [
            VideoPhase::Preparing,
            VideoPhase::Failed,
            VideoPhase::Closing,
            VideoPhase::Closed
        ] {
            assert_eq!(video_space_action(phase), None);
        }
    }

    #[test]
    fn chairman_video_authority_requires_current_video_and_emits_absolute_commands() {
        use crate::fleet::protocol::{ChairmanVideoControl, VideoPhase, VideoStatus};
        let mut show = empty_show();
        let file = file("clip.mp4", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.video = Some(VideoStatus {
            generation: 10,
            operation_id: 0,
            seek_operation_id: 0,
            show_id: 10,
            material_sha256: file.sha256.clone(),
            state: VideoPhase::Ready,
            duration: Some(10.0),
            position: Some(0.0),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None
        });
        let authority = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 7
        };
        show.apply_chairman_update(1, Some(authority.clone()));
        let ack = show.take_chairman_ack().expect("video ack");
        assert!(ack.applied);
        assert_eq!(ack.slide, None, "видео не передаёт номер слайда");
        assert!(show.chairman_video_ready());
        let start = show
            .chairman_video_command(ChairmanVideoControl::Start)
            .unwrap();
        assert_eq!(start.sequence, 1);
        assert_eq!(start.show_id, 10);
        assert_eq!(start.authority_epoch, 7);
        let pause = show
            .chairman_video_command(ChairmanVideoControl::Pause)
            .unwrap();
        assert_eq!(pause.sequence, 2);
        show.apply_chairman_update(2, None);
        assert!(!show.chairman_video_ready());
        assert!(show
            .chairman_video_command(ChairmanVideoControl::Stop)
            .is_err());
        let mut wrong = authority;
        wrong.presentation_sha256 = "b".repeat(64);
        show.apply_chairman_update(3, Some(wrong));
        let ack = show.take_chairman_ack().expect("rejected ack");
        assert!(!ack.applied);
        assert!(ack.error.is_some());
    }

    #[test]
    fn chairman_navigation_is_emitted_only_for_independent_native_change() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        let authority = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 5,
        };
        show.apply_chairman_update(1, Some(authority.clone()));
        let ack = show.take_chairman_ack().expect("ack применения");
        assert!(ack.applied);
        assert_eq!(ack.slide, Some(1));
        assert_eq!(ack.state, Some(authority));
        show.update_position(10, 2, 10);
        let event = show.chairman_navigation().expect("событие позиции");
        assert_eq!(event.show_id, 10);
        assert_eq!(event.slide, 2);
        assert_eq!(event.authority_epoch, 5);
        assert_eq!(event.sequence, 1);
        show.confirm_chairman_navigation(event.sequence);
        show.update_position(10, 2, 10);
        assert!(show.chairman_navigation().is_none(), "повтор позиции не событие");
        show.update_position(10, 7, 10);
        let event = show.chairman_navigation().expect("последняя позиция");
        assert_eq!(event.slide, 7);
        assert_eq!(event.sequence, 2);
        show.confirm_chairman_navigation(event.sequence);
        show.apply_chairman_update(2, None);
        assert!(show.take_chairman_ack().is_some_and(|ack| ack.applied && ack.state.is_none()));
        show.update_position(10, 8, 10);
        assert!(show.chairman_navigation().is_none(), "после отзыва событий нет");
    }

    #[test]
    fn chairman_click_step_emits_event_without_slide_change() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.click_index = Some(0);
        show.status.click_count = Some(3);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        assert!(show.chairman_navigation().is_none(), "исходный шаг не событие");
        show.update_click(10, 1, Some(1), Some(3));
        let event = show.chairman_navigation().expect("шаг без смены слайда");
        assert_eq!(event.slide, 1);
        assert_eq!(event.click_index, Some(1));
        assert_eq!(event.click_count, Some(3));
        let sequence = event.sequence;
        show.confirm_chairman_navigation(sequence);
        show.update_click(10, 1, Some(1), Some(3));
        assert!(
            show.chairman_navigation().is_none(),
            "повтор того же шага не создаёт событие"
        );
    }

    #[test]
    fn chairman_media_command_requires_current_slide_shape_and_authority() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.media = Some(vec![MediaObjectStatus {
            shape_id: 5,
            name: "video".into(),
            video: true,
            state: Some(MediaPlaybackState::Playing),
            position: Some(1),
            duration: Some(10),
            rect: [0.0; 4]
        }]);
        assert!(show.chairman_media_command(5, MediaControl::Pause).is_err());
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        let command = show
            .chairman_media_command(5, MediaControl::Pause)
            .expect("authority + shape");
        assert_eq!(command.show_id, 10);
        assert_eq!(command.slide, 1);
        assert_eq!(command.shape_id, 5);
        assert_eq!(command.control, MediaControl::Pause);
        assert_eq!(command.sequence, 1);
        assert_eq!(
            show.chairman_media_command(5, MediaControl::Stop)
                .unwrap()
                .sequence,
            2
        );
        assert!(show.chairman_media_command(6, MediaControl::Play).is_err());
        show.clear_chairman_authority();
        assert!(show.chairman_media_command(5, MediaControl::Play).is_err());
    }

    #[test]
    fn chairman_navigation_coalesces_to_last_position_until_confirmed() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.update_position(10, 3, 10);
        show.update_position(10, 9, 10);
        show.update_position(10, 4, 10);
        let event = show.chairman_navigation().expect("только последняя позиция");
        assert_eq!(event.slide, 4);
        assert_eq!(event.sequence, 3);
        // Новое изменение до подтверждения заменяет событие.
        show.update_position(10, 6, 10);
        assert_eq!(show.chairman_navigation().map(|event| event.slide), Some(6));
        show.confirm_chairman_navigation(3);
        assert!(show.chairman_navigation().is_some(), "старый sequence не очищает новое");
        show.confirm_chairman_navigation(4);
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn chairman_ack_requires_matching_native_runtime() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 99,
            presentation_sha256: "b".repeat(64),
            authority_epoch: 1,
        }));
        let ack = show.take_chairman_ack().expect("отказ применения");
        assert!(!ack.applied);
        assert!(ack.error.is_some());
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn cleared_chairman_can_be_reapplied_after_reconnect_with_same_receipt() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        let state = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        };
        show.apply_chairman_update(1, Some(state.clone()));
        assert!(show.take_chairman_ack().is_some());
        show.clear_chairman_authority();
        show.apply_chairman_update(1, Some(state.clone()));
        let ack = show.take_chairman_ack().expect("повторное применение после reconnect");
        assert!(ack.applied);
        assert_eq!(ack.state, Some(state));
    }

    #[test]
    fn finishing_runtime_pos_does_not_change_current_runtime_or_navigation() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        let mut finishing = current(2, 20, file.clone());
        finishing.com_gen = 20;
        show.finishing = Some(finishing);
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(4);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.update_position(20, 9, 10);
        assert_eq!(show.status.current_slide, Some(4), "finishing Pos не меняет позицию");
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn controller_goto_is_not_reported_as_chairman_navigation() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 3,
        }));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.desired_goto = Some(request);
        show.update_position(10, 5, 10);
        assert!(show.chairman_navigation().is_none(), "команда Controller не событие");
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        show.update_position(10, 5, 10);
        assert!(show.chairman_navigation().is_none(), "поздний Pos команды подавлен");
        show.update_position(10, 6, 10);
        let event = show.chairman_navigation().expect("после команды новая ручная навигация");
        assert_eq!(event.slide, 6);
    }

    #[test]
    fn chairman_navigation_requires_exact_show_and_material_identity() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 99,
            presentation_sha256: "b".repeat(64),
            authority_epoch: 1,
        }));
        show.update_position(10, 2, 10);
        assert!(show.chairman_navigation().is_none(), "чужой show/SHA не даёт события");
    }

    #[test]
    fn transition_while_starting_is_deferred_and_close_clears_it() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.desired_goto = Some(GotoRequest { operation_id: 7, show_id: 10, slide: 4, click: None, absolute: false });
        show.poll_goto();
        assert!(show.desired_goto.is_some(), "Preparing не вызывает COM");
        show.close(2, 10);
        assert_eq!(show.desired_goto, None);
        assert_eq!(show.goto_in_flight, None);
    }

    #[test]
    fn same_slide_goto_is_not_skipped_for_manual_sync() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.phase = PresentationPhase::Shown;
        show.status.show_id = 10;
        show.status.current_slide = Some(1);
        show.desired_goto = Some(GotoRequest {
            operation_id: 45,
            show_id: 10,
            slide: 1,
            click: None,
            absolute: false,
        });
        show.poll_goto();
        assert!(
            show.desired_goto.is_none(),
            "GoTo должен быть отправлен в COM, а не пропущен по совпадению номера"
        );
        assert!(
            show.status.error.is_some(),
            "без запущенного моста попытка COM видна как ошибка, а не как успех"
        );
    }

    #[test]
    fn goto_timeout_marks_unconfirmed_without_releasing_com_flight() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() - Duration::from_secs(1),
        });
        show.poll_goto();
        assert!(show.goto_in_flight.is_some());
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("COM-вызов")));
        show.desired_goto = Some(GotoRequest { operation_id: 45, show_id: 10, slide: 6, click: None, absolute: false });
        show.poll_goto();
        assert_eq!(show.goto_in_flight.unwrap().request, request, "новый COM не запускается параллельно");
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.desired_goto.unwrap().slide, 6, "после завершения остаётся только последняя цель");
    }

    #[test]
    fn stale_goto_completion_does_not_change_new_show_status() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.status.operation_id = 200;
        show.goto_in_flight = Some(GotoFlight {
            request_id: 44,
            request: GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false },
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.status.operation_id, 200);
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }

    #[test]
    fn close_of_other_show_does_not_cancel_new_navigation() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.desired_goto = Some(GotoRequest { operation_id: 45, show_id: 20, slide: 6, click: None, absolute: false });
        show.close(9, 10);
        assert_eq!(show.desired_goto.unwrap().show_id, 20);
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }

    #[test]
    fn release_of_a_while_b_is_current_is_delivered_separately() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.finishing = Some(current(1, 10, file("a.pptx", 'a')));
        show.release_finishing();
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 10);
        assert_eq!(released[0].operation_id, 1);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(released[0].file.as_ref().is_some_and(|file| file.name == "a.pptx"));
        assert_eq!(show.current.as_ref().unwrap().show_id, 20, "B остаётся текущей");
        assert!(show.take_released().is_empty(), "событие забирается один раз");
    }

    #[test]
    fn cancelled_queued_b_is_confirmed_while_a_is_still_current() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.queued_open = Some(QueuedOpen {
            operation_id: 2,
            show_id: 20,
            kind: MaterialKind::PowerPoint,
            display_mode: DisplayMode::Native,
            file: file("b.pptx", 'b'),
            resolve: dummy_resolve(),
            pinned: false,
            raster: None,
        });
        show.close(300, 20);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 20);
        assert_eq!(released[0].operation_id, 300);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(show.queued_open.is_none());
        assert_eq!(show.current.as_ref().unwrap().show_id, 10, "A не закрыта отменой B");
    }

    #[test]
    fn rejected_open_b_gets_failed_status_without_replacing_current_a() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.reject_new(500, 20, file("b.pptx", 'b'), "open rejected".into());
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 20);
        assert_eq!(released[0].phase, PresentationPhase::Failed);
        assert!(released[0].error.as_deref().is_some_and(|error| error.contains("rejected")));
        assert_eq!(show.status.show_id, 10, "фактическое состояние A не подменено");
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
    }

    #[test]
    fn close_of_absent_old_show_confirms_absence_without_closing_current_b() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.status.operation_id = 2;
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Shown;
        show.close(901, 10);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 10);
        assert_eq!(released[0].operation_id, 901);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(released[0].file.is_none(), "Idle без FileMeta допустим для известного show_id");
        assert_eq!(show.current.as_ref().unwrap().show_id, 20, "B не закрыта");
        assert_eq!(show.status.show_id, 20, "текущий статус B не перезаписан");
        assert_eq!(show.status.phase, PresentationPhase::Shown);
    }

    #[test]
    fn repeated_close_after_finished_show_returns_idle_without_resources() {
        let mut show = empty_show();
        show.close(700, 10);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.show_id, 10);
        assert_eq!(show.status.operation_id, 700);
        assert!(show.take_released().is_empty());
        assert!(show.current.is_none() && show.finishing.is_none());
    }

    #[test]
    fn common_open_dispatches_supported_formats_once_and_rejects_unimplemented_formats() {
        let (events, _rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
        );
        agent.stop();
        let mut show = empty_show();
        show.open(1, 10, file("deck.pptx", 'a'), &agent);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::PowerPoint);
        let generation = show.com_seq;
        show.open(2, 10, file("deck.pptx", 'a'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Open не создаёт runtime");
        assert_eq!(show.status.phase, PresentationPhase::Preparing, "отправка не является Shown");
        show.open(3, 11, file("document.pdf", 'b'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Pdf);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(4, 11, file("document.pdf", 'b'), &agent);
        assert_eq!(show.com_seq, generation, "повторный PDF Open не создаёт второй runtime");

        show.open(5, 12, file("image.png", 'c'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Image);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(6, 12, file("image.png", 'c'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Image Open не создаёт второй runtime");

        show.open(7, 13, file("clip.mp4", 'd'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Video);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(8, 13, file("clip.mp4", 'd'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Video Open не создаёт второй runtime");

        let mut rejected = empty_show();
        for name in ["sound.mp3", "unknown.exe"] {
            rejected.open(3, 20, file(name, 'b'), &agent);
            assert_eq!(rejected.status.phase, PresentationPhase::Failed, "{name}");
            assert!(rejected.status.error.is_some(), "{name}");
            assert!(rejected.current.is_none() && rejected.finishing.is_none() && rejected.queued_open.is_none());
            assert_eq!(rejected.com_seq, 0, "{name}: runtime не создан");
        }
    }
}


#[cfg(test)]
mod click_target_tests {
    use super::click_target_allowed;

    #[test]
    fn click_count_of_previous_slide_does_not_reject_cross_slide_target() {
        // Слайд без анимаций -> слайд с анимациями.
        assert!(click_target_allowed(Some(1), Some(0), 5, 3));
        // Старый ClickCount больше, чем у нового слайда.
        assert!(click_target_allowed(Some(2), Some(9), 3, 3));
        // На том же слайде фактический диапазон по-прежнему соблюдается.
        assert!(click_target_allowed(Some(2), Some(2), 2, 2));
        assert!(!click_target_allowed(Some(2), Some(2), 2, 3));
        // Неизвестный ClickCount не отклоняет команду до GotoSlide: новый
        // слайд проверяется по своему фактическому количеству в COM worker.
        assert!(click_target_allowed(Some(2), None, 2, 3));
        assert!(click_target_allowed(None, Some(0), 2, 4));
        assert!(!click_target_allowed(Some(2), Some(2), 2, -3));
    }
}

#[cfg(test)]
mod pdf_lifecycle_tests {
    use super::*;

    fn presentation(file: FileMeta) -> AgentPresentation {
        AgentPresentation::new(1, 10, 10, MaterialKind::Pdf, file, true)
    }

    #[test]
    fn pdf_confirmation_requires_current_generation_and_material() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "c".repeat(64), size: 1, name: "a.pdf".into() };
        let current = presentation(file);
        let generation = current.com_gen;
        show.current = Some(current);
        assert!(show.pdf_target_matches(generation));
        assert!(!show.pdf_target_matches(generation + 1));
        let mut current = presentation(FileMeta { sha256: "e".repeat(64), size: 1, name: "c.pdf".into() });
        current.kind = MaterialKind::PowerPoint;
        show.current = Some(current);
        assert!(!show.pdf_target_matches(generation));
        let mut current = presentation(FileMeta { sha256: "d".repeat(64), size: 1, name: "b.pdf".into() });
        current.closing = true;
        show.current = Some(current);
        assert!(!show.pdf_target_matches(1));
    }

    #[test]
    fn close_before_pdf_worker_start_finishes_without_com() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "a".repeat(64), size: 1, name: "a.pdf".into() };
        let mut current = presentation(file.clone());
        current.pinned = false;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none() && show.finishing.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.current_slide, None);
    }

    #[test]
    fn pdf_pin_is_released_only_by_actual_worker_confirmation() {
        let root = std::env::temp_dir().join(format!("presentator_pdf_pin_{}", crate::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root).unwrap()));
        let file = FileMeta { sha256: "a".repeat(64), size: 1, name: "a.pdf".into() };
        let mut show = AgentShow::new(0, Some(cache.clone()));
        assert!(show.pin_file(&file));
        let mut current = presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        current.close_operation = 2;
        let (tx, rx) = channel();
        current.pdf_release = Some(rx);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        show.poll_pdf_release();
        assert!(show.current.is_some());
        assert!(cache.lock().unwrap().is_pinned(&"a".repeat(64)));
        tx.send(()).unwrap();
        show.poll_pdf_release();
        assert!(show.current.is_none());
        assert!(!cache.lock().unwrap().is_pinned(&"a".repeat(64)));
        let _ = std::fs::remove_dir_all(root);
    }

    fn image_presentation(file: FileMeta) -> AgentPresentation {
        AgentPresentation::new(1, 10, 10, MaterialKind::Image, file, true)
    }

    #[test]
    fn close_before_image_worker_start_finishes_without_runtime() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() };
        let mut current = image_presentation(file.clone());
        current.pinned = false;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none() && show.finishing.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

    #[test]
    fn image_pin_is_released_only_by_worker_confirmation() {
        let root = std::env::temp_dir().join(format!("presentator_image_pin_{}", crate::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root).unwrap()));
        let file = FileMeta { sha256: "b".repeat(64), size: 1, name: "photo.png".into() };
        let mut show = AgentShow::new(0, Some(cache.clone()));
        assert!(show.pin_file(&file));
        let mut current = image_presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        current.close_operation = 2;
        let (tx, rx) = channel();
        current.image_release = Some(rx);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        show.poll_image_release();
        assert!(show.current.is_some());
        assert!(cache.lock().unwrap().is_pinned(&"b".repeat(64)));
        tx.send(()).unwrap();
        show.poll_image_release();
        assert!(show.current.is_none());
        assert!(!cache.lock().unwrap().is_pinned(&"b".repeat(64)));
        let _ = std::fs::remove_dir_all(root);
    }

    fn video_presentation(file: FileMeta) -> AgentPresentation {
        AgentPresentation::new(1, 10, 10, MaterialKind::Video, file, true)
    }

    #[test]
    fn close_before_video_worker_start_finishes_without_runtime() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "a".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(file.clone());
        current.pinned = false;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none() && show.finishing.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

    #[test]
    fn video_pin_is_released_only_by_worker_confirmation() {
        let root = std::env::temp_dir().join(format!("presentator_video_pin_{}", crate::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root).unwrap()));
        let file = FileMeta { sha256: "c".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut show = AgentShow::new(0, Some(cache.clone()));
        assert!(show.pin_file(&file));
        let mut current = video_presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        current.close_operation = 2;
        let (tx, rx) = channel();
        current.video_release = Some(rx);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        show.poll_video_release();
        assert!(show.current.is_some());
        assert!(cache.lock().unwrap().is_pinned(&"c".repeat(64)));
        tx.send(()).unwrap();
        show.poll_video_release();
        assert!(show.current.is_none());
        assert!(!cache.lock().unwrap().is_pinned(&"c".repeat(64)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn lost_video_release_is_not_reported_as_closed() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "d".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        let (_tx, rx) = channel();
        drop(_tx);
        current.video_release = Some(rx);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        show.poll_video_release();
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.current.is_some());
        assert!(show.status.error.as_deref().unwrap_or("").contains("видео"));
    }

    #[test]
    fn stage84_agent_show_tracks_video_hwnd_until_release() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "8".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(file.clone());
        current.open_started = true;
        show.current = Some(current);
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, _commands) = agent_video::test_runtime(10, &file.sha256, false);
        show.video = Some(runtime);

        events.send(video::VideoEvent::Window(401)).unwrap();
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(show.current.as_ref().unwrap().hwnd, 401);
        events.send(video::VideoEvent::Stopped).unwrap();
        events.send(video::VideoEvent::Ended).unwrap();
        show.poll_video();
        assert_eq!(show.current.as_ref().unwrap().hwnd, 401);
        events.send(video::VideoEvent::Window(402)).unwrap();
        show.poll_video();
        assert_eq!(show.current.as_ref().unwrap().hwnd, 402, "loop spare обновляет только текущий runtime");

        show.close(2, 10);
        events.send(video::VideoEvent::Closed).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while show.current.is_some() && Instant::now() < deadline {
            show.poll_video_release();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(show.current.is_none(), "фон освобождается после подтверждённого Closed");
    }

    #[test]
    fn video_runtime_commands_and_close_confirmation_are_integrated() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "e".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(file.clone());
        current.open_started = true;
        show.current = Some(current);
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, commands) = agent_video::test_runtime(10, &file.sha256, false);
        show.video = Some(runtime);

        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(show.status.phase, PresentationPhase::Shown);
        show.video_command(agent_video::VideoCommand::Start).unwrap();
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        assert_eq!(show.video_status().unwrap().state, agent_video::VideoRuntimeState::Playing);
        show.video_command(agent_video::VideoCommand::Pause).unwrap();
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        show.poll_video();
        assert_eq!(show.video_status().unwrap().state, agent_video::VideoRuntimeState::Paused);
        show.video_command(agent_video::VideoCommand::SetMuted(true)).unwrap();
        events.send(video::VideoEvent::Mute { desired: true, confirmed: Some(true), error: None }).unwrap();
        show.poll_video();
        assert_eq!(show.video_status().unwrap().muted_confirmed, Some(true));

        show.close(2, 10);
        assert!(show.current.is_some(), "видео удерживается до Closed");
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        events.send(video::VideoEvent::Closed).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while show.current.is_some() && Instant::now() < deadline {
            show.poll_video_release();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        let log = commands.lock().unwrap().clone();
        assert!(log.contains(&"start"));
        assert!(log.contains(&"pause"));
        assert!(log.contains(&"mute"));
        assert!(log.contains(&"close"));
    }

    #[test]
    fn video_finishing_blocks_new_pdf_until_video_closed() {
        let mut show = AgentShow::new(0, None);
        let video_file = FileMeta { sha256: "1".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(video_file.clone());
        current.open_started = true;
        show.current = Some(current);
        show.status.file = Some(video_file);
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, _commands) = agent_video::test_runtime(12, &"1".repeat(64), false);
        show.video = Some(runtime);

        let pdf_file = FileMeta { sha256: "2".repeat(64), size: 2, name: "doc.pdf".into() };
        let (_resolve_tx, resolve_rx) = channel();
        show.begin_open(2, 20, MaterialKind::Pdf, pdf_file.clone(), resolve_rx, true);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Pdf);
        assert_eq!(show.finishing.as_ref().unwrap().kind, MaterialKind::Video);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);

        events.send(video::VideoEvent::Closed).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while show.finishing.is_some() && Instant::now() < deadline {
            show.poll_video_release();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(show.finishing.is_none());
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Pdf);
    }

    #[test]
    fn video_a_to_video_b_waits_for_old_release_and_late_events_are_not_routed() {
        let mut show = AgentShow::new(0, None);
        let file_a = FileMeta { sha256: "3".repeat(64), size: 1, name: "a.mp4".into() };
        let mut current = video_presentation(file_a.clone());
        current.open_started = true;
        show.current = Some(current);
        show.status.file = Some(file_a.clone());
        show.status.phase = PresentationPhase::Shown;
        let (runtime_a, events_a, _commands_a) = agent_video::test_runtime(13, &"3".repeat(64), false);
        show.video = Some(runtime_a);

        let file_b = FileMeta { sha256: "4".repeat(64), size: 1, name: "b.mp4".into() };
        let (_resolve_tx, resolve_rx) = channel();
        show.begin_open(2, 20, MaterialKind::Video, file_b.clone(), resolve_rx, true);
        assert_eq!(show.current.as_ref().unwrap().file.sha256, file_b.sha256);
        assert_eq!(show.finishing.as_ref().unwrap().file.sha256, file_a.sha256);
        // Позднее событие старого runtime не должно попасть в новый: старый
        // runtime уже передан watcher-у освобождения.
        events_a.send(video::VideoEvent::Pos { pos: 9.0, dur: 10.0, playing: true }).unwrap();
        events_a.send(video::VideoEvent::Closed).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while show.finishing.is_some() && Instant::now() < deadline {
            show.poll_video_release();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(show.finishing.is_none());
        assert_eq!(show.current.as_ref().unwrap().file.sha256, file_b.sha256);
        assert_eq!(show.status.show_id, 20);
    }

    #[test]
    #[ignore = "real Windows media engine and AgentShow window; PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
    fn stage641_agent_show_video_runtime_real_engine_prepare_and_close() {
        assert_eq!(
            std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
            Some("I_UNDERSTAND")
        );
        let path = std::env::var_os("TEST_VIDEO").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stage12_video.mp4")
        });
        let mut show = AgentShow::new(0, None);
        let file = FileMeta {
            sha256: "9".repeat(64),
            size: std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(1),
            name: "clip.mp4".into()
        };
        let mut current = video_presentation(file.clone());
        current.path = Some(path);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Preparing;
        show.start_video(10);

        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            show.poll_video();
            if show.video_status().is_some_and(|status| status.state == agent_video::VideoRuntimeState::Ready) {
                break;
            }
            assert!(Instant::now() < deadline, "AgentShow video did not become Ready");
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(show.status.phase, PresentationPhase::Shown);
        show.video_command(agent_video::VideoCommand::Start).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            show.poll_video();
            if show.video_status().is_some_and(|status| status.state == agent_video::VideoRuntimeState::Playing) {
                break;
            }
            assert!(Instant::now() < deadline, "AgentShow video did not start");
            std::thread::sleep(Duration::from_millis(25));
        }
        show.video_command(agent_video::VideoCommand::SetMuted(true)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            show.poll_video();
            if show.video_status().is_some_and(|status| status.muted_confirmed == Some(true)) {
                break;
            }
            assert!(Instant::now() < deadline, "AgentShow video mute not confirmed");
            std::thread::sleep(Duration::from_millis(25));
        }
        show.close(2, 10);
        let deadline = Instant::now() + Duration::from_secs(20);
        while show.current.is_some() && Instant::now() < deadline {
            show.poll_video_release();
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(show.current.is_none(), "AgentShow video was not released");
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

    #[test]
    fn video_shutdown_waits_for_confirmed_closed() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "f".repeat(64), size: 1, name: "clip.mp4".into() };
        let mut current = video_presentation(file.clone());
        current.open_started = true;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, _commands) = agent_video::test_runtime(11, &"f".repeat(64), false);
        show.video = Some(runtime);
        let done = show.stop_async().expect("shutdown must wait for video");
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        events.send(video::VideoEvent::Closed).unwrap();
        assert!(done.recv_timeout(Duration::from_secs(2)).is_ok());
        assert!(show.current.is_some(), "shutdown не выдаёт ложный Idle до освобождения");
        assert_eq!(show.status.phase, PresentationPhase::Closing);
    }

    #[test]
    fn missing_image_runtime_on_close_finishes_instead_of_sticking() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "c".repeat(64), size: 1, name: "photo.png".into() };
        let mut current = image_presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        show.stop_current_image();
        assert!(show.current.is_none(), "Close без ImageRuntime не должен оставлять Closing");
    }

    #[test]
    fn image_confirmation_requires_current_generation() {
        let mut show = AgentShow::new(0, None);
        let current = image_presentation(FileMeta { sha256: "d".repeat(64), size: 1, name: "photo.png".into() });
        let generation = current.com_gen;
        show.current = Some(current);
        assert!(show.image_target_matches(generation));
        assert!(!show.image_target_matches(generation + 1));
    }

    #[test]
    fn missing_pdf_runtime_on_close_finishes_instead_of_sticking_in_closing() {
        let mut show = AgentShow::new(0, None);
        let file = FileMeta { sha256: "f".repeat(64), size: 1, name: "f.pdf".into() };
        let mut current = presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        assert!(show.pdf.is_none());
        show.stop_current_pdf();
        assert!(show.current.is_none(), "Close без runtime не должен оставлять вечный Closing");
        assert!(show.finishing.is_none());
    }

    #[test]
    fn disconnected_pdf_release_channel_is_not_proof_of_resource_release() {
        let root = std::env::temp_dir().join(format!("presentator_pdf_pin_lost_{}", crate::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root).unwrap()));
        let file = FileMeta { sha256: "b".repeat(64), size: 1, name: "b.pdf".into() };
        let mut show = AgentShow::new(0, Some(cache.clone()));
        show.pin_file(&file);
        let mut current = presentation(file.clone());
        current.open_started = true;
        current.closing = true;
        let (tx, rx) = channel();
        current.pdf_release = Some(rx);
        show.current = Some(current);
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Closing;
        drop(tx);
        show.poll_pdf_release();
        assert!(show.current.is_some(), "Disconnected не освобождает PDF");
        assert!(cache.lock().unwrap().is_pinned(&"b".repeat(64)));
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn preparing_image_image_and_image_pdf_replacements_keep_single_current() {
        let mut show = AgentShow::new(0, None);
        for (operation, show_id, name) in [
            (1, 10, "a.png"),
            (2, 11, "b.png"),
            (3, 12, "deck.pdf"),
            (4, 13, "a.png"),
        ] {
            let file = FileMeta { sha256: format!("{:064x}", operation), size: 1, name: name.into() };
            let kind = MaterialKind::from_name(name).unwrap();
            let (_tx, rx) = channel();
            show.begin_open(operation, show_id, kind, file, rx, false);
            assert_eq!(show.current.as_ref().unwrap().kind, kind);
            assert!(show.finishing.is_none(), "без запущенного runtime освобождать нечего");
        }
    }

    #[test]
    fn preparing_pdf_pdf_and_pdf_powerpoint_replacements_keep_single_current() {
        let mut show = AgentShow::new(0, None);
        for (operation, show_id, name) in [
            (1, 10, "a.pdf"),
            (2, 11, "b.pdf"),
            (3, 12, "deck.pptx"),
            (4, 13, "a.pdf"),
        ] {
            let file = FileMeta { sha256: format!("{:064x}", operation), size: 1, name: name.into() };
            let kind = MaterialKind::from_name(name).unwrap();
            let (_tx, rx) = channel();
            show.begin_open(operation, show_id, kind, file, rx, false);
            assert_eq!(show.current.as_ref().unwrap().kind, kind);
            assert!(show.finishing.is_none(), "пока worker не запущен, старому показу нечего удерживать");
        }
    }
}

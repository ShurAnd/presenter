use crate::*;
use super::native_stage;
#[path = "players/mod.rs"]
mod players;
use presentator_core::interactive::{InteractiveTrigger, MediaIdentity, TriggerIdentity};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use fleet::AgentHandle;
use material::{DisplayMode, MaterialKind};
use fleet::protocol::{
    ChairmanAuthorityAck, ChairmanAuthorityState, ChairmanInputMode, ChairmanNavigationEvent, ChairmanVideoCommand,
    ChairmanMediaCommand, InteractiveAction, InteractiveIntent, InteractiveIntentAck, InteractiveIntentOutcome,
    ChairmanVideoControl, FileMeta, MediaControl, MediaObjectStatus, MediaPlaybackState,
    PresentationCommand, PresentationFocus, PresentationPhase, PresentationStatus, SceneKind,
    SceneState,
};
use fleet::raster::{RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};
use presentator_engine_api::{
    EmbeddedMediaControl, EngineGeneration, EngineKind, PlaybackPosition, PlayerApply, PlayerCommand, PlayerEvent,
    PlayerEventKind, PlayerIdentity, PlayerOpen, PlayerOperationKind, PlayerRequest, PlayerScope,
    PlayerSlot, PlayerSlotPolicy, PlayerStartDecision,
};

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
const MAX_EXPLICIT_INTENTS: usize = 32;
const MAX_RELEASE_BACKLOG: usize = 64;
const AGENT_SHOW_EVENT_QUEUE: usize = 128;
const AGENT_SHOW_COMPLETION_QUEUE: usize = 64;
const AGENT_SHOW_CHAIRMAN_QUEUE: usize = 32;
const AGENT_SHOW_TERMINAL_GENERATIONS: usize = 4;
const AGENT_SHOW_ESC_QUEUE: usize = 4;
const EXPLICIT_INTENT_ACK_TIMEOUT: Duration = Duration::from_secs(5);
const EXPLICIT_INPUT_PREPARE_TIMEOUT: Duration = Duration::from_secs(2);

/// После неудачного запуска сцена остаётся только если она уже была показана
/// (или её удерживает сцена/председатель). Иначе фон не выдумываем: основное
/// окно Agent должно вернуться.
fn keep_background_after_failure(keep_stage: bool, scene: bool, stage_ready: bool) -> bool {
    keep_stage || scene || stage_ready
}

#[derive(Default)]
struct PptObservationQueue {
    events: VecDeque<(u64, ppt::PptEvent)>,
}

impl PptObservationQueue {
    fn push(&mut self, generation: u64, event: ppt::PptEvent) {
        let metrics = presentator_diagnostics::queue::register(
            "agent.show.ppt.observations",
            AGENT_SHOW_EVENT_QUEUE,
        );
        if self.events.len() >= AGENT_SHOW_EVENT_QUEUE {
            self.events.pop_front();
            metrics.dequeued();
            metrics.coalesced();
        }
        self.events.push_back((generation, event));
        metrics.enqueued();
    }

    fn pop(&mut self) -> Option<(u64, ppt::PptEvent)> {
        let event = self.events.pop_front();
        if event.is_some() {
            presentator_diagnostics::queue::register(
                "agent.show.ppt.observations",
                AGENT_SHOW_EVENT_QUEUE,
            )
            .dequeued();
        }
        event
    }
}

#[derive(Default)]
struct PptEventOverflow {
    generations: BTreeSet<u64>,
    all_generations: bool,
}

impl PptEventOverflow {
    fn record(&mut self, generation: u64) {
        if self.all_generations {
            return;
        }
        if self.generations.len() >= AGENT_SHOW_TERMINAL_GENERATIONS
            && !self.generations.contains(&generation)
        {
            self.generations.clear();
            self.all_generations = true;
            return;
        }
        self.generations.insert(generation);
    }

    fn applies_to(&self, generation: u64) -> bool {
        self.all_generations || self.generations.contains(&generation)
    }
}

#[derive(Default)]
struct PptTerminalMailbox {
    events: BTreeMap<u64, ppt::PptEvent>,
    overflow: PptEventOverflow,
}

impl PptTerminalMailbox {
    fn push(&mut self, generation: u64, event: ppt::PptEvent) {
        let metrics = presentator_diagnostics::queue::register(
            "agent.show.ppt.terminal",
            AGENT_SHOW_TERMINAL_GENERATIONS,
        );
        if let Some(previous) = self.events.get_mut(&generation) {
            if matches!(previous, ppt::PptEvent::Closed) {
                metrics.coalesced();
                return;
            }
            *previous = event;
            metrics.coalesced();
            return;
        }
        if self.events.len() >= AGENT_SHOW_TERMINAL_GENERATIONS {
            self.overflow.record(generation);
            metrics.dropped();
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] TERMINAL_MAILBOX_UNCONFIRMED generation={generation}"
            );
            return;
        }
        self.events.insert(generation, event);
        metrics.enqueued();
    }

    fn drain(&mut self) -> (BTreeMap<u64, ppt::PptEvent>, PptEventOverflow) {
        let metrics = presentator_diagnostics::queue::register(
            "agent.show.ppt.terminal",
            AGENT_SHOW_TERMINAL_GENERATIONS,
        );
        for _ in 0..self.events.len() {
            metrics.dequeued();
        }
        (
            std::mem::take(&mut self.events),
            std::mem::take(&mut self.overflow),
        )
    }
}

fn ppt_event_is_terminal(event: &ppt::PptEvent) -> bool {
    matches!(
        event,
        ppt::PptEvent::Ended
            | ppt::PptEvent::Closed
            | ppt::PptEvent::CloseFailed(_)
            | ppt::PptEvent::Error(_)
    )
}

fn ppt_event_is_completion(event: &ppt::PptEvent) -> bool {
    matches!(
        event,
        ppt::PptEvent::Ready(..)
            | ppt::PptEvent::WindowChanged { .. }
            | ppt::PptEvent::MediaCompleted { .. }
            | ppt::PptEvent::ActivateCompleted { .. }
            | ppt::PptEvent::VisibilityConfirmed { .. }
            | ppt::PptEvent::GotoCompleted { .. }
            | ppt::PptEvent::NextCompleted { .. }
            | ppt::PptEvent::NativeActionCompleted { .. }
            | ppt::PptEvent::NativeTriggerCompleted { .. }
            | ppt::PptEvent::AnimationMetadata { .. }
            | ppt::PptEvent::PreviewOpened { .. }
            | ppt::PptEvent::PreviewExported { .. }
            | ppt::PptEvent::PreviewClosed { .. }
    )
}

#[derive(Clone, Debug)]
struct PendingInteractiveIntent {
    intent: InteractiveIntent,
    queued_at: Instant,
    sent_at: Option<Instant>,
}

fn next_interactive_intent_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_micros() as u64)
        .unwrap_or(1);
    NEXT.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        .max(now)
}

fn resolve_native_trigger(
    analysis: &crate::materials::pptx_analysis::PptxAnalysis,
    material_sha256: &str,
    identity: &TriggerIdentity,
) -> Result<InteractiveTrigger, String> {
    if analysis
        .slide_animation(identity.slide_number)
        .is_some_and(|slide| slide.has_automatic)
    {
        return Err("Native trigger на слайде с automatic animations не поддерживается".into());
    }
    let mut matches = analysis.interactive_triggers.iter().filter_map(|trigger| {
        let mut trigger = trigger.clone();
        trigger.id.bind_material(material_sha256);
        (trigger.id == *identity).then_some(trigger)
    });
    let trigger = matches
        .next()
        .ok_or_else(|| "TriggerIdentity отсутствует в локальном PPTX analysis Agent".to_string())?;
    if matches.next().is_some() {
        return Err("TriggerIdentity неоднозначна в локальном PPTX analysis Agent".into());
    }
    Ok(trigger)
}

fn resolve_native_media(
    analysis: &crate::materials::pptx_analysis::PptxAnalysis,
    material_sha256: &str,
    identity: &MediaIdentity,
) -> Option<presentator_core::interactive::EmbeddedMedia> {
    let mut matches = analysis.embedded_media.iter().filter_map(|media| {
        let mut media = media.clone();
        media.id.bind_material(material_sha256);
        (media.id == *identity).then_some(media)
    });
    let media = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(media)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AgentNativeActionFlight {
    request_id: u64,
    operation_id: u64,
    show_id: u64,
    deadline: Instant,
    trigger: Option<TriggerIdentity>,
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
    pse_recovery_attempted: bool,
    closing: bool,
    close_posted: bool,
    close_operation: u64,
    close_requested_at: Option<Instant>,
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
    /// Identity созданного ресурса не зависит от последующих reconnect.
    player: Option<PlayerIdentity>,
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
            pse_recovery_attempted: false,
            closing: false,
            close_posted: false,
            close_operation: 0,
            close_requested_at: None,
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
            player: None,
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
/// `PlayerSlot.queued` выбирает актуальный intent; эта запись только хранит
/// platform-контекст строго для той же identity.
struct QueuedOpen {
    identity: PlayerIdentity,
    com_gen: u64,
    operation_id: u64,
    show_id: u64,
    kind: MaterialKind,
    display_mode: DisplayMode,
    file: FileMeta,
    resolve: Receiver<Result<PathBuf, String>>,
    pinned: bool,
    raster: Option<RasterOpenSpec>,
}

/// Временный владелец pin до передачи в current/queued. Любой ранний выход
/// снимает только pin отклонённой операции, не затрагивая действующий player.
struct OpenPinGuard {
    cache: Option<fleet::transfer::SharedCache>,
    sha256: String,
    pinned: bool,
    armed: bool,
}

impl OpenPinGuard {
    fn new(cache: Option<fleet::transfer::SharedCache>, file: &FileMeta, pinned: bool) -> Self {
        let armed = pinned && cache.is_some();
        Self { cache, sha256: file.sha256.clone(), pinned, armed }
    }

    fn keep(mut self) -> bool {
        self.armed = false;
        self.pinned
    }
}

impl Drop for OpenPinGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(cache) = &self.cache {
            let mut cache = cache.lock().unwrap_or_else(|error| error.into_inner());
            cache.unpin(&self.sha256);
        }
    }
}

#[derive(Clone, Debug)]
struct ForceResetWait {
    session_id: u64,
    session_epoch: u64,
    show_id: u64,
    generation: Option<u64>,
    operation_ids: Vec<u64>,
    deadline: Instant,
}

const MAX_FORCE_RESET_SCOPES: usize = 16;
const MAX_FORCE_RESET_WAITERS: usize = 16;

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
const MAX_NATIVE_ACTION_SEQUENCE: usize = 32;
const NATIVE_ACTION_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);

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

    fn remove_show(&mut self, show_id: u64) {
        self.queue.retain(|request| request.show_id != show_id);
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

#[cfg(test)]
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
    let show_id = current
        .map(|current| current.show_id)
        .or_else(|| finishing.map(|finishing| finishing.show_id))
        .or_else(|| queued.map(|queued| queued.show_id))
        .unwrap_or(1);
    open_decision_mode(
        current,
        finishing,
        queued,
        operation_id,
        show_id,
        DisplayMode::Native,
        file,
        stopping,
    )
}

#[cfg(test)]
fn open_decision_mode(
    current: Option<&AgentPresentation>,
    finishing: Option<&AgentPresentation>,
    queued: Option<&QueuedOpen>,
    operation_id: u64,
    show_id: u64,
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
            if current.show_id == show_id && same_request(&current.file, current.display_mode) {
                return OpenDecision::Existing;
            }
            return OpenDecision::Queue;
        }
        if current.show_id == show_id && same_request(&current.file, current.display_mode) {
            return OpenDecision::Existing;
        }
        if same_request(&current.file, current.display_mode) {
            return OpenDecision::Conflict;
        }
        return OpenDecision::Start;
    }
    if let Some(finishing) = finishing {
        if finishing.show_id == show_id
            && finishing.operation_id == operation_id
            && same_request(&finishing.file, finishing.display_mode)
        {
            return OpenDecision::Existing;
        }
        return OpenDecision::Queue;
    }
    if let Some(queued) = queued {
        if queued.show_id == show_id && same_request(&queued.file, queued.display_mode) {
            return OpenDecision::Existing;
        }
        if same_request(&queued.file, queued.display_mode) {
            return OpenDecision::Conflict;
        }
        return OpenDecision::Queue;
    }
    OpenDecision::Start
}

fn operation_precedes_force_reset(operation_id: u64, reset_floor: u64) -> bool {
    operation_id != 0 && operation_id < reset_floor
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
    pse: std::sync::Arc<super::pse::PseBridge>,
    pse_preparing: Option<(u64, FileMeta, bool, Receiver<Result<PathBuf, String>>)>,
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
    observations: std::sync::Arc<std::sync::Mutex<PptObservationQueue>>,
    completion_rx: Receiver<(u64, ppt::PptEvent)>,
    terminal_events: std::sync::Arc<std::sync::Mutex<PptTerminalMailbox>>,
    completion_overflow: std::sync::Arc<std::sync::Mutex<PptEventOverflow>>,
    chairman_rx: Receiver<ppt::NavAction>,
    chairman_input_failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    esc_fallback: std::sync::Arc<std::sync::atomic::AtomicBool>,
    esc_rx: Receiver<()>,
    cache: Option<fleet::transfer::SharedCache>,
    current: Option<AgentPresentation>,
    /// Предыдущий показ, который ещё не подтвердил освобождение ресурсов.
    finishing: Option<AgentPresentation>,
    players: PlayerSlot,
    queued_open: Option<QueuedOpen>,
    force_resets: Vec<ForceResetWait>,
    force_reset_floor: u64,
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
    last_command_epoch: u64,
    session_changed_at: Option<Instant>,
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
    /// Ограниченная FIFO подтверждений прямых Native-действий.
    native_action_inflight: std::collections::VecDeque<AgentNativeActionFlight>,
    status: PresentationStatus,
    dirty: bool,
    stopping: bool,
    stage_visible: bool,
    stage_sent: bool,
    stage_top: Option<bool>,
    bg: Option<crate::engines::image::frame::AgentBackground>,
    native_stage: native_stage::NativeStage,
    bg_shown: bool,
    bg_tx: std::sync::mpsc::SyncSender<Result<background::Frames, String>>,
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
    chairman_ack_input_mode: ChairmanInputMode,
    explicit_input_enabled: bool,
    chairman_input_mode: ChairmanInputMode,
    chairman_explicit_since: Option<Instant>,
    explicit_capture_latched: bool,
    interactive_sequence: u64,
    interactive_pending: VecDeque<PendingInteractiveIntent>,
    interactive_last_ack: Option<InteractiveIntentAck>,
    pse_media_pending: VecDeque<ChairmanMediaCommand>,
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
    animation_analysis: Option<std::sync::Arc<crate::materials::pptx_analysis::PptxAnalysis>>,
    animation_analysis_rx: Option<Receiver<(String, Result<crate::materials::pptx_analysis::PptxAnalysis, String>)>>,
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

fn push_bounded_release(releases: &mut Vec<PresentationStatus>, status: PresentationStatus) {
    if let Some(existing) = releases.iter_mut().find(|existing| {
        existing.session_id == status.session_id
            && existing.operation_id == status.operation_id
            && existing.show_id == status.show_id
    }) {
        *existing = status;
        presentator_diagnostics::queue::register("agent.show.releases", MAX_RELEASE_BACKLOG)
            .coalesced();
        return;
    }
    let metrics = presentator_diagnostics::queue::register(
        "agent.show.releases",
        MAX_RELEASE_BACKLOG,
    );
    let mut unconfirmed = 0usize;
    while releases.len() >= MAX_RELEASE_BACKLOG {
        let aggregate = releases.first().is_some_and(|status| {
            status.operation_id == 0
                && status.show_id == 0
                && status.error.as_deref().is_some_and(|error| error.starts_with("release backlog unconfirmed"))
        });
        if aggregate {
            releases.remove(1);
        } else {
            releases.remove(0);
            releases.insert(0, PresentationStatus {
                phase: PresentationPhase::Failed,
                confirmed: false,
                error: Some("release backlog unconfirmed".into()),
                ..PresentationStatus::idle()
            });
        }
        unconfirmed += 1;
        metrics.dropped();
    }
    if unconfirmed > 0 {
        releases[0].error = Some(format!(
            "release backlog unconfirmed count={unconfirmed}; требуется reconciliation ресурсов"
        ));
        presentator_diagnostics::jlog_critical!(
            "[AgentShow] RELEASE_BACKLOG_UNCONFIRMED count={unconfirmed}"
        );
    }
    releases.push(status);
    metrics.enqueued();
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
            let identity = Self::queued_identity(&queued, operation_id);
            self.players.close(&identity);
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
            || !self.native_stage.is_painted()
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
    /// проверки точного Native/PSE runtime и установки базовой позиции.
    pub(crate) fn set_explicit_input_enabled(&mut self, enabled: bool) {
        self.explicit_input_enabled = enabled;
    }

    fn cancel_interactive_intents(&mut self, reason: &str) {
        let cancelled = std::mem::take(&mut self.interactive_pending);
        for pending in cancelled {
            jlog!(
                "[AgentShow] INTERACTIVE_INTENT_UNCONFIRMED intent={} source_seq={} reason={reason}",
                pending.intent.intent_id,
                pending.intent.source_sequence
            );
        }
    }

    pub(crate) fn apply_chairman_update(
        &mut self,
        receipt: u64,
        authority: Option<ChairmanAuthorityState>
    ) {
        if receipt == self.chairman_receipt {
            return;
        }
        jlog!(
            "[AgentShow] CHAIRMAN_RECEIPT receipt={receipt} previous={} epoch={:?} present={} capture={}",
            self.chairman_receipt,
            authority.as_ref().map(|state| state.authority_epoch),
            authority.is_some(),
            self.explicit_capture_latched
        );
        self.chairman_receipt = receipt;
        if authority.is_some() && self.chairman_authority == authority {
            // Повторная доставка того же поколения: сохраняем базовую позицию
            // и ещё не отправленный самостоятельный переход, но подтверждаем
            // получение заново.
            let state = authority.expect("checked");
            if self.chairman_explicit_since.is_some() {
                return;
            }
            self.chairman_ack_input_mode = self.chairman_input_mode;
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
                self.chairman_input_mode = ChairmanInputMode::Observation;
                self.explicit_capture_latched = false;
                self.chairman_explicit_since = None;
                self.cancel_interactive_intents("native runtime identity changed");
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
        self.chairman_input_mode = ChairmanInputMode::Observation;
        self.chairman_ack_input_mode = ChairmanInputMode::Observation;
        self.chairman_explicit_since = None;
        self.explicit_capture_latched = false;
        self.cancel_interactive_intents("authority changed");
        self.chairman_video_sequence = 0;
        self.chairman_media_sequence = 0;
        match authority {
            None => {
                ppt::grab_chairman_navigation(false);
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
                    let is_pse = self.current.as_ref().is_some_and(|current| {
                        current.display_mode == DisplayMode::Pse
                    });
                    let slide = (!is_video).then_some(self.status.current_slide).flatten();
                    self.chairman_baseline = slide;
                    self.chairman_baseline_click = self.status.click_index;
                    self.chairman_authority = Some(state.clone());
                    self.pse.set_authority(state.authority_epoch);
                    if is_pse {
                        self.chairman_input_mode = ChairmanInputMode::Explicit;
                        self.chairman_ack_input_mode = ChairmanInputMode::Explicit;
                        self.chairman_ack = Some(ChairmanAuthorityAck {
                            state: Some(state),
                            applied: true,
                            slide,
                            sequence: 0,
                            error: None,
                        });
                    } else if !is_video && self.explicit_input_enabled {
                        self.chairman_explicit_since = Some(Instant::now());
                        self.explicit_capture_latched = true;
                        ppt::grab_chairman_navigation(true);
                        jlog!(
                            "[AgentShow] CHAIRMAN_INPUT_PREPARING show={} epoch={} route=register_hotkey",
                            state.show_id,
                            state.authority_epoch
                        );
                    } else {
                        self.chairman_ack_input_mode = ChairmanInputMode::Observation;
                        self.chairman_ack = Some(ChairmanAuthorityAck {
                            state: Some(state),
                            applied: true,
                            slide,
                            sequence: 0,
                            error: None
                        });
                    }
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
        self.pse.set_authority(0);
        self.chairman_authority = None;
        self.chairman_baseline = None;
        self.chairman_baseline_click = None;
        self.chairman_sequence = 0;
        self.chairman_suppress_slide = None;
        self.chairman_last_goto = 0;
        self.chairman_pending = None;
        self.chairman_input_mode = ChairmanInputMode::Observation;
        self.chairman_explicit_since = None;
        self.explicit_capture_latched = false;
        ppt::grab_chairman_navigation(false);
        self.cancel_interactive_intents("fleet session unavailable");
        self.chairman_ack = None;
        self.chairman_receipt = 0;
        self.chairman_video_sequence = 0;
        self.chairman_media_sequence = 0;
    }

    pub(crate) fn take_chairman_ack(&mut self) -> Option<ChairmanAuthorityAck> {
        self.chairman_ack.take()
    }

    pub(crate) fn take_chairman_ack_with_mode(
        &mut self,
    ) -> Option<(ChairmanAuthorityAck, ChairmanInputMode)> {
        self.take_chairman_ack()
            .map(|ack| (ack, self.chairman_ack_input_mode))
    }

    pub(crate) fn chairman_input_status(&self) -> String {
        if self.chairman_input_mode == ChairmanInputMode::Explicit
            && self.chairman_authority.is_some()
        {
            "explicit".into()
        } else if self.chairman_explicit_since.is_some() {
            "preparing".into()
        } else if self.explicit_capture_latched && self.chairman_authority.is_none() {
            "unavailable".into()
        } else {
            "observation".into()
        }
    }

    pub(crate) fn interactive_pending_count(&self) -> usize {
        self.interactive_pending.len()
    }

    pub(crate) fn interactive_last_result(&self) -> Option<String> {
        self.interactive_last_ack.as_ref().map(|ack| {
            format!(
                "{}:{}:{:?}",
                ack.intent_id, ack.controller_sequence, ack.outcome
            )
        })
    }

    pub(crate) fn chairman_authority(&self) -> Option<ChairmanAuthorityState> {
        self.chairman_authority.clone()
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

    fn poll_chairman_input(&mut self) {
        let Some(since) = self.chairman_explicit_since else { return };
        let Some(authority) = self.chairman_authority.clone() else {
            self.chairman_explicit_since = None;
            return;
        };
        if !self.chairman_runtime_matches(&authority) {
            self.chairman_explicit_since = None;
            return;
        }
        if !ppt::chairman_navigation_foreground() {
            // Пока оператор работает в Controller, захват глобальных клавиш
            // не запрашивается. Registration timeout отсчитывается только после
            // активации именно текущего Native show.
            self.chairman_explicit_since = Some(Instant::now());
            return;
        }
        if ppt::chairman_navigation_ready() {
            self.chairman_input_mode = ChairmanInputMode::Explicit;
            self.chairman_ack_input_mode = ChairmanInputMode::Explicit;
            self.chairman_explicit_since = None;
            self.chairman_ack = Some(ChairmanAuthorityAck {
                state: Some(authority.clone()),
                applied: true,
                slide: self.chairman_ack_slide(),
                sequence: self.chairman_sequence,
                error: None,
            });
            jlog!(
                "[AgentShow] CHAIRMAN_INPUT_READY show={} epoch={} mode=explicit keys=right,left,pagedown,pageup",
                authority.show_id,
                authority.authority_epoch
            );
        } else if since.elapsed() >= EXPLICIT_INPUT_PREPARE_TIMEOUT {
            self.chairman_input_mode = ChairmanInputMode::Observation;
            self.chairman_ack_input_mode = ChairmanInputMode::Observation;
            self.chairman_explicit_since = None;
            self.explicit_capture_latched = false;
            ppt::grab_chairman_navigation(false);
            self.chairman_ack = Some(ChairmanAuthorityAck {
                state: Some(authority.clone()),
                applied: true,
                slide: self.chairman_ack_slide(),
                sequence: self.chairman_sequence,
                error: Some("explicit input hotkeys недоступны; observation fallback".into()),
            });
            jlog!(
                "[AgentShow] CHAIRMAN_INPUT_FALLBACK show={} epoch={} reason=hotkey_registration_timeout",
                authority.show_id,
                authority.authority_epoch
            );
        }
    }

    pub(crate) fn queue_chairman_action(&mut self, action: InteractiveAction) {
        if self.chairman_input_mode != ChairmanInputMode::Explicit {
            jlog!("[AgentShow] INTERACTIVE_INPUT_UNAVAILABLE reason=authority_or_controller_offline");
            return;
        }
        let Some(authority) = self.chairman_authority.clone() else { return };
        if self.last_command_session == 0
            || !self.chairman_runtime_matches(&authority)
            || self.current.as_ref().is_none_or(|current| {
                current.kind != MaterialKind::PowerPoint
                    || !matches!(current.display_mode, DisplayMode::Native | DisplayMode::Pse)
            })
        {
            jlog!("[AgentShow] INTERACTIVE_INPUT_REJECTED reason=runtime_identity");
            return;
        }
        if self.interactive_pending.len() >= MAX_EXPLICIT_INTENTS {
            jlog!(
                "[AgentShow] INTERACTIVE_INTENT_BUSY source_seq={} limit={MAX_EXPLICIT_INTENTS}",
                self.interactive_sequence.saturating_add(1)
            );
            return;
        }
        self.interactive_sequence = self.interactive_sequence.saturating_add(1).max(1);
        let intent = InteractiveIntent {
            intent_id: next_interactive_intent_id(),
            source_sequence: self.interactive_sequence,
            session_id: self.last_command_session,
            show_id: authority.show_id,
            presentation_sha256: authority.presentation_sha256,
            authority_epoch: authority.authority_epoch,
            action: action.clone(),
        };
        jlog!(
            "[AgentShow] INTERACTIVE_INTENT_QUEUED intent={} source_seq={} action={action:?} pending={}",
            intent.intent_id,
            intent.source_sequence,
            self.interactive_pending.len() + 1
        );
        self.interactive_pending.push_back(PendingInteractiveIntent {
            intent,
            queued_at: Instant::now(),
            sent_at: None,
        });
    }

    fn queue_chairman_explicit_action(&mut self, action: ppt::NavAction) {
        self.queue_chairman_action(match action {
            ppt::NavAction::Next => InteractiveAction::Next,
            ppt::NavAction::Previous => InteractiveAction::Previous,
        });
    }

    pub(crate) fn next_interactive_intent(&self) -> Option<InteractiveIntent> {
        self.interactive_pending
            .iter()
            .find(|pending| pending.sent_at.is_none())
            .map(|pending| pending.intent.clone())
    }

    pub(crate) fn confirm_interactive_intent_sent(&mut self, intent_id: u64) {
        if let Some(pending) = self
            .interactive_pending
            .iter_mut()
            .find(|pending| pending.intent.intent_id == intent_id)
        {
            pending.sent_at = Some(Instant::now());
        }
    }

    pub(crate) fn apply_interactive_ack(&mut self, ack: InteractiveIntentAck) {
        let Some(index) = self
            .interactive_pending
            .iter()
            .position(|pending| pending.intent.intent_id == ack.intent_id)
        else {
            jlog!(
                "[AgentShow] INTERACTIVE_ACK_LATE intent={} outcome={:?}",
                ack.intent_id,
                ack.outcome
            );
            return;
        };
        let matches = self.interactive_pending[index].intent.source_sequence == ack.source_sequence
            && self.interactive_pending[index].intent.show_id == ack.show_id
            && self.interactive_pending[index].intent.authority_epoch == ack.authority_epoch;
        if !matches {
            return;
        }
        self.interactive_pending.remove(index);
        jlog!(
            "[AgentShow] INTERACTIVE_ACK intent={} source_seq={} controller_seq={} target_revision={} operation={:?} outcome={:?} reason={:?}",
            ack.intent_id,
            ack.source_sequence,
            ack.controller_sequence,
            ack.target_revision,
            ack.operation_id,
            ack.outcome,
            ack.reason
        );
        self.interactive_last_ack = Some(ack);
    }

    fn expire_interactive_intents(&mut self, now: Instant) {
        let mut expired_intents = Vec::new();
        self.interactive_pending.retain(|pending| {
            let age = pending.sent_at.unwrap_or(pending.queued_at);
            let is_expired = now.saturating_duration_since(age) >= EXPLICIT_INTENT_ACK_TIMEOUT;
            if is_expired {
                expired_intents.push(pending.intent.clone());
            }
            !is_expired
        });
        for intent in expired_intents {
            jlog!(
                "[AgentShow] INTERACTIVE_INTENT_UNCONFIRMED intent={} source_seq={} reason=ack_timeout",
                intent.intent_id,
                intent.source_sequence
            );
            self.interactive_last_ack = Some(InteractiveIntentAck {
                intent_id: intent.intent_id,
                source_sequence: intent.source_sequence,
                show_id: intent.show_id,
                authority_epoch: intent.authority_epoch,
                controller_sequence: 0,
                target_revision: 0,
                operation_id: None,
                outcome: InteractiveIntentOutcome::Unconfirmed,
                reason: Some("ACK не получен; relative action не повторяется".into()),
            });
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
            matches!(current.display_mode, DisplayMode::Native | DisplayMode::Pse)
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
    /// если Native/PSE runtime и список медиа подтверждены.
    pub(crate) fn chairman_media_ready(&self) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.kind == MaterialKind::PowerPoint
                && matches!(current.display_mode, DisplayMode::Native | DisplayMode::Pse)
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
        if self.chairman_explicit_since.is_some() {
            self.chairman_baseline = Some(current);
            self.chairman_baseline_click = self.status.click_index;
            return;
        }
        if self.desired_goto.is_some()
            || self.goto_in_flight.is_some()
            || !self.native_action_inflight.is_empty()
        {
            // COM observation не сообщает источник изменения. В окне Controller
            // operation нельзя отличить ожидаемый ACK от одновременного ввода;
            // подавление предотвращает echo, а такой одновременный ввод остаётся
            // документированным ограничением Protocol 4.
            let click = self.status.click_index;
            if self.chairman_baseline != Some(current)
                || self.chairman_baseline_click != click
            {
                jlog!(
                    "[AgentShow] CHAIRMAN_OBSERVATION_SUPPRESSED slide={current} click={click:?} cause=controller_operation_ambiguous"
                );
            }
            self.chairman_baseline = Some(current);
            self.chairman_baseline_click = click;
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
        Self::new_with_pse(
            main_hwnd,
            cache,
            super::pse::PseBridge::new(next_interactive_intent_id()),
        )
    }

    pub(crate) fn new_with_pse(
        main_hwnd: isize,
        cache: Option<fleet::transfer::SharedCache>,
        pse: std::sync::Arc<super::pse::PseBridge>,
    ) -> Self {
        let observations = std::sync::Arc::new(std::sync::Mutex::new(
            PptObservationQueue::default(),
        ));
        let (completion_tx, completion_rx) =
            std::sync::mpsc::sync_channel(AGENT_SHOW_COMPLETION_QUEUE);
        let (chairman_tx, chairman_rx) =
            std::sync::mpsc::sync_channel(AGENT_SHOW_CHAIRMAN_QUEUE);
        let (esc_tx, esc_rx) = std::sync::mpsc::sync_channel(AGENT_SHOW_ESC_QUEUE);
        let terminal_events = std::sync::Arc::new(std::sync::Mutex::new(
            PptTerminalMailbox::default(),
        ));
        let completion_overflow = std::sync::Arc::new(std::sync::Mutex::new(
            PptEventOverflow::default(),
        ));
        let chairman_input_failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let esc_fallback = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let host_terminal = terminal_events.clone();
        let host_overflow = completion_overflow.clone();
        let host_observations = observations.clone();
        let host = ppt::Host::new(move |gen, event| {
            if ppt_event_is_terminal(&event) {
                host_terminal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(gen, event);
            } else if ppt_event_is_completion(&event) {
                let metrics = presentator_diagnostics::queue::register(
                    "agent.show.ppt.completions",
                    AGENT_SHOW_COMPLETION_QUEUE,
                );
                match completion_tx.try_send((gen, event)) {
                    Ok(()) => metrics.enqueued(),
                    Err(_) => {
                        host_overflow
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .record(gen);
                        metrics.dropped();
                        presentator_diagnostics::jlog_critical!(
                            "[AgentShow] COMPLETION_QUEUE_UNCONFIRMED generation={gen}"
                        );
                    }
                }
            } else {
                host_observations
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(gen, event);
            }
        });
        let esc_overflow = esc_fallback.clone();
        ppt::install_esc_hook(move || {
            if esc_tx.try_send(()).is_err() {
                esc_overflow.store(true, std::sync::atomic::Ordering::SeqCst);
                presentator_diagnostics::jlog_critical!("[AgentShow] ESC_QUEUE_COALESCED");
            }
        });
        let chairman_overflow = chairman_input_failed.clone();
        ppt::install_chairman_navigation_hook(move |action| {
            if chairman_tx.try_send(action).is_err() {
                chairman_overflow.store(true, std::sync::atomic::Ordering::SeqCst);
                presentator_diagnostics::jlog_critical!(
                    "[AgentShow] CHAIRMAN_EVENT_REJECTED action={action:?}"
                );
            }
        });
        let (bg_tx, bg_rx) = std::sync::mpsc::sync_channel(1);
        video::set_cursor(false);
        Self {
            host,
            pse,
            pse_preparing: None,
            pdf: None,
            image: None,
            raster: None,
            video: None,
            pending_video_command: None,
            pending_video_mute: None,
            video_position_published: None,
            video_position_published_at: Instant::now(),
            observations,
            completion_rx,
            terminal_events,
            completion_overflow,
            chairman_rx,
            chairman_input_failed,
            esc_fallback,
            esc_rx,
            cache,
            current: None,
            finishing: None,
            players: if crate::storage::profile::is_lab()
                && std::env::var_os("PRESENTATOR_PROBE_AGENT_SATURATED_RETIREMENT").is_some()
            {
                PlayerSlot::with_policy(PlayerSlotPolicy { max_retired: 0, allow_concurrent: false })
            } else {
                PlayerSlot::new()
            },
            queued_open: None,
            force_resets: Vec::new(),
            force_reset_floor: 0,
            resolving: None,
            desired_goto: None,
            goto_in_flight: None,
            goto_sequence: GotoSequence::default(),
            last_command_session: 0,
            last_command_epoch: 0,
            session_changed_at: None,
            raster_wait_slide: None,
            raster_retry_at: Instant::now(),
            raster_wait_deadline: Instant::now(),
            releases: Vec::new(),
            com_seq: 0,
            goto_request_seq: 0,
            native_action_inflight: std::collections::VecDeque::new(),
            status: PresentationStatus::idle(),
            dirty: true,
            stopping: false,
            stage_visible: false,
            stage_sent: false,
            stage_top: None,
            bg: None,
            native_stage: native_stage::NativeStage::new(),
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
            chairman_ack_input_mode: ChairmanInputMode::Observation,
            explicit_input_enabled: false,
            chairman_input_mode: ChairmanInputMode::Observation,
            chairman_explicit_since: None,
            explicit_capture_latched: false,
            interactive_sequence: 0,
            interactive_pending: VecDeque::new(),
            interactive_last_ack: None,
            pse_media_pending: VecDeque::new(),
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

    fn player_identity_parts(
        &self,
        operation_id: u64,
        show_id: u64,
        com_gen: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: &FileMeta,
    ) -> PlayerIdentity {
        let engine = EngineKind::resolve(Some(kind), display_mode)
            .unwrap_or(EngineKind::None);
        PlayerIdentity {
            scope: PlayerScope {
                runtime_instance: self.pse.instance_id(),
                session_id: self.last_command_session,
                session_epoch: self.last_command_epoch,
                group_id: show_id,
            },
            show_id,
            generation: EngineGeneration(com_gen),
            player: com_gen,
            operation_id,
            material_sha256: file.sha256.to_ascii_lowercase(),
            engine,
        }
    }

    fn player_identity(&self, current: &AgentPresentation, operation_id: u64) -> PlayerIdentity {
        let mut identity = current.player.clone().unwrap_or_else(|| {
            self.player_identity_parts(
                operation_id,
                current.show_id,
                current.com_gen,
                current.kind,
                current.display_mode,
                &current.file,
            )
        });
        identity.operation_id = operation_id;
        identity
    }

    fn queued_identity(queued: &QueuedOpen, operation_id: u64) -> PlayerIdentity {
        let mut identity = queued.identity.clone();
        identity.operation_id = operation_id;
        identity
    }

    fn apply_player_event(&mut self, identity: PlayerIdentity, kind: PlayerEventKind) -> PlayerApply {
        let applied = self.players.apply(PlayerEvent::new(identity, kind));
        if applied != PlayerApply::Stale {
            self.dirty = true;
        }
        applied
    }

    fn player_released(&mut self, current: &AgentPresentation) {
        let identity = self.player_identity(current, current.operation_id);
        if current.open_started {
            self.apply_player_event(identity.clone(), PlayerEventKind::Closed);
            self.apply_player_event(identity, PlayerEventKind::ResourceReleased);
        } else {
            self.apply_player_event(identity, PlayerEventKind::ResourceNotCreated);
        }
        self.players.reap();
        let pin_count = self.cache.as_ref().map(|cache| {
            let cache = cache.lock().unwrap_or_else(|error| error.into_inner());
            cache.pin_count(&current.file.sha256)
        });
        jlog!(
            "[AgentShow] PLAYER_RESOURCE_RELEASED show={} current={} retired={} queued={} sha_pins={pin_count:?}",
            current.show_id,
            usize::from(self.players.current().is_some()),
            self.players.retired_len(),
            usize::from(self.players.queued().is_some())
        );
    }

    fn player_worker_lost(&mut self, identity: PlayerIdentity) {
        self.apply_player_event(identity, PlayerEventKind::WorkerExitedWithoutResult);
    }

    fn adopt_current_player(&mut self) {
        if self.players.current().is_some() {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        let identity = self.player_identity(current, current.operation_id);
        let close_identity = self.player_identity(current, current.close_operation);
        let shown = self.status.phase == PresentationPhase::Shown;
        let open_started = current.open_started;
        let closing = current.closing;
        let failed = current.failure.clone();
        let hwnd = current.hwnd;
        if let Some(current) = self.current.as_mut() {
            current.player.get_or_insert(identity.clone());
        }
        self.players.start(identity.clone());
        if open_started {
            self.players.apply(PlayerEvent::new(
                identity.clone(),
                PlayerEventKind::ResourceCreated { surface: (hwnd != 0).then_some(hwnd as u64) },
            ));
            self.players.apply(PlayerEvent::new(identity.clone(), PlayerEventKind::Opened));
        }
        if shown {
            self.players.apply(PlayerEvent::new(identity.clone(), PlayerEventKind::FirstFrame));
            self.players.apply(PlayerEvent::new(identity.clone(), PlayerEventKind::Shown));
        }
        if closing {
            self.players.close(&close_identity);
        }
        if let Some(error) = failed {
            self.players.apply(PlayerEvent::with_detail(identity, PlayerEventKind::Failed, error));
        }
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

    fn queued_context_consistent(&self) -> bool {
        match (self.players.queued(), self.queued_open.as_ref()) {
            (None, None) => true,
            (Some(expected), Some(actual)) => {
                expected == &actual.identity && expected.operation_id == actual.operation_id
            }
            _ => false,
        }
    }

    fn reconcile_queued_open(&mut self) {
        if self.queued_context_consistent() {
            return;
        }
        let expected = self.players.take_queued();
        let actual = self.queued_open.take();
        presentator_diagnostics::jlog_critical!(
            "[AgentShow] QUEUED_CONTEXT_MISMATCH expected={} actual={}",
            expected.as_ref().map_or(0, |identity| identity.operation_id),
            actual.as_ref().map_or(0, |queued| queued.operation_id)
        );
        let actual_identity = actual.as_ref().map(|queued| queued.identity.clone());
        if let Some(queued) = actual {
            self.unpin_file(&queued.file, queued.pinned);
            self.push_released(
                queued.operation_id,
                queued.show_id,
                queued.file,
                Some("queued Start отменён: platform-контекст не совпадает с PlayerSlot".into()),
            );
        }
        if let Some(identity) = expected.filter(|expected| {
            actual_identity.as_ref() != Some(expected)
        }) {
            self.push_force_reset_failure(
                identity.operation_id,
                identity.show_id,
                "queued Start отменён: отсутствует согласованный platform-контекст",
            );
        }
    }

    fn complete_cancelled_queued(&mut self, expected: Option<PlayerIdentity>) {
        if expected.is_none() && self.queued_open.is_none() {
            return;
        }
        let actual = self.queued_open.take();
        let actual_identity = actual.as_ref().map(|queued| queued.identity.clone());
        if let Some(queued) = actual {
            let matches = expected.as_ref() == actual_identity.as_ref()
                && expected.as_ref().map_or(0, |identity| identity.operation_id) == queued.operation_id;
            self.unpin_file(&queued.file, queued.pinned);
            let failure = (!matches).then(|| {
                "queued Start отменён: platform-контекст не совпадает с PlayerSlot".to_string()
            });
            self.push_released(queued.operation_id, queued.show_id, queued.file, failure);
        }
        if let Some(identity) = expected.filter(|expected| {
            actual_identity.as_ref() != Some(expected)
        }) {
            self.push_force_reset_failure(
                identity.operation_id,
                identity.show_id,
                "queued Start отменён: отсутствует согласованный platform-контекст",
            );
        }
    }

    pub(crate) fn status(&self) -> &PresentationStatus {
        &self.status
    }

    pub(crate) fn pse_generation(&self) -> Option<u64> {
        self.current
            .as_ref()
            .filter(|current| current.display_mode == DisplayMode::Pse && current.open_started)
            .map(|current| current.com_gen)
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
        let released = std::mem::take(&mut self.releases);
        let metrics = presentator_diagnostics::queue::register(
            "agent.show.releases",
            MAX_RELEASE_BACKLOG,
        );
        for _ in 0..released.len() {
            metrics.dequeued();
        }
        released
    }

    /// Вернуть неотправленные подтверждения, если соединения ещё нет.
    pub(crate) fn restore_released(&mut self, released: Vec<PresentationStatus>) {
        let current = std::mem::take(&mut self.releases);
        for status in released.into_iter().chain(current) {
            self.push_release_status(status);
        }
    }

    fn push_release_status(&mut self, status: PresentationStatus) {
        push_bounded_release(&mut self.releases, status);
    }

    fn push_released(&mut self, operation_id: u64, show_id: u64, file: FileMeta, failure: Option<String>) {
        let mut status = PresentationStatus::idle();
        status.session_id = self.last_command_session;
        status.operation_id = operation_id;
        status.show_id = show_id;
        status.file = Some(file);
        if let Some(error) = failure {
            status.phase = PresentationPhase::Failed;
            status.error = Some(error);
        }
        self.push_release_status(status);
    }

    fn push_released_absent(&mut self, operation_id: u64, show_id: u64) {
        let mut status = PresentationStatus::idle();
        status.session_id = self.last_command_session;
        status.operation_id = operation_id;
        status.show_id = show_id;
        self.push_release_status(status);
    }

    fn push_force_reset_failure(&mut self, operation_id: u64, show_id: u64, error: &str) {
        let mut status = PresentationStatus::idle();
        status.session_id = self.last_command_session;
        status.operation_id = operation_id;
        status.show_id = show_id;
        status.phase = PresentationPhase::Failed;
        status.error = Some(error.into());
        self.push_release_status(status);
        self.dirty = true;
    }

    pub(crate) fn handle(
        &mut self,
        session_id: u64,
        session_epoch: u64,
        command: PresentationCommand,
        agent: &AgentHandle,
    ) {
        // Команда сохраняет сессию до точки принятия: переподключение между
        // извлечением из очереди и исполнением не должно запустить старую команду.
        if !fleet::agent::presentation_command_session_ok(session_id, agent.current_session())
            || session_epoch != agent.current_session_epoch()
        {
            jlog!(
                "[AgentShow] STALE_COMMAND_REJECTED session={session_id} current={} operation={}",
                agent.current_session(),
                command.operation_id()
            );
            return;
        }
        self.observe_command_session(session_id, session_epoch);
        if !matches!(command, PresentationCommand::ForceReset { .. })
            && operation_precedes_force_reset(command.operation_id(), self.force_reset_floor)
        {
            jlog!(
                "[AgentShow] STALE_SHOW_EVENT_IGNORED reason=pre_force_reset_command operation={} show={} reset_floor={}",
                command.operation_id(),
                command.show_id(),
                self.force_reset_floor
            );
            return;
        }
        match command {
            PresentationCommand::Open { operation_id, show_id, file, display_mode } => {
                self.session_changed_at = None;
                self.open_mode(operation_id, show_id, file, display_mode, agent);
            }
            PresentationCommand::PsePrepare { operation_id, file, .. } => {
                if let Some((_, previous, pinned, _)) = self.pse_preparing.take() {
                    self.unpin_file(&previous, pinned);
                }
                let pinned = self.pin_file(&file);
                let resolve = agent.resolve_material(file.clone());
                self.pse_preparing = Some((operation_id, file, pinned, resolve));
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
                self.session_changed_at = None;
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
            PresentationCommand::ForceReset { operation_id, show_id } => {
                self.force_reset(operation_id, show_id)
            }
            PresentationCommand::GoToSlide { operation_id, show_id, slide_number } => {
                self.go_to_slide(session_id, operation_id, show_id, slide_number, agent)
            }
            PresentationCommand::PseGoTo { operation_id, show_id, slide_number, semantic_step } => {
                self.pse_go_to(session_id, operation_id, show_id, slide_number, semantic_step, agent)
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
                control,
                media
            } => self.media_control(
                session_id,
                operation_id,
                show_id,
                &presentation_sha256,
                slide_number,
                shape_id,
                control,
                media,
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
        media_identity: Option<MediaIdentity>,
        agent: &AgentHandle,
    ) {
        let Some(identity) = self
            .current
            .as_ref()
            .map(|current| self.player_identity(current, operation_id))
        else {
            agent.reject_presentation(session_id, operation_id, show_id, "медиа не открыто".into());
            return;
        };
        let control = match control {
            MediaControl::Play => EmbeddedMediaControl::Play,
            MediaControl::Pause => EmbeddedMediaControl::Pause,
            MediaControl::Resume => EmbeddedMediaControl::Resume,
            MediaControl::Stop => EmbeddedMediaControl::Stop,
            MediaControl::Restart => EmbeddedMediaControl::Restart,
            MediaControl::Mute => EmbeddedMediaControl::Mute,
            MediaControl::Unmute => EmbeddedMediaControl::Unmute,
        };
        let mut identity = identity;
        identity.material_sha256 = presentation_sha256.to_ascii_lowercase();
        let receipt = players::submit(
            self,
            PlayerRequest {
                identity,
                command: PlayerCommand::EmbeddedMedia {
                    slide: slide_number,
                    shape_id,
                    media: media_identity,
                    control,
                },
                deadline: None,
            },
            None,
            Some(agent),
        );
        if !receipt.is_accepted() {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("player adapter MediaControl отклонён: {receipt:?}"),
            );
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
        let Some(identity) = self
            .current
            .as_ref()
            .filter(|current| current.kind == MaterialKind::Video && current.show_id == show_id && !current.closing)
            .map(|current| self.player_identity(current, operation_id))
        else {
            agent.reject_presentation(session_id, operation_id, show_id, "видео не открыто".into());
            return;
        };
        let command = match control {
            crate::fleet::protocol::VideoControl::Start => PlayerCommand::Play,
            crate::fleet::protocol::VideoControl::Pause => PlayerCommand::Pause,
            crate::fleet::protocol::VideoControl::Resume => PlayerCommand::Resume,
            crate::fleet::protocol::VideoControl::Stop => PlayerCommand::Stop,
            crate::fleet::protocol::VideoControl::Restart => PlayerCommand::Restart,
            crate::fleet::protocol::VideoControl::Seek(seconds) => {
                PlayerCommand::Seek { seconds, relative: false }
            }
            crate::fleet::protocol::VideoControl::SetMuted(muted) => PlayerCommand::Mute(muted),
        };
        let receipt = players::submit(
            self,
            PlayerRequest {
                identity,
                command,
                deadline: None,
            },
            None,
            Some(agent),
        );
        if !receipt.is_accepted() {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("player adapter VideoControl отклонён: {receipt:?}"),
            );
        }
    }

    fn video_control_inner(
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
        let identity = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
            .map(|current| self.player_identity(current, operation_id))
            .or_else(|| {
                self.queued_open
                    .as_ref()
                    .filter(|queued| queued.show_id == show_id)
                    .map(|queued| Self::queued_identity(queued, operation_id))
            });
        let Some(identity) = identity else {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к активному показу".into());
            return;
        };
        let request = PlayerRequest {
            identity,
            command: PlayerCommand::GoToSlide {
                slide: slide_number,
                semantic_step: None,
            },
            deadline: None,
        };
        let receipt = players::submit(self, request, None, Some(agent));
        if !receipt.is_accepted() {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("player adapter GoToSlide отклонён: {receipt:?}"),
            );
        }
    }

    fn go_to_slide_inner(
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
            .map(|current| current.kind)
            .or_else(|| {
                self.queued_open
                    .as_ref()
                    .filter(|queued| queued.show_id == show_id)
                    .map(|queued| queued.kind)
            });
        let Some(kind) = target else {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к активному показу".into());
            return;
        };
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

    fn recover_pse_identity(
        &mut self,
        operation_id: u64,
        show_id: u64,
        slide: u32,
    ) -> Result<bool, String> {
        if self.current.as_ref().is_some_and(|current| current.pse_recovery_attempted) {
            return Ok(false);
        }
        if !self.pse.close_stale(operation_id, show_id)? {
            return Ok(false);
        }
        if let Some(current) = self.current.as_mut().filter(|current| current.show_id == show_id) {
            current.pse_recovery_attempted = true;
            current.open_started = false;
            current.operation_id = operation_id;
        }
        self.desired_goto = Some(GotoRequest {
            operation_id,
            show_id,
            slide,
            click: None,
            absolute: true,
        });
        self.status.phase = PresentationPhase::Starting;
        self.status.operation_id = operation_id;
        self.status.error = None;
        self.dirty = true;
        jlog!("[AgentShow] PSE_IDENTITY_RECOVERY operation={operation_id} show={show_id} slide={slide}");
        Ok(true)
    }

    fn pse_go_to(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        semantic_step: Option<i32>,
        agent: &AgentHandle,
    ) {
        let Some(identity) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && current.display_mode == DisplayMode::Pse && !current.closing)
            .map(|current| self.player_identity(current, operation_id))
        else {
            agent.reject_presentation(session_id, operation_id, show_id, "PseGoTo не относится к текущему PSE показу".into());
            return;
        };
        let receipt = players::submit(
            self,
            PlayerRequest {
                identity,
                command: PlayerCommand::GoToSlide {
                    slide: slide_number,
                    semantic_step,
                },
                deadline: None,
            },
            None,
            Some(agent),
        );
        if !receipt.is_accepted() {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("player adapter PseGoTo отклонён: {receipt:?}"),
            );
        }
    }

    fn pse_go_to_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        semantic_step: Option<i32>,
        agent: &AgentHandle,
    ) {
        let Some(current) = self.current.as_ref().filter(|current| {
            current.show_id == show_id
                && current.display_mode == DisplayMode::Pse
                && !current.closing
        }) else {
            agent.reject_presentation(session_id, operation_id, show_id, "PseGoTo не относится к текущему PSE показу".into());
            return;
        };
        if slide_number == 0 {
            agent.reject_presentation(session_id, operation_id, show_id, "PSE slide_number должен быть положительным".into());
            return;
        }
        if let Err(error) = self.pse.navigate(
            operation_id,
            current.show_id,
            presentator_api::OoxmlPlayerAction::GoToSlide,
            Some(slide_number),
            semantic_step,
            true,
        ) {
            let recovered = error == "PSE show identity не совпадает"
                && self.recover_pse_identity(operation_id, show_id, slide_number).unwrap_or(false);
            if !recovered {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        } else {
            jlog!("[AgentShow] PSE_GOTO_QUEUED operation={operation_id} show={show_id} slide={slide_number} step={semantic_step:?}");
        }
    }

    fn pse_native_action(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    ) {
        let Some(_current) = self.current.as_ref().filter(|current| {
            current.show_id == show_id
                && current.display_mode == DisplayMode::Pse
                && !current.closing
        }) else {
            agent.reject_presentation(session_id, operation_id, show_id, "действие не относится к текущему PSE показу".into());
            return;
        };
        let result = match action {
            crate::fleet::protocol::NativeAction::Next => self.pse.navigate(
                operation_id,
                show_id,
                presentator_api::OoxmlPlayerAction::Next,
                None,
                None,
                false,
            ),
            crate::fleet::protocol::NativeAction::Previous => self.pse.navigate(
                operation_id,
                show_id,
                presentator_api::OoxmlPlayerAction::Previous,
                None,
                None,
                false,
            ),
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => {
                self.pse.trigger(operation_id, show_id, trigger)
            }
        };
        if let Err(error) = result {
            agent.reject_presentation(session_id, operation_id, show_id, error);
        } else {
            jlog!("[AgentShow] PSE_ACTION_QUEUED operation={operation_id} show={show_id}");
        }
    }

    fn poll_pse_prepare(&mut self) {
        let result = match self.pse_preparing.as_ref() {
            Some((_, _, _, rx)) => rx.try_recv(),
            None => return,
        };
        match result {
            Ok(result) => {
                let Some((operation_id, file, pinned, _)) = self.pse_preparing.take() else { return };
                match result {
                    Ok(path) => self.pse.prepare(operation_id, path, file.sha256.clone()),
                    Err(error) => jlog!("[AgentShow] PSE_PREPARE_FAILED sha={} reason={error}", &file.sha256[..file.sha256.len().min(12)]),
                }
                self.unpin_file(&file, pinned);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if let Some((_, file, pinned, _)) = self.pse_preparing.take() {
                    self.unpin_file(&file, pinned);
                }
            }
        }
    }

    fn poll_pse(&mut self) {
        let close_timed_out = self.current.as_ref().is_some_and(|current| {
            current.display_mode == DisplayMode::Pse
                && current.close_requested_at.is_some_and(|since| since.elapsed() >= Duration::from_secs(10))
        });
        let finishing_timed_out = self.finishing.as_ref().is_some_and(|current| {
            current.display_mode == DisplayMode::Pse
                && current.close_requested_at.is_some_and(|since| since.elapsed() >= Duration::from_secs(10))
        });
        let error = "PSE Closed не подтверждён за 10 с; ресурс не освобождён";
        if close_timed_out {
            if let Some(current) = self.current.as_ref() {
                let identity = self.player_identity(current, current.close_operation);
                self.apply_player_event(identity, PlayerEventKind::Timeout);
            }
        }
        if close_timed_out
            && (self.status.phase != PresentationPhase::Failed
                || self.status.error.as_deref() != Some(error))
        {
            self.status.phase = PresentationPhase::Failed;
            self.status.error = Some(error.into());
            self.dirty = true;
        }
        if finishing_timed_out {
            if let Some(finishing) = self.finishing.as_ref() {
                let identity = self.player_identity(finishing, finishing.close_operation);
                self.apply_player_event(identity, PlayerEventKind::Timeout);
            }
            if let Some(finishing) = self.finishing.as_mut() {
                if finishing.failure.as_deref() != Some(error) {
                    finishing.failure = Some(error.into());
                    finishing.close_posted = false;
                    presentator_diagnostics::jlog!(
                        "[AgentShow] STALE_SHOW_EVENT_IGNORED reason=pse_close_timeout show={} current={}",
                        finishing.show_id,
                        self.current.as_ref().map_or(0, |current| current.show_id)
                    );
                }
            }
            if self.current.is_none()
                && (self.status.phase != PresentationPhase::Failed
                    || self.status.error.as_deref() != Some(error))
            {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = Some(error.into());
            }
            self.dirty = true;
        }
        for event in self.pse.drain_events() {
            match event {
                super::pse::PseEvent::Observation(observation) => {
                    let current_match = self.current.as_ref().is_some_and(|current| {
                        current.display_mode == DisplayMode::Pse
                            && current.show_id == observation.group_id.to_u64()
                            && current.com_gen == observation.engine_generation.to_u64()
                    });
                    let finishing_match = self.finishing.as_ref().is_some_and(|current| {
                        current.display_mode == DisplayMode::Pse
                            && current.show_id == observation.group_id.to_u64()
                            && current.com_gen == observation.engine_generation.to_u64()
                    });
                    if !current_match && !finishing_match {
                        continue;
                    }
                    if observation.phase == presentator_api::OoxmlPlayerPhase::Failed {
                        let identity = if current_match {
                            self.current.as_ref().map(|current| self.player_identity(current, current.operation_id))
                        } else {
                            self.finishing.as_ref().map(|current| self.player_identity(current, current.operation_id))
                        };
                        if let Some(identity) = identity {
                            self.players.apply(PlayerEvent::with_detail(
                                identity,
                                PlayerEventKind::Failed,
                                observation.error.clone().unwrap_or_else(|| "PSE viewer сообщил ошибку".into()),
                            ));
                        }
                    }
                    if observation.phase == presentator_api::OoxmlPlayerPhase::Closed {
                        if current_match {
                            self.finish_current();
                        } else {
                            self.release_finishing();
                        }
                        self.promote_queued();
                        continue;
                    }
                    if !current_match {
                        if observation.phase == presentator_api::OoxmlPlayerPhase::Failed {
                            let error = observation
                                .error
                                .clone()
                                .unwrap_or_else(|| "PSE viewer прежнего показа сообщил ошибку".into());
                            if let Some(finishing) = self.finishing.as_mut() {
                                if finishing.failure.is_none() {
                                    finishing.failure = Some(error.clone());
                                }
                            }
                            if self.current.is_none() {
                                self.status.phase = PresentationPhase::Failed;
                                self.status.error = Some(error);
                            }
                            self.dirty = true;
                        }
                        continue;
                    }
                    self.dirty = true;
                    self.status.display_mode = DisplayMode::Pse;
                    self.status.click_index = None;
                    self.status.click_count = None;
                    self.status.current_slide = observation.observed_slide.or(self.status.current_slide);
                    self.status.total_slides = observation.total_slides.or(self.status.total_slides);
                    self.status.semantic_step = observation.observed_step.or(self.status.semantic_step);
                    self.status.semantic_step_count = observation.step_count.or(self.status.semantic_step_count);
                    self.status.semantic_animation_running = observation.animation_running.or(self.status.semantic_animation_running);
                    self.status.media = Some(self.pse.current_media(observation.group_id.to_u64(), self.status.current_slide));
                    if let Some(media) = observation.media.as_ref() {
                        jlog!(
                            "[AgentShow] PSE_MEDIA_OBSERVED shape={} control={:?} playing={} position_ms={:?} duration_ms={:?} muted={:?}",
                            media.media.shape_id,
                            media.control,
                            media.playing,
                            media.position_ms,
                            media.duration_ms,
                            media.muted
                        );
                        jlog!(
                            "[AgentShow] MEDIA_OBSERVED backend=pse operation={} slide={} shape={} control={:?} playing={} position_ms={:?} duration_ms={:?} muted={:?}",
                            self.status.operation_id,
                            media.media.slide_number,
                            media.media.shape_id,
                            media.control,
                            media.playing,
                            media.position_ms,
                            media.duration_ms,
                            media.muted
                        );
                    }
                    if let Some(effect) = observation.effect_id {
                        self.status.operation_id = effect.to_u64();
                    }
                    match observation.phase {
                        presentator_api::OoxmlPlayerPhase::Ready | presentator_api::OoxmlPlayerPhase::Playing => {
                            let closing = self.current.as_ref().is_some_and(|current| current.closing);
                            let identity = self.current.as_ref().map(|current| {
                                self.player_identity(current, current.operation_id)
                            });
                            if let Some(current) = self.current.as_mut() {
                                current.open_started = true;
                                if !closing {
                                    current.phase = PptPhase::Shown;
                                }
                            }
                            if let Some(identity) = identity {
                                self.apply_player_event(identity.clone(), PlayerEventKind::ResourceCreated { surface: None });
                                self.apply_player_event(identity.clone(), PlayerEventKind::Opened);
                                self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
                                self.apply_player_event(identity, PlayerEventKind::Shown);
                            }
                            if !closing {
                                self.status.phase = PresentationPhase::Shown;
                                self.status.focus = PresentationFocus::NotApplicable;
                                self.status.error = observation.error.clone();
                            }
                        }
                        presentator_api::OoxmlPlayerPhase::Failed => {
                            self.status.phase = PresentationPhase::Failed;
                            self.status.error = observation.error.or_else(|| Some("PSE viewer сообщил ошибку".into()));
                        }
                        presentator_api::OoxmlPlayerPhase::Closing => {
                            self.status.phase = PresentationPhase::Closing;
                        }
                        _ => {}
                    }
                }
                super::pse::PseEvent::Interaction(super::pse::PseInteraction::Intent {
                    action,
                    show_id,
                    session_id,
                    authority_epoch,
                    ..
                }) => {
                    let allowed = session_id == self.last_command_session
                        && self.chairman_authority.as_ref().is_some_and(|authority| {
                            authority.show_id == show_id && authority.authority_epoch == authority_epoch
                        })
                        && self.current.as_ref().is_some_and(|current| {
                            current.display_mode == DisplayMode::Pse
                                && current.show_id == show_id
                                && self.status.phase == PresentationPhase::Shown
                        });
                    if allowed {
                        self.queue_chairman_action(action);
                    }
                }
                super::pse::PseEvent::Interaction(super::pse::PseInteraction::Media {
                    media,
                    control,
                    show_id,
                    session_id,
                    authority_epoch,
                    ..
                }) => {
                    let allowed = session_id == self.last_command_session
                        && self.chairman_authority.as_ref().is_some_and(|authority| {
                            authority.show_id == show_id && authority.authority_epoch == authority_epoch
                        });
                    if allowed {
                        if let Ok(command) = self.chairman_media_command(media.shape_id as i32, control) {
                            self.pse_media_pending.push_back(command);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn take_pse_media_command(&mut self) -> Option<ChairmanMediaCommand> {
        self.pse_media_pending.pop_front()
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
        let Some(identity) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
            .map(|current| self.player_identity(current, operation_id))
        else {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к активному показу".into());
            return;
        };
        let command = match action {
            crate::fleet::protocol::NativeAction::Next => PlayerCommand::Next,
            crate::fleet::protocol::NativeAction::Previous => PlayerCommand::Previous,
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => {
                PlayerCommand::Trigger(trigger)
            }
        };
        let receipt = players::submit(
            self,
            PlayerRequest {
                identity,
                command,
                deadline: None,
            },
            None,
            Some(agent),
        );
        if !receipt.is_accepted() {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("player adapter NativeAction отклонён: {receipt:?}"),
            );
        }
    }

    fn native_action_inner(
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
        if self.native_action_inflight.len() >= MAX_NATIVE_ACTION_SEQUENCE {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "очередь прямых Native-действий заполнена".into(),
            );
            jlog!(
                "[AgentShow] NATIVE_NAV_SEQUENCE_OVERFLOW operation={operation_id} show={show_id} limit={MAX_NATIVE_ACTION_SEQUENCE}"
            );
            return;
        }
        let gen = current.com_gen;
        if let crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } = &action {
            if self.status.current_slide != Some(trigger.slide_number)
                || !current.file.sha256.eq_ignore_ascii_case(&trigger.presentation_sha256)
            {
                agent.reject_presentation(
                    session_id,
                    operation_id,
                    show_id,
                    "trigger slide/material не совпадает с активным Native показом".into(),
                );
                return;
            }
        }
        let current_sha256 = current.file.sha256.clone();
        let request_id = self.next_goto_request_id();
        let action_for_log = action.clone();
        let trigger_for_flight = match &action {
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => Some(trigger.clone()),
            _ => None,
        };
        let dispatch = match action {
            crate::fleet::protocol::NativeAction::Next => {
                self.host.native_action(gen, request_id, ppt::NavAction::Next)
            }
            crate::fleet::protocol::NativeAction::Previous => {
                self.host.native_action(gen, request_id, ppt::NavAction::Previous)
            }
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => {
                let sha = current_sha256.to_ascii_lowercase();
                match self.animation_analysis.as_ref().filter(|_| {
                    self.animation_analysis_sha.as_deref() == Some(sha.as_str())
                }) {
                    Some(analysis) => resolve_native_trigger(analysis, &sha, &trigger)
                        .and_then(|definition| self.host.native_trigger(gen, request_id, definition)),
                    None => Err("локальный PPTX analysis Agent ещё не готов для Native trigger".into()),
                }
            }
        };
        self.status.trigger = None;
        match dispatch {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.native_action_last_operation = operation_id;
                }
                self.native_action_inflight
                    .push_back(AgentNativeActionFlight {
                        request_id,
                        operation_id,
                        show_id,
                        deadline: Instant::now() + NATIVE_ACTION_CONFIRM_TIMEOUT,
                        trigger: trigger_for_flight,
                    });
                // operation_id публикуется только terminal completion, иначе
                // промежуточная позиция предыдущего действия выглядела бы как
                // подтверждение нового.
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] NATIVE_NAV_ACTION_DISPATCHED operation={operation_id} show={show_id} gen={gen} request={request_id} action={action_for_log:?}"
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
        self.open_mode(operation_id, show_id, file, DisplayMode::Native, agent);
    }

    fn open_mode(&mut self, operation_id: u64, show_id: u64, file: FileMeta, display_mode: DisplayMode, agent: &AgentHandle) {
        // Новый материал не наследует незавершённую последовательность
        // предыдущего показа и ранние команды прежнего видео.
        self.reset_sequence();
        self.native_action_inflight.clear();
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
        let Some(kind) = MaterialKind::from_name(&file.name) else {
            self.reject_new(operation_id, show_id, file, "неизвестный формат материала".into());
            return;
        };
        if let Err(error) = EngineKind::resolve(Some(kind), display_mode) {
            self.reject_new_mode(operation_id, show_id, file, display_mode, error.to_string());
            return;
        }
        if kind == MaterialKind::Audio {
            self.reject_new(
                operation_id,
                show_id,
                file,
                "удалённый показ аудио не реализован".into(),
            );
            return;
        }
        self.open_material_mode(kind, operation_id, show_id, file, display_mode, agent);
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
        self.native_action_inflight.clear();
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
        if self.stopping {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                "показная подсистема Agent останавливается".into(),
            );
            return;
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
        if self.is_repeated_open(operation_id, show_id, &file, DisplayMode::Raster) {
            self.ack_existing(operation_id, show_id, file, DisplayMode::Raster);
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
        let com_gen = self.next_com_gen();
        let identity = self.player_identity_parts(
            operation_id,
            show_id,
            com_gen,
            MaterialKind::PowerPoint,
            DisplayMode::Raster,
            &file,
        );
        let request = PlayerRequest {
            identity,
            command: PlayerCommand::Open(PlayerOpen {
                material: MaterialKind::PowerPoint,
                display_mode: DisplayMode::Raster,
                target: PlaybackPosition {
                    slide: Some(slide),
                    ..PlaybackPosition::default()
                },
                total_slides: total,
                suppress_auto_media: true,
            }),
            deadline: None,
        };
        let open = players::AgentOpenContext::Raster {
            file: file.clone(),
            spec,
            resolve: never_rx,
            pinned: false,
        };
        let receipt = players::submit(self, request, Some(open), Some(agent));
        if !receipt.is_accepted() {
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                DisplayMode::Raster,
                format!("player adapter Raster Open отклонён: {receipt:?}"),
            );
        }
    }

    fn open_material_mode(&mut self, kind: MaterialKind, operation_id: u64, show_id: u64, file: FileMeta, display_mode: DisplayMode, agent: &AgentHandle) {
        if self.stopping {
            self.reject_new(
                operation_id,
                show_id,
                file,
                "показная подсистема Agent останавливается".into(),
            );
            return;
        }
        if show_id == 0 || operation_id == 0 {
            self.reject_new(operation_id, show_id, file, "нулевой идентификатор операции показа".into());
            return;
        }
        if self.is_repeated_open(operation_id, show_id, &file, display_mode) {
            self.ack_existing(operation_id, show_id, file, display_mode);
            return;
        }
        // Файл удерживается с момента принятия команды, а не только после
        // запуска runtime: иначе очистка кэша могла бы удалить материал между
        // проверкой SHA-256 и фактическим открытием.
        let pinned = self.pin_file(&file);
        let resolve = agent.resolve_material(file.clone());
        let com_gen = self.next_com_gen();
        let identity = self.player_identity_parts(
            operation_id,
            show_id,
            com_gen,
            kind,
            display_mode,
            &file,
        );
        let request = PlayerRequest {
            identity,
            command: PlayerCommand::Open(PlayerOpen {
                material: kind,
                display_mode,
                target: PlaybackPosition::from_show(kind.initial_position(), None, None),
                total_slides: None,
                suppress_auto_media: false,
            }),
            deadline: None,
        };
        let open = players::AgentOpenContext::Material {
            kind,
            display_mode,
            file: file.clone(),
            resolve,
            pinned,
        };
        let receipt = players::submit(self, request, Some(open), Some(agent));
        if !receipt.is_accepted() {
            self.unpin_file(&file, pinned);
            self.reject_new_mode(
                operation_id,
                show_id,
                file,
                display_mode,
                format!("player adapter Open отклонён: {receipt:?}"),
            );
        }
    }

    fn is_repeated_open(
        &self,
        operation_id: u64,
        show_id: u64,
        file: &FileMeta,
        display_mode: DisplayMode,
    ) -> bool {
        let matches = |candidate: &FileMeta, candidate_show: u64, candidate_mode: DisplayMode| {
            candidate_show == show_id && candidate_mode == display_mode && same_material(candidate, file)
        };
        self.current.as_ref().is_some_and(|current| {
            matches(&current.file, current.show_id, current.display_mode)
                && (!current.closing || current.operation_id == operation_id)
        }) || self.queued_open.as_ref().is_some_and(|queued| {
            matches(&queued.file, queued.show_id, queued.display_mode)
        }) || self.finishing.as_ref().is_some_and(|finishing| {
            matches(&finishing.file, finishing.show_id, finishing.display_mode)
                && finishing.operation_id == operation_id
        })
    }

    fn ack_existing(&mut self, operation_id: u64, show_id: u64, file: FileMeta, display_mode: DisplayMode) {
        self.reset_goto();
        let matches = |candidate: &FileMeta, candidate_show: u64, candidate_mode: DisplayMode| {
            candidate_show == show_id && candidate_mode == display_mode && same_material(candidate, &file)
        };
        let target_queued = self
            .queued_open
            .as_ref()
            .is_some_and(|queued| matches(&queued.file, queued.show_id, queued.display_mode));
        let target_current = !target_queued
            && self
                .current
                .as_ref()
                .is_some_and(|current| matches(&current.file, current.show_id, current.display_mode));
        let target_finishing = !target_queued
            && !target_current
            && self
                .finishing
                .as_ref()
                .is_some_and(|finishing| matches(&finishing.file, finishing.show_id, finishing.display_mode));

        if target_queued {
            let identity = self.queued_open.as_ref().map(|queued| {
                Self::queued_identity(queued, operation_id)
            });
            if let Some(identity) = identity {
                if self.players.update_queued_operation(&identity) == PlayerApply::Applied {
                    if let Some(queued) = self.queued_open.as_mut() {
                        queued.operation_id = operation_id;
                        queued.identity = identity;
                    }
                } else {
                    self.reconcile_queued_open();
                }
            }
        } else if let Some(current) = self.current.as_mut().filter(|_| target_current) {
            current.operation_id = operation_id;
        } else if let Some(finishing) = self.finishing.as_mut().filter(|_| target_finishing) {
            finishing.operation_id = operation_id;
        }

        if target_current || (self.current.is_none() && target_finishing) {
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.file = Some(file);
            self.status.display_mode = display_mode;
            jlog!("[AgentShow] REPEAT_OPEN_ACK operation={operation_id} show={show_id}");
        }
        self.dirty = true;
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
        self.begin_open_mode(operation_id, show_id, kind, DisplayMode::Native, file, resolve, pinned);
    }

    fn begin_open_mode(
        &mut self,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        let com_gen = self.next_com_gen();
        self.begin_open_with_generation(
            com_gen,
            operation_id,
            show_id,
            kind,
            display_mode,
            file,
            resolve,
            pinned,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_open_with_generation(
        &mut self,
        com_gen: u64,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        let pin = OpenPinGuard::new(self.cache.clone(), &file, pinned);
        self.reconcile_queued_open();
        self.adopt_current_player();
        self.reset_goto();
        let identity = self.player_identity_parts(
            operation_id,
            show_id,
            com_gen,
            kind,
            display_mode,
            &file,
        );
        let outcome = self.players.start(identity.clone());
        match outcome.decision {
            PlayerStartDecision::Existing => {
                self.ack_existing(operation_id, show_id, file, display_mode);
                return;
            }
            PlayerStartDecision::Conflict | PlayerStartDecision::Rejected => {
                self.reject_new_mode(operation_id, show_id, file, display_mode, "player identity конфликтует с активным показом".into());
                return;
            }
            PlayerStartDecision::Saturated => {
                self.reject_new_mode(operation_id, show_id, file, display_mode, "player retirement storage исчерпан; Unknown resources сохранены".into());
                return;
            }
            PlayerStartDecision::Queue => {
                self.complete_cancelled_queued(outcome.cancelled_queued);
                if outcome.close_current {
                    if let Some(current) = self.current.as_ref() {
                        let close_operation = current.close_operation;
                        let current_show = current.show_id;
                        self.begin_close(close_operation, current_show);
                    }
                }
                self.queued_open = Some(QueuedOpen {
                    identity,
                    com_gen,
                    operation_id,
                    show_id,
                    kind,
                    display_mode,
                    file,
                    resolve,
                    pinned: pin.keep(),
                    raster: None,
                });
                self.dirty = true;
                jlog!("[AgentShow] OPEN_QUEUED operation={operation_id} show={show_id} mode={display_mode:?} com_gen={com_gen}");
                return;
            }
            PlayerStartDecision::Start => {}
        }
        self.complete_cancelled_queued(outcome.cancelled_queued);
        if self.current.is_none() && self.finishing.is_none() {
            self.last_close_operation = 0;
        }
        if self.current.is_some() {
            self.retire_current();
        }
        let mut current = AgentPresentation::new(operation_id, show_id, com_gen, kind, file.clone(), pin.keep());
        current.display_mode = display_mode;
        current.player = Some(identity);
        self.current = Some(current);
        self.resolving = Some((com_gen, resolve));
        self.reset_status_preserving_seq();
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.file = Some(file);
        self.status.phase = PresentationPhase::Preparing;
        self.status.display_mode = display_mode;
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

    #[allow(clippy::too_many_arguments)]
    fn begin_raster_open_with_generation(
        &mut self,
        com_gen: u64,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        spec: RasterOpenSpec,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        let pin = OpenPinGuard::new(self.cache.clone(), &file, pinned);
        self.reconcile_queued_open();
        self.adopt_current_player();
        let pending = self
            .desired_goto
            .take()
            .filter(|request| request.show_id == show_id);
        let identity = self.player_identity_parts(
            operation_id,
            show_id,
            com_gen,
            MaterialKind::PowerPoint,
            DisplayMode::Raster,
            &file,
        );
        let outcome = self.players.start(identity.clone());
        match outcome.decision {
            PlayerStartDecision::Existing => {
                self.ack_existing(operation_id, show_id, file, DisplayMode::Raster);
                return;
            }
            PlayerStartDecision::Conflict | PlayerStartDecision::Rejected => {
                self.reject_new_mode(operation_id, show_id, file, DisplayMode::Raster, "player identity конфликтует с активным показом".into());
                return;
            }
            PlayerStartDecision::Saturated => {
                self.reject_new_mode(operation_id, show_id, file, DisplayMode::Raster, "player retirement storage исчерпан; Unknown resources сохранены".into());
                return;
            }
            PlayerStartDecision::Queue => {
                self.complete_cancelled_queued(outcome.cancelled_queued);
                if outcome.close_current {
                    if let Some(current) = self.current.as_ref() {
                        let close_operation = current.close_operation;
                        let current_show = current.show_id;
                        self.begin_close(close_operation, current_show);
                    }
                }
                self.queued_open = Some(QueuedOpen {
                    identity,
                    com_gen,
                    operation_id,
                    show_id,
                    kind: MaterialKind::PowerPoint,
                    display_mode: DisplayMode::Raster,
                    file,
                    resolve,
                    pinned: pin.keep(),
                    raster: Some(spec),
                });
                self.dirty = true;
                jlog!("[AgentShow] OPEN_QUEUED operation={operation_id} show={show_id} mode=Raster com_gen={com_gen}");
                return;
            }
            PlayerStartDecision::Start => {}
        }
        self.complete_cancelled_queued(outcome.cancelled_queued);
        if self.current.is_none() && self.finishing.is_none() {
            self.last_close_operation = 0;
        }
        if self.current.is_some() {
            self.retire_current();
        }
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
                self.apply_player_event(identity.clone(), PlayerEventKind::Failed);
                self.apply_player_event(identity, PlayerEventKind::ResourceNotCreated);
                self.players.reap();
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
        self.apply_player_event(identity.clone(), PlayerEventKind::ResourceCreated { surface: None });
        let total = runtime.total();
        let mut current = AgentPresentation::with_mode(
            operation_id,
            show_id,
            com_gen,
            MaterialKind::PowerPoint,
            DisplayMode::Raster,
            file.clone(),
            pin.keep(),
        );
        current.player = Some(identity);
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
            self.player_released(&old);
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
        let com_gen = self.next_com_gen();
        if let Some(spec) = raster {
            self.begin_raster_open_with_generation(
                com_gen,
                operation_id,
                show_id,
                file,
                spec,
                resolve,
                pinned,
            );
        } else {
            self.begin_open_with_generation(
                com_gen,
                operation_id,
                show_id,
                kind,
                display_mode,
                file,
                resolve,
                pinned,
            );
        }
    }

    /// Начать отложенный Open только после подтверждённого освобождения.
    fn promote_queued(&mut self) {
        if self.stopping || self.current.is_some() || self.finishing.is_some() {
            return;
        }
        self.reconcile_queued_open();
        let Some(queued) = self.queued_open.take() else { return };
        let expected = self.players.take_queued();
        if expected.as_ref() != Some(&queued.identity) {
            self.queued_open = Some(queued);
            self.reconcile_queued_open();
            return;
        }
        if queued.display_mode == DisplayMode::Raster {
            let Some(spec) = queued.raster else {
                self.unpin_file(&queued.file, queued.pinned);
                self.reject_new_mode(
                    queued.operation_id,
                    queued.show_id,
                    queued.file,
                    DisplayMode::Raster,
                    "Raster-контекст потерян".into(),
                );
                return;
            };
            self.begin_raster_open_with_generation(
                queued.com_gen,
                queued.operation_id,
                queued.show_id,
                queued.file,
                spec,
                queued.resolve,
                queued.pinned,
            );
            return;
        }
        self.begin_open_with_generation(
            queued.com_gen,
            queued.operation_id,
            queued.show_id,
            queued.kind,
            queued.display_mode,
            queued.file,
            queued.resolve,
            queued.pinned,
        );
        jlog!(
            "[AgentShow] OPEN_PROMOTED operation={} show={} com_gen={}",
            queued.operation_id,
            queued.show_id,
            queued.com_gen
        );
    }

    fn force_reset(&mut self, operation_id: u64, show_id: u64) {
        if operation_id == 0 || show_id == 0 {
            self.push_force_reset_failure(
                operation_id,
                show_id,
                "аварийный сброс требует ненулевые operation_id и show_id",
            );
            return;
        }
        self.force_reset_floor = self.force_reset_floor.max(operation_id);
        let generation = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id)
            .map(|current| current.com_gen)
            .or_else(|| {
                self.finishing
                    .as_ref()
                    .filter(|finishing| finishing.show_id == show_id)
                    .map(|finishing| finishing.com_gen)
            });
        if let Some(wait) = self.force_resets.iter_mut().find(|wait| {
            wait.session_id == self.last_command_session
                && wait.session_epoch == self.last_command_epoch
                && wait.show_id == show_id
                && wait.generation == generation
        }) {
            if wait.operation_ids.contains(&operation_id) {
                return;
            }
            if wait.operation_ids.len() >= MAX_FORCE_RESET_WAITERS {
                self.push_force_reset_failure(
                    operation_id,
                    show_id,
                    "слишком много ожидающих подтверждений одного аварийного сброса",
                );
                return;
            }
            wait.operation_ids.push(operation_id);
            self.dirty = true;
            return;
        }
        if self.force_resets.len() >= MAX_FORCE_RESET_SCOPES {
            self.push_force_reset_failure(
                operation_id,
                show_id,
                "очередь аварийного сброса заполнена; занятые ресурсы сохранены",
            );
            return;
        }
        self.reset_goto_for_show(show_id);
        self.pse.cancel_preparation(show_id);
        self.session_changed_at = None;
        if self
            .chairman_authority
            .as_ref()
            .is_some_and(|authority| authority.show_id == show_id)
        {
            self.chairman_authority = None;
            self.explicit_capture_latched = false;
        }
        jlog!("[AgentShow] FORCE_AGENT_RESET_REQUESTED operation={operation_id} show={show_id}");
        let queued_matches = self.queued_open.as_ref().is_some_and(|queued| queued.show_id == show_id);
        if queued_matches {
            if let Some(queued) = self.queued_open.take() {
                let identity = Self::queued_identity(&queued, operation_id);
                self.players.reset(&identity);
                self.unpin_file(&queued.file, queued.pinned);
            }
        }
        let current_matches = self.current.as_ref().is_some_and(|current| current.show_id == show_id);
        if current_matches {
            self.keep_stage_after_close = true;
            self.stage_visible = true;
            self.native_action_inflight.retain(|flight| flight.show_id != show_id);
            let pse = self.current.as_ref().is_some_and(|current| current.display_mode == DisplayMode::Pse);
            let open_started = self.current.as_ref().is_some_and(|current| current.open_started);
            if open_started {
                self.begin_close(operation_id, show_id);
            } else {
                self.finish_current();
            }
            if let Some(current) = self.current.as_ref() {
                let identity = self.player_identity(current, operation_id);
                self.players.reset(&identity);
            }
            if pse {
                self.pse.mark_reset(show_id);
            }
        }
        let finishing_matches = self.finishing.as_ref().is_some_and(|finishing| finishing.show_id == show_id);
        if finishing_matches {
            self.keep_stage_after_close = true;
            self.stage_visible = true;
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_operation = operation_id;
                finishing.close_requested_at.get_or_insert_with(Instant::now);
                finishing.close_posted = false;
            }
            self.close_finishing();
            if let Some(finishing) = self.finishing.as_ref() {
                let identity = self.player_identity(finishing, operation_id);
                self.players.reset(&identity);
            }
            if self.finishing.as_ref().is_some_and(|finishing| finishing.display_mode == DisplayMode::Pse) {
                self.pse.mark_reset(show_id);
            }
        }
        if !queued_matches && !current_matches && !finishing_matches {
            let background_visible = self.current.is_none()
                && self.finishing.is_none()
                && self.queued_open.is_none()
                && self.stage_visible
                && self.native_stage.has_visibility_evidence();
            if background_visible {
                self.push_released_absent(operation_id, show_id);
                jlog!("[AgentShow] FORCE_AGENT_RESET_CONFIRMED operation={operation_id} show={show_id} reason=absent_background_visible");
            } else {
                self.push_force_reset_failure(
                    operation_id,
                    show_id,
                    "старый resource отсутствует; возврат устройства к видимому фону не подтверждён",
                );
                jlog!("[AgentShow] FORCE_SHOW_RESET_UNCONFIRMED operation={operation_id} show={show_id} reason=absent_background_unconfirmed");
            }
            return;
        }
        self.force_resets.push(ForceResetWait {
            session_id: self.last_command_session,
            session_epoch: self.last_command_epoch,
            show_id,
            generation,
            operation_ids: vec![operation_id],
            deadline: Instant::now() + Duration::from_secs(5),
        });
        self.dirty = true;
    }

    fn complete_force_resets(&mut self) {
        let now = Instant::now();
        let mut remaining = Vec::with_capacity(self.force_resets.len());
        for wait in std::mem::take(&mut self.force_resets) {
            let matches = |presentation: &AgentPresentation| {
                presentation.show_id == wait.show_id
                    && wait.generation.is_none_or(|generation| presentation.com_gen == generation)
            };
            let busy = self.current.as_ref().is_some_and(&matches)
                || self.finishing.as_ref().is_some_and(&matches)
                || self.queued_open.as_ref().is_some_and(|queued| {
                    wait.generation.is_none() && queued.show_id == wait.show_id
                });
            let confirmed = !busy && self.stage_visible && self.native_stage.has_visibility_evidence();
            if now < wait.deadline && !confirmed {
                remaining.push(wait);
                continue;
            }
            for operation_id in &wait.operation_ids {
                let mut status = PresentationStatus::idle();
                status.session_id = wait.session_id;
                status.operation_id = *operation_id;
                status.show_id = wait.show_id;
                if !confirmed {
                    status.phase = PresentationPhase::Failed;
                    status.error = Some(if busy {
                        "аварийный сброс не подтвердил освобождение player; ресурс сохранён".into()
                    } else {
                        "аварийный сброс не подтвердил видимость фона".into()
                    });
                }
                self.push_release_status(status);
            }
            if confirmed {
                jlog!(
                    "[AgentShow] FORCE_AGENT_RESET_CONFIRMED operations={} show={} background_visible=true",
                    wait.operation_ids.len(),
                    wait.show_id
                );
            } else {
                jlog!(
                    "[AgentShow] FORCE_SHOW_RESET_UNCONFIRMED operations={} show={} resource_busy={busy} background_painted={}",
                    wait.operation_ids.len(),
                    wait.show_id,
                    self.native_stage.is_painted()
                );
            }
            self.dirty = true;
        }
        self.force_resets = remaining;
    }

    fn close(&mut self, operation_id: u64, show_id: u64) {
        let identity = self
            .queued_open
            .as_ref()
            .filter(|queued| show_id == 0 || queued.show_id == show_id)
            .map(|queued| Self::queued_identity(queued, operation_id))
            .or_else(|| {
                self.current
                    .as_ref()
                    .filter(|current| show_id == 0 || current.show_id == show_id)
                    .map(|current| self.player_identity(current, operation_id))
            })
            .or_else(|| {
                self.finishing
                    .as_ref()
                    .filter(|finishing| show_id == 0 || finishing.show_id == show_id)
                    .map(|finishing| self.player_identity(finishing, operation_id))
            })
            .or_else(|| {
                (show_id != 0)
                    .then(|| self.current.as_ref().map(|current| self.player_identity(current, operation_id)))
                    .flatten()
            });
        let Some(mut identity) = identity else {
            self.close_inner(operation_id, show_id);
            return;
        };
        identity.show_id = show_id;
        let request = PlayerRequest {
            identity,
            command: PlayerCommand::Close,
            deadline: None,
        };
        let receipt = players::submit(self, request, None, None);
        if !receipt.is_accepted() {
            jlog!(
                "[AgentShow] PLAYER_CLOSE_ADAPTER_REJECTED operation={operation_id} show={show_id} receipt={receipt:?}"
            );
            self.close_inner(operation_id, show_id);
        }
    }

    fn close_inner(&mut self, operation_id: u64, show_id: u64) {
        self.dirty = true;
        // Удалённое завершение оставляет Agent на фоне.
        self.keep_stage_after_close = true;
        if show_id == 0 {
            self.reset_goto();
            self.last_close_operation = operation_id;
            if let Some(queued) = self.queued_open.take() {
                let identity = Self::queued_identity(&queued, operation_id);
                self.players.close(&identity);
                self.unpin_file(&queued.file, queued.pinned);
                self.push_released(operation_id, queued.show_id, queued.file, None);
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
                let identity = Self::queued_identity(&queued, operation_id);
                self.players.close(&identity);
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
            self.players.take_queued();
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
        self.pse.cancel_preparation(show_id);
        if let Some(current) = self.current.as_ref() {
            let identity = self.player_identity(current, operation_id);
            self.players.close(&identity);
        }
        let Some(current) = self.current.as_mut() else { return };
        self.resolving = None;
        self.last_close_operation = operation_id;
        current.closing = true;
        current.close_operation = operation_id;
        current.close_requested_at.get_or_insert_with(Instant::now);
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
            if display_mode == DisplayMode::Pse {
                if let Err(error) = self.pse.close(operation_id, net_show) {
                    let error = format!("PSE Close не поставлен в очередь: {error}");
                    if let Some(current) = self.current.as_mut() {
                        current.close_posted = false;
                        if current.failure.is_none() {
                            current.failure = Some(error.clone());
                        }
                    }
                    self.status.phase = PresentationPhase::Failed;
                    self.status.error = Some(error);
                }
            } else if display_mode == DisplayMode::Raster {
                self.stop_current_raster();
            } else {
                players::close_native_backend(self, kind, false);
            }
        } else if !open_started {
            self.finish_current();
        }
        jlog!("[AgentShow] CLOSE_REQUESTED show={show_id} operation={operation_id}");
    }

    fn close_finishing(&mut self) {
        if let Some(finishing) = self.finishing.as_ref() {
            let identity = self.player_identity(finishing, finishing.close_operation);
            self.players.close(&identity);
        }
        let Some(finishing) = self.finishing.as_mut() else { return };
        let need_post = finishing.open_started && !finishing.close_posted;
        finishing.close_requested_at.get_or_insert_with(Instant::now);
        let kind = finishing.kind;
        let display_mode = finishing.display_mode;
        if need_post {
            finishing.close_posted = true;
        }
        let release_now = !finishing.open_started;
        self.dirty = true;
        if need_post {
            if display_mode == DisplayMode::Pse {
                let close_result = self.pse.close(finishing.close_operation, finishing.show_id);
                if let Err(error) = close_result {
                    let error = format!("PSE Close прежнего показа не поставлен в очередь: {error}");
                    if let Some(finishing) = self.finishing.as_mut() {
                        finishing.close_posted = false;
                        if finishing.failure.is_none() {
                            finishing.failure = Some(error.clone());
                        }
                    }
                    if self.current.is_none() {
                        self.status.phase = PresentationPhase::Failed;
                        self.status.error = Some(error);
                    }
                }
            } else if display_mode == DisplayMode::Raster {
                self.stop_finishing_raster();
            } else {
                players::close_native_backend(self, kind, true);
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
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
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
            Some(false) => {
                let identity = self.finishing.as_ref().map(|finishing| {
                    self.player_identity(finishing, finishing.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
                self.dirty = true;
            }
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
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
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
            Some(false) => {
                let identity = self.finishing.as_ref().map(|finishing| {
                    self.player_identity(finishing, finishing.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
                self.dirty = true;
            }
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
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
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
            Some(false) => {
                let identity = self.finishing.as_ref().map(|finishing| {
                    self.player_identity(finishing, finishing.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
                self.dirty = true;
            }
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
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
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
            Some(false) => {
                let identity = self.finishing.as_ref().map(|finishing| {
                    self.player_identity(finishing, finishing.close_operation)
                });
                if let Some(identity) = identity {
                    self.player_worker_lost(identity);
                }
                self.dirty = true;
            }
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
        self.player_released(&old);
        if self.keep_stage_after_close || self.scene.is_some() || old.display_mode == DisplayMode::Pse {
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
        self.player_released(&old);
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
                self.keep_stage_after_close || old.display_mode == DisplayMode::Pse,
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
        if self
            .goto_in_flight
            .is_some_and(|flight| flight.request.show_id == show_id)
        {
            self.goto_in_flight = None;
        }
        self.goto_sequence.remove_show(show_id);
        self.native_action_inflight.retain(|flight| flight.show_id != show_id);
        if self.pending_video_command.as_ref().is_some_and(|pending| pending.show_id == show_id) {
            self.pending_video_command = None;
        }
        if self.pending_video_mute.as_ref().is_some_and(|pending| pending.show_id == show_id) {
            self.pending_video_mute = None;
        }
        self.interactive_pending.retain(|pending| pending.intent.show_id != show_id);
        self.pse_media_pending.retain(|command| command.show_id != show_id);
    }

    fn reset_sequence(&mut self) {
        self.goto_sequence.clear();
    }

    pub(crate) fn observe_command_session(&mut self, session_id: u64, session_epoch: u64) {
        if self.last_command_session != 0
            && (self.last_command_session != session_id || self.last_command_epoch != session_epoch)
        {
            // Reconnect не должен доигрывать очередь прежней сессии. Новая
            // команда Controller снова задаст актуальную цель.
            self.force_reset_floor = 0;
            self.reset_goto();
            self.session_changed_at = Some(Instant::now());
            jlog!(
                "[AgentShow] GROUP_SEQUENCE_CANCELLED session={session_id} previous={} reason=session_changed",
                self.last_command_session
            );
        }
        self.last_command_session = session_id;
        self.last_command_epoch = session_epoch;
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
        let identity = self.player_identity(&current, current.operation_id);
        self.players.apply(PlayerEvent::with_detail(
            identity.clone(),
            PlayerEventKind::Failed,
            error.clone(),
        ));
        self.pse.cancel_preparation(current.show_id);
        self.pending_video_command = None;
        self.pending_video_mute = None;
        self.video_position_published = None;
        jlog!("[AgentShow] FAILED show={} reason={error}", current.show_id);
        self.resolving = None;
        let stage_ready = self.stage_sent && ppt::stage_window_ready();
        if keep_background_after_failure(
            self.keep_stage_after_close || current.display_mode == DisplayMode::Pse,
            self.scene.is_some(),
            stage_ready,
        ) {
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
            self.players.retire(&identity);
            self.finishing = Some(current);
            self.close_finishing();
        } else if !current.open_started {
            self.unpin_file(&current.file, current.pinned);
            self.player_released(&current);
        } else {
            current.failure = Some(error);
            self.current = Some(current);
            return;
        }
        self.dirty = true;
    }

    fn fail_ppt_pending_operations(&mut self, gen: u64, reason: &str) {
        if let Some(flight) = self
            .goto_in_flight
            .filter(|flight| flight.com_gen == gen)
        {
            self.goto_completed(gen, flight.request_id, Err(reason.to_string()));
        }
        let flights: Vec<AgentNativeActionFlight> = self
            .native_action_inflight
            .iter()
            .filter(|flight| {
                flight.show_id
                    == self
                        .current
                        .as_ref()
                        .filter(|current| current.com_gen == gen)
                        .map_or(0, |current| current.show_id)
            })
            .cloned()
            .collect();
        for flight in flights {
            let Some(index) = self
                .native_action_inflight
                .iter()
                .position(|pending| pending.request_id == flight.request_id)
            else {
                continue;
            };
            self.native_action_inflight.remove(index);
            self.status.operation_id = flight.operation_id;
            self.status.error = Some(format!("Native-действие: {reason}"));
            if let Some(trigger) = flight.trigger {
                self.status.trigger = Some(crate::fleet::protocol::TriggerObservation {
                    trigger,
                    visual_change: false,
                });
            }
            self.dirty = true;
        }
        if self.current.as_ref().is_some_and(|current| current.com_gen == gen) {
            self.activation_in_flight = None;
        }
    }

    fn ppt_completion_overflow(&mut self, gen: u64) {
        let reason = "результат PowerPoint операции не подтверждён: очередь completions переполнена";
        self.fail_ppt_pending_operations(gen, reason);
        if self.current.as_ref().is_some_and(|current| current.com_gen == gen) {
            let closing = self.current.as_ref().is_some_and(|current| current.closing);
            let starting = matches!(
                self.status.phase,
                PresentationPhase::Preparing | PresentationPhase::Starting
            );
            if closing {
                if let Some(current) = self.current.as_mut() {
                    current.close_posted = false;
                    current.failure = Some(reason.into());
                }
                self.status.phase = PresentationPhase::Failed;
                self.status.error = Some(reason.into());
                self.dirty = true;
            } else if starting && self.finishing.is_none() {
                self.fail_current(reason.into());
            } else {
                self.status.focus = PresentationFocus::Unconfirmed;
                self.status.error = Some(reason.into());
                self.dirty = true;
            }
        }
        if self
            .finishing
            .as_ref()
            .is_some_and(|finishing| finishing.com_gen == gen)
        {
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.failure = Some(reason.into());
            }
            if self.current.is_none() {
                self.status.phase = PresentationPhase::Failed;
                self.status.error = Some(reason.into());
            }
            self.dirty = true;
        }
    }

    fn ppt_terminal_overflow(&mut self, gen: u64) {
        let reason = "terminal результат PowerPoint не подтверждён: переполнение reserved mailbox";
        self.fail_ppt_pending_operations(gen, reason);
        if self.current.as_ref().is_some_and(|current| current.com_gen == gen) {
            if self.finishing.is_none() {
                self.fail_current(reason.into());
            } else {
                if let Some(current) = self.current.as_mut() {
                    current.closing = true;
                    current.close_posted = false;
                    current.failure = Some(reason.into());
                }
                self.status.phase = PresentationPhase::Failed;
                self.status.focus = PresentationFocus::Unconfirmed;
                self.status.error = Some(reason.into());
                self.dirty = true;
            }
        }
        if self
            .finishing
            .as_ref()
            .is_some_and(|finishing| finishing.com_gen == gen)
        {
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
                finishing.failure = Some(reason.into());
            }
            if self.current.is_none() {
                self.status.phase = PresentationPhase::Failed;
                self.status.focus = PresentationFocus::Unconfirmed;
                self.status.error = Some(reason.into());
            }
            self.dirty = true;
        }
    }

    fn poll_event_delivery(&mut self) {
        while self.esc_rx.try_recv().is_ok() {
            self.esc();
        }
        if self
            .esc_fallback
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            self.esc();
        }
        // Сначала применяем уже ожидающие observations: GotoCompleted проверяет
        // фактическую позицию и не должен обгонять Pos из того же COM-перехода.
        loop {
            let next = self
                .observations
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .pop();
            let Some((gen, event)) = next else { break };
            self.ppt_event(gen, event);
        }
        while let Ok((gen, event)) = self.completion_rx.try_recv() {
            presentator_diagnostics::queue::register(
                "agent.show.ppt.completions",
                AGENT_SHOW_COMPLETION_QUEUE,
            )
            .dequeued();
            self.ppt_event(gen, event);
        }
        let (terminal, terminal_overflow) = self
            .terminal_events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .drain();
        for (gen, event) in terminal {
            self.ppt_event(gen, event);
        }
        let completion_overflow = std::mem::take(
            &mut *self
                .completion_overflow
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        );
        for gen in [
            self.current.as_ref().map(|current| current.com_gen),
            self.finishing.as_ref().map(|finishing| finishing.com_gen),
        ]
        .into_iter()
        .flatten()
        .filter(|gen| completion_overflow.applies_to(*gen))
        .collect::<BTreeSet<_>>() {
            self.ppt_completion_overflow(gen);
        }
        for gen in [
            self.current.as_ref().map(|current| current.com_gen),
            self.finishing.as_ref().map(|finishing| finishing.com_gen),
        ]
        .into_iter()
        .flatten()
        .filter(|gen| terminal_overflow.applies_to(*gen))
        .collect::<BTreeSet<_>>() {
            self.ppt_terminal_overflow(gen);
        }
        while let Ok(action) = self.chairman_rx.try_recv() {
            self.queue_chairman_explicit_action(action);
        }
        if self
            .chairman_input_failed
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            self.status.error = Some(
                "Ввод Chairman отклонён переполнением; действие не выполнено и не повторяется"
                    .into(),
            );
            self.dirty = true;
        }
    }

    pub(crate) fn poll(&mut self) {
        if self.session_changed_at.is_some_and(|since| since.elapsed() >= Duration::from_secs(5)) {
            self.session_changed_at = None;
            if let Some((operation_id, show_id)) = self.current.as_ref().map(|current| {
                (current.operation_id, current.show_id)
            }) {
                jlog!("[AgentShow] STALE_SESSION_CLOSE show={show_id}");
                self.begin_close(operation_id, show_id);
            }
        }
        while let Ok(result) = self.bg_rx.try_recv() {
            self.bg_loading = false;
            match result {
                Ok(frames) => self.bg = Some(crate::engines::image::frame::AgentBackground::new(frames)),
                Err(error) => {
                    jlog!("[AgentShow] BACKGROUND_LOAD_FAILED reason={error}");
                }
            }
        }
        self.poll_pse_prepare();
        self.poll_pse();
        self.poll_resolve();
        self.poll_animation_analysis();
        self.poll_media_status();
        self.poll_event_delivery();
        self.poll_pdf();
        self.poll_image();
        self.poll_raster();
        self.poll_video();
        self.poll_pdf_release();
        self.poll_image_release();
        self.poll_raster_release();
        self.poll_video_release();
        self.promote_queued();
        self.poll_chairman_input();
        self.expire_interactive_intents(Instant::now());
        if !self.stopping {
            self.tick();
        }
        self.stage_window();
        self.complete_force_resets();
        self.hold_show_windows();
        ppt::grab_esc(self.current.is_some() || self.background_scene_active());
        if self.current.is_none() {
            self.explicit_capture_latched = false;
        }
        let capture = self.explicit_capture_latched
            && self.current.as_ref().is_some_and(|current| {
                current.kind == MaterialKind::PowerPoint
                    && current.display_mode == DisplayMode::Native
                    && !current.closing
            });
        ppt::grab_chairman_navigation(capture);
    }

    fn poll_resolve(&mut self) {
        let Some((com_gen, rx)) = &self.resolving else { return };
        let com_gen = *com_gen;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("проверка материала прервана".into()),
        };
        if self
            .current
            .as_ref()
            .is_none_or(|current| current.com_gen != com_gen || current.closing)
        {
            self.resolving = None;
            return;
        }
        self.resolving = None;
        match result {
            Ok(path) => {
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.operation_id)
                });
                if let Some(current) = self.current.as_mut() {
                    current.path = Some(path.clone());
                    current.opened = Instant::now();
                    current.phase = PptPhase::PreparingBackground;
                }
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::PreparationCompleted);
                }
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                if self.current.as_ref().is_some_and(|current| current.display_mode == DisplayMode::Pse)
                    && self.finishing.is_none()
                {
                    self.start_pse(com_gen);
                }
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn start_pse(&mut self, com_gen: u64) {
        let Some(open) = self.current.as_ref().filter(|current| {
            current.display_mode == DisplayMode::Pse
                && current.com_gen == com_gen
                && !current.closing
                && !current.open_started
        }).and_then(|current| {
            current.path.clone().map(|path| super::pse::PseOpen {
                operation_id: current.operation_id,
                show_id: current.show_id,
                session_id: self.last_command_session,
                generation: current.com_gen,
                file: current.file.clone(),
                path,
                target_slide: self.desired_goto.as_ref().map(|target| target.slide).or(Some(1)),
                target_step: None,
                suppress_auto_media: self.desired_goto.is_some(),
            })
        }) else {
            return;
        };
        match self.pse.open(open) {
            Ok(super::pse::PseOpenStatus::Ready) => {
                let identity = self.current.as_ref().map(|current| {
                    self.player_identity(current, current.operation_id)
                });
                if let Some(current) = self.current.as_mut() {
                    current.open_started = true;
                }
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
                }
                jlog!("[AgentShow] PSE_OPEN_QUEUED show={} generation={com_gen}", self.status.show_id);
            }
            Ok(super::pse::PseOpenStatus::Preparing) => {
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn poll_pdf(&mut self) {
        let Some(gen) = self.current.as_ref().filter(|current| current.kind == MaterialKind::Pdf)
            .map(|current| current.com_gen) else { return };
        let Some(mut pdf) = self.pdf.take() else { return };
        let events = pdf.poll(gen);
        self.pdf = Some(pdf);
        for event in events {
            match event {
                agent_pdf::PdfEvent::PageCount(pages) => {
                    if let Some(current) = self.current.as_ref() {
                        let identity = self.player_identity(current, current.operation_id);
                        self.apply_player_event(identity, PlayerEventKind::Opened);
                    }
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

    fn pdf_presented(&mut self, gen: u64, page: usize, frame: crate::engines::image::frame::AgentFrame) {
        if !ppt::stage_window_ready() || !self.pdf_target_matches(gen) {
            return;
        }
        let Some(confirmed) = self.pdf.as_mut().and_then(|pdf| pdf.confirm_presented(page, frame)) else { return };
        if let Some(current) = self.current.as_ref() {
            let identity = self.player_identity(current, current.operation_id);
            self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
            self.apply_player_event(identity, PlayerEventKind::Shown);
        }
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

    fn poll_raster(&mut self) {
        let Some(gen) = self
            .current
            .as_ref()
            .filter(|current| current.is_raster())
            .map(|current| current.com_gen)
        else {
            return;
        };
        let Some(mut raster) = self.raster.take() else { return };
        let events = raster.poll(gen);
        self.raster = Some(raster);
        for event in events {
            match event {
                agent_raster::RasterEvent::Ready { total } => {
                    if let Some(current) = self.current.as_ref() {
                        let identity = self.player_identity(current, current.operation_id);
                        self.apply_player_event(identity, PlayerEventKind::Opened);
                    }
                    jlog!("[AgentShow] RASTER_DECODED show={gen} wait={:?} total={total}", self.raster_wait_slide);
                    if self.status.total_slides != Some(total) {
                        self.status.total_slides = Some(total);
                        self.dirty = true;
                    }
                }
                agent_raster::RasterEvent::Failed { slide, error } => {
                    jlog!("[AgentShow] RASTER_DECODE_FAILED show={gen} slide={slide} error={error}");
                    let text = format!("Raster: слайд {slide} не готов: {error}");
                    if self.status.error.as_deref() != Some(text.as_str()) {
                        self.status.error = Some(text);
                        self.dirty = true;
                    }
                }
            }
        }
    }

    fn raster_presented(&mut self, gen: u64, slide: u32, frame: crate::engines::image::frame::AgentFrame) {
        if !ppt::stage_window_ready() || !self.raster_target_matches(gen) {
            return;
        }
        let Some(confirmed) = self
            .raster
            .as_mut()
            .and_then(|raster| raster.confirm_presented(slide, frame))
        else {
            return;
        };
        self.raster_wait_slide = None;
        if let Some(current) = self.current.as_ref() {
            let identity = self.player_identity(current, current.operation_id);
            self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
            self.apply_player_event(identity, PlayerEventKind::Shown);
        }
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

    fn poll_image(&mut self) {
        let Some(gen) = self.current.as_ref().filter(|current| current.kind == MaterialKind::Image)
            .map(|current| current.com_gen) else { return };
        let Some(mut image) = self.image.take() else { return };
        let events = image.poll(gen);
        self.image = Some(image);
        for event in events {
            match event {
                agent_image::ImageEvent::Ready => {
                    if let Some(current) = self.current.as_ref() {
                        let identity = self.player_identity(current, current.operation_id);
                        self.apply_player_event(identity, PlayerEventKind::Opened);
                    }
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

    fn start_image(&mut self, gen: u64) {
        let identity = self.current.as_ref().map(|current| {
            self.player_identity(current, current.operation_id)
        });
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        #[cfg(debug_assertions)]
        if crate::storage::profile::is_lab()
            && std::env::var_os("PRESENTATOR_PROBE_AGENT_IMAGE_FAILURE").is_some()
        {
            self.fail_current("инжектированная ошибка Image Open".into());
            return;
        }
        let max_side = 8192;
        match agent_image::ImageRuntime::new(gen, path, max_side) {
            Ok(runtime) => {
                current.open_started = true;
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
                }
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
        let identity = self.current.as_ref().map(|current| {
            self.player_identity(current, current.operation_id)
        });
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
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
                }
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
                            if let Some(current) = self.current.as_ref() {
                                let identity = self.player_identity(current, current.operation_id);
                                self.apply_player_event(identity.clone(), PlayerEventKind::Opened);
                                self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
                                self.apply_player_event(identity, PlayerEventKind::Shown);
                            }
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

    #[cfg(test)]
    pub(crate) fn video_status(&self) -> Option<agent_video::VideoRuntimeStatus> {
        self.video.as_ref().map(|video| video.status().clone())
    }

    fn image_presented(&mut self, gen: u64) {
        if !ppt::stage_window_ready() || !self.image_target_matches(gen) {
            return;
        }
        if self.status.phase == PresentationPhase::Shown {
            return;
        }
        if let Some(current) = self.current.as_ref() {
            let identity = self.player_identity(current, current.operation_id);
            self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
            self.apply_player_event(identity, PlayerEventKind::Shown);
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
        let identity = self.current.as_ref().map(|current| {
            self.player_identity(current, current.operation_id)
        });
        let Some(current) = self.current.as_mut() else { return };
        if current.closing || current.open_started {
            return;
        }
        let Some(path) = current.path.clone() else { return };
        match agent_pdf::PdfRuntime::new(gen, path) {
            Ok(runtime) => {
                current.open_started = true;
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
                }
                self.pdf = Some(runtime);
                self.status.phase = PresentationPhase::Starting;
                self.dirty = true;
                jlog!("[AgentShow] PDF_OPEN show={gen}");
            }
            Err(error) => self.fail_current(error),
        }
    }

    fn expire_native_action_flights(&mut self) {
        let now = Instant::now();
        let expired: Vec<_> = self
            .native_action_inflight
            .iter()
            .filter(|flight| now >= flight.deadline)
            .cloned()
            .collect();
        if expired.is_empty() {
            return;
        }
        self.native_action_inflight
            .retain(|flight| now < flight.deadline);
        for flight in expired {
            self.status.operation_id = flight.operation_id;
            if let Some(current) = self.current.as_ref() {
                self.status.show_id = current.show_id;
            }
            self.status.error = Some(
                "Native-действие не подтверждено; результат неизвестен".into(),
            );
            self.dirty = true;
            jlog!(
                "[AgentShow] NATIVE_NAV_ACTION_UNCONFIRMED request={} operation={} result=unknown action_repeated=false",
                flight.request_id,
                flight.operation_id
            );
        }
    }

    fn tick(&mut self) {
        self.expire_native_action_flights();
        let Some(current) = self.current.as_ref() else { return };
        let gen = current.com_gen;
        if current.display_mode == DisplayMode::Pse {
            if !current.closing && !current.open_started && current.path.is_some() && self.finishing.is_none() {
                self.start_pse(gen);
            }
            return;
        }
        if current.kind == MaterialKind::Video {
            // Новый VideoRuntime не стартует, пока не подтверждено освобождение
            // предыдущего показа: иначе два движка/окна пересекаются.
            if self.finishing.is_some() {
                return;
            }
            let gen = current.com_gen;
            if !current.open_started {
                self.start_video(gen);
            }
            return;
        }
        if current.is_raster() {
            self.tick_raster();
            return;
        }
        if self.finishing.is_some() {
            // Предыдущий показ ещё не подтвердил освобождение ресурсов.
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
            self.start_image(gen);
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
            LaunchStep::Wait(_) => {}
            LaunchStep::Idle => {
                self.poll_focus();
                self.poll_goto();
            }
            LaunchStep::RequestMinimize => {
                native_stage::minimize_main(self.main_hwnd);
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
                        if let Some(current) = self.current.as_ref() {
                            let identity = self.player_identity(current, current.operation_id);
                            self.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
                            self.apply_player_event(identity, PlayerEventKind::Shown);
                        }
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
                            Some(_delay) => {
                                jlog!(
                                    "[AgentShow] REVEAL_RETRY show={gen} hwnd={hwnd:#x} reason={error}"
                                );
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
                if phase == PptPhase::PreparingBackground {
                    jlog!(
                        "[AgentShow] BACKGROUND_READY_FAILED show={gen} elapsed_ms={} stage_visible={} stage_sent={} window_ready={} bg_shown={} bg_loading={} bg_attempted={}",
                        opened.elapsed().as_millis(),
                        self.stage_visible,
                        self.stage_sent,
                        ppt::stage_window_ready(),
                        self.bg_shown,
                        self.bg_loading,
                        self.bg_attempted
                    );
                }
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

    fn tick_raster(&mut self) {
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
        // poll() повторяет ограниченное ожидание без создания COM-вызовов.
    }

    fn start_powerpoint(&mut self, gen: u64) {
        let identity = self.current.as_ref().map(|current| {
            self.player_identity(current, current.operation_id)
        });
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
                if let Some(identity) = identity {
                    self.apply_player_event(identity, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
                }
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
            ppt::PptEvent::NativeTriggerCompleted {
                request_id,
                trigger,
                attempted,
                visual_change,
                result,
            } => {
                self.native_trigger_completed(gen, request_id, trigger, attempted, visual_change, result);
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
                if let Some(current) = self.current.as_ref() {
                    let identity = self.player_identity(current, current.operation_id);
                    self.apply_player_event(
                        identity.clone(),
                        PlayerEventKind::ResourceCreated { surface: Some(hwnd as u64) },
                    );
                    self.apply_player_event(identity, PlayerEventKind::Opened);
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
                    if let Some(current) = self.current.as_ref() {
                        let identity = self.player_identity(current, current.close_operation);
                        self.players.apply(PlayerEvent::with_detail(
                            identity,
                            PlayerEventKind::CloseFailed,
                            error.clone(),
                        ));
                    }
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
                    if let Some(finishing) = self.finishing.as_ref() {
                        let identity = self.player_identity(finishing, finishing.close_operation);
                        self.players.apply(PlayerEvent::with_detail(
                            identity,
                            PlayerEventKind::CloseFailed,
                            error.clone(),
                        ));
                    }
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
                    if let Some(current) = self.current.as_ref() {
                        let identity = self.player_identity(current, current.operation_id);
                        self.players.apply(PlayerEvent::with_detail(
                            identity,
                            PlayerEventKind::Failed,
                            error.clone(),
                        ));
                    }
                    if self.current.as_ref().is_some_and(|current| current.closing) {
                        jlog!("[AgentShow] CLOSE_ERROR_IGNORED show={gen} reason={error}");
                    } else {
                        self.fail_current(error);
                    }
                } else if finishing_match {
                    if let Some(finishing) = self.finishing.as_ref() {
                        let identity = self.player_identity(finishing, finishing.operation_id);
                        self.players.apply(PlayerEvent::with_detail(
                            identity,
                            PlayerEventKind::Failed,
                            error.clone(),
                        ));
                    }
                    if let Some(finishing) = self.finishing.as_mut() {
                        if finishing.failure.is_none() {
                            finishing.failure = Some(error.clone());
                        }
                    }
                    self.dirty = true;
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
                    jlog!(
                        "[AgentShow] MEDIA_BACKEND_RESULT generation={gen} operation={request_id} result={} error={:?}",
                        if result.is_ok() { "completed" } else { "failed" },
                        result.as_ref().err(),
                    );
                    self.status.operation_id = request_id;
                    self.status.error = result.err();
                    if let Some(error) = self.status.error.as_deref() {
                        jlog!(
                            "[AgentShow] MEDIA_COMPLETED_FAILED request={request_id} slide={:?} current={:?} reason={error}",
                            self.media_slide,
                            self.status.current_slide
                        );
                    }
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
            | ppt::PptEvent::NativeTriggerCompleted { .. }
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
            || current.display_mode != crate::core::material::DisplayMode::Native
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
            let result = crate::materials::pptx_analysis::analyze_pptx(&path);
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
                muted: item.muted,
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
        let next = if native_ppt {
            self.media.as_ref().map(|media| Self::media_protocol_list(media))
        } else {
            None
        };
        if self.status.media != next {
            if let Some(media) = next.as_ref() {
                for item in media {
                    jlog!(
                        "[AgentShow] MEDIA_STATUS slide={:?} shape={} state={:?} position={:?} duration={:?} muted={:?}",
                        self.status.current_slide,
                        item.shape_id,
                        item.state,
                        item.position,
                        item.duration,
                        item.muted
                    );
                    jlog!(
                        "[AgentShow] MEDIA_OBSERVED backend=native operation={} slide={:?} shape={} state={:?} position={:?} duration={:?} muted={:?}",
                        self.status.operation_id,
                        self.status.current_slide,
                        item.shape_id,
                        item.state,
                        item.position,
                        item.duration,
                        item.muted
                    );
                }
            }
            self.status.media = next;
        }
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

    fn native_trigger_completed(
        &mut self,
        gen: u64,
        request_id: u64,
        trigger: TriggerIdentity,
        attempted: bool,
        visual_change: bool,
        result: Result<(), String>,
    ) {
        if self.current.as_ref().is_none_or(|current| current.com_gen != gen) {
            jlog!("[AgentShow] NATIVE_TRIGGER_COMPLETION_STALE gen={gen} request={request_id}");
            return;
        }
        let Some(index) = self
            .native_action_inflight
            .iter()
            .position(|flight| flight.request_id == request_id)
        else {
            jlog!("[AgentShow] NATIVE_TRIGGER_COMPLETION_STALE gen={gen} request={request_id}");
            return;
        };
        if self.native_action_inflight[index].trigger.as_ref() != Some(&trigger) {
            jlog!("[AgentShow] NATIVE_TRIGGER_COMPLETION_CONFLICT gen={gen} request={request_id}");
            return;
        }
        let flight = self.native_action_inflight.remove(index).expect("position checked");
        self.status.operation_id = flight.operation_id;
        if let Some(current) = self.current.as_ref() {
            self.status.show_id = current.show_id;
        }
        let confirmed = attempted && visual_change && result.is_ok();
        self.status.trigger = Some(crate::fleet::protocol::TriggerObservation {
            trigger: trigger.clone(),
            visual_change: confirmed,
        });
        self.dirty = true;
        match result {
            Ok(()) if confirmed => {
                self.status.error = None;
                jlog!(
                    "[AgentShow] NATIVE_TRIGGER_EXECUTED operation={} gen={gen} request={request_id} shape={} visual_change=true",
                    flight.operation_id,
                    trigger.shape_id
                );
            }
            Ok(()) => {
                self.status.error = Some("Native trigger не подтвердил visual outcome; повторный click не выполнялся".into());
                jlog!(
                    "[AgentShow] NATIVE_TRIGGER_UNCONFIRMED operation={} gen={gen} request={request_id} attempted={attempted} visual_change=false action_repeated=false",
                    flight.operation_id
                );
            }
            Err(error) => {
                self.status.error = Some(format!("Native trigger: {error}"));
                jlog!(
                    "[AgentShow] NATIVE_TRIGGER_UNCONFIRMED operation={} gen={gen} request={request_id} attempted={attempted} visual_change=false action_repeated=false reason={error}",
                    flight.operation_id
                );
            }
        }
    }

    fn native_action_completed(
        &mut self,
        gen: u64,
        request_id: u64,
        action: ppt::NavAction,
        executed: bool,
        result: Result<(), String>
    ) {
        if self
            .current
            .as_ref()
            .is_none_or(|current| current.com_gen != gen)
        {
            jlog!(
                "[AgentShow] NATIVE_NAV_ACTION_COMPLETION_STALE gen={gen} request={request_id} action={action:?}"
            );
            return;
        }
        let Some(index) = self
            .native_action_inflight
            .iter()
            .position(|flight| flight.request_id == request_id)
        else {
            jlog!(
                "[AgentShow] NATIVE_NAV_ACTION_COMPLETION_STALE gen={gen} request={request_id} action={action:?}"
            );
            return;
        };
        let operation_id = self
            .native_action_inflight
            .remove(index)
            .expect("position checked")
            .operation_id;
        self.status.operation_id = operation_id;
        if let Some(current) = self.current.as_ref() {
            self.status.show_id = current.show_id;
        }
        self.status.error = None;
        self.dirty = true;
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
    fn hold_show_windows(&mut self) {
        let now = Instant::now();
        if now < self.window_guard_at {
            return;
        }
        self.window_guard_at = now + Duration::from_millis(500);
        let Some(current) = self.current.as_ref() else {
            // Сцена без материала (фон/таймер/часы) также занимает экран.
            if self.stage_visible {
                if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
                    native_stage::minimize_main(self.main_hwnd);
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
                native_stage::restore_main(self.main_hwnd);
                self.main_minimized = false;
            }
            return;
        };
        if current.closing || current.display_mode == DisplayMode::Pse {
            return;
        }
        // Основное окно Agent не должно перекрывать показ. Минимизация уже
        // используется существующим PPT-launch и не останавливает event loop.
        if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
            native_stage::minimize_main(self.main_hwnd);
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

    fn stage_window(&mut self) {
        if self.current.as_ref().is_some_and(|current| {
            current.display_mode == DisplayMode::Pse
                && current.phase == PptPhase::Shown
                && self.status.phase == PresentationPhase::Shown
        }) {
            return;
        }
        if !self.stage_visible {
            self.native_stage.hide();
            return;
        }
        if self.bg.is_none() && !self.bg_attempted {
            self.bg_loading = true;
            self.bg_attempted = true;
            let tx = self.bg_tx.clone();
            std::thread::spawn(move || {
                let _ = tx.try_send(background::load(8192));
            });
        }
        native_stage::take_painted(&mut self.native_stage);
        let inputs = self.native_stage.pump();
        native_stage::take_painted(&mut self.native_stage);
        let video_chair = self.chairman_video_ready();
        let video_phase = self.status.video.as_ref().map(|video| video.state);
        let pdf_nav_state = self.pdf.as_ref().map(|pdf| (pdf.position.desired(), pdf.position.total()));
        let mut local_pdf_page = None;
        for input in inputs {
            match input {
                native_stage::NativeStageInput::Close => self.close_local(),
                native_stage::NativeStageInput::Escape => self.esc(),
                native_stage::NativeStageInput::DoubleClick if self.background_scene_active() => {
                    self.close_background_scene();
                }
                native_stage::NativeStageInput::DoubleClick => {}
                native_stage::NativeStageInput::Key(key) => {
                    if video_chair {
                        let action = match key {
                            0x20 => video_phase.and_then(video_space_action),
                            0x53 => Some(ChairmanVideoControl::Stop),
                            0x52 => Some(ChairmanVideoControl::Restart),
                            _ => None,
                        };
                        if action.is_some() {
                            self.chairman_video_action = action;
                        }
                    }
                    if let Some((desired, total)) = pdf_nav_state {
                        local_pdf_page = match key {
                            0x27 | 0x22 => total.map_or(Some(desired.saturating_add(1)), |total| {
                                (desired < total).then_some(desired + 1)
                            }),
                            0x25 | 0x21 => (desired > 1).then_some(desired - 1),
                            0x24 => (desired > 1).then_some(1),
                            0x23 => total.filter(|total| desired < *total),
                            _ => None,
                        };
                    }
                }
            }
        }
        let normal_top = true;
        let video_hwnd = self.live_video_hwnd();
        let video_active = video_hwnd.is_some();
        let top = video::stage_on_top(normal_top, video_hwnd);
        let sent = self.stage_sent;
        let previous_top = self.stage_top;
        if sent && previous_top != Some(top) {
            let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
            jlog!("[AgentShow] STAGE_ZORDER_CHANGED gen={gen} top={top} previous={previous_top:?} video={video_active}");
        }
        let monitor_rect = display::target("").map(|monitor| monitor.rect);
        let (width, height) = monitor_rect
            .map(|rect| ((rect.2 - rect.0).max(16) as u32, (rect.3 - rect.1).max(16) as u32))
            .unwrap_or((1920, 1080));
        let pdf_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Pdf)
            .map(|current| current.com_gen);
        if let Some(gen) = pdf_gen {
            if let Some(pdf) = self.pdf.as_mut() {
                pdf.want(width, height, gen);
            }
        }
        let pdf_view = pdf_gen.and_then(|gen| self.pdf.as_ref().and_then(|pdf| pdf.frame(gen)));
        let image_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Image)
            .map(|current| current.com_gen);
        let image_view = image_gen.and_then(|_| self.image.as_ref().and_then(agent_image::ImageRuntime::frame).cloned());
        let raster_gen = self.current.as_ref().filter(|current| current.is_raster())
            .map(|current| current.com_gen);
        let raster_view = raster_gen.and_then(|_| self.raster.as_ref().and_then(agent_raster::RasterRuntime::frame));
        let material_visible = image_view.is_some() || raster_view.is_some() || pdf_view.is_some();
        let scene = self.scene.clone();
        let scene_extra = self.scene_received.elapsed().as_millis() as u64;
        let overlay = if material_visible {
            None
        } else if let Some(scene) = scene.as_ref().filter(|scene| scene.kind == SceneKind::Timer) {
            scene.timer.as_ref().map(|timer| {
                let info = crate::network::net::TimerInfo {
                    countdown: timer.countdown,
                    total: timer.total,
                    elapsed: timer.elapsed_ms + if timer.running { scene_extra } else { 0 },
                    running: timer.running,
                };
                let (text, phase) = presentator_core::timer_text(&info, 0);
                native_stage::SceneOverlay::Timer { text, phase }
            })
        } else if scene.as_ref().is_some_and(|scene| scene.kind == SceneKind::Clock) {
            let time = screen::local_time();
            Some(native_stage::SceneOverlay::Clock {
                time: format!("{:02}:{:02}", time.h, time.m),
                date: screen::date_text(&time),
            })
        } else {
            None
        };
        let background_frame = if material_visible {
            None
        } else {
            if let Some(background) = self.bg.as_mut() {
                let _ = background.tick();
                Some(background.frame().clone())
            } else {
                None
            }
        };
        let selected = image_view.as_ref().map(|frame| (frame, false)).or_else(|| {
            raster_view.as_ref().map(|(_, frame, _)| (frame, false))
        }).or_else(|| {
            pdf_view.as_ref().map(|(_, frame, _)| (frame, false))
        }).or_else(|| background_frame.as_ref().map(|frame| (frame, true)));
        let presented = self.native_stage.present(
            selected.map(|(frame, _)| frame),
            selected.is_some_and(|(_, cover)| cover),
            overlay,
        );
        if let Err(error) = presented {
            if self.current.is_some() {
                self.fail_current(format!("нативная сцена недоступна: {error}"));
            } else {
                self.status.error = Some(format!("нативная сцена недоступна: {error}"));
                self.dirty = true;
            }
            return;
        }
        let painted = presented.unwrap_or(false);
        self.stage_sent = true;
        self.stage_top = Some(top);
        if top && (!sent || previous_top != Some(true)) {
            self.native_stage.focus();
            let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
            jlog!("[AgentShow] STAGE_FOCUS_REQUESTED show={gen} previous_top={previous_top:?}");
        }
        if !material_visible && background_frame.is_some() {
            self.bg_shown |= painted;
        }
        if !video_active {
            ppt::stage_topmost(top);
        }
        if let Some(rect) = monitor_rect {
            display::fit_hwnd(ppt::own_stage_window(), rect, 1);
        }
        if painted {
            if let Some(gen) = image_gen.filter(|_| image_view.is_some()) {
                self.image_presented(gen);
            }
            if let (Some(gen), Some((page, frame, true))) = (pdf_gen, pdf_view) {
                self.pdf_presented(gen, page, frame);
            }
            if let (Some(gen), Some((slide, frame, true))) = (raster_gen, raster_view) {
                self.raster_presented(gen, slide, frame);
            }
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
    }

    /// Тестовый локальный цикл видео без egui-окна/сцены.
    #[cfg(test)]
    pub(crate) fn poll_video_test(&mut self) {
        self.poll_resolve();
        self.poll_video();
        self.poll_video_release();
        self.promote_queued();
        self.tick();
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.stopping = true;
        let lifecycle = self.players.shutdown();
        if lifecycle.retained > 0 {
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] SHUTDOWN_RETAINED players={} unknown={}",
                lifecycle.retained,
                lifecycle.unknown
            );
        }
        self.reset_goto();
        self.resolving = None;
        if let Some(queued) = self.queued_open.take() {
            self.unpin_file(&queued.file, queued.pinned);
        }
        if let Some((_, file, pinned, _)) = self.pse_preparing.take() {
            self.unpin_file(&file, pinned);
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
        if !self.pse.shutdown_preparation(Duration::from_millis(50)) {
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] PSE_PREPARE_SHUTDOWN_UNCONFIRMED worker=running"
            );
        }
        self.stage_visible = false;
        self.native_stage.destroy();
        ppt::grab_esc(false);
        ppt::grab_chairman_navigation(false);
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
        ppt::grab_chairman_navigation(false);
        ppt::install_esc_hook(|| {});
    }
}

#[cfg(test)]
mod tests;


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
        let root = std::env::temp_dir().join(format!("presentator_pdf_pin_{}", crate::network::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
        let root = std::env::temp_dir().join(format!("presentator_image_pin_{}", crate::network::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
        let root = std::env::temp_dir().join(format!("presentator_video_pin_{}", crate::network::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
    fn agent_show_tracks_video_hwnd_until_release() {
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
        let root = std::env::temp_dir().join(format!("presentator_pdf_pin_lost_{}", crate::network::net::unique_prefix()));
        let cache = Arc::new(std::sync::Mutex::new(fleet::transfer::Cache::open(&root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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

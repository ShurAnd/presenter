//! FIX №6.4: независимый оконный runtime оператора.
//!
//! Он не является участником Fleet, не получает show_id демонстрационного
//! устройства, не входит в N/N, retired, ошибки и файловую синхронизацию.
//! Материал открывается только по явной настройке «Запускать материал у
//! оператора» и всегда в обычном оконном режиме.

use super::*;
use crate::fleet::protocol::{FileMeta, VideoControl, VideoPhase, VideoStatus};
use crate::material::MaterialKind;
use std::collections::VecDeque;

const OPERATOR_OPEN_TIMEOUT: Duration = Duration::from_secs(25);
const OPERATOR_RELEASE_TIMEOUT: Duration = Duration::from_secs(12);
const OPERATOR_PPT_ECHO: Duration = Duration::from_millis(1200);
const OPERATOR_PPT_RETRY_DELAY: Duration = Duration::from_millis(180);
const OPERATOR_PPT_REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
const OPERATOR_PPT_MAX_NO_PROGRESS: u8 = 3;
const OPERATOR_LOCAL_INTENT_STABLE: Duration = Duration::from_millis(600);
const OPERATOR_UNKNOWN_CLICK_WAIT: Duration = Duration::from_secs(3);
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
    pub(crate) group_id: u64,
    pub(crate) kind: MaterialKind,
    pub(crate) file: FileMeta,
    pub(crate) path: PathBuf,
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
}

struct OperatorPdf {
    gen: u64,
    request_seq: u64,
    preview: pdf_preview::PdfPreview,
    total: Option<u32>,
    page: u32,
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

struct OperatorVideo {
    gen: u64,
    player: video::Video,
    hwnd: Option<isize>,
    phase: VideoPhase,
    position: Option<f64>,
    duration: Option<f64>,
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
    pdf: Option<OperatorPdf>,
    image: Option<OperatorImage>,
    video: Option<OperatorVideo>,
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
    }

    pub(crate) fn button_label(&self) -> &'static str {
        match self.state {
            OperatorRuntimeState::Hidden => "Показать",
            OperatorRuntimeState::Visible | OperatorRuntimeState::Opening => "Скрыть",
            OperatorRuntimeState::Failed => "Восстановить",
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
    pub(crate) fn operator_runtime_material_key(&self) -> Option<OperatorMaterial> {
        let active = self.show_control.active()?;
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
                    .filter(|source| source.sha256.eq_ignore_ascii_case(&active.material.sha256))
                    .map(|source| source.path.clone())
            })
            .or_else(|| {
                self.recovery_material_source
                    .as_ref()
                    .filter(|source| !source.trim().is_empty())
                    .map(PathBuf::from)
            })?;
        Some(OperatorMaterial {
            group_id: active.group_id,
            kind: active.kind?,
            file: active.material.clone(),
            path: source,
        })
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

    pub(crate) fn operator_runtime_toggle_visibility(&mut self) {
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
            OperatorRuntimeState::Visible | OperatorRuntimeState::Opening => {
                self.operator_runtime.visible = false;
                self.operator_runtime.visibility_policy_hidden = true;
                self.operator_runtime.state = OperatorRuntimeState::Hidden;
                self.operator_runtime_apply_visibility(false);
                self.ui.status = "Окно оператора скрыто; показ и группа продолжаются".into();
                jlog!("[OperatorRuntime] OPERATOR_WINDOW_HIDDEN source=button");
            }
            OperatorRuntimeState::Hidden => {
                self.operator_runtime.visible = true;
                self.operator_runtime.visibility_policy_hidden = false;
                self.operator_runtime.state = if self.operator_runtime.has_backend() {
                    OperatorRuntimeState::Visible
                } else {
                    OperatorRuntimeState::Opening
                };
                self.operator_runtime_apply_visibility(true);
                self.operator_runtime_check_lost_window();
                self.ui.status = "Окно оператора показано".into();
                jlog!("[OperatorRuntime] OPERATOR_WINDOW_SHOWN source=button");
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
            self.operator_runtime.error =
                Some("не удалось определить локальный источник материала".into());
            self.operator_runtime.state = OperatorRuntimeState::Failed;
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
        self.operator_runtime.catch_up = material.kind == MaterialKind::PowerPoint;
        self.operator_runtime.catch_up_since = Instant::now();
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
            self.ui.status = format!("Операторское окно не открыто: {error}");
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
        }
        self.operator_runtime.image = None;
        if let Some(mut video) = self.operator_runtime.video.take() {
            closing.done = video.player.stop_async();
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
        self.operator_runtime.closing = Some(closing);
        self.operator_runtime.state = OperatorRuntimeState::Closing;
        self.operator_runtime.visible = true;
        jlog!(
            "[OperatorRuntime] OPERATOR_RUNTIME_CLOSE_REQUESTED reason={reason} gen={generation} format={kind:?}"
        );
    }

    /// Проверить подтверждение освобождения предыдущего runtime и, если оно
    /// получено, открыть только последний ожидающий материал.
    fn operator_runtime_poll_release(&mut self, now: Instant) {
        let Some(closing) = self.operator_runtime.closing.as_ref() else { return };
        let gen = closing.generation;
        let wait_ppt = closing.wait_ppt;
        let waited_ms = now.duration_since(closing.started).as_millis();
        let close_reason = closing.reason.clone();
        let poll = operator_release_poll(
            closing.done.as_ref(),
            wait_ppt,
            closing.deadline,
            now,
        );
        if poll == ReleasePoll::Confirmed {
            self.operator_runtime.closing = None;
            self.operator_runtime.state = if self.cfg.operator_show_material {
                OperatorRuntimeState::Idle
            } else {
                OperatorRuntimeState::Disabled
            };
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
        let Some(active) = self.show_control.active() else {
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            return;
        };
        if self.operator_runtime.closing.is_some()
            || pending.material.group_id != active.group_id
            || !pending
                .material
                .file
                .sha256
                .eq_ignore_ascii_case(&active.material.sha256)
        {
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            return;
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
        self.ppt
            .host
            .open(gen, &material.path, true, "", None, 0)
            .map_err(|error| format!("PowerPoint: {error}"))?;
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
        let visible = self.operator_runtime.visible;
        let mut lost = None;
        if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
            if ppt.hwnd != 0 {
                let identity =
                    ppt::OperatorWindowIdentity::from_host(&self.ppt.host, ppt.hwnd, ppt.gen);
                let current_generation = self.ppt.host.current_generation();
                let result = if visible {
                    ppt::show_operator_slideshow(
                        identity,
                        &ppt.doc_name,
                        foreground,
                        current_generation,
                    )
                } else {
                    ppt::hide_operator_slideshow(
                        identity,
                        &ppt.doc_name,
                        current_generation,
                    )
                };
                if let Err(error) = result {
                    lost = Some((ppt.gen, error));
                }
            }
        }
        if let Some((gen, error)) = lost {
            self.set_operator_window_lost(
                gen,
                &format!("окно PowerPoint не подтверждено: {error}"),
            );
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
        let lost = self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
            ppt.hwnd == 0
                || ppt.hwnd != managed
                || !ppt::slideshow_window_valid(ppt.hwnd)
        });
        if lost {
            self.set_operator_window_lost(gen, "окно PowerPoint потеряно или не совпадает с managed_hwnd");
        }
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
        if self.show_control.active().is_none() && self.operator_runtime.closing.is_none() {
            return;
        }
        if self.operator_runtime.state == OperatorRuntimeState::Hidden {
            // Намеренно скрытое окно не раскрываем восстановлением Agent.
            return;
        }
        if let Some(closing) = self.operator_runtime.closing.as_ref() {
            if closing.wait_ppt
                && closing.path.is_some()
                && self.operator_runtime.state == OperatorRuntimeState::Failed
            {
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
            if self.operator_runtime.state == OperatorRuntimeState::Failed {
                // Явное действие оператора: PDF/video worker не подтвердил
                // завершение. Не выдаём это за успех, но разрешаем новый
                // runtime без бесконечного ожидания.
                let gen = closing.generation;
                self.operator_runtime.closing = None;
                self.operator_runtime.error = None;
                self.operator_runtime.notice =
                    Some("Прежний операторский worker не подтвердил завершение; выполняется явное восстановление".into());
                jlog!(
                    "[OperatorRuntime] OPERATOR_RUNTIME_RELEASE_TIMEOUT gen={gen} action=explicit_restore"
                );
                if self.show_control.active().is_some() {
                    self.operator_runtime_open_current(false);
                } else {
                    self.operator_runtime.state = OperatorRuntimeState::Idle;
                }
            }
            return;
        }
        if self.operator_runtime.state == OperatorRuntimeState::Failed
            && self.show_control.active().is_some()
        {
            self.operator_runtime_open_current(false);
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
        if self.operator_runtime.state == OperatorRuntimeState::Opening
            && now.duration_since(self.operator_runtime.opened_at) > OPERATOR_OPEN_TIMEOUT
        {
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some("операторское окно не подтвердило готовность".into());
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED reason=open_timeout");
        }
        let Some(active) = self.show_control.active() else {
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
        if self
            .operator_runtime
            .material
            .as_ref()
            .is_some_and(|material| material.group_id != group_id)
        {
            self.operator_runtime_close_material("group_changed");
        }
        if self.operator_runtime.closing.is_some() || self.operator_runtime.material.is_none() {
            return;
        }
        self.operator_runtime_poll_ppt(now);
        self.operator_runtime_process_intent(now);
        self.operator_runtime_follow_group(now);
        self.operator_runtime_follow_video(now);
        if self.operator_runtime.state.is_open() {
            self.ctx.request_repaint_after(Duration::from_millis(250));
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
            self.operator_runtime.state = OperatorRuntimeState::Failed;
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
        match event {
            ppt::PptEvent::Ready(total, hwnd) => {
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
                    ppt.ready = true;
                    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
                }
                if *hwnd == 0 {
                    self.operator_runtime.state = OperatorRuntimeState::Failed;
                    self.operator_runtime.error =
                        Some("PowerPoint не подтвердил окно управляемого показа".into());
                    return true;
                }
                self.operator_runtime.state = state;
                self.operator_runtime.error = None;
                // Однократная активация при явном открытии/включении опции.
                // Последующие слайды и позиции окно не активируют.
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
                    if pump.suppressed {
                        self.operator_runtime.state = OperatorRuntimeState::Failed;
                    }
                    if pump.error.is_some() {
                        self.operator_runtime.state = OperatorRuntimeState::Failed;
                    }
                    if pump.error.is_some() {
                        self.operator_runtime.error = pump.error;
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
                let slide = u32::try_from(*slide).ok().filter(|slide| *slide > 0);
                let visible = self.operator_runtime.visible;
                let mut lost = false;
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.slide = slide;
                    ppt.total = Some(u32::try_from(*total).unwrap_or(u32::MAX).max(1));
                    let managed = self.ppt.host.managed_hwnd();
                    lost = ppt.hwnd != 0
                        && (ppt.hwnd != managed || !ppt::slideshow_window_valid(ppt.hwnd));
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
                if lost {
                    self.set_operator_window_lost(gen, "окно PowerPoint потеряно");
                } else {
                    self.operator_runtime_after_ppt_position(now);
                }
            }
            ppt::PptEvent::Click {
                slide,
                click_index,
                click_count,
            } => {
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.slide = u32::try_from(*slide).ok().filter(|slide| *slide > 0);
                    ppt.click = *click_index;
                    ppt.click_count = *click_count;
                }
                self.operator_runtime_after_ppt_position(now);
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
            }
            ppt::PptEvent::WindowChanged { old, hwnd } => {
                if let Some(ppt) = self.operator_runtime.ppt.as_mut() {
                    ppt.hwnd = *hwnd;
                    ppt.in_flight = None;
                    ppt.suppressed = None;
                    ppt.no_progress = 0;
                    ppt.retry_at = None;
                }
                if *hwnd != 0 && self.operator_runtime.state == OperatorRuntimeState::Failed {
                    self.operator_runtime.state = if self.operator_runtime.visible {
                        OperatorRuntimeState::Visible
                    } else {
                        OperatorRuntimeState::Hidden
                    };
                    self.operator_runtime.error = None;
                    self.operator_runtime.catch_up = true;
                    self.operator_runtime.catch_up_since = now;
                }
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
                }
                self.operator_runtime.ppt = None;
                jlog!("[OperatorRuntime] OPERATOR_RUNTIME_CLOSED gen={gen} reason=closed");
            }
            ppt::PptEvent::Error(error) => {
                self.operator_runtime.state = OperatorRuntimeState::Failed;
                self.operator_runtime.error = Some(format!("PowerPoint: {error}"));
                jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED gen={gen} reason={error}");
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
            let observed = ppt.slide.map(|slide| (slide, ppt.click));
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

    fn operator_runtime_apply_ppt_outcome(&mut self, outcome: PptPumpOutcome) {
        let window_ready = outcome.started
            && self.operator_runtime.ppt.as_ref().is_some_and(|ppt| {
                ppt.ready && ppt.hwnd != 0 && ppt.suppressed.is_none()
            });
        if outcome.recovered || window_ready {
            self.operator_runtime.error = None;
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
            self.operator_runtime.state = OperatorRuntimeState::Failed;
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
        let visible = self.operator_runtime.visible;
        let Some(video) = self.operator_runtime.video.as_mut() else { return true };
        let mut closed = None;
        let mut failed = None;
        let mut mute_error = None;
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
        if let Some(error) = mute_error {
            self.operator_runtime.error = Some(error);
        }
        if let Some(error) = failed {
            self.operator_runtime.state = OperatorRuntimeState::Failed;
            self.operator_runtime.error = Some(error.clone());
            self.operator_runtime.video = None;
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_FAILED gen={gen} reason={error}");
        } else if let Some(reason) = closed {
            self.operator_runtime.video = None;
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            self.operator_runtime.closed_by_user = true;
            self.operator_runtime.material = None;
            self.operator_runtime.notice =
                Some("Окно видео закрыто; группа продолжает работу".into());
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_CLOSED gen={gen} reason={reason}");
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
            if let Some(mut pdf) = self.operator_runtime.pdf.take() {
                let request = pdf.request_seq.wrapping_add(1).max(1);
                let _ = pdf.preview.close(pdf.gen, request);
            }
            self.operator_runtime.image = None;
            self.operator_runtime.state = OperatorRuntimeState::Idle;
            self.operator_runtime.closed_by_user = true;
            self.operator_runtime.material = None;
            self.operator_runtime.viewport_open = false;
            self.ui.status = "Окно оператора закрыто; групповой показ продолжается".into();
            jlog!("[OperatorRuntime] OPERATOR_RUNTIME_CLOSED reason=user_close format=pdf_image");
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
        let page = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index())
            .unwrap_or(1);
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

fn operator_ppt_matches(ppt: &OperatorPpt, target: PptTarget) -> bool {
    if ppt.slide != Some(target.slide) {
        return false;
    }
    match target.click {
        None => true,
        Some(click) => ppt.click == Some(click),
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
    let observed = ppt.slide.map(|slide| (slide, ppt.click));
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
    if ppt.desired == Some(target) || operator_ppt_matches(ppt, target) {
        return;
    }
    ppt.desired = None;
    ppt.queued.clear();
    ppt.pending_unknown = None;
    ppt.unknown_since = None;
    ppt.retry_at = None;
    ppt.no_progress = 0;
    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
    // Неизвестный ClickCount не даёт права угадывать число шагов или
    // перескакивать на следующий слайд. Ждём подтверждения ограниченно.
    if ppt.click_count.is_none()
        && (target.click.is_some_and(|click| click > 0)
            || (ppt.click.is_some()
                && ppt.slide.is_some_and(|slide| target.slide == slide.saturating_add(1))))
    {
        ppt.pending_unknown = Some(target);
        ppt.unknown_since = Some(now);
        return;
    }
    // Переход через границу одного слайда сохраняет подтверждённые шаги
    // текущего слайда, если PowerPoint уже сообщил ClickCount.
    if let (Some(current), Some(count), Some(current_click)) =
        (ppt.slide, ppt.click_count, ppt.click)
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
                if step != target && !operator_ppt_matches(ppt, step) {
                    ppt.queued.push_back(step);
                }
            }
        }
    }
    if !operator_ppt_matches(ppt, target) {
        ppt.queued.push_back(target);
    }
    if ppt.desired.is_none() {
        ppt.desired = ppt.queued.pop_front();
    }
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
    let request_id = ppt.request_seq.wrapping_add(1).max(1);
    ppt.request_seq = request_id;
    // Позиция, которую вернёт COM после этой команды, является эхом, а не
    // самостоятельным действием оператора.
    ppt.suppress_until = now + OPERATOR_PPT_ECHO;
    let result = match target.click {
        Some(click) => host.goto_click_checked(
            ppt.gen,
            request_id,
            target.slide as usize,
            click,
            false,
        ),
        None => host.goto_checked(ppt.gen, request_id, target.slide as usize),
    };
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
    let progressed = (ppt.slide, ppt.click) != flight.started_position;
    if reached {
        ppt.no_progress = 0;
        ppt.retry_at = None;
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
    if progressed {
        ppt.no_progress = 0;
        ppt.retry_at = None;
        return outcome;
    }
    if flight.timed_out {
        // После timeout недостижимая команда не повторяется; подавление
        // снимается только достижением цели или явным восстановлением.
        return outcome;
    }
    // Успешный GotoCompleted сам по себе не доказывает достижение цели.
    ppt.no_progress = ppt.no_progress.saturating_add(1);
    if ppt.no_progress >= OPERATOR_PPT_MAX_NO_PROGRESS {
        ppt.desired = None;
        ppt.queued.clear();
        ppt.retry_at = None;
        ppt.suppressed = Some(PptSuppression {
            target: flight.target,
            reason: "нет фактического прогресса после COM-перехода".into(),
            since: now,
        });
        outcome.suppressed = true;
        outcome.error = Some(format!(
            "операторский переход {}/{:?} не изменил позицию после {} попыток; повтор подавлен",
            flight.target.slide,
            flight.target.click,
            OPERATOR_PPT_MAX_NO_PROGRESS
        ));
        outcome.notice =
            Some("Операторское окно не достигло цели; повторные коррекции остановлены".into());
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_NO_PROGRESS gen={} slide={} click={:?} attempts={}",
            ppt.gen,
            flight.target.slide,
            flight.target.click,
            ppt.no_progress
        );
    } else {
        // Ограниченная повторная сверка: не чаще, чем раз в RETRY_DELAY.
        ppt.retry_at = Some(now + OPERATOR_PPT_RETRY_DELAY);
        outcome.notice = Some("Позиция PowerPoint не подтвердила шаг; выполняется повторная сверка".into());
        jlog!(
            "[OperatorRuntime] OPERATOR_NAV_NO_PROGRESS_RETRY gen={} slide={} click={:?} attempt={}",
            ppt.gen,
            flight.target.slide,
            flight.target.click,
            ppt.no_progress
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            suppressed: None,
            path: PathBuf::from("C:\\deck.pptx"),
            doc_name: "deck.pptx".into(),
            suppress_until: Instant::now(),
            last_observed: Some((slide, Some(click))),
            observed_since: Instant::now(),
            blocked_notice_at: None,
            blocked_position: None,
            intent_sent_for: None,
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
    fn pending_unknown_and_catch_up_block_false_navigation_intent() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.slide = Some(4);
        ppt.click = Some(0);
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

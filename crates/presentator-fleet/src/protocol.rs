//! Версионируемый протокол управления агентами показа. Полностью независим от
//! классического WebSocket-протокола Presentator (`C2S`/`S2C`): другой порт,
//! другие сообщения, другая авторизация.
//!
//! Диагностика, передача файлов и типизированный удалённый PowerPoint.
//! Произвольное выполнение команд и путей запрещено.

use presentator_core::interactive::{InteractiveRegionId, MediaIdentity, TriggerIdentity};
use presentator_core::material::{DisplayMode, MaterialKind};
use serde::{Deserialize, Serialize};

/// Версия протокола агентов. Не зависит от версии приложения.
///
/// 4 — явное намерение подключения (`manual`), типизированное принудительное
/// отключение/удаление и разделение обычной авторизации и повторной регистрации.
/// Проводной формат несовместим с версией 3.
/// Пакет 14.0 добавляет только optional capability-gated messages и сохраняет 4:
/// несогласованные новые enum variants не отправляются старым узлам.
pub const FLEET_PROTOCOL_VERSION: u32 = 4;
/// Порт по умолчанию (классический сервер использует 14999).
pub const DEFAULT_PORT: u16 = 15900;
/// Верхний предел одного входящего сообщения.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Сколько секунд агент шлёт heartbeat.
pub const HEARTBEAT_SECS: u64 = 5;
/// Через сколько секунд без активности агент считается потерянным.
pub const INACTIVITY_TIMEOUT_SECS: u64 = 15;
/// Тайм-аут полного handshake (TLS + WebSocket + Hello/challenge/регистрация).
pub const HANDSHAKE_TIMEOUT_SECS: u64 = 10;
/// Тайм-аут результата диагностической команды.
pub const COMMAND_TIMEOUT_SECS: u64 = 6;

/// Что потенциально умеет устройство. `Unknown` — достоверно не определено,
/// `Detected` — возможность найдена локально. Реализованность удалённого показа
/// этим не утверждается (первый этап его не содержит).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    #[default]
    Unknown,
    Detected,
    Unavailable
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AgentCapabilities {
    /// PowerPoint найден локально (без запуска).
    pub powerpoint: Capability,
    /// Локальный показ PDF/видео/картинок в этой сборке существует.
    pub pdf: bool,
    pub video: bool,
    pub image: bool,
    /// Общий транспорт удалённого показа; конкретные форматы пе речислены отдельно .
    pub remote_show: bool,
    /// Приём файлов в локальный кэш Agent (Fleet, этап 3).
    #[serde(default)]
    pub file_transfer: bool,
    /// Абсолютные переходы и фактическая позиция PowerPoint (этап 5).
    #[serde(default)]
    pub slide_sync: bool,
    /// 6.7.2: Agent сообщает ClickIndex/ClickCount и принимает абсолютный
    /// GoToClick для обычных пошаговых анимаций Native PowerPoint.
    #[serde(default)]
    pub slide_animations: bool,
    /// 6.7.3: Agent управляет встроенными видео/аудио текущего слайда Native
    /// PowerPoint по абсолютному Shape.Id.
    #[serde(default)]
    pub embedded_media: bool,
    /// 14.4: адресный Muted read/write для встроенного media Shape.
    #[serde(default)]
    pub embedded_media_mute: bool,
    /// Явный запрос возврата в активный показ после локального выхода.
    #[serde(default)]
    pub show_return: bool,
    /// Приём полноразмерных PNG слайдов и хранение RasterManifest.
    #[serde(default)]
    pub raster_slides: bool,
    /// Реализованный удалённый показ последовательности PNG. 7.IMG.2 Agent
    /// умеет только принимать и кэшировать изображения, поэтому это отдельный
    /// признак, а не следствие `raster_slides`.
    #[serde(default)]
    pub raster_show: bool,
    /// 6.4.2: Agent принимает Prepare/Start/Pause/Resume/Stop/Restart/
    /// SetMuted/Close и передаёт типизированный статус видео. Отдельно от
    /// локального `video`, чтобы старый Controller не начал удалённый показ.
    #[serde(default)]
    pub video_show: bool,
    /// Agent принимает абсолютную групповую перемотку видео (`VideoControl::Seek`).
    /// Отдельный признак, чтобы старые Agent не получали неизвестную команду.
    #[serde(default)]
    pub video_seek: bool,
    /// Форматы с реализованным удалённым runtime. Пустой список у старого Agent
    /// означает только его прежний PowerPoint, а не все локальные движки.
    #[serde(default)]
    pub remote_show_materials: Vec<MaterialKind>,
    /// Agent умеет самостоятельно сообщать о навигации председателя.
    #[serde(default)]
    pub chairman_control: bool,
    /// Agent подтверждает применение или отзыв полномочий председателя.
    /// Отдельный признак нужен для совместимости с Agent 7.CHAIR.1.
    #[serde(default)]
    pub chairman_ack: bool,
    /// 6.4.4: Agent принимает полномочия председателя для группового видео и
    /// отправляет типизированные Start/Pause/Resume/Stop/Restart. Отдельно от
    /// PowerPoint chairman_control.
    #[serde(default)]
    pub chairman_video: bool,
    /// 7.6.4.2: Agent умеет продолжать недокачанный файл с сохранённого
    /// непрерывного смещения. Включается только при согласии обеих сторон.
    #[serde(default)]
    pub resume_transfer: bool,
    /// 7.6.4.4: Agent понимает абсолютный GoToClick без серии Next.
    #[serde(default)]
    pub absolute_click: bool,
    /// 6.6.4: Agent принимает typed Next/Previous без предварительного
    /// ClickIndex; Native использует COM, PSE — semantic viewer operation.
    #[serde(default)]
    pub native_action: bool,
    /// 8.11: удалённое управление демонстрационной сценой Agent без
    /// открытого show_id (фон, таймер, часы).
    #[serde(default)]
    pub scene_control: bool,
    /// 14.0: типизированный wire contract явных пользовательских намерений.
    #[serde(default)]
    pub interactive_intent: bool,
    /// 14.0: реальный маршрут перехвата navigation keys текущего Native показа.
    #[serde(default)]
    pub chairman_explicit_input: bool,
    /// Исполнительные возможности отдельных действий, а не общий флаг
    /// интерактивности для всех текущих и будущих команд.
    #[serde(default)]
    pub interactive_next: bool,
    #[serde(default)]
    pub interactive_previous: bool,
    #[serde(default)]
    pub interactive_go_to_slide: bool,
    /// 14.1: explicit hyperlink input с полной slide/shape/action identity.
    /// Текущий Native Chairman использует observation и не включает этот флаг.
    #[serde(default)]
    pub interactive_hyperlink: bool,
    /// 14.2: Chairman explicit trigger input; текущий Native route его не объявляет.
    #[serde(default)]
    pub interactive_trigger: bool,
    /// 14.2: bounded executor конкретного Shape/trigger на Native Agent.
    #[serde(default)]
    pub native_trigger: bool,
    /// 14.4.5: общий Presentator Slide Engine в Agent WebView2 без COM.
    #[serde(default)]
    pub pse: bool,
    /// 14.4.7: приоритетный аварийный возврат конкретного ShowId к фону.
    #[serde(default)]
    pub emergency_reset: bool
}

impl AgentCapabilities {
    pub fn declares_remote_show(&self, kind: MaterialKind) -> bool {
        if kind == MaterialKind::Video {
            // Видео согласуется отдельным capability video_show и намеренно
            // не входит в remote_show_materials: старый Controller не должен
            // увидеть его в старом списке и отправить Open.
            return self.remote_show && self.video_show;
        }
        self.remote_show
            && if self.remote_show_materials.is_empty() {
                kind == MaterialKind::PowerPoint
            } else {
                self.remote_show_materials.contains(&kind)
            }
    }

    pub fn supports_remote_show(&self, kind: MaterialKind) -> bool {
        self.declares_remote_show(kind)
            && if kind == MaterialKind::Video {
                self.video && self.file_transfer
            } else {
                kind != MaterialKind::PowerPoint || self.powerpoint != Capability::Unavailable
            }
    }

    pub fn supports_pse(&self) -> bool {
        self.pse && self.remote_show && self.file_transfer && self.slide_sync
    }

    pub fn supports_video_show(&self) -> bool {
        self.supports_remote_show(MaterialKind::Video)
    }

    /// Абсолютная групповая перемотка доступна только вместе с удалённым
    /// видео и явной поддержкой Seek.
    pub fn supports_video_seek(&self) -> bool {
        self.supports_video_show() && self.video_seek
    }

    /// Пошаговые анимации Native PowerPoint требуют прежней синхронизации
    /// слайдов и собственной capability 6.7.2.
    pub fn supports_slide_animations(&self) -> bool {
        self.supports_slide_animations_for(DisplayMode::Native)
    }

    pub fn supports_slide_animations_for(&self, mode: DisplayMode) -> bool {
        self.slide_animations
            && self.slide_sync
            && match mode {
                DisplayMode::Native => self.supports_remote_show(MaterialKind::PowerPoint),
                DisplayMode::Pse => self.supports_pse(),
                DisplayMode::Raster => false,
            }
    }

    /// 6.6.4: прямое действие не зависит от предварительного ClickIndex.
    /// PSE использует тот же typed command с semantic executor вместо COM.
    pub fn supports_native_action(&self) -> bool {
        self.supports_native_action_for(DisplayMode::Native)
    }

    pub fn supports_native_action_for(&self, mode: DisplayMode) -> bool {
        self.native_action
            && self.slide_sync
            && match mode {
                DisplayMode::Native => self.supports_remote_show(MaterialKind::PowerPoint),
                DisplayMode::Pse => self.supports_pse(),
                DisplayMode::Raster => false,
            }
    }

    pub fn supports_embedded_media(&self) -> bool {
        self.supports_embedded_media_for(DisplayMode::Native)
    }

    pub fn supports_embedded_media_for(&self, mode: DisplayMode) -> bool {
        self.embedded_media
            && self.slide_sync
            && match mode {
                DisplayMode::Native => self.supports_remote_show(MaterialKind::PowerPoint),
                DisplayMode::Pse => self.supports_pse(),
                DisplayMode::Raster => false,
            }
    }

    pub fn supports_embedded_media_mute(&self) -> bool {
        self.supports_embedded_media_mute_for(DisplayMode::Native)
    }

    pub fn supports_embedded_media_mute_for(&self, mode: DisplayMode) -> bool {
        self.embedded_media_mute && self.supports_embedded_media_for(mode)
    }

    /// Raster не требует PowerPoint на Agent: нужны приём PNG и реализованный
    /// RasterRuntime. Capability проверяется отдельно от Native PowerPoint.
    pub fn supports_raster_show(&self) -> bool {
        self.remote_show && self.raster_slides && self.raster_show && self.slide_sync
    }

    pub fn supports_chairman_control(&self) -> bool {
        self.supports_chairman_control_for(DisplayMode::Native)
    }

    pub fn supports_chairman_control_for(&self, mode: DisplayMode) -> bool {
        self.chairman_control
            && self.slide_sync
            && match mode {
                DisplayMode::Native => self.supports_remote_show(MaterialKind::PowerPoint),
                DisplayMode::Pse => self.supports_pse(),
                DisplayMode::Raster => false,
            }
    }

    /// Новый механизм подтверждения полномочий. Старый Agent 7.CHAIR.1
    /// продолжает работать как председатель без типизированного ack.
    pub fn supports_chairman_ack(&self) -> bool {
        self.supports_chairman_ack_for(DisplayMode::Native)
    }

    pub fn supports_chairman_ack_for(&self, mode: DisplayMode) -> bool {
        self.supports_chairman_control_for(mode) && self.chairman_ack
    }

    /// Председатель видео требует подтверждённого video_show и отдельного
    /// capability. Старый Agent не получает ни полномочий, ни команд.
    pub fn supports_video_chairman(&self) -> bool {
        self.supports_video_show() && self.chairman_video
    }

    /// Сцена Agent не зависит от открытого материала.
    pub fn supports_scene_control(&self) -> bool {
        self.scene_control
    }

    pub fn supports_interactive_intent(&self) -> bool {
        self.interactive_intent
    }

    pub fn supports_interactive_action(&self, action: &InteractiveAction) -> bool {
        self.supports_interactive_action_for(DisplayMode::Native, action)
    }

    pub fn supports_interactive_action_for(&self, mode: DisplayMode, action: &InteractiveAction) -> bool {
        self.supports_interactive_intent()
            && match action {
                InteractiveAction::Next => {
                    self.interactive_next && self.supports_native_action_for(mode)
                }
                InteractiveAction::Previous => {
                    self.interactive_previous && self.supports_native_action_for(mode)
                }
                InteractiveAction::GoToSlide { .. } => {
                    self.interactive_go_to_slide
                        && self.slide_sync
                        && (mode == DisplayMode::Native || self.supports_pse())
                }
                InteractiveAction::ActivateHyperlink { .. } => {
                    self.interactive_hyperlink && mode == DisplayMode::Native
                }
                InteractiveAction::ActivateTrigger { .. } => {
                    self.interactive_trigger && mode == DisplayMode::Native
                }
            }
    }

    pub fn supports_chairman_explicit_input(&self) -> bool {
        self.supports_chairman_explicit_input_for(DisplayMode::Native)
    }

    pub fn supports_chairman_explicit_input_for(&self, mode: DisplayMode) -> bool {
        self.supports_chairman_ack_for(mode)
            && self.chairman_explicit_input
            && self.supports_interactive_action_for(mode, &InteractiveAction::Next)
            && self.supports_interactive_action_for(mode, &InteractiveAction::Previous)
    }
}

/// 8.11: состояние демонстрационной сцены Agent без привязки к show_id.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SceneKind {
    #[default]
    Background,
    Timer,
    Clock
}

/// Параметры демонстрационного таймера. `elapsed_ms` — накопленное время на
/// момент формирования состояния; Agent продолжает отсчёт по своим монотонным
/// часам.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SceneTimer {
    pub countdown: bool,
    pub total: u32,
    pub elapsed_ms: u64,
    pub running: bool,
    #[serde(default)]
    pub revision: u64
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SceneState {
    pub kind: SceneKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<SceneTimer>,
    #[serde(default)]
    pub revision: u64
}

impl Default for SceneState {
    fn default() -> Self {
        Self {
            kind: SceneKind::Background,
            timer: None,
            revision: 0
        }
    }
}

/// 14.0: конкретное пользовательское действие. HWND, COM pointers, локальные
/// пути и экранные координаты в платформенно-независимый контракт не входят.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "c", rename_all = "snake_case")]
pub enum InteractiveAction {
    Next,
    Previous,
    GoToSlide { slide_number: u32 },
    ActivateHyperlink { region: InteractiveRegionId },
    ActivateTrigger { trigger: TriggerIdentity },
}

/// Явное намерение назначенного Chairman. AgentId и роль источника не
/// передаются: Controller выводит их из авторизованной Fleet session.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InteractiveIntent {
    pub intent_id: u64,
    pub source_sequence: u64,
    pub session_id: u64,
    pub show_id: u64,
    pub presentation_sha256: String,
    pub authority_epoch: u64,
    pub action: InteractiveAction,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractiveIntentOutcome {
    Accepted,
    Rejected,
    Duplicate,
    Stale,
    Busy,
    Unsupported,
    Cancelled,
    Unconfirmed,
    RequiresReconciliation,
}

/// Controller ordering и target revision имеют разные назначения и не
/// заменяются source sequence или OperationId. Accepted подтверждает только
/// постановку операции, а не визуальный результат участников.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InteractiveIntentAck {
    pub intent_id: u64,
    pub source_sequence: u64,
    pub show_id: u64,
    pub authority_epoch: u64,
    pub controller_sequence: u64,
    pub target_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<u64>,
    pub outcome: InteractiveIntentOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChairmanInputMode {
    #[default]
    Observation,
    Explicit,
}

/// Переданное право управления показом одному Agent. Пустое состояние
/// означает отзыв права; epoch не переиспользуется.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChairmanAuthorityState {
    pub show_id: u64,
    pub presentation_sha256: String,
    pub authority_epoch: u64
}

/// Разрешённые председателю видео абсолютные команды. Mute, выбор материала,
/// состав группы и Close сюда намеренно не входят.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChairmanVideoControl {
    Start,
    Pause,
    Resume,
    Stop,
    Restart
}

/// Намерение председателя, проверенное Controller по authority/show/SHA/epoch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChairmanVideoCommand {
    pub show_id: u64,
    pub presentation_sha256: String,
    pub authority_epoch: u64,
    pub sequence: u64,
    pub control: ChairmanVideoControl
}

/// Самостоятельная навигация председателя из подтверждённого Native runtime.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChairmanNavigationEvent {
    pub show_id: u64,
    pub presentation_sha256: String,
    pub slide: u32,
    /// 6.7.4: фактический шаг обычных анимаций, если COM его подтвердил.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_index: Option<i32>,
    /// 6.7.4: количество шагов на слайде, если доступно.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_count: Option<i32>,
    pub authority_epoch: u64,
    pub sequence: u64,
    /// Последний успешно завершённый GoTo Controller на Agent. Позволяет
    /// отличить ручной переход после команды от запоздавшего события до неё.
    #[serde(default)]
    pub goto_operation_id: u64
}

/// 6.7.4: явное намерение председателя по встроенному медиа текущего слайда.
/// Controller проверяет show/SHA/slide/Shape.Id/epoch/sequence.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChairmanMediaCommand {
    pub show_id: u64,
    pub presentation_sha256: String,
    pub slide: u32,
    pub shape_id: i32,
    pub authority_epoch: u64,
    pub sequence: u64,
    pub control: MediaControl
}

/// Подтверждение фактического применения полномочий Agent. `state = None`
/// означает отзыв. `slide` и `sequence` фиксируют базовую позицию, на которой
/// Agent начал самостоятельную навигацию.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChairmanAuthorityAck {
    pub state: Option<ChairmanAuthorityState>,
    pub applied: bool,
    pub slide: Option<u32>,
    #[serde(default)]
    pub sequence: u64,
    pub error: Option<String>
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentHello {
    pub agent_id: String,
    pub name: String,
    pub computer: String,
    pub app_version: String,
    pub protocol_version: u32,
    pub arch: String,
    pub os_version: String,
    /// Разрешение основного экрана, если удалось получить.
    pub primary_screen: Option<String>,
    pub capabilities: AgentCapabilities,
    /// Локальное предпочтение PPTX для автоматического выбора Operator.
    #[serde(default)]
    pub preferred_display_mode: DisplayMode,
    /// Явное действие пользователя «Подключиться». Одноразовый флаг: он
    /// позволяет снять состояние «отключено оператором» или начать повторную
    /// регистрацию после удаления. Автоматический backoff всегда отправляет
    /// `false`, чтобы старая попытка не отменяла действие оператора.
    #[serde(default)]
    pub manual: bool
}

/// Типизированная причина принудительного завершения сессии.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// Оператор нажал «Отключить»; доверие и место в лимите сохраняются.
    OperatorDisconnected,
    /// Устройство удалено; для подключения нужна новая регистрация.
    DeviceRemoved,
    /// Controller останавливается; повтор разрешён после перезапуска.
    ServerStopping
}

impl DisconnectReason {
    pub fn label(self) -> &'static str {
        match self {
            DisconnectReason::OperatorDisconnected => "Отключено управляющим сервером",
            DisconnectReason::DeviceRemoved => "Устройство удалено. Подключитесь повторно",
            DisconnectReason::ServerStopping => "Сервер остановлен. Переподключение"
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShowReturnPhase {
    Ready,
    WaitingMaterial,
    Restoring,
    Failed
}

/// Желаемый материал и позиция, к которым Controller разрешает вернуться.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShowReturnState {
    pub show_id: u64,
    pub intent_seq: u64,
    pub file: FileMeta,
    /// Текущая позиция оператора; `None` для одиночного изображения.
    pub position: Option<u32>,
    pub total: Option<u32>,
    /// Способ показа, к которому относится разрешение возврата.
    #[serde(default)]
    pub display_mode: DisplayMode,
    pub phase: ShowReturnPhase,
    pub error: Option<String>
}

/// Агент → управляющий сервер.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t")]
pub enum AgentToController {
    Hello(AgentHello),
    Authenticate { agent_id: String, proof: String },
    /// Первичная регистрация: временный токен приглашения и НОВЫЙ индивидуальный
    /// секрет Agent. Передаётся только внутри проверенного TLS.
    EnrollmentRequest { agent_id: String, token: String, secret: String },
    /// Аутентифицированная отмена ожидающего запроса. HMAC привязан к
    /// request_id и AgentId; чужой запрос отменить нельзя.
    CancelEnrollment { agent_id: String, request_id: String, proof: String },
    Heartbeat { agent_id: String },
    /// Ответ на предложение файла: кэш уже содержит проверенный объект,
    /// требуется передача или предложение отклонено.
    FileOfferResult {
        transfer_id: u64,
        agent_id: String,
        result: FileOfferResult
    },
    /// Файл полностью получен, размер и SHA-256 проверены, объект опубликован.
    FileReady {
        transfer_id: u64,
        agent_id: String,
        sha256: String
    },
    /// Передача не завершена; причина — в журнале и компактном уведомлении.
    FileFailed {
        transfer_id: u64,
        agent_id: String,
        reason: String
    },
    /// Последнее фактическое состояние долгой операции показа PowerPoint.
    PresentationState { status: PresentationStatus },
    /// 8.11: фактическое состояние сцены Agent (фон/таймер/часы).
    /// `accepted` — команда принята, но старый материал ещё освобождается;
    /// `applied` — сцена действительно стала активной после освобождения.
    SceneStatus {
        session_id: u64,
        operation_id: u64,
        #[serde(default)]
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>
    },
    /// Явный запрос возврата; исполняется только в текущей авторизованной сессии.
    ShowReturnRequest { session_id: u64, show_id: u64, intent_seq: u64 },
    /// Подтверждённая самостоятельная навигация председателя.
    ChairmanNavigation {
        session_id: u64,
        event: ChairmanNavigationEvent
    },
    /// Применение или отзыв полномочий подтверждён самим Agent после проверки
    /// актуального Native runtime и установки базовой позиции.
    ChairmanAuthorityAck {
        session_id: u64,
        ack: ChairmanAuthorityAck,
        /// Фактически активированный input route; старый Controller поле игнорирует.
        #[serde(default)]
        input_mode: ChairmanInputMode
    },
    /// 14.0: явное намерение до самостоятельного исполнения Native движком.
    InteractiveIntent {
        session_id: u64,
        intent: InteractiveIntent
    },
    /// Абсолютное намерение председателя для активного группового видео.
    ChairmanVideoCommand {
        session_id: u64,
        command: ChairmanVideoCommand
    },
    /// 6.7.4: явное управление встроенным медиа председателем PowerPoint.
    ChairmanMediaCommand {
        session_id: u64,
        command: ChairmanMediaCommand
    },
    /// Команда отклонена без изменения фактического показа.
    PresentationRejected {
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        error: String
    },
    CommandResult {
        command_id: u64,
        agent_id: String,
        status: CommandOutcome,
        message: String
    }
}

/// Машиночитаемая причина отказа авторизации. Агент выбирает политику
/// переподключения по коду, а не по тексту сообщения.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthRejectCode {
    /// Неверный секрет или некорректное подтверждение — повторять бессмысленно.
    InvalidCredentials,
    /// Версия протокола не совпадает — нужна другая сборка.
    UnsupportedProtocol,
    /// Сервер временно не может принять (например, AgentId ещё занят).
    TemporarilyBusy,
    /// AgentId уже обслуживается активной сессией.
    DuplicateAgentId,
    /// Нарушен порядок/формат handshake.
    ProtocolError,
    /// Сервер останавливается или перегружен.
    ServerUnavailable,
    /// Индивидуальное доверие для AgentId отсутствует.
    NotRegistered,
    /// Запрос регистрации ожидает подтверждения оператором.
    EnrollmentPending,
    /// Запрос регистрации окончательно отклонён.
    EnrollmentRejected,
    /// Срок действия приглашения истёк.
    EnrollmentExpired,
    /// Исчерпан лимит регистраций приглашения.
    EnrollmentLimit,
    /// Устройство заблокировано оператором (совместимость со старыми записями).
    DeviceBlocked,
    /// Доверие устройства отозвано (совместимость со старыми записями).
    TrustRevoked,
    /// Оператор принудительно отключил устройство; нужен явный Connect.
    OperatorDisconnected,
    /// Устройство удалено; нужна повторная регистрация по сохранённому приглашению.
    DeviceRemoved
}

impl AuthRejectCode {
    pub fn label(self) -> &'static str {
        match self {
            AuthRejectCode::InvalidCredentials => "неверный секрет",
            AuthRejectCode::UnsupportedProtocol => "несовместимая версия протокола",
            AuthRejectCode::TemporarilyBusy => "сервер временно занят",
            AuthRejectCode::DuplicateAgentId => "AgentId уже подключён",
            AuthRejectCode::ProtocolError => "ошибка протокола",
            AuthRejectCode::ServerUnavailable => "сервер недоступен",
            AuthRejectCode::NotRegistered => "устройство не зарегистрировано",
            AuthRejectCode::EnrollmentPending => "ожидается подтверждение регистрации",
            AuthRejectCode::EnrollmentRejected => "регистрация отклонена",
            AuthRejectCode::EnrollmentExpired => "приглашение истекло",
            AuthRejectCode::EnrollmentLimit => "исчерпан лимит регистраций",
            AuthRejectCode::DeviceBlocked => "устройство заблокировано",
            AuthRejectCode::TrustRevoked => "доверие устройства отозвано",
            AuthRejectCode::OperatorDisconnected => "отключено управляющим сервером",
            AuthRejectCode::DeviceRemoved => "устройство удалено; требуется повторная регистрация"
        }
    }

    /// Имеет ли смысл повторять попытку автоматически.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            AuthRejectCode::TemporarilyBusy
                | AuthRejectCode::DuplicateAgentId
                | AuthRejectCode::ServerUnavailable
                | AuthRejectCode::NotRegistered
                | AuthRejectCode::EnrollmentPending
        )
    }
}

pub use presentator_core::material::FileMeta;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PresentationPhase {
    #[default]
    Idle,
    Preparing,
    Starting,
    Shown,
    Closing,
    Failed
}

impl PresentationPhase {
    pub fn label(self) -> &'static str {
        match self {
            PresentationPhase::Idle => "Показ не запущен",
            PresentationPhase::Preparing => "Проверяется материал",
            PresentationPhase::Starting => "Запускается",
            PresentationPhase::Shown => "Показ запущен",
            PresentationPhase::Closing => "Закрывается",
            PresentationPhase::Failed => "Ошибка показа"
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Shown | PresentationPhase::Closing)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PresentationFocus {
    #[default]
    NotApplicable,
    Unknown,
    Confirmed,
    Unconfirmed
}

/// Фактическое состояние показа Agent. `Preparing`/`Starting` — только признак
/// принятой работы, `Shown` отправляется после вывода окна PowerPoint.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaPlaybackState {
    Playing,
    Paused,
    Stopped,
    NotStarted
}

/// Встроенный видео/аудиообъект текущего слайда Native/PSE.
/// `None` в полях означает, что движок не дал достоверного значения.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MediaObjectStatus {
    pub shape_id: i32,
    pub name: String,
    pub video: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<MediaPlaybackState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    /// Координаты для рамок на миниатюре: лево, верх, право, низ в долях.
    #[serde(default)]
    pub rect: [f32; 4]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PresentationStatus {
    pub session_id: u64,
    pub operation_id: u64,
    pub show_id: u64,
    pub phase: PresentationPhase,
    pub file: Option<FileMeta>,
    pub error: Option<String>,
    pub focus: PresentationFocus,
    /// Controller сбрасывает признак при Offline: прошлое состояние не считается подтверждённым.
    #[serde(default = "default_true")]
    pub confirmed: bool,
    /// Фактическая позиция PowerPoint с единицы; None — Unknown.
    #[serde(default)]
    pub current_slide: Option<u32>,
    #[serde(default)]
    pub total_slides: Option<u32>,
    /// 6.7.2: фактический шаг обычных анимаций текущего слайда Native
    /// PowerPoint. `None` — COM не дал достоверного значения. Отрицательные
    /// служебные MsoClickState не публикуются как шаг.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_index: Option<i32>,
    /// 6.7.2: количество шагов анимации на текущем слайде, если известно.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_count: Option<i32>,
    /// 14.4.5: фактическая semantic phase PSE; не является COM ClickIndex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_step_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_animation_running: Option<bool>,
    /// 6.7.3: `None` — перечисление недоступно или ошибка COM; `Some(empty)` —
    /// достоверно подтверждённое отсутствие медиа на текущем слайде.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<MediaObjectStatus>>,
    /// Монотонная версия состояния внутри Agent; защита от запоздалых сообщений.
    #[serde(default)]
    pub state_seq: u64,
    /// Фактический способ отображения. Старые сообщения означают Native.
    #[serde(default)]
    pub display_mode: DisplayMode,
    /// Типизированное состояние видео 6.4.2. Старые Agent/Controller это поле
    /// игнорируют; оно сериализуется только для принятого видео-capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoStatus>,
    /// 14.2: отдельное подтверждение trigger; ClickIndex его не заменяет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerObservation>
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoPhase {
    #[default]
    Preparing,
    Ready,
    Playing,
    Paused,
    Stopped,
    Ended,
    Closing,
    Closed,
    Failed
}

impl VideoPhase {
    pub fn label(self) -> &'static str {
        match self {
            VideoPhase::Preparing => "подготовка видео",
            VideoPhase::Ready => "видео готово",
            VideoPhase::Playing => "воспроизведение",
            VideoPhase::Paused => "пауза",
            VideoPhase::Stopped => "остановлено",
            VideoPhase::Ended => "видео завершено",
            VideoPhase::Closing => "закрытие видео",
            VideoPhase::Closed => "видео закрыто",
            VideoPhase::Failed => "ошибка видео"
        }
    }

    pub fn is_ready(self) -> bool {
        matches!(self, VideoPhase::Ready | VideoPhase::Playing | VideoPhase::Paused | VideoPhase::Stopped | VideoPhase::Ended)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct VideoStatus {
    #[serde(default)]
    pub generation: u64,
    /// 6.6.3: последняя команда VideoControl, фактически применённая этим
    /// runtime. Старые Agent не присылают поле; Controller тогда не выдаёт
    /// перемотку за подтверждённую.
    #[serde(default)]
    pub operation_id: u64,
    /// 6.6.3: последняя именно применённая команда Seek. Остаётся неизменной
    /// при Pause/Resume/Mute и позволяет подтверждать перемотку по её
    /// собственному operation_id.
    #[serde(default)]
    pub seek_operation_id: u64,
    /// 6.6.3: show_id, к которому относится команда/позиция. Старые сообщения
    /// проверяются по внешнему PresentationStatus.
    #[serde(default)]
    pub show_id: u64,
    /// SHA-256 материала, к которому относится runtime (6.4.3). Старые
    /// сообщения не содержат поле и проверяются по внешнему статусу.
    #[serde(default)]
    pub material_sha256: String,
    #[serde(default)]
    pub state: VideoPhase,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub position: Option<f64>,
    #[serde(default)]
    pub muted_desired: bool,
    #[serde(default)]
    pub muted_confirmed: Option<bool>,
    #[serde(default)]
    pub mute_error: Option<String>,
    #[serde(default)]
    pub playback_error: Option<String>
}

fn default_true() -> bool {
    true
}

fn is_native_display_mode(mode: &DisplayMode) -> bool {
    *mode == DisplayMode::Native
}

impl Default for PresentationStatus {
    fn default() -> Self {
        Self::idle()
    }
}

impl PresentationStatus {
    pub fn idle() -> Self {
        Self {
            session_id: 0,
            operation_id: 0,
            show_id: 0,
            phase: PresentationPhase::Idle,
            file: None,
            error: None,
            focus: PresentationFocus::NotApplicable,
            confirmed: true,
            current_slide: None,
            total_slides: None,
            click_index: None,
            click_count: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
            media: None,
            state_seq: 0,
            display_mode: DisplayMode::Native,
            video: None,
            trigger: None
        }
    }
}

/// Статус относится к освобождению другого (прежнего) show_id, а не к
/// фактическому состоянию текущего показа. Такой статус обновляет retired,
/// но не должен подменять Shown/Starting B в snapshot и GUI.
pub fn is_release_of_other_show(
    previous: Option<&PresentationStatus>,
    incoming: &PresentationStatus
) -> bool {
    previous.is_some_and(|previous| {
        previous.confirmed
            && previous.show_id != 0
            && incoming.show_id != 0
            && previous.show_id != incoming.show_id
            && matches!(incoming.phase, PresentationPhase::Idle | PresentationPhase::Failed)
            && (previous.phase.is_active() || previous.phase == PresentationPhase::Failed)
    })
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum VideoControl {
    Start,
    Pause,
    Resume,
    Stop,
    Restart,
    SetMuted(bool),
    /// Абсолютная позиция воспроизведения в секундах. Отправляется только
    /// Agent с capability `video_seek`; старый Agent команду не получает.
    Seek(f64)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaControl {
    Play,
    Pause,
    Resume,
    Stop,
    Restart,
    Mute,
    Unmute
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NativeAction {
    Next,
    Previous,
    ActivateTrigger { trigger: TriggerIdentity }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TriggerObservation {
    pub trigger: TriggerIdentity,
    pub visual_change: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "c")]
pub enum PresentationCommand {
    Open {
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        /// Старые записи и Agent означают Native. PSE отправляется только после capability check.
        #[serde(default, skip_serializing_if = "is_native_display_mode")]
        display_mode: DisplayMode
    },
    /// Подготовить только проверенный metadata cache выбранного PPTX. ShowId и
    /// player lease не создаются; визуальное состояние Agent не меняется.
    PsePrepare {
        operation_id: u64,
        file: FileMeta
    },
    Close {
        operation_id: u64,
        /// 0 — закрыть текущий показ; ненулевой ID защищает новый показ от старого Close.
        show_id: u64
    },
    /// Приоритетный сброс только указанного lifecycle с подтверждением фона.
    /// Отправляется отдельной очередью и только при capability emergency_reset.
    ForceReset {
        operation_id: u64,
        show_id: u64
    },
    /// Абсолютный переход PowerPoint с единицы; относительные нажатия не используются.
    GoToSlide {
        operation_id: u64,
        show_id: u64,
        slide_number: u32
    },
    /// Абсолютная PSE semantic position. Это не PowerPoint ClickIndex.
    PseGoTo {
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        semantic_step: Option<i32>
    },
    /// 6.7.2: абсолютный переход к шагу обычных анимаций Native PowerPoint.
    /// `click_index` неотрицателен; слайд и шаг проверяет Agent.
    GoToClick {
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        click_index: i32,
        /// 7.6.4.4: абсолютная коррекция шага. Optional; старый Agent
        /// игнорирует поле и использует безопасный последовательный fallback.
        #[serde(default)]
        absolute: bool
    },
    /// 6.6.4: прямое последовательное действие Native PowerPoint. Agent
    /// выполняет ровно один `Next`/`Previous`; ClickIndex не передаётся и не
    /// требуется до отправки. Старый Agent получает понятный отказ Controller.
    NativeAction {
        operation_id: u64,
        show_id: u64,
        action: NativeAction
    },
    /// 6.7.3: абсолютное управление встроенным медиа по Shape.Id текущего
    /// слайда Native/PSE. SHA-256, Material/Slide identity проверяются Agent.
    MediaControl {
        operation_id: u64,
        show_id: u64,
        presentation_sha256: String,
        slide_number: u32,
        shape_id: i32,
        control: MediaControl,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media: Option<MediaIdentity>
    },
    /// Открыть исходный PPTX в режиме последовательности PNG. Старые Agent
    /// этот вариант не получают: Controller проверяет отдельную capability.
    OpenRaster {
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        slide: u32,
        total_slides: u32,
        profile: String,
        export_version: u32
    },
    /// Абсолютные команды подготовленного VideoRuntime. Старые Agent этот
    /// вариант не получают: Controller проверяет `video_show`.
    VideoControl {
        operation_id: u64,
        show_id: u64,
        control: VideoControl
    }
}

impl PresentationCommand {
    pub fn operation_id(&self) -> u64 {
        match self {
            PresentationCommand::Open { operation_id, .. }
            | PresentationCommand::PsePrepare { operation_id, .. }
            | PresentationCommand::Close { operation_id, .. }
            | PresentationCommand::ForceReset { operation_id, .. }
            | PresentationCommand::GoToSlide { operation_id, .. }
            | PresentationCommand::PseGoTo { operation_id, .. }
            | PresentationCommand::GoToClick { operation_id, .. }
            | PresentationCommand::NativeAction { operation_id, .. }
            | PresentationCommand::MediaControl { operation_id, .. }
            | PresentationCommand::OpenRaster { operation_id, .. }
            | PresentationCommand::VideoControl { operation_id, .. } => *operation_id
        }
    }

    pub fn show_id(&self) -> u64 {
        match self {
            PresentationCommand::PsePrepare { .. } => 0,
            PresentationCommand::Open { show_id, .. }
            | PresentationCommand::Close { show_id, .. }
            | PresentationCommand::ForceReset { show_id, .. }
            | PresentationCommand::GoToSlide { show_id, .. }
            | PresentationCommand::PseGoTo { show_id, .. }
            | PresentationCommand::GoToClick { show_id, .. }
            | PresentationCommand::NativeAction { show_id, .. }
            | PresentationCommand::MediaControl { show_id, .. }
            | PresentationCommand::OpenRaster { show_id, .. }
            | PresentationCommand::VideoControl { show_id, .. } => *show_id
        }
    }

    pub fn display_mode(&self) -> DisplayMode {
        match self {
            PresentationCommand::Open { display_mode, .. } => *display_mode,
            PresentationCommand::OpenRaster { .. } => DisplayMode::Raster,
            PresentationCommand::PseGoTo { .. } | PresentationCommand::PsePrepare { .. } => DisplayMode::Pse,
            _ => DisplayMode::Native
        }
    }
}

/// Ответ Agent на предложение файла.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileOfferResult {
    Cached,
    NeedUpload,
    /// Новый Agent просит продолжить с непрерывного смещения. Вариант
    /// отправляется только если Controller объявил `resume_transfer`.
    Resume { offset: u64 },
    Rejected(String)
}

/// Управляющий сервер → агент.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t")]
pub enum ControllerToAgent {
    HelloAck {
        protocol_version: u32,
        challenge: String,
        /// Контроллер умеет принимать файлы Agent (этап 3).
        #[serde(default)]
        file_transfer: bool,
        /// Controller понимает состояния удалённого показа; у старой сборки false.
        #[serde(default)]
        remote_show: bool,
        #[serde(default)]
        slide_sync: bool,
        /// Controller принимает ClickIndex/ClickCount и GoToClick 6.7.2.
        #[serde(default)]
        slide_animations: bool,
        /// Controller принимает управление встроенным медиа 6.7.3.
        #[serde(default)]
        embedded_media: bool,
        #[serde(default)]
        show_return: bool,
        #[serde(default)]
        chairman_control: bool,
        #[serde(default)]
        chairman_ack: bool,
        #[serde(default)]
        video_show: bool,
        #[serde(default)]
        chairman_video: bool,
        /// Controller умеет принимать Resume с сохранённого смещения.
        #[serde(default)]
        resume_transfer: bool,
        /// Controller умеет отправлять абсолютный GoToClick.
        #[serde(default)]
        absolute_click: bool,
        /// Controller умеет управлять сценой Agent 8.11.
        #[serde(default)]
        scene_control: bool,
        /// 14.0: двустороннее согласование wire, input route и действий.
        #[serde(default)]
        interactive_intent: bool,
        #[serde(default)]
        chairman_explicit_input: bool,
        #[serde(default)]
        interactive_next: bool,
        #[serde(default)]
        interactive_previous: bool,
        #[serde(default)]
        interactive_go_to_slide: bool,
        #[serde(default)]
        interactive_hyperlink: bool,
        #[serde(default)]
        interactive_trigger: bool,
        #[serde(default)]
        native_trigger: bool
    },
    AuthResult {
        ok: bool,
        reason: String,
        /// Причина отказа; `None` допустим для успешного результата.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<AuthRejectCode>
    },
    EnrollmentPending {
        request_id: String,
        code: String,
        retry_after_secs: u64,
        /// Unix-время окончания именно этой попытки. Бессрочное приглашение
        /// не делает pending-запрос бессрочным.
        #[serde(default)]
        expires_at: u64
    },
    EnrollmentAccepted { agent_id: String },
    EnrollmentRejected { reason: String, code: Option<AuthRejectCode> },
    EnrollmentCancelled { request_id: String },
    Registered {
        session_id: u64,
        heartbeat_secs: u64,
        /// Контроллер поддерживает передачу файлов (этап 3).
        #[serde(default)]
        file_transfer: bool,
        #[serde(default)]
        remote_show: bool,
        #[serde(default)]
        slide_sync: bool,
        /// Controller принимает ClickIndex/ClickCount и GoToClick 6.7.2.
        #[serde(default)]
        slide_animations: bool,
        /// Controller принимает управление встроенным медиа 6.7.3.
        #[serde(default)]
        embedded_media: bool,
        #[serde(default)]
        show_return: bool,
        #[serde(default)]
        chairman_control: bool,
        #[serde(default)]
        chairman_ack: bool,
        /// Controller принимает сетевые команды и статусы видео 6.4.2.
        #[serde(default)]
        video_show: bool,
        /// Controller принимает команды председателя видео 6.4.4.
        #[serde(default)]
        chairman_video: bool,
        /// Controller умеет принимать Resume с сохранённого смещения.
        #[serde(default)]
        resume_transfer: bool,
        /// Controller умеет отправлять абсолютный GoToClick.
        #[serde(default)]
        absolute_click: bool,
        /// Controller умеет управлять сценой Agent 8.11.
        #[serde(default)]
        scene_control: bool,
        /// 14.0: двустороннее согласование wire, input route и действий.
        #[serde(default)]
        interactive_intent: bool,
        #[serde(default)]
        chairman_explicit_input: bool,
        #[serde(default)]
        interactive_next: bool,
        #[serde(default)]
        interactive_previous: bool,
        #[serde(default)]
        interactive_go_to_slide: bool,
        #[serde(default)]
        interactive_hyperlink: bool,
        #[serde(default)]
        interactive_trigger: bool,
        #[serde(default)]
        native_trigger: bool
    },
    HeartbeatAck,
    Command { command_id: u64, command: FleetCommand },
    /// Долгая операция показа не входит в шестисекундный диагностический timeout.
    /// Команда удалённого показа привязана к конкретной авторизованной сессии.
    /// Старое сообщение не должно исполняться после переподключения Agent.
    PresentationCommand {
        #[serde(default)]
        session_id: u64,
        command: PresentationCommand
    },
    /// 8.11: состояние сцены не требует открытого show_id. Отправляется только
    /// Agent с capability `scene_control`.
    SceneCommand {
        session_id: u64,
        operation_id: u64,
        scene: SceneState
    },
    /// Отправляется только Agent с согласованной capability `show_return`.
    ShowReturnState { session_id: u64, state: Option<ShowReturnState> },
    /// Право самостоятельной навигации; только Agent с `chairman_control`.
    ChairmanAuthority { session_id: u64, state: Option<ChairmanAuthorityState> },
    /// 14.0: результат admission отдельного intent; Applied/Observed участников
    /// продолжают приходить существующими PresentationStatus сообщениями.
    InteractiveIntentAck { session_id: u64, ack: InteractiveIntentAck },
    /// Предложение файла: Agent проверяет кэш и отвечает FileOfferResult.
    /// `raster` отправляется только Agent с capability `raster_slides`.
    FileOffer {
        transfer_id: u64,
        file: FileMeta,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raster: Option<super::raster::RasterSlideMetadata>
    },
    /// Все блоки переданы; Agent проверяет размер/SHA-256 и отвечает FileReady.
    FileFinish { transfer_id: u64 },
    /// Отмена передачи (удаление материала, обрыв, остановка).
    FileCancel { transfer_id: u64, reason: String },
    /// Принудительное завершение: Agent должен прекратить автоматические
    /// попытки до явного действия пользователя.
    Disconnect { reason: DisconnectReason },
    Error { reason: String }
}

/// Разрешённые диагностические команды первого этапа.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "c")]
pub enum FleetCommand {
    Ping,
    Identify,
    RequestStatus
}

impl FleetCommand {
    pub fn label(&self) -> &'static str {
        match self {
            FleetCommand::Ping => "Проверить",
            FleetCommand::Identify => "Идентифицировать",
            FleetCommand::RequestStatus => "Запросить состояние"
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    Ok,
    Error,
    Rejected,
    Timeout,
    Offline
}

impl CommandOutcome {
    pub fn label(self) -> &'static str {
        match self {
            CommandOutcome::Ok => "выполнено",
            CommandOutcome::Error => "ошибка",
            CommandOutcome::Rejected => "отклонено",
            CommandOutcome::Timeout => "тайм-аут",
            CommandOutcome::Offline => "офлайн"
        }
    }
}

/// Разбор входящего текстового сообщения с ограничением размера.
pub fn decode_agent<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err("сообщение слишком большое".into());
    }
    serde_json::from_str(text).map_err(|_| "некорректное сообщение протокола".into())
}

pub fn decode_controller<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err("сообщение слишком большое".into());
    }
    serde_json::from_str(text).map_err(|_| "некорректное сообщение протокола".into())
}

pub fn encode<T: Serialize>(msg: &T) -> Result<String, String> {
    serde_json::to_string(msg).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_agent_messages() {
        let hello = AgentToController::Hello(AgentHello {
            agent_id: "id-1".into(),
            name: "Планшет 01".into(),
            computer: "PC".into(),
            app_version: "3.1.0".into(),
            protocol_version: FLEET_PROTOCOL_VERSION,
            arch: "x86_64".into(),
            os_version: "Windows 10".into(),
            primary_screen: Some("1920x1080".into()),
            capabilities: AgentCapabilities::default(),
            preferred_display_mode: DisplayMode::Native,
            manual: false
        });
        let text = encode(&hello).unwrap();
        let back: AgentToController = decode_agent(&text).unwrap();
        assert_eq!(hello, back);
        let cmd = ControllerToAgent::Command { command_id: 7, command: FleetCommand::Ping };
        let text = encode(&cmd).unwrap();
        let back: ControllerToAgent = decode_controller(&text).unwrap();
        assert_eq!(cmd, back);
    }

    #[test]
    fn malformed_and_oversized_messages_are_rejected() {
        assert!(decode_agent::<AgentToController>("{").is_err());
        assert!(decode_agent::<AgentToController>(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
        assert!(decode_agent::<AgentToController>(r#"{"t":"NoSuchMessage"}"#).is_err());
    }

    #[test]
    fn unknown_command_type_is_rejected() {
        assert!(decode_controller::<ControllerToAgent>(r#"{"t":"Command","command_id":1,"command":{"c":"RunPowerShell"}}"#).is_err());
    }

    #[test]
    fn command_outcomes_are_stable() {
        assert_eq!(CommandOutcome::Ok.label(), "выполнено");
        assert_eq!(FleetCommand::Identify.label(), "Идентифицировать");
    }

    #[test]
    fn old_controller_messages_default_file_transfer_to_false() {
        // Сборка без расширения не присылает поле — новый Agent видит false
        // и не ждёт предложений файлов.
        let ack: ControllerToAgent =
            decode_controller(r#"{"t":"HelloAck","protocol_version":4,"challenge":"x"}"#).unwrap();
        match ack {
            ControllerToAgent::HelloAck { file_transfer, remote_show, show_return, .. } => {
                assert!(!file_transfer);
                assert!(!remote_show);
                assert!(!show_return);
            }
            other => panic!("ожидался HelloAck: {other:?}")
        }
        let reg: ControllerToAgent =
            decode_controller(r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#).unwrap();
        match reg {
            ControllerToAgent::Registered { file_transfer, remote_show, show_return, .. } => {
                assert!(!file_transfer);
                assert!(!remote_show);
                assert!(!show_return);
            }
            other => panic!("ожидался Registered: {other:?}")
        }
    }

    #[test]
    fn old_agent_capabilities_default_file_transfer_to_false() {
        let caps: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"unknown","pdf":true,"video":true,"image":true,"remote_show":false}"#
        )
        .unwrap();
        assert!(!caps.file_transfer);
        assert!(!caps.show_return);
        assert!(!caps.chairman_control);
        assert!(!caps.chairman_ack);
    }

    #[test]
    fn chairman_authority_and_navigation_roundtrip_with_legacy_defaults() {
        let state = ChairmanAuthorityState {
            show_id: 21,
            presentation_sha256: "a".repeat(64),
            authority_epoch: 7
        };
        let authority = ControllerToAgent::ChairmanAuthority { session_id: 4, state: Some(state.clone()) };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&authority).unwrap()).unwrap(), authority);
        let event = ChairmanNavigationEvent {
            show_id: 21,
            presentation_sha256: "a".repeat(64),
            slide: 10,
            click_index: None,
            click_count: None,
            authority_epoch: 7,
            sequence: 3,
            goto_operation_id: 0
        };
        let navigation = AgentToController::ChairmanNavigation { session_id: 4, event: event.clone() };
        assert_eq!(decode_agent::<AgentToController>(&encode(&navigation).unwrap()).unwrap(), navigation);
        let ack = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(10),
            sequence: 3,
            error: None
        };
        let message = AgentToController::ChairmanAuthorityAck { session_id: 4, ack: ack.clone(), input_mode: ChairmanInputMode::Explicit };
        assert_eq!(decode_agent::<AgentToController>(&encode(&message).unwrap()).unwrap(), message);
        let revoked = ChairmanAuthorityAck {
            state: None,
            applied: true,
            slide: None,
            sequence: 0,
            error: None
        };
        let message = AgentToController::ChairmanAuthorityAck { session_id: 4, ack: revoked, input_mode: ChairmanInputMode::Observation };
        assert_eq!(decode_agent::<AgentToController>(&encode(&message).unwrap()).unwrap(), message);
        let legacy: ControllerToAgent =
            decode_controller(r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#).unwrap();
        match legacy {
            ControllerToAgent::Registered { chairman_control, chairman_ack, .. } => {
                assert!(!chairman_control);
                assert!(!chairman_ack);
            }
            other => panic!("ожидалось Registered: {other:?}")
        }
        let caps: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"slide_sync":true}"#
        ).unwrap();
        assert!(!caps.chairman_control);
        assert!(!caps.chairman_ack);
        assert!(!caps.supports_chairman_control());
        assert!(!caps.supports_chairman_ack());
        let legacy_chair: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"slide_sync":true,"chairman_control":true}"#
        ).unwrap();
        assert!(legacy_chair.supports_chairman_control());
        assert!(!legacy_chair.supports_chairman_ack());
        assert!(AgentCapabilities {
            chairman_control: true,
            chairman_ack: true,
            remote_show: true,
            slide_sync: true,
            powerpoint: Capability::Detected,
            ..AgentCapabilities::default()
        }.supports_chairman_ack());
    }

    #[test]
    fn resume_capability_and_offer_result_are_optional_and_backward_compatible() {
        let legacy_caps: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"file_transfer":true}"#
        ).unwrap();
        assert!(!legacy_caps.resume_transfer);
        assert!(!legacy_caps.absolute_click);
        let caps = AgentCapabilities {
            file_transfer: true,
            resume_transfer: true,
            ..legacy_caps
        };
        assert!(serde_json::from_str::<AgentCapabilities>(&encode(&caps).unwrap()).unwrap().resume_transfer);
        let legacy_offer = ControllerToAgent::FileOffer {
            transfer_id: 1,
            file: FileMeta { sha256: "a".repeat(64), size: 100, name: "deck.pptx".into() },
            raster: None,
        };
        let text = encode(&legacy_offer).unwrap();
        assert!(!text.contains("resume"));
        let result = AgentToController::FileOfferResult {
            transfer_id: 1,
            agent_id: "agent".into(),
            result: FileOfferResult::Resume { offset: 90 },
        };
        assert_eq!(
            decode_agent::<AgentToController>(&encode(&result).unwrap()).unwrap(),
            result
        );
        let legacy: ControllerToAgent = decode_controller(
            r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#
        ).unwrap();
        let ControllerToAgent::Registered { resume_transfer, .. } = legacy else {
            panic!("Registered")
        };
        assert!(!resume_transfer);
    }

    #[test]
    fn file_offer_roundtrip() {
        let msg = ControllerToAgent::FileOffer {
            transfer_id: 42,
            file: FileMeta {
                sha256: "a".repeat(64),
                size: 12345,
                name: "Доклад.pptx".into()
            },
            raster: None,
        };
        let text = encode(&msg).unwrap();
        assert_eq!(decode_controller::<ControllerToAgent>(&text).unwrap(), msg);
    }

    #[test]
    fn enrollment_messages_roundtrip() {
        let req = AgentToController::EnrollmentRequest {
            agent_id: "id".into(), token: "a".repeat(64), secret: "b".repeat(64)
        };
        let text = encode(&req).unwrap();
        assert_eq!(decode_agent::<AgentToController>(&text).unwrap(), req);
        for msg in [
            ControllerToAgent::EnrollmentPending { request_id: "r".into(), code: "123456".into(), retry_after_secs: 3, expires_at: 0 },
            ControllerToAgent::EnrollmentAccepted { agent_id: "id".into() },
            ControllerToAgent::EnrollmentRejected { reason: "no".into(), code: Some(AuthRejectCode::EnrollmentRejected) }
        ] {
            let text = encode(&msg).unwrap();
            assert_eq!(decode_controller::<ControllerToAgent>(&text).unwrap(), msg);
        }
    }

    #[test]
    fn auth_rejection_code_is_wire_typed() {
        let msg = ControllerToAgent::AuthResult {
            ok: false, reason: "занято".into(), code: Some(AuthRejectCode::DuplicateAgentId)
        };
        let text = encode(&msg).unwrap();
        assert!(text.contains("\"code\":\"duplicate_agent_id\""));
        let back: ControllerToAgent = decode_controller(&text).unwrap();
        assert_eq!(msg, back);
        // Старый сервер без code читается как None, а не как ошибка разбора.
        let legacy: ControllerToAgent =
            decode_controller(r#"{"t":"AuthResult","ok":false,"reason":"нет"}"#).unwrap();
        assert!(matches!(legacy, ControllerToAgent::AuthResult { code: None, .. }));
    }

    #[test]
    fn presentation_commands_and_long_running_states_roundtrip() {
        let file = FileMeta { sha256: "a".repeat(64), size: 123, name: "Доклад.ppsx".into() };
        let open = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::Open { operation_id: 71, show_id: 9, file: file.clone(), display_mode: DisplayMode::Native }
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&open).unwrap()).unwrap(), open);
        let mut status = PresentationStatus::idle();
        status.session_id = 4;
        status.operation_id = 71;
        status.show_id = 9;
        status.phase = PresentationPhase::Starting;
        status.file = Some(file);
        let message = AgentToController::PresentationState { status };
        assert_eq!(decode_agent::<AgentToController>(&encode(&message).unwrap()).unwrap(), message);
        let close = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::Close { operation_id: 72, show_id: 9 }
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&close).unwrap()).unwrap(), close);
        let reset = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::ForceReset { operation_id: 73, show_id: 9 }
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&reset).unwrap()).unwrap(), reset);
    }

    #[test]
    fn show_return_roundtrip_and_capability_defaults() {
        let state = ShowReturnState {
            show_id: 9,
            intent_seq: 4,
            file: FileMeta { sha256: "a".repeat(64), size: 123, name: "deck.pptx".into() },
            position: Some(7),
            total: Some(24),
            display_mode: DisplayMode::Native,
            phase: ShowReturnPhase::Ready,
            error: None
        };
        let message = ControllerToAgent::ShowReturnState { session_id: 3, state: Some(state) };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&message).unwrap()).unwrap(), message);
        let request = AgentToController::ShowReturnRequest { session_id: 3, show_id: 9, intent_seq: 4 };
        assert_eq!(decode_agent::<AgentToController>(&encode(&request).unwrap()).unwrap(), request);
    }

    #[test]
    fn slide_navigation_roundtrip_and_legacy_defaults() {
        let command = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::GoToSlide { operation_id: 81, show_id: 9, slide_number: 7 }
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&command).unwrap()).unwrap(), command);
        let native = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::NativeAction {
                operation_id: 82,
                show_id: 9,
                action: NativeAction::Previous
            }
        };
        assert_eq!(
            decode_controller::<ControllerToAgent>(&encode(&native).unwrap()).unwrap(),
            native
        );
        let mut status = PresentationStatus::idle();
        status.session_id = 4;
        status.show_id = 9;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(7);
        status.total_slides = Some(24);
        status.state_seq = 42;
        let state = AgentToController::PresentationState { status };
        assert_eq!(decode_agent::<AgentToController>(&encode(&state).unwrap()).unwrap(), state);
        let legacy: PresentationStatus = serde_json::from_str(
            r#"{"session_id":4,"operation_id":1,"show_id":9,"phase":"shown","file":null,"error":null,"focus":"unknown","confirmed":true}"#,
        )
        .unwrap();
        assert_eq!(legacy.current_slide, None);
        assert_eq!(legacy.total_slides, None);
        assert_eq!(legacy.state_seq, 0);
        let caps: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"file_transfer":true}"#,
        )
        .unwrap();
        assert!(!caps.slide_sync);
        assert!(!caps.native_action);
        assert!(!caps.supports_native_action());
        let with_native: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"file_transfer":true,"slide_sync":true,"native_action":true}"#,
        )
        .unwrap();
        assert!(with_native.supports_native_action());
        let old_without_field = AgentCapabilities {
            slide_sync: true,
            slide_animations: true,
            remote_show: true,
            ..AgentCapabilities::default()
        };
        assert!(!old_without_field.supports_native_action());
    }

    #[test]
    fn legacy_agent_without_remote_show_remains_compatible() {
        let caps: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":false,"file_transfer":true}"#,
        )
        .unwrap();
        assert!(!caps.remote_show);
        assert_eq!(caps.powerpoint, Capability::Detected);
    }

    #[test]
    fn remote_show_capabilities_are_explicit_and_legacy_agent_has_only_powerpoint() {
        let legacy: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"file_transfer":true,"slide_sync":true}"#,
        )
        .unwrap();
        assert!(legacy.supports_remote_show(MaterialKind::PowerPoint));
        for kind in [
            MaterialKind::Pdf,
            MaterialKind::Image,
            MaterialKind::Video,
            MaterialKind::Audio
        ] {
            assert!(
                !legacy.supports_remote_show(kind),
                "локальный движок не означает удалённый runtime {kind:?}"
            );
        }
        let current = AgentCapabilities {
            powerpoint: Capability::Detected,
            remote_show: true,
            slide_sync: true,
            remote_show_materials: vec![MaterialKind::PowerPoint, MaterialKind::Pdf, MaterialKind::Image],
            ..AgentCapabilities::default()
        };
        assert!(current.supports_remote_show(MaterialKind::PowerPoint));
        assert!(current.supports_remote_show(MaterialKind::Pdf));
        assert!(current.supports_remote_show(MaterialKind::Image));
        for kind in [MaterialKind::Video, MaterialKind::Audio] {
            assert!(!current.supports_remote_show(kind));
        }
        let unavailable = AgentCapabilities {
            powerpoint: Capability::Unavailable,
            ..current.clone()
        };
        assert!(!unavailable.supports_remote_show(MaterialKind::PowerPoint));
        assert!(unavailable.supports_remote_show(MaterialKind::Pdf));
        let encoded = encode(&current).unwrap();
        assert!(encoded.contains("\"remote_show_materials\":[\"powerpoint\",\"pdf\",\"image\"]"));
        assert_eq!(
            serde_json::from_str::<AgentCapabilities>(&encoded).unwrap(),
            current
        );
    }

    #[test]
    fn powerpoint_wire_commands_do_not_gain_kind_or_position_fields() {
        let command = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::Open {
                operation_id: 71,
                show_id: 9,
                file: FileMeta {
                    sha256: "a".repeat(64),
                    size: 123,
                    name: "deck.pptx".into()
                },
                display_mode: DisplayMode::Native
            }
        };
        let text = encode(&command).unwrap();
        assert_eq!(
            text,
            format!(
                r#"{{"t":"PresentationCommand","session_id":4,"command":{{"c":"Open","operation_id":71,"show_id":9,"file":{{"sha256":"{}","size":123,"name":"deck.pptx"}}}}}}"#,
                "a".repeat(64)
            )
        );
        let legacy: ControllerToAgent = decode_controller(&text).unwrap();
        assert_eq!(legacy, command);
    }
    #[test]
    fn explicit_interactive_intent_wire_roundtrip_and_legacy_capability_defaults() {
        let mut sizes = Vec::new();
        for action in [
            InteractiveAction::Next,
            InteractiveAction::Previous,
            InteractiveAction::GoToSlide { slide_number: 7 },
        ] {
            let intent = InteractiveIntent {
                intent_id: 91,
                source_sequence: 3,
                session_id: 4,
                show_id: 21,
                presentation_sha256: "a".repeat(64),
                authority_epoch: 8,
                action,
            };
            let message = AgentToController::InteractiveIntent {
                session_id: 4,
                intent: intent.clone(),
            };
            let encoded = encode(&message).unwrap();
            assert!(encoded.len() < MAX_MESSAGE_BYTES);
            sizes.push(encoded.len());
            assert_eq!(decode_agent::<AgentToController>(&encoded).unwrap(), message);
            let ack = InteractiveIntentAck {
                intent_id: 91,
                source_sequence: 3,
                show_id: 21,
                authority_epoch: 8,
                controller_sequence: 12,
                target_revision: 44,
                operation_id: Some(101),
                outcome: InteractiveIntentOutcome::Accepted,
                reason: None,
            };
            let reply = ControllerToAgent::InteractiveIntentAck { session_id: 4, ack };
            assert_eq!(
                decode_controller::<ControllerToAgent>(&encode(&reply).unwrap()).unwrap(),
                reply
            );
        }
        println!("INTERACTIVE_WIRE_BYTES next={} previous={} go_to={}", sizes[0], sizes[1], sizes[2]);
        let legacy = decode_controller::<ControllerToAgent>(
            r#"{"t":"HelloAck","protocol_version":4,"challenge":"x"}"#,
        )
        .unwrap();
        assert!(matches!(
            legacy,
            ControllerToAgent::HelloAck {
                interactive_intent: false,
                chairman_explicit_input: false,
                interactive_next: false,
                interactive_previous: false,
                interactive_go_to_slide: false,
                interactive_hyperlink: false,
                ..
            }
        ));
        let legacy_ack: AgentToController = decode_agent(
            r#"{"t":"ChairmanAuthorityAck","session_id":4,"ack":{"state":null,"applied":true,"slide":null,"sequence":0,"error":null}}"#,
        )
        .unwrap();
        assert!(matches!(
            legacy_ack,
            AgentToController::ChairmanAuthorityAck {
                input_mode: ChairmanInputMode::Observation,
                ..
            }
        ));
        assert!(decode_agent::<AgentToController>(
            r#"{"t":"InteractiveIntent","session_id":4,"intent":{"intent_id":1,"source_sequence":1,"session_id":4,"show_id":2,"presentation_sha256":"a","authority_epoch":1,"action":{"c":"activate_shape","shape_id":9}}}"#,
        )
        .is_err());
    }

    #[test]
    fn hyperlink_action_roundtrip_is_identity_typed_and_capability_gated() {
        let region = InteractiveRegionId {
            presentation_sha256: "a".repeat(64),
            slide_id: 256,
            slide_number: 1,
            shape_id: 7,
            action: presentator_core::interactive::HyperlinkActionIdentity {
                relationship_id: Some("rId9".into()),
                action: "ppaction://hlinksldjump".into(),
                trigger: presentator_core::interactive::HyperlinkTrigger::Click,
                text: Some(presentator_core::interactive::TextFragmentIdentity {
                    paragraph_index: 2,
                    run_index: 3,
                }),
                occurrence: 1,
            },
        };
        let action = InteractiveAction::ActivateHyperlink { region };
        let intent = InteractiveIntent {
            intent_id: 92,
            source_sequence: 4,
            session_id: 4,
            show_id: 21,
            presentation_sha256: "a".repeat(64),
            authority_epoch: 8,
            action,
        };
        let message = AgentToController::InteractiveIntent { session_id: 4, intent };
        let encoded = encode(&message).unwrap();
        assert!(encoded.len() < MAX_MESSAGE_BYTES);
        assert_eq!(decode_agent::<AgentToController>(&encoded).unwrap(), message);
        println!("INTERACTIVE_WIRE_BYTES activate_hyperlink={}", encoded.len());
        assert!(!AgentCapabilities::default().supports_interactive_action(&message_action(&message)));
        let mut capable = AgentCapabilities {
            interactive_intent: true,
            interactive_hyperlink: true,
            ..AgentCapabilities::default()
        };
        assert!(capable.supports_interactive_action(&message_action(&message)));
        capable.interactive_hyperlink = false;
        assert!(!capable.supports_interactive_action(&message_action(&message)));
    }

    #[test]
    fn trigger_actions_roundtrip_without_changing_existing_native_navigation_wire() {
        let trigger = TriggerIdentity {
            presentation_sha256: "a".repeat(64),
            slide_id: 256,
            slide_number: 1,
            shape_id: 7,
            sequence_id: 20,
            group_index: 1,
        };
        let action = InteractiveAction::ActivateTrigger { trigger: trigger.clone() };
        let message = AgentToController::InteractiveIntent {
            session_id: 4,
            intent: InteractiveIntent {
                intent_id: 93,
                source_sequence: 5,
                session_id: 4,
                show_id: 21,
                presentation_sha256: "a".repeat(64),
                authority_epoch: 8,
                action,
            },
        };
        let encoded = encode(&message).unwrap();
        assert!(encoded.len() < MAX_MESSAGE_BYTES);
        assert_eq!(decode_agent::<AgentToController>(&encoded).unwrap(), message);
        println!("INTERACTIVE_WIRE_BYTES activate_trigger={}", encoded.len());
        let mut capabilities = AgentCapabilities {
            interactive_intent: true,
            interactive_trigger: true,
            ..AgentCapabilities::default()
        };
        assert!(capabilities.supports_interactive_action(&message_action(&message)));
        capabilities.interactive_trigger = false;
        assert!(!capabilities.supports_interactive_action(&message_action(&message)));

        let next = PresentationCommand::NativeAction {
            operation_id: 9,
            show_id: 2,
            action: NativeAction::Next,
        };
        assert_eq!(
            serde_json::to_value(&next).unwrap(),
            serde_json::json!({"c":"NativeAction","operation_id":9,"show_id":2,"action":"next"})
        );
        let native = PresentationCommand::NativeAction {
            operation_id: 10,
            show_id: 2,
            action: NativeAction::ActivateTrigger { trigger: trigger.clone() },
        };
        let decoded: PresentationCommand = serde_json::from_value(serde_json::to_value(&native).unwrap()).unwrap();
        assert_eq!(decoded, native);
        let status = PresentationStatus {
            operation_id: 10,
            trigger: Some(TriggerObservation { trigger, visual_change: true }),
            ..PresentationStatus::idle()
        };
        assert_eq!(serde_json::from_value::<PresentationStatus>(serde_json::to_value(&status).unwrap()).unwrap(), status);
    }

    fn message_action(message: &AgentToController) -> InteractiveAction {
        match message {
            AgentToController::InteractiveIntent { intent, .. } => intent.action.clone(),
            _ => panic!("InteractiveIntent expected"),
        }
    }

    #[test]
    fn explicit_input_capabilities_require_real_navigation_executors() {
        let caps = AgentCapabilities {
            powerpoint: Capability::Detected,
            remote_show: true,
            slide_sync: true,
            native_action: true,
            chairman_control: true,
            chairman_ack: true,
            interactive_intent: true,
            chairman_explicit_input: true,
            interactive_next: true,
            interactive_previous: true,
            interactive_go_to_slide: true,
            ..AgentCapabilities::default()
        };
        assert!(caps.supports_chairman_explicit_input());
        assert!(caps.supports_interactive_action(&InteractiveAction::Next));
        assert!(caps.supports_interactive_action(&InteractiveAction::GoToSlide { slide_number: 1 }));
        let partial = AgentCapabilities {
            interactive_previous: false,
            ..caps
        };
        assert!(!partial.supports_chairman_explicit_input());
        assert!(!partial.supports_interactive_action(&InteractiveAction::Previous));
        assert!(partial.supports_interactive_action(&InteractiveAction::Next));
    }

    #[test]
    fn pse_capabilities_do_not_require_powerpoint_or_extend_native_chairman() {
        let caps = AgentCapabilities {
            powerpoint: Capability::Unavailable,
            remote_show: true,
            file_transfer: true,
            slide_sync: true,
            slide_animations: true,
            embedded_media: true,
            embedded_media_mute: true,
            native_action: true,
            chairman_control: true,
            chairman_ack: true,
            interactive_intent: true,
            chairman_explicit_input: true,
            interactive_next: true,
            interactive_previous: true,
            interactive_go_to_slide: true,
            pse: true,
            ..AgentCapabilities::default()
        };
        assert!(!caps.supports_native_action());
        assert!(!caps.supports_chairman_explicit_input());
        assert!(caps.supports_native_action_for(DisplayMode::Pse));
        assert!(caps.supports_slide_animations_for(DisplayMode::Pse));
        assert!(caps.supports_embedded_media_for(DisplayMode::Pse));
        assert!(caps.supports_embedded_media_mute_for(DisplayMode::Pse));
        assert!(caps.supports_chairman_explicit_input_for(DisplayMode::Pse));
        assert!(caps.supports_interactive_action_for(DisplayMode::Pse, &InteractiveAction::Next));
        assert!(caps.supports_interactive_action_for(DisplayMode::Pse, &InteractiveAction::Previous));
        assert!(!caps.supports_native_action_for(DisplayMode::Raster));
        assert!(!caps.supports_chairman_control_for(DisplayMode::Raster));
    }
}


#[cfg(test)]
mod raster_protocol_tests {
    use super::*;
    use crate::raster::{RasterSlideMetadata, RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};

    #[test]
    fn raster_offer_is_optional_and_capability_defaults_to_false() {
        let legacy: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true,"file_transfer":true}"#,
        ).unwrap();
        assert!(!legacy.raster_slides);
        assert!(!legacy.raster_show);
        assert!(!legacy.supports_raster_show());
        let file = FileMeta {
            sha256: "b".repeat(64),
            size: 100,
            name: "slide-1.png".into(),
        };
        let ordinary = ControllerToAgent::FileOffer {
            transfer_id: 1,
            file: file.clone(),
            raster: None,
        };
        let ordinary_text = encode(&ordinary).unwrap();
        assert!(!ordinary_text.contains("\"raster\""));
        let legacy_offer: ControllerToAgent = decode_controller(&format!(
            r#"{{"t":"FileOffer","transfer_id":1,"file":{{"sha256":"{}","size":100,"name":"slide-1.png"}}}}"#,
            "b".repeat(64)
        )).unwrap();
        assert_eq!(legacy_offer, ordinary);

        let raster = RasterSlideMetadata {
            presentation_sha256: "a".repeat(64),
            slide: 1,
            total_slides: 2,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: file.sha256.clone(),
            image_size: file.size,
        };
        let message = ControllerToAgent::FileOffer {
            transfer_id: 2,
            file,
            raster: Some(raster),
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&message).unwrap()).unwrap(), message);
    }

    #[test]
    fn raster_open_and_display_mode_roundtrip_with_native_defaults() {
        let file = FileMeta { sha256: "c".repeat(64), size: 100, name: "deck.pptx".into() };
        let command = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: PresentationCommand::OpenRaster {
                operation_id: 91,
                show_id: 12,
                file,
                slide: 1,
                total_slides: 8,
                profile: RASTER_PROFILE_1920X1080.into(),
                export_version: RASTER_EXPORT_VERSION,
            },
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&command).unwrap()).unwrap(), command);
        let legacy: PresentationStatus = serde_json::from_str(
            r#"{"session_id":4,"operation_id":1,"show_id":9,"phase":"shown","file":null,"error":null,"focus":"unknown","confirmed":true}"#,
        ).unwrap();
        assert_eq!(legacy.display_mode, DisplayMode::Native);
        let status = PresentationStatus {
            display_mode: DisplayMode::Raster,
            ..legacy
        };
        let state = AgentToController::PresentationState { status };
        assert_eq!(decode_agent::<AgentToController>(&encode(&state).unwrap()).unwrap(), state);
        assert!(AgentCapabilities {
            remote_show: true,
            raster_slides: true,
            raster_show: true,
            slide_sync: true,
            ..AgentCapabilities::default()
        }.supports_raster_show());
        assert!(!AgentCapabilities {
            remote_show: true,
            raster_slides: true,
            slide_sync: true,
            ..AgentCapabilities::default()
        }.supports_raster_show());
    }

    #[test]
    fn video_seek_is_optional_and_backward_compatible() {
        let old: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"unknown","pdf":true,"video":true,"image":true,"remote_show":true,"video_show":true}"#,
        ).unwrap();
        assert!(!old.supports_video_seek());
        let new = AgentCapabilities {
            powerpoint: Capability::Detected,
            remote_show: true,
            video: true,
            video_show: true,
            video_seek: true,
            file_transfer: true,
            ..AgentCapabilities::default()
        };
        assert!(new.supports_video_seek());
        let encoded = encode(&new).unwrap();
        let decoded: AgentCapabilities = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.video_seek);
        let command = ControllerToAgent::PresentationCommand {
            session_id: 5,
            command: PresentationCommand::VideoControl {
                operation_id: 72,
                show_id: 9,
                control: VideoControl::Seek(42.5),
            },
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&command).unwrap()).unwrap(), command);
    }

    #[test]
    fn video_control_and_status_roundtrip_with_legacy_defaults() {
        let command = ControllerToAgent::PresentationCommand {
            session_id: 5,
            command: PresentationCommand::VideoControl {
                operation_id: 71,
                show_id: 9,
                control: VideoControl::SetMuted(true)
            }
        };
        assert_eq!(decode_controller::<ControllerToAgent>(&encode(&command).unwrap()).unwrap(), command);
        let mut status = PresentationStatus::idle();
        status.session_id = 5;
        status.show_id = 9;
        status.phase = PresentationPhase::Shown;
        status.video = Some(VideoStatus {
            generation: 3,
            operation_id: 71,
            seek_operation_id: 71,
            show_id: 9,
            material_sha256: "b".repeat(64),
            state: VideoPhase::Playing,
            duration: Some(120.0),
            position: Some(12.5),
            muted_desired: true,
            muted_confirmed: Some(true),
            mute_error: None,
            playback_error: None
        });
        let message = AgentToController::PresentationState { status: status.clone() };
        let encoded = encode(&message).unwrap();
        assert!(encoded.contains("\"video\""));
        assert_eq!(decode_agent::<AgentToController>(&encoded).unwrap(), message);
        let legacy = decode_agent::<AgentToController>(
            r#"{"t":"PresentationState","status":{"session_id":1,"operation_id":2,"show_id":3,"phase":"shown","file":null,"error":null,"focus":"not_applicable"}}"#
        ).unwrap();
        let AgentToController::PresentationState { status } = legacy else { panic!("PresentationState expected") };
        assert!(status.video.is_none());
        assert_eq!(status.display_mode, DisplayMode::Native);

        let legacy_video = decode_agent::<AgentToController>(
            r#"{"t":"PresentationState","status":{"session_id":1,"operation_id":2,"show_id":3,"phase":"shown","file":null,"error":null,"focus":"not_applicable","video":{"generation":4,"state":"playing","duration":120.0,"position":12.5}}}"#
        ).unwrap();
        let AgentToController::PresentationState { status } = legacy_video else {
            panic!("PresentationState expected")
        };
        let video = status.video.unwrap();
        assert_eq!(video.operation_id, 0, "старый Agent не подтверждает Seek");
        assert_eq!(video.seek_operation_id, 0);
        assert_eq!(video.show_id, 0);
        assert_eq!(video.generation, 4);
    }

    #[test]
    fn chairman_video_command_roundtrip_and_legacy_capability_defaults() {
        let command = ChairmanVideoCommand {
            show_id: 21,
            presentation_sha256: "a".repeat(64),
            authority_epoch: 7,
            sequence: 4,
            control: ChairmanVideoControl::Restart
        };
        let message = AgentToController::ChairmanVideoCommand { session_id: 4, command };
        assert_eq!(
            decode_agent::<AgentToController>(&encode(&message).unwrap()).unwrap(),
            message
        );
        let old = AgentCapabilities {
            remote_show: true,
            video: true,
            video_show: true,
            file_transfer: true,
            ..AgentCapabilities::default()
        };
        assert!(!old.supports_video_chairman());
        let new = AgentCapabilities {
            chairman_video: true,
            ..old
        };
        assert!(new.supports_video_chairman());
        let legacy = decode_controller::<ControllerToAgent>(
            r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#
        )
        .unwrap();
        let ControllerToAgent::Registered { video_show, chairman_video, .. } = legacy else {
            panic!("Registered expected")
        };
        assert!(!video_show);
        assert!(!chairman_video);
    }

    #[test]
    fn embedded_media_command_roundtrip_and_legacy_defaults() {
        let command = PresentationCommand::MediaControl {
            operation_id: 9,
            show_id: 22,
            presentation_sha256: "a".repeat(64),
            slide_number: 3,
            shape_id: 7,
            control: MediaControl::Restart,
            media: None
        };
        let message = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: command.clone()
        };
        assert_eq!(
            decode_controller::<ControllerToAgent>(&encode(&message).unwrap()).unwrap(),
            message
        );
        let idle: PresentationStatus = serde_json::from_str(
            r#"{"session_id":1,"operation_id":0,"show_id":2,"phase":"shown","file":null,"error":null,"focus":"not_applicable"}"#
        )
        .unwrap();
        assert_eq!(idle.media, None, "старый Agent не подтверждает медиа");
        let old = AgentCapabilities {
            slide_sync: true,
            remote_show: true,
            ..AgentCapabilities::default()
        };
        assert!(!old.supports_embedded_media());
        let new = AgentCapabilities {
            embedded_media: true,
            ..old
        };
        assert!(new.supports_embedded_media());
        assert!(!new.supports_embedded_media_mute());
        let muted = AgentCapabilities {
            embedded_media_mute: true,
            ..new
        };
        assert!(muted.supports_embedded_media_mute());
        for control in [MediaControl::Mute, MediaControl::Unmute] {
            let message = ControllerToAgent::PresentationCommand {
                session_id: 4,
                command: PresentationCommand::MediaControl {
                    operation_id: 9,
                    show_id: 22,
                    presentation_sha256: "a".repeat(64),
                    slide_number: 3,
                    shape_id: 7,
                    control,
                    media: None
                }
            };
            assert_eq!(decode_controller::<ControllerToAgent>(&encode(&message).unwrap()).unwrap(), message);
        }
        assert_eq!(idle.media, None);
    }

    #[test]
    fn legacy_chairman_navigation_has_no_fake_animation_step() {
        let legacy: ChairmanNavigationEvent = serde_json::from_str(
            r#"{"show_id":21,"presentation_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","slide":10,"authority_epoch":7,"sequence":3,"goto_operation_id":0}"#
        )
        .unwrap();
        assert_eq!(legacy.click_index, None);
        assert_eq!(legacy.click_count, None);
    }

    #[test]
    fn chairman_media_command_roundtrip() {
        let command = ChairmanMediaCommand {
            show_id: 22,
            presentation_sha256: "a".repeat(64),
            slide: 3,
            shape_id: 7,
            authority_epoch: 9,
            sequence: 4,
            control: MediaControl::Pause
        };
        let message = AgentToController::ChairmanMediaCommand { session_id: 5, command };
        assert_eq!(
            decode_agent::<AgentToController>(&encode(&message).unwrap()).unwrap(),
            message
        );
    }

    #[test]
    fn slide_animation_command_and_legacy_status_are_compatible() {
        let command = PresentationCommand::GoToClick {
            operation_id: 7,
            show_id: 11,
            slide_number: 2,
            click_index: 3,
            absolute: false
        };
        let message = ControllerToAgent::PresentationCommand {
            session_id: 1,
            command: command.clone()
        };
        assert_eq!(
            decode_controller::<ControllerToAgent>(&encode(&message).unwrap()).unwrap(),
            message
        );
        let idle: PresentationStatus = serde_json::from_str(
            r#"{"session_id":1,"operation_id":0,"show_id":2,"phase":"shown","file":null,"error":null,"focus":"not_applicable"}"#
        )
        .unwrap();
        assert_eq!(idle.click_index, None);
        assert_eq!(idle.click_count, None);
        let legacy = decode_controller::<ControllerToAgent>(
            r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#
        )
        .unwrap();
        let ControllerToAgent::Registered { slide_animations, .. } = legacy else {
            panic!("Registered expected")
        };
        assert!(!slide_animations, "старый Controller не объявляет шаги");
        let old_agent = AgentCapabilities {
            slide_sync: true,
            ..AgentCapabilities::default()
        };
        assert!(!old_agent.supports_slide_animations());
        let new_agent = AgentCapabilities {
            slide_animations: true,
            slide_sync: true,
            remote_show: true,
            ..AgentCapabilities::default()
        };
        assert!(new_agent.supports_slide_animations());
    }

    #[test]
    fn scene_command_roundtrip_and_legacy_capabilities_default_off() {
        let scene = SceneState {
            kind: SceneKind::Timer,
            timer: Some(SceneTimer {
                countdown: true,
                total: 300,
                elapsed_ms: 12_345,
                running: true,
                revision: 7,
            }),
            revision: 7,
        };
        let command = ControllerToAgent::SceneCommand {
            session_id: 4,
            operation_id: 91,
            scene: scene.clone(),
        };
        assert_eq!(
            decode_controller::<ControllerToAgent>(&encode(&command).unwrap()).unwrap(),
            command
        );
        let status = AgentToController::SceneStatus {
            session_id: 4,
            operation_id: 91,
            accepted: true,
            applied: true,
            scene,
            error: None,
        };
        assert_eq!(
            decode_agent::<AgentToController>(&encode(&status).unwrap()).unwrap(),
            status
        );
        let legacy_status: AgentToController = decode_agent(
            r#"{"t":"SceneStatus","session_id":4,"operation_id":91,"applied":true,"scene":{"kind":"background","timer":null,"revision":91},"error":null}"#,
        )
        .unwrap();
        assert!(matches!(
            legacy_status,
            AgentToController::SceneStatus {
                accepted: false,
                applied: true,
                ..
            }
        ));
        let old: AgentCapabilities = serde_json::from_str(
            r#"{"powerpoint":"detected","pdf":true,"video":true,"image":true,"remote_show":true}"#,
        )
        .unwrap();
        assert!(!old.scene_control);
        assert!(!old.supports_scene_control());
        let new = AgentCapabilities {
            scene_control: true,
            ..old
        };
        assert!(new.supports_scene_control());
        let legacy_ack: ControllerToAgent =
            decode_controller(r#"{"t":"HelloAck","protocol_version":4,"challenge":"x"}"#).unwrap();
        assert!(matches!(
            legacy_ack,
            ControllerToAgent::HelloAck { scene_control: false, .. }
        ));
        let legacy_registered: ControllerToAgent = decode_controller(
            r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#,
        )
        .unwrap();
        assert!(matches!(
            legacy_registered,
            ControllerToAgent::Registered { scene_control: false, .. }
        ));
    }

    #[test]
    fn video_capability_requires_explicit_video_show_and_old_agents_stay_unsupported() {
        let old = AgentCapabilities {
            remote_show: true,
            file_transfer: true,
            video: true,
            remote_show_materials: vec![MaterialKind::PowerPoint, MaterialKind::Pdf, MaterialKind::Image],
            ..AgentCapabilities::default()
        };
        assert!(!old.supports_video_show());
        let new = AgentCapabilities {
            video_show: true,
            ..old.clone()
        };
        assert!(new.supports_video_show());
        assert!(new.supports_remote_show(MaterialKind::Video));
        assert!(!new.remote_show_materials.contains(&MaterialKind::Video));
        let legacy_registered = decode_controller::<ControllerToAgent>(
            r#"{"t":"Registered","session_id":1,"heartbeat_secs":5}"#
        ).unwrap();
        let ControllerToAgent::Registered { video_show, .. } = legacy_registered else { panic!("Registered") };
        assert!(!video_show);
    }
}


#[cfg(test)]
mod media_identity_tests {
    use super::*;

    #[test]
    fn embedded_media_identity_is_optional_and_roundtrips() {
        let identity = MediaIdentity {
            presentation_sha256: "a".repeat(64),
            slide_id: 257,
            slide_number: 2,
            shape_id: 6,
            relationship_id: "rId3".into(),
            action_id: Some(2),
        };
        let command = PresentationCommand::MediaControl {
            operation_id: 10,
            show_id: 22,
            presentation_sha256: "a".repeat(64),
            slide_number: 2,
            shape_id: 6,
            control: MediaControl::Play,
            media: Some(identity),
        };
        let message = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command,
        };
        let encoded = encode(&message).unwrap();
        assert_eq!(decode_controller::<ControllerToAgent>(&encoded).unwrap(), message);

        let legacy = PresentationCommand::MediaControl {
            operation_id: 10,
            show_id: 22,
            presentation_sha256: "a".repeat(64),
            slide_number: 2,
            shape_id: 6,
            control: MediaControl::Play,
            media: None,
        };
        let legacy_message = ControllerToAgent::PresentationCommand {
            session_id: 4,
            command: legacy,
        };
        let legacy_json = encode(&legacy_message).unwrap();
        assert!(!legacy_json.contains("\"media\""));
        assert_eq!(decode_controller::<ControllerToAgent>(&legacy_json).unwrap(), legacy_message);
    }
}

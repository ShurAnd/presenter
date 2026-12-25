# Runtime и жизненный цикл показа

## Владение

Application Runtime исполняет команды в отдельном прикладном потоке. GUI не ожидает
COM/filesystem/network вызовы напрямую. `PlaybackRuntime` владеет локальным open/close,
generation и handoff; `ShowRuntime` делегирует группу единственному `ShowCoordinator`.

Координатор хранит desired target, состав активной группы, выбранные Native/PSE режимы,
Chairman и групповые Restore/Reset решения. Каждый удалённый участник имеет собственный
`AgentSession`; независимых одновременных групп нет. Controller не является участником Fleet.
`Recovery` (`show_coordinator/recovery.rs`) владеет переходами и операциями восстановления;
`DisplayTransition` (`display_transition.rs`) — lifecycle смены Native/PSE. `RetiredShows`
(`retired.rs`) владеет записями прежних показов, release evidence и их автоматическими Close operations;
Coordinator координирует replacement/exclude/remove и общий NavigationPlan.

## AgentSession и независимые операции

`crates/presentator-application/src/agent_session.rs` — чистый изменяемый объект конкретного
участника. Он владеет AgentId/SessionId/ShowId, online и прикладной фазой, фактическими
material/display mode/position, navigation/recovery state, последней ошибкой и ограниченным
набором ожидающих Open/Close с индивидуальными OperationId/deadline. Retired AgentSession хранит
только evidence прежнего физического показа. `Participant` — compatibility alias, не второй объект.
Конфигурация/next preference остаётся групповой настройкой, network registry — у Fleet, а COM/HWND/
WebView2/player resources — у Supervisor и StageHost на Agent.

## RetiredShows и release evidence

`RetiredShows` хранит пары `(AgentId, ShowId) → RetiredShow` и отдельные операции автоматического
Close. Обе коллекции закрыты: регистрация, Restore прежнего runtime, observation, explicit/automatic
Close, reconnect/offline, удаление Agent и pending routing проходят через узкие операции владельца.
Read-only snapshots получают прежний `RetiredShow` iterator; второго списка ActiveShow или физического
PlayerSlot не создаётся. `AgentSession` хранит `RecoveryState`. Его `close_operations` — ShowId,
блокирующие активное восстановление, и OperationId их recovery Close. Отдельная приватная map
`RetiredShows::close_operations` принадлежит automatic Close неактивных Agent и хранит session,
число отправок и backoff. Это разные ownership и retry policy; Recovery получает от RetiredShows
только типизированный `RetiredObservation { kind, show_id }` и сам применяет свой переход.

Observation принимается после session/ShowId/material SHA+size/state_seq/confirmed guards. `Idle` без
FileMeta допустим для известного ShowId; `Failed`, timeout и disconnect не являются release. При
нескольких retired ShowId одного Agent удаление записи B не трогает OperationId/deadline Close A.
Recovery получает `WaitingMaterial` только когда accepted Idle удалил соответствующий ожидающий ShowId
и блокирующих Close больше не осталось; OperationId позднего legitimate Idle может отличаться.
Повторный terminal идемпотентен, дополнительный live ShowId получает собственный Close OperationId
без продления существующего deadline, automatic retry ограничен тремя отправками.

Reconnect обновляет SessionId/state_seq прежних записей без утраты физической identity и подтверждённый
status новой authority снова делает active участника online. Доверенный initial `Idle(show_id=0)` после
restart очищает записи только этого Agent; явное удаление Agent очищает его records и Close operations.
В остальных случаях запись потенциально живого ресурса сохраняется до адресного подтверждённого Idle.
M01–M16 и исходные R03/T10–T18 проверяют независимые release/failure, reconnect, replacement, Reset,
bounded retry и отсутствие orphan pending на production harness.

Входящий путь: `FleetEvent → ShowRuntime → ShowService → ShowCoordinator → AgentSession`.
Статус сначала проходит registry/session/ShowId/material/state_seq guards, затем меняет только своего
владельца и возвращает NavigationPlan. Подтверждённый terminal статус снимает matching Open/Close
pending в том же authoritative-обработчике; unconfirmed, stale state_seq и чужой material сохраняют
текущие pending/deadline. Поздний legitimate retired Idle завершает свой Close до удаления retired record.
Исходящий путь: пользовательский intent или recovery →
NavigationPlan → `ShowRuntime::dispatch_plan` → `FleetCommandSink` → bounded ControllerHandle.
До отправки Open/Close резервируется операция в AgentSession; transport error/overflow отменяет
резервацию и записывает адресный Failed/Unconfirmed. Dispatch failure сопоставляется по
kind/AgentId/ShowId/OperationId, поэтому active и retired `Close=0` не перехватывают ошибки друг друга.
Асинхронный `PresentationRejected` атомарно снимает только matching pending и по его kind завершает
ordinary/recovery/display-transition операцию. Обычный Open получает Failed, обычный Close — Unconfirmed
без release evidence, retired Close сохраняет bounded retry; повторный и stale rejection терминального
или нового показа ничего не завершают. Отправка других получателей продолжается,
сетевого ACK внутри обхода группы нет.

Open ожидает terminal observation до 120 с, Close — до 45 с, навигация использует прежние 5 с.
На один логический показ допускается не более 8 Open/Close pending; Full не вытесняет старую операцию
и не превращается в Accepted/Completed. Новая SessionId инвалидирует только stale network pending
этого Agent. Desired ShowId/mode и неподтверждённые physical resource records сохраняются, recovery
использует absolute position и не повторяет Next/Previous/triggers/hyperlinks/media actions.
Recovery Opening имеет собственный scoped deadline 120 с, сохраняемый при reconnect. Повтор одинакового
Preparing/Starting, новый state_seq и heartbeat его не продлевают; истечение даёт диагностируемый Failed
без повторного Open поверх неподтверждённого живого player. Recovery Close известного прежнего player
ограничен 45 с и предшествует новому Open. Failed завершает сетевую операцию с диагностикой, но не
доказывает physical release. Rejected observation не меняет active recovery. Terminal Close timeout
не оживает от повторных Shown/Preparing/Starting/Closing, reconnect или heartbeat; новый deadline и
серия Close при этом не создаются. Подтверждённый legitimate late Idle удаляет своё retired evidence и
разрешает один Open после освобождения остальных блокирующих ShowId независимо от OperationId. Явный Restore после timeout/Failed сохраняет все известные блокирующие ShowId и разрешает новый retry budget.
Непосредственный late Idle последнего из них переводит Recovery в WaitingMaterial без обязательного
промежуточного Shown. Частичный release после Restore переводит Recovery в Closing с новым сроком 45 с,
если более раннего deadline нет; heartbeat, duplicate Idle, reconnect и release очередного ресурса его не
продлевают. Ручной retry с сохранёнными blockers также ждёт observation, а не разрешает Open. Если пришёл
Shown известного ресурса, Recovery отправляет новый Close с новым OperationId без продления общего срока;
нулевой OperationId в recovery map до этого Close обозначает только сохранённый блокер.
Неизвестный/неподтверждённый Idle не считается release, duplicate после завершения не создаёт Open.
Duplicate/late ACK завершает запись только при полном session/show/operation совпадении.

Snapshots создаются как read-only projections и публикуются через существующий dirty/revision путь.
Dispatcher не клонирует ShowSnapshot. Групповой Start использует один planning snapshot, один индекс
Fleet registry и один батч Open: число адресных lookup линейно по участникам, полный clone в цикле
отсутствует. Потоки/Runtime на Agent не создаются.

## Recovery и DisplayTransition

`RecoveryState` централизует AwaitingStatus/WaitingMaterial/Opening/Navigating/Closing/Failed,
OperationId/deadline, блокирующие Close, backoff, open attempts, terminal conflict и explicit Restore.
Opening сохраняет исходный deadline 120 с через reconnect, recovery Close — самый ранний общий deadline
45 с; телеметрия их не продлевает. Ожидания не расходуют retry, automatic Open ограничен тремя фактическими
попытками на неизменную цель. Failed завершает automatic cycle; явный Restore создаёт разрешённый новый
budget, не теряя resource blockers. Новый Runtime и второй Coordinator не создаются.

`DisplayTransition` одного Agent владеет Preparing → ClosingOld → OpeningNew → Navigating → Failed,
подтверждением запрошенного режима и восстановлением актуальной абсолютной цели. Close/Open используют
прежние 30-секундные deadlines, подготовка — 60 с. Пока Recovery существует, выбор режима применяется его
Open; при Shown в другом режиме общая policy сначала завершает Recovery и только затем создаёт
DisplayTransition. В `OpeningNew` Shown/Failed завершает текущий Open только при совпадении его
OperationId; material identity всегда включает SHA-256 и size. Это operation ACK, тогда как подтверждённый
Idle без FileMeta остаётся physical release evidence и отменяет только pending соответствующего
session/show/operation. Reconnect забирает незавершённый переход в Recovery с `resume_transition`; старые
SessionId/ShowId/OperationId не завершают новый player. Close/ForceReset и новый материал отменяют старый
переход. Автоматический PSE↔Native fallback и повтор одноразовых действий отсутствуют.

## Desired/Observed reconciliation

`ShowCoordinator` через `ActiveShow` остаётся единственным владельцем desired material/position/mode/
participation. `ActiveShow.intent_seq` меняется только авторизованным намерением; runtime generation и
монотонный reset epoch входят в identity плана. `AgentSession` остаётся владельцем observed state,
включая отдельные `online` и `observation_confirmed`: Offline, Unconfirmed, Pending, Failed и Confirmed
не смешиваются. Unknown position/animation не равны нулю или совпадению.

`reconciliation.rs` содержит read-only `DesiredShowState`/`ObservedAgentState` и чистую `reconcile()`.
Она возвращает `ReconciliationPlan` с AgentId/SessionId/GroupId/ShowId, material SHA+size, intent revision,
reset epoch, содержательной observed revision и объяснённым решением. Heartbeat и `state_seq` не входят
в содержательную revision. Перед recovery Open план повторно вычисляется и сравнивается с запросом;
старые session/show/material/intent/reset не исполняются. Тот же policy используется VideoRecovery;
DisplayTransition и retired Close остаются специализированными исполнителями с ownership guards.

Общая policy является authoritative для automatic recovery при Shown: `AlreadySynchronized`, `Limited`,
`Unconfirmed`, `ManualRecoveryRequired` и `RecoveryFailed` не создают команд; `CorrectAbsolutePosition`
однажды исполняется через существующие PendingSlide/send_pending. Подтверждённый matching Open/navigation
удаляется из observed bookkeeping, а действующий pending не дублируется. Обычная sequential navigation,
явная синхронизация и специализированный DisplayTransition этим recovery-исполнителем не заменяются.

Ожидание connection/material/observation/pending/backoff не расходует попытку. Автоматический Open
использует только существующие `open_attempts`/`attempts`, backoff и лимит 3; второго retry budget и
постоянного polling loop нет. Смена транспортной SessionId сохраняет счётчик для неизменной цели Agent/
Group/Show/material/mode; heartbeat и state_seq его не сбрасывают. Новый материал и явный Restore создают
допустимый новый бюджет. Terminal `Failed` останавливает автоматический цикл, явный Restore создаёт
разрешённую новую попытку. Close/ForceReset увеличивают reset boundary; исключённый участник не получает
план, а явное восстановление участия получает новый ShowId. Неизвестный чужой показ требует ручного
решения, известный retired resource закрывается через прежний release path.

Material-scoped completion не позволяет чужому SHA завершить desired Open даже при совпавших
SessionId/ShowId/OperationId. Несовпадение SHA или размера во время recovery Open является terminal
ownership conflict: matching сетевой pending отменяется, исходная причина и запрет автоматического Open
сохраняются после deadline/reconnect, чужой player не закрывается. Неподтверждённый, stale или
material-mismatched retired Idle не изменяет recovery и не удаляет evidence; подтверждённый legitimate
Idle с FileMeta или без него завершает только соответствующий retired resource. Повторный Idle после
release не создаёт duplicate Open; при release удаляется только matching `close_operations` entry,
а после освобождения последнего блокирующего ShowId map пуста.
D01–D36 проверяют production policy и dispatch, включая 1/3/10/24/50 simulated Agent с нулём команд
при синхронизированной группе. Durable recovery store и автоматический reopen Operator после перезапуска
не меняются.

## PlayerSlot и evidence

`PlayerSlot` (`presentator-engine-api`) владеет решениями Start/Close/Reset и bounded retired
records. `PlaybackRuntime` является production adapter для Controller Stage/PSE; на Agent
`PlayerSlot` принадлежит единственному Player Supervisor в `src/ui/agent/supervisor/`.
Supervisor имеет постоянный execution context, bounded normal/emergency mailboxes и monotonic
deadlines. AgentShow выбирает прикладную видимость и исполняет platform commands через узкий
`AgentPlayerExecution`; он не содержит второй lifecycle state machine. Специализированные handles,
COM launch phase, текстуры и release receivers остаются у соответствующих adapters.

Phase, operation и resource разделены. `CommandAccepted` переводит Open в Opening, но не означает
Opened или FirstFrame. Shown не доказывает видимость на физическом мониторе. Closed не означает
ResourceReleased; Timeout/Failed/panic сохраняют Unknown ownership. BackgroundPainted и
BackgroundVisible учитываются независимо. Запись удаляется только при доказанном release либо
подтверждённом NotCreated; terminal storage ограничен и при исчерпании возвращает явный отказ.

Start проверяет runtime/session/group/show/generation/player/operation/material/engine identity;
SHA-256 не является identity экземпляра. Повтор активного Start сохраняет generation и lease.
Новая operation во время Closing остаётся queued, а не исчезает как duplicate. Это относится и к
повторному запуску того же SHA/engine после другого ShowId: bounded queue продвигается после release.
События retiring A
могут завершить только его release и не меняют B. Если во время reconnect/включения другой Agent уже
продвинул общий intent, release A синхронизирует session/intent текущего recovery B без сброса фазы или
open_attempts; stale intent не блокирует pump навсегда и не приводит к повторному старому Start.
Production запрещает несовместимый overlap и
ограничивает совместимый одним retiring backend; тестовая concurrent policy проверяет A→B→C→D.

AgentShow сохраняет исходную physical identity ресурса до release; reconnect меняет только
authority для новых команд и не перепривязывает существующий player. `PlayerSlot.queued` является
единственным владельцем выбора queued Start, а `AgentShow.queued_open` хранит platform-контекст
строго с совпадающей identity/operation/generation/engine/SHA. Несогласованный контекст завершается
диагностируемой ошибкой и не продвигается. Каждый принятый pin имеет одного владельца и один unpin;
ранние `Existing/Conflict/Rejected/Saturated`, ошибка preparation/runtime, отмена и штатный Close
не оставляют pin отклонённой операции. Timeout и operation results проверяют operation identity,
а адресный Closed/ResourceReleased допускается для своего physical player независимо от завершения
старой команды.

## Unified Player API и capabilities

`presentator-engine-api` содержит typed `PlayerRequest`/`PlayerCommand`, `PlayerAdapter`,
`PlayerRegistry` и `PlayerSubmission`. Adapter получает полную `PlayerIdentity`, проверяет
capability и возвращает только результат постановки ограниченного задания. Accepted/Dispatched
не означают Completed или физическое воспроизведение; completion, observations и release
приходят отдельными событиями. Unsupported/Busy/Rejected/Cancelled/Failed/Unconfirmed являются
явными результатами, тихого fallback нет. COM, HWND, XML/ZIP, чтение файлов и тяжёлое
декодирование остаются в существующих workers, а не исполняются в общем Runtime.

Registry явно регистрирует adapters и создаёт их лениво, но не владеет mutable player state.
`PlayerSlot` остаётся единственным источником lifecycle transitions. Production подключены
Image, PDF, Video, Native PowerPoint, PSE Agent и PSE Controller. Controller effects
проходят через Tauri adapters, Agent format execution — через `src/ui/agent/players/`.
Capabilities различают свойства engine, backend/material readiness и scoped operations:
например, `embedded_media_mute` не совпадает с mute видеофайла. Fleet negotiation и
Operator/Chairman authority остаются отдельными проверками.

Engine resolution строгая:

| MaterialKind | Native | PSE |
|---|---|---|
| PowerPoint | NativePowerPoint | OoxmlPowerPoint |
| PDF | Pdf | ошибка |
| Image | Image | ошибка |
| Video | Video | ошибка |
| Audio | Audio | ошибка | ошибка |
| отсутствует | None | ошибка | ошибка |

`EngineKind::Html` существует только как внутренняя точка расширения contract tests;
MockHtmlPlayer не регистрируется в production и не добавляет MaterialKind, GUI или Fleet capability.

## Identity и ordering

Каждый эффект привязан к применимым session/group/show/material/generation/operation
identity. Запоздалый Shown, ACK, Failed, Closed или timeout старого lifecycle не меняет
новый current. Native baseline обновляется до dispatch; semantic PSE step не присваивается
Native ClickIndex без доказанного mapping.

Локальные навигационные намерения имеют bounded FIFO. Каждый Agent имеет собственную
bounded queue и один in-flight; медленный участник не блокирует остальных. SlideChanged
или absolute recovery отменяет неприменимый relative backlog. AnimationCompleted без
соответствующей цели не создаёт blind Next.

Повторный Start активного не-closing материала и того же состава — no-op, включая Preparing.
Auto rejoin использует scoped mode и авторитетное preference из ShowRuntime, а не UI projection default;
поэтому Video/Image/PDF между PPTX не подменяют выбранный PSE/Native режим следующего PPTX.
Start во время Close является новым intent и использует retirement прежней группы вместо
ошибочного duplicate no-op. StartSelected с другим составом отклоняется или обрабатывается как явно новый intent
по действующему контракту, но не принимается как эквивалентный повтор.

## Неблокирующие workers и bounded queues

| Компонент | Ёмкость и overflow policy |
|---|---|
| Application input / emergency / material results | 256 / 16 / 128; emergency идёт первым, Full возвращает Busy |
| Journal normal / critical | 1024 / 128; отдельный consumer, batch до 64, потери и ошибки считаются |
| PSE preparation jobs / results / cache | 16 / 32 / 8; generation-aware cancel и stale discard |
| Agent commands / ForceReset | 16 / 16; последовательные команды сохраняют порядок |
| Supervisor normal / emergency / Reset scopes / waiters | 64 / 16 / 4 / 16; emergency обгоняет ordinary, повтор не продлевает deadline |
| StageHost inputs / background jobs / completions | 64 / 1 / bounded 64; terminal overflow и timeout остаются Unconfirmed |
| Presentation latest / releases / outbound | 1 / 64 / 128; latest coalescing, terminal overflow → Unconfirmed |
| CacheJob / CacheResult | 32 / 32; backpressure вне управляющих потоков |
| AgentShow observations / completions / terminal generations | 128 / 64 / 4; observations latest-wins, completions отдельно, terminal per generation; overflow → Failed/Unconfirmed без ложного release |
| AgentShow Esc / Chairman | 4 / 32; Esc до telemetry, переполнение Esc сворачивается в один one-bit сигнал без replay |
| Sync ordinary / critical / cancel / reset / hash / file data | 256 / 256 / 64 / 1 / 32 / 8; Progress не конкурирует с terminal, cancel сохраняется до отправки |
| PowerPoint normal / priority | 64 / 32; FIFO, Full даёт ошибку или Unconfirmed |

Application Runtime проверяет зарезервированный emergency mailbox после каждой ordinary-команды внутри
batch. Reset, полученный во время предыдущей команды, устанавливает boundary до следующего queued Start.

Journal не выполняет filesystem write или flush в Runtime/UI. PSE analysis не выполняется
в Application/Agent Runtime или общем EffectHost. `EffectHost::stop` и preparation shutdown
ограничены по времени и при неподтверждённом worker возвращают Unconfirmed. Preview readiness
и ошибка Preview не участвуют в допуске remote Start: требуются исходник, Agent cache readiness
и обязательная подготовка выбранного движка, но успешный Show публикуется только по observations.

Sync не выполняет неограниченный `join` в управляющем потоке. Отменённые transfer workers
переходят в bounded retirement и продолжают занимать worker budget до фактического exit;
результаты проверяются по agent/session/transfer identity. Исчерпание budget явно останавливает
только запуск новых передач, остальные Agent продолжают работу в доступных slots. Shutdown ACK
отдельного stop-thread приходит после завершения transfer/hash workers; timeout остаётся
Unconfirmed, а не release.

## Open, Close и handoff

Новый runtime не заменяет старый до готовности материала и подтверждённого освобождения
конфликтующих ресурсов. Standalone→group использует LocalRebind существующего resource,
а не второй пользовательский Start.

Close имеет приоритет и bounded lifecycle. Pending effects отменяются терминально;
retained participants могут получить Unconfirmed. Accepted, network dispatch и timeout
не означают Closed. Lease/player освобождаются по подтверждённому terminal outcome с
совпадающей identity. Повторный Close не продлевает deadline бесконечно.
`CloseLocalGroup` сохраняет EngineKind до очистки активного ShowSnapshot, поэтому adapter
не отклоняет group Close с пустым engine. Local emergency Reset дополнительно ждёт отдельное
`BackgroundVisible` наблюдение StageHost или видимого главного Operator HWND; обычный
`Completed` без этого наблюдения остаётся Unconfirmed.

Persistent Agent StageHost владеет единственным защитным Win32 background, его message pump,
монитором/DPI, Z-order и cursor policy в Supervisor context. Окно создаётся скрытым при запуске
роли и переживает смену движка, ошибки Open/Close, reconnect, Reset и retirement. При первом
Open безопасная заливка показывается и окрашивается синхронным WM_PAINT до focus и подготовки
player; пользовательское изображение загружается отдельным lazy worker и не блокирует покрытие.
Первый reveal дополнительно ожидает DWM composition через `DwmFlush`, без фиксированного sleep.
Повторный Start использует тот же HWND. `BackgroundPainted` требует кадра/WM_PAINT, а
`BackgroundVisible` дополнительно фактического rect, видимости и Z-order/hit-test evidence.
Эти данные не являются аппаратным доказательством отсутствия перекрытий.

Production Agent допускает один active и один retiring backend. PDF/Image и другие
совместимые engine могут запускаться при неподтверждённом release старого player; Native,
повторный PSE и повторный Video конфликтуют и остаются queued/Busy/Unconfirmed. Третий активный
intent не создаёт неограниченную цепочку: сохраняется один queued Start с Supervisor deadline.
Поздний release старого physical identity освобождает его pin и не меняет новый player.

PSE background остаётся под fullscreen player. WebView2 скрыт во время подготовки, Close и Reset
и раскрывается только после FirstFrame/Shown; обычное окно Agent восстанавливается при явном
выходе из режима показа. Ошибка старого PSE Close не меняет фазу нового Image/PDF/PPTX.
PDF/Image release подтверждается фактическим кадром/window state; COM release — соответствующим
наблюдением, а не исчезновением одного handle.

## ForceReset и восстановление

`force_reset_show` инвалидирует текущую группу и pending effects, отзывает Chairman,
закрывает локальный показ и отправляет capability-gated ForceReset участникам.
`force_reset_agent_show` применяет scoped retired lifecycle только к выбранному Agent.
Fleet Server, trust, кэш, engine preferences и `show_enabled` сохраняются.

Agent использует отдельную bounded priority queue и прямой trusted callback из авторизованного
Fleet ingress в Supervisor mailbox. Session/epoch проверяются до callback; новый сетевой порт и
wire-поля не создаются. Supervisor устанавливает reset boundary до постановки execution команды
в AgentShow, коалесцирует повторы без продления 3-секундного deadline и раздельно измеряет accept,
Stage request, BackgroundVisible, Close, Closed, ResourceReleased и доступность следующего Start.
Подтверждение требует фактического release и native background; недоступные/частичные результаты
публикуются честно через существующий release channel независимо от обычного Agent Runtime poll.
Индивидуальный Reset подавляет auto-return только старого ShowId. Явный Restore создаёт новый
ShowId; следующий материал восстанавливает обычную политику участия.

Reset boundary отменяет только старые пользовательские намерения соответствующего scope.
`LocalEngine`, `LocalNavigationOutcome`, `EffectResult` и `RecoveryCleanup` не отбрасываются
по меньшему CommandId: их применимость определяется runtime/session/group/show/generation/
operation guards. Поздний terminal может завершить старый retirement, но не меняет новый показ.
Старый Reset не понижает новый floor; per-Agent таблица ограничена 256 записями, очищается при
удалении/reset устройств, а при переполнении используется консервативный global boundary.

Reconnect/Restore использует актуальный material и absolute target, не replay старых
relative actions. Неизвестная animation phase остаётся Unknown, Restore завершается `Unconfirmed`
и не называется Restored. Chairman `RequiresReconciliation` допускает только абсолютную OOXML
correction; один accepted outcome не создаёт повторное действие ни до, ни после terminal result.
Прежний Operator show после перезапуска не восстанавливается автоматически.

## Scene и завершение процесса

SceneService владеет desired/confirmed Background/Clock/Timer и scope Agent. Смена роли
и выход используют ShutdownBarrier: request, worker acknowledgement и фактическое release
разделены. Чужие PowerPoint и физические Agent не завершаются.

Открытые отказы и физическая приёмка перечислены в `../backlog.md`.

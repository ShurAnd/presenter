# Architecture v3 — аудит отказоустойчивости и технический проект

Статус: аудит исходного состояния и проект дальнейшей миграции; реализация №15.1–15.6 отмечена в §2.1–2.8.
База аудита: `1c38a369c05c2f346e4a862594095c3406e6579d`, ветка `v3.2`.
Версии Application API 1, Fleet Protocol 4, `.fleet` 2 и `.presentatorpack` 1 сохраняются.

## 1. Вывод

Текущая версия уже содержит важные основы: отдельный Application Runtime, bounded input/effect queues,
`EventGap` и resync, identity guards, per-Agent one-in-flight navigation, подтверждения release,
`Unconfirmed`, NativeStage и ShutdownBarrier. Их нужно сохранить и расширить.

Основной риск — не отсутствие очередей, а разрыв между ними: Runtime и Agent Runtime остаются
единственными исполнителями; PSE bridge имеет отдельный несогласованный lease; прежний player в
`finishing` блокирует следующий материал; доказательства Closed/Released/BackgroundVisible частично
смешаны; аварийная команда теряет приоритет на части маршрута. Ошибка native/WebView или зависший
синхронный вызов всё ещё может лишить оператора работающего механизма восстановления.

Рекомендация: поэтапно перейти к одному `ShowController` для desired state, чистым `AgentSession`
для observed state, единому PlayerSlot/Supervisor и постоянному StageHost. Process isolation нужен
точечно для Native PowerPoint и PSE Agent после стабилизации контрактов. Полный rewrite, actor task
на каждый Agent и изоляция всех форматов сразу не нужны.

### Требования и проектный ответ

| Требования | Ответ Architecture v3 |
|---|---|
| R1, R2, R3, R4 | Ошибка локализуется в AgentSession/PlayerSlot; новый Start отделяется от неизвестного старого release только через supervisor/reset boundary, без ложного Closed |
| R5, R6 | Отдельный emergency mailbox на каждом уровне; ограниченные deadline, отмена до dispatch и честный `Unconfirmed` после неподтверждённого вызова |
| R7 | Полная identity + per-session reset epoch; одноразовые команды не восстанавливаются после reconnect |
| R8 | Persistent StageHost владеет фоном и Z-order; player не владеет окном фона |
| R9 | Preview остаётся наблюдением/кэшем; Start зависит от исходника, SHA, capability и Agent readiness, но не от `PreviewService.error` |
| R10 | Регистрация PlayerDescriptor + узкий Player API; Fleet/Chairman/recovery не знают внутренности нового движка |
| R11, R13 | Неблокирующий Runtime, коалесцирование observations, ленивый запуск не более одного risky child на Agent; цели измеряются на слабом Windows 10 |
| R12 | Heartbeat/progress и адресные observations по Runtime, Session, Player, Stage и Network |
| R14 | Служебные режимы остаются в том же EXE; IPC не требует второго установленного приложения |
| R15 | Миграция только адаптерами и работающими промежуточными сборками; порядок — `ROADMAP_V3.md` |

## 2. Доказательная база и границы проверки

Классификация: **REPRODUCED** — тест на исследуемом HEAD дал ожидаемый FAIL;
**CONFIRMED** — дефект следует из детерминированного пути кода; **POTENTIAL RACE** — доказано окно,
но порядок потоков не воспроизведён; **ARCHITECTURAL RISK** — подтверждена граница отказа, а не
конкретный исторический incident; **NOT TESTED** — необходимый физический/сетевой тест не выполнялся.

| Проверка на текущем HEAD | Фактический результат |
|---|---|
| Три coordinator FAIL из backlog, каждый запущен отдельным `cargo test -p presentator-application --lib <name>` | 3 FAIL: подробности в §7 |
| Временный probe двойного `PseBridge::attach` | FAIL: второй player получил `pending=[]`, `Open` потерян |
| Временный probe `close_finishing` с новым Image `Shown` | FAIL: общий статус стал `Failed` с ошибкой прежнего PSE |
| Временный probe 17 Reset при неосвобождённом Native | FAIL: первый Reset получил `Idle`, хотя `current` остался занятым |
| Временный probe `reset_goto_for_show` | FAIL: элемент старого `show_id` остался в `goto_sequence` |
| Шесть существующих guards: absent Reset, finishing PSE timeout, absent Close, stale Goto, обычный PSE attach, scoped PSE reset | 6 PASS; они не покрывают перечисленные выше ветки |
| `cargo run --locked -- --application-probe` | FAIL: `runtime не загрузил сохранённое состояние в snapshot` |
| `cargo run --locked -- --application-api-probe` | PASS, 44 сценария; `event_gaps=1091` относится к нагрузочным проверкам probe |
| Physical Agents, настоящий зависший COM/WebView, видимый desktop, 8 часов, 1000 переключений | NOT TESTED в №15.0 |

### 2.1. Состояние после реализации №15.1

Таблица выше фиксирует исходный аудит, а не текущие FAIL. В действующей реализации:

- ошибка старого `finishing` хранится отдельно и не меняет новый current; повторный Close не
  продлевает первый deadline;
- Agent и Operator PSE handoff атомарны по player identity; Open/Close передаются до terminal
  readiness, одноразовые действия после неопределённого claim получают Failed/Unconfirmed;
- Reset коалесцирует ожидание одного ресурса без потери busy state; `force_reset_floor` ограничен
  монотонным epoch авторизованного handshake, включая повторно используемый числовой SessionId;
- PSE lease живёт до matching Closed. Empty Reset scope публикует `no_resources`; native background
  подтверждается window visibility/minimized/owner evidence, отсутствие доказательства — Unconfirmed;
- Runtime и ControllerReq имеют отдельные bounded emergency входы; старые queued команды отменяются
  по scope, новый Start и другие Agent сохраняются. Приоритет относится к работающим исполнителям;
- active Start override и next preference разделены; повторный PPT после Image/PDF использует
  авторитетное предпочтение Agent, а не UI default;
- `--application-probe` и `--application-api-probe` проходят без production recovery prompt.

Заданные coordinator regressions проходят. Coordinator и Fleet presentation suites не имеют
известных FAIL. `RequiresReconciliation` допускает только абсолютную OOXML correction; один Chairman
outcome не запускает действие повторно. OOXML→Native Restore с неизвестной animation phase завершается
`Unconfirmed`, а не `Restored`; выдуманный ClickIndex и относительный Next не создаются.

Физические мониторы, Windows 10, настоящий hung Runtime/COM/WebView и process isolation не проверены;
они остаются границами последующих пакетов и физической приёмки.

Временные probes исходного аудита были удалены после выполнения; выводы сохранены в
`target/test-results/architecture-v3/`, который не входит в Git. Ни один FAIL не используется как
доказательство первопричины реальных зависаний владельца.

### 2.2. Состояние после реализации №15.2

- Журнал использует отдельный bounded asynchronous writer: normal 1024, critical 128,
  batching до 64, диагностика потерь/ошибок, контролируемые flush и ограниченный shutdown.
  Runtime/UI не выполняют файловую запись синхронно и не имеют fallback на неё.
- PSE interactive analysis вынесен в постоянный generation-aware preparation worker с очередью
  16, results 32 и кэшем 8. Close/Reset инвалидирует preparation; поздние результаты не меняют
  новый показ, ошибка анализа не подменяется пустыми интерактивными метаданными.
- Agent release/rejection/cache, Sync input/hash/cancel и PowerPoint normal/priority ограничены.
  PresentationStatus остаётся latest-value watch. FileCancel сохраняется и повторяется независимо
  от CacheJob/Sync progress; terminal overflow даёт Unconfirmed, а не ложный Idle.
- Preview error не участвует в Start planning. Добавлены monotonic queue/worker metrics и
  воспроизводимые fault tests F1–F12. `EffectHost::stop` и preparation shutdown ограничены по времени.
- Глобальный Fleet Controller critical overflow, зависший player/finishing, отдельные
  PDF/Image/Raster/Video result channels и независимый Emergency Controller остаются открытыми
  задачами соответствующих пакетов. Player Supervisor, StageHost и process isolation не реализованы.

### 2.3. Состояние после реализации №15.2.1

- AgentShow получил latest-wins observations (128), отдельные operation completions (64) и
  terminal mailbox для четырёх generation. Overflow завершает операцию Failed/Unconfirmed,
  сохраняет generation/operation/player guards и не выдаёт ложный Idle/Shown или release.
- PowerPoint Open отклоняется до принятия при недоступной очереди; Close/Quit имеют bounded
  priority path и адресный failure. Sequential navigation получает terminal ошибку, Esc
  coalesces без повторного действия.
- Sync отделяет Progress от terminal/session events. Critical overflow ограничен identity
  records, завершает затронутую session/transfer и не останавливает остальные Agent. Reset
  после Cancel ACK timeout отправляется фактически либо эквивалентен уже ожидающему Reset;
  Disconnected завершает состояние.
- Reset отменяет устаревшие намерения, но сохраняет execution results для старого retirement.
  Применимость определяется identity guards, не меньшим CommandId. Per-Agent floors монотонны,
  ограничены и очищаются при смене устройств.
- PSE analyzer имеет 120-секундный deadline, panic isolation, bounded tombstones и общий Arc
  для completed/cache. Полное восстановление после навсегда зависшего in-process вызова требует
  owned process host и остаётся в №15.12.

### 2.4. Состояние после реализации №15.3

- `presentator-engine-api` содержит детерминированный `PlayerSlot`: phase/operation/resource,
  полная player identity, один queued intent и bounded retired records. L01–L28 покрывают ошибки,
  panic/timeout, stale session/generation, repeated Start/Close/Reset, fast A→B→C→D и reused HWND.
- Production adapters подключены в `PlaybackRuntime` (Controller Stage/PSE) и `AgentShow`
  (Image/PDF/Raster/Video/Native/PSE Agent). Прежний production Start classifier удалён;
  `EngineLease.phase` и `ClosingLease.unconfirmed` заменены проекцией PlayerSlot. Platform launch
  phase, HWND, pin и release receivers остаются специализированными adapter facts.
- Opened/FirstFrame/Shown/Closed/ResourceReleased/Background evidence разделены. Unknown resources
  сохраняются после timeout/panic/lost Close; поздний release адресно завершает старый player и не
  меняет новый. Повторный Start сохраняет lease, новый Start во время Closing не теряется.
- Sync получил bounded worker retirement без `join` в Manager: остальные Agent продолжают работу,
  budget не создаёт orphan threads, shutdown ACK ждёт реальное завершение workers. Reset floors
  монотонны по scope: старый group Reset не удаляет более новый individual boundary.
- Supervisor/persistent StageHost №15.5, process isolation, watchdog и принудительное завершение
  зависших Rust threads не реализованы. Консервативная блокировка несовместимого overlap,
  физическая видимость фона и приёмка на устройствах остаются открытыми.

### 2.5. Состояние после реализации №15.3.1

- AgentShow сохраняет исходную physical `PlayerIdentity` в adapter context до фактического release.
  Reconnect/session epoch меняет authority только для новых команд; старый player не перепривязывается,
  а Close/Reset и поздний release адресуют его исходную identity. Network stale guards сохранены.
- `PlayerSlot.queued` единолично выбирает актуальный queued Start. `AgentShow.queued_open` хранит
  platform-контекст с совпадающей operation/show/generation/engine/SHA identity; mismatch завершается
  диагностируемым Failed и не продвигается. `cancelled_queued` сохраняет точную identity и outcome.
- Cache pin имеет scoped ownership: ранние `Existing/Conflict/Rejected/Saturated`, ошибка resolve или
  Raster runtime, отмена queued, Reset и штатный Close снимают ровно один собственный pin. Действующий
  player с тем же SHA не теряет своё удержание при отказе новой операции.
- `ResourceNotCreated` не отменяет positive creation evidence; старый Open Accepted, CloseFailed и
  Timeout не меняют новую operation. Closed/ResourceReleased остаются адресными physical evidence
  независимо от operation id; Released player нельзя оживить поздним результатом.
- Native embedded media production path не изменён. Diagnostic probe ждёт следующее observation
  после Resume: COM возвращает миллисекунды, а Fleet status хранит целые секунды, поэтому немедленный
  `Some(0)` не является подтверждённым отсутствием playhead.

### 2.6. Состояние после реализации №15.4

- `presentator-engine-api` содержит typed `PlayerRequest`/`PlayerCommand`, `PlayerCapabilities`,
  `PlayerAdapter` и явно собираемую `PlayerRegistry`. Receipt разделяет Accepted/Dispatched и
  Rejected/Busy/Cancelled/Failed/Unconfirmed/Unsupported; completion и lifecycle evidence
  приходят отдельно. `PlayerSlot` остаётся единственным владельцем lifecycle transitions.
- Production adapters: Image, PDF, Raster, Video, Native PowerPoint, PSE Agent и PSE Controller.
  Agent format execution вынесен в `src/ui/agent/players/`, Controller effects проходят через
  Tauri adapters. Renderer/COM/PDF/video workers и PSE viewer не переписаны; новых крупных
  зависимостей нет. `EngineKind::resolve` строго различает MaterialKind × DisplayMode и
  возвращает ошибку для недопустимых сочетаний.
- Capabilities отделяют engine/backend/material readiness и scoped operations; embedded mute
  не смешивается с mute видеофайла. A01–A25 и test-only MockHtmlPlayer проверяют registration,
  lifecycle/fault boundaries и extension без изменений ShowCoordinator/Chairman/Fleet state machines.
- NATIVE-004 воспроизведён детерминированно: участник с подтверждённым Shown/slide/show/material,
  но `current_media=None` раньше пропускался без media-команды. Coordinator теперь хранит bounded
  pending только для неотправленного intent по полной identity и deadline. Готовые Agent не ждут,
  Stop/slide/session/authority/Close отменяют pending, duplicate/transport outcomes не вызывают replay.
  Диагностика разделяет intent/plan/eligibility/dispatch/transport/Agent/backend/observed.
- Application probe подтвердил два дополнительных boundary дефекта: недоставленный Close теперь
  получает Unconfirmed вместо отклонённого CloseFailed, а scoped embedded mute отделён от mute
  видеофайла. Supervisor, persistent StageHost и process isolation остаются следующими пакетами.

### 2.7. Состояние после реализации №15.5

- Agent Player Supervisor владеет единственным `PlayerSlot` в постоянном execution context с
  normal 64/emergency 16 mailboxes. AgentShow получает snapshots и исполняет platform commands
  через узкий `AgentPlayerExecution`; конкурирующего lifecycle и `Arc<Mutex<AgentShow>>` нет.
- Persistent StageHost владеет Win32 окном/message pump, монитором/DPI, Z-order, видимостью,
  cursor и фоном. HWND создаётся скрытым при запуске роли и переживает смену player, ошибки,
  reconnect и Reset. Безопасный кадр/синхронный WM_PAINT предшествует focus, запуску background
  loader и подготовке player; повторный Start сохраняет HWND. PSE WebView раскрывается после
  FirstFrame/Shown и скрывается под защитным фоном во время переходов.
- Авторизованный Fleet ForceReset устанавливает Supervisor boundary до execution queue и работает
  независимо от остановленного AgentShow poll. Повторы коалесцируются без продления 3-секундного
  deadline; BackgroundVisible, Closed, ResourceReleased и следующий Start измеряются отдельно.
  Unknown resource сохраняется, terminal result не выдаёт timeout за release.
- Production budget — один active и один retiring backend. Совместимый Start продолжается при
  старом release; Native, повторный PSE/Video и третий конфликтующий intent остаются queued с
  Supervisor deadline. Поздний release адресно освобождает pin и не меняет новый player.
- Shutdown coordinator ждёт фактические backend ACK, затем ограниченно останавливает Supervisor,
  StageHost и background loader. Созданы постоянные fault tests S01–S30 и controlled-rectangle
  visual runner без сохранения desktop/посторонних окон. Физические мониторы/DPI, Windows 10,
  планшеты, настоящий навсегда зависший COM/WebView и process isolation остаются последующей
  аппаратной приёмкой/roadmap; Supervisor сам и in-process backend нельзя принудительно
  реанимировать при hard hang.

### 2.8. Состояние после реализации №15.6

- `Participant` эволюционировал в чистый per-Agent `AgentSession`. Ему принадлежат session/show
  binding, observed material/mode/phase/position, navigation/recovery, ошибки и bounded Open/Close
  operations с индивидуальными deadline. Общая изменяемая `ShowRuntime::pending_presentations`
  удалена; compatibility alias и snapshots не содержат самостоятельного business state.
- FleetEvent применяется через ShowService к одному AgentSession с identity guards. Dispatcher до
  отправки резервирует операцию владельца; timeout, transport rejection и per-Agent Full не отменяют
  команды здоровых участников и не создают ложный terminal. Новый SessionId инвалидирует только
  stale network pending этого Agent, retired physical evidence сохраняется.
- Групповой Start использует один planning snapshot, индекс registry и адресные HashMap lookup,
  без полного clone на участника. Детерминированные A01–A25 и 1/2/10/24/50 simulations используют
  production Coordinator/Runtime/dispatch. Visual Lab `agent-session` добавляет реальный disconnect,
  продолжение работы двух Agent, новую SessionId, Restore и индивидуальный Reset.
- В №15.7 добавлены read-only Desired/Observed projections и единый чистый ReconciliationPlan.
  Recovery Open/Video и Display recovery вызывают общую policy; retries ограничены тремя, heartbeat и
  state_seq не создают работу. Владельцы ActiveShow/AgentSession и API 1/Protocol 4 сохранены.
- В №15.8.1 прежние показы и автоматические Close operations выделены в `RetiredShows`.
  Модуль владеет observation/release contract, bounded retry, reconnect/offline и безопасной очисткой;
  несколько retired ShowId одного Agent завершаются независимо, без потери deadline другого Close.
- В №15.8.2 `Recovery` и `DisplayTransition` получили собственные модули и transition operations.
  RetiredShows возвращает identity-bound observation, Recovery принимает решение о своём переходе;
  reconnect передаёт незавершённую смену режима Recovery без параллельного Open. Explicit Restore
  сохраняет блокирующие ShowId, поэтому late Idle последнего ресурса больше не оставляет AwaitingStatus
  бессрочно. Production Harness подтверждает оба порядка release, terminal conflict и отсутствие replay.
- Границы прежние: общий Runtime и Fleet Controller остаются SPOF; декомпозиция ShowController,
  независимый Emergency Controller и process isolation относятся к №15.8–15.12.

## 3. Фактическая архитектура

### 3.1. Направления зависимостей и обратные пути

```mermaid
flowchart LR
  R[React Controller] --> I[Tauri IPC]
  I --> API[Application API v1]
  API --> AR[Application Runtime thread]
  AR --> MAT[Material / Preview / Sync / Offline / Audio / Scene / Vinteo]
  AR --> PB[PlaybackRuntime]
  AR --> SR[ShowRuntime / ShowService]
  SR --> SC[ShowCoordinator]
  AR -->|PlatformEffect| EH[tauri-effect-host]
  EH --> ST[Controller StageHost]
  EH --> OH[Controller OoxmlHost]
  ST -->|result / observation| AR
  OH -->|result / observation| AR
  AR -->|UserCommand / snapshot / EventGap| R
  SR --> FC[Fleet Controller Tokio thread]
  FC -->|per-session WSS| FA[Fleet Agent Tokio thread]
  FA -->|bounded ordinary / reset queues| ARun[Agent Runtime thread]
  ARun --> AS[AgentShow]
  AS --> PPT[PowerPoint Host / COM worker]
  AS --> PDF[PDF worker]
  AS --> VID[Video workers]
  AS --> IMG[Image / Raster workers]
  AS --> PBri[Agent PseBridge]
  ARagent[Agent React / OOXML player] -->|attach / pending / observe| PBri
  PBri -->|wake| ARun
  AS -->|watch + releases| FA
  FA -->|PresentationState| FC
```

Циклов зависимостей Cargo crates на этом пути нет. Циклы возникают на уровне владения:
Runtime → effects → hosts → Runtime; Agent Runtime → PseBridge → wake → Agent Runtime;
transport snapshot → FleetService registry → ShowCoordinator session → transport command.
Это допустимые цепочки сообщений только при одном владельце записи; сейчас часть ресурсов имеет
второго владельца в PseBridge/Stage/AgentShow.

### 3.2. Карта подсистем

В столбце «Отказы» перечислены последствия зависания/аварийного завершения и фактическая возможность
независимого восстановления. «Нет» означает отсутствие независимого владельца восстановления, а не
отсутствие любых timeout.

| Подсистема | Назначение и фактический владелец состояния | Исполнение, команды → события, зависимости | Блокировки, отмена, сроки | Отказы и восстановление |
|---|---|---|---|---|
| Composition Root / Shell | CLI, профили, роль; `ShellState.data.owner` (`src/ui/tauri/shell.rs:28`, `src/bootstrap.rs:103`) | Tauri main + shutdown workers; CLI/Close → создание/остановка ControllerState/AgentState | Role switch ожидает release; frontend readiness до 45 с (`shell.rs:374`) | При Unconfirmed новая роль не создаётся; независимого восстановления зависшего Shell нет |
| Application Runtime | Все прикладные сервисы Controller; `RuntimeState` (`crates/presentator-application/src/runtime.rs:890`) | Отдельный `application-runtime`; AppCommand/Fleet observations → snapshots/effects/events (`runtime.rs:984`) | Input 256, до 32 inputs/iteration; scheduler 100/250 мс; cancel только до apply (`runtime.rs:36`, `1070`) | Зависание останавливает все прикладные команды и Confirm; recovery вне потока отсутствует |
| Application API | Request identity/history; `ApplicationApi.requests` (`crates/presentator-api/src/submission.rs:237`) | React→Tauri `spawn_blocking`→`try_submit`; receipt/query/cancel (`src/ui/tauri/ipc.rs:87`) | `try_submit` не ждёт Runtime; дедуп до 256; request history mutex короткий | Не выполняет player сам; при Runtime failure доступен только старый snapshot/rejected command |
| Runtime input queues | `RuntimeInput`, отдельный material-result reserve (`runtime.rs:52`) | GUI/Fleet wake/material workers → один Runtime | 256/128; Full→Busy; Wake может быть потерян без вреда | Close/Reset используют общий FIFO; старые команды могут исполниться после таймаута вызывающего |
| Event delivery | `EventHubInner`, per-subscriber очереди (`event_dispatch.rs:70`) | Runtime→512 channel→Legacy/subscribers→snapshot | Subscriber 1..1024; overflow→EventGap→resync (`event_dispatch.rs:38`) | Медленный frontend не останавливает Runtime; слабое место — не доставка, а работа самого Runtime |
| Platform effects | Pending effects в Runtime/Playback/Show; `TrustedEffectDispatcher.pending` (`crates/presentator-api/src/trusted.rs:151`) | Runtime→EffectHost→Stage/Ooxml/material workers→Runtime | Effect 64, Stage 64, material 64; cancel/deadline перед исполнением (`composition.rs:177`) | Синхронный adapter может задержать весь EffectHost; `EffectHost.stop()` делает join (`composition.rs:104`) |
| ShowService | Транзакции/revision и read-only Deref единственного Coordinator (`show.rs:185`) | Только Application Runtime; команды Coordinator→NavigationPlan | Clone Coordinator для rollback (`show.rs:280`); нет собственного IO | Не второй владелец в production, но snapshot в debug содержит transitional test coordinator (`show.rs:122`) |
| ShowRuntime | Fleet dispatch, effects и emergency journal (`show_runtime.rs`) | Application Runtime; NavigationPlan→ControllerHandle; FleetEvent→Coordinator/AgentSession | Open 120 с и Close 45 с принадлежат AgentSession, Reset 5 с | Slow Agent не ждётся синхронно; общий transport и групповой emergency journal остаются SPOF |
| ShowCoordinator | Active group, desired target, AgentSession и делегирование RetiredShows (`show_coordinator.rs`) | Чистая синхронная state machine в Runtime; input intent/status→NavigationPlan | Без собственных blocking IO; navigation 5 с, recovery максимум 3 Open | Ошибка/паника в общем Runtime поражает группу; per-Agent отказы не меняют чужие AgentSession |
| PlaybackRuntime | Локальный current/pending_open/closing/suppression/generation (`playback_runtime.rs:110`) | Application Runtime→PlatformEffect→Stage/Ooxml | Open 120 с, Close 45 с, control 5 с; cancel до adapter call (`playback_runtime.rs:28`) | Unconfirmed сохраняется и не даёт silently reopen; отказ от конфликтующего ресурса без supervisor невозможен |
| Material/Event | Список, пути, SHA, preparation/readiness; `MaterialService.records`, `EventService` (`materials.rs:110`) | Runtime→MaterialEffect→2 Tauri material workers→result reserve | Preparation slot 120 с; cancel меняет generation, уже выполняющийся IO не прерывается (`material_runtime.rs:140`) | Error материала не обязан останавливать другие; worker зависает до внешнего вызова, slot получает timeout, но ресурс остаётся unknown |
| Preview / Raster | Preview target/selection/thumbnail needs; `PreviewService`, `RasterService` (`preview.rs:128`) | Runtime read-only plan→PreviewHost 30-мс loop→PreviewWorker/PdfPreview/PPT preview | Preview generation отбрасывает stale; отмена best effort (`src/ui/tauri/preview_host.rs:66`) | `PreviewService.error` не используется Start planning; зависший thumbnail не должен запрещать remote Start, но общий PPT COM связывает preview с Native |
| Fleet Controller | Сетевые sessions/trust presentation snapshot; `ControllerSnapshot`, `sessions` (`crates/presentator-fleet/src/controller.rs:161`, `1192`) | Отдельный current-thread Tokio + task на session; ControllerReq→WSS; Internal→FleetEvent | Req 128, Internal 2048, Event 1024, per-session out/ack 32; write 3 с (`controller.rs:32`, `2411`) | Один Agent имеет собственный session task; критический Event overflow останавливает весь Controller (`controller.rs:404`, `1205`) |
| Fleet Agent | Connection/reconnect, session, исходящие статусы/cache jobs; `AgentHandle` (`agent.rs:197`) | Current-thread Tokio + agent-cache; WSS→ordinary 16/Reset 16; watch + releases→WSS | Write 3 с, Close 1 с; heartbeat/reconnect; unbounded releases/rejections/cache channels (`agent.rs:910`) | Network reconnect независим от player; зависший cache join и неограниченный backlog могут удерживать shutdown |
| Agent Runtime / AgentShow | AgentApp владеет AgentShow; AgentShow владеет current/finishing/queued/status (`src/ui/agent/show.rs:493`) | `presentator-agent-runtime` 20/120 мс; Fleet commands→AgentShow→workers; snapshot/status→Fleet (`src/ui/agent/runtime.rs:590`) | Close и navigation guards; PSE Close timeout 10 с; video release 30 с; stop Agent до 12/15 с | Один poll обслуживает все форматы; любой `finishing` блокирует новый запуск; независимого supervisor нет |
| Agent PSE bridge | Lease, текущий player, operations/events/analysis cache (`src/ui/agent/pse.rs:90`) | Mutex разделяют Agent Runtime и Tauri IPC; React poll 75 мс; Open→observations/events | Operations 32, events 64; resource bytes в `spawn_blocking`; analysis синхронен в Runtime (`pse.rs:151`, `src/ui/tauri/agent_ipc.rs:170`) | Double attach теряет Open; Reset стирает lease до Closed; ошибка bridge может оставить AgentShow Preparing |
| Tauri IPC | Versioned allowlist Controller/Agent (`src/ui/tauri/lifecycle.rs:15`) | JS invoke→Rust ShellState/API/PseBridge; resources→raw bytes | Command submit/resource чтение выгружены; sync PSE attach/pending/observe используют Mutex | Потеря WebView не уничтожает Runtime автоматически, но аварийного маршрута без текущего frontend нет |
| React frontend / SnapshotStore | View state, request IDs, DOM; не владеет Fleet/COM (`frontend/src/api.ts:47`) | WebView JS; commands→IPC; subscriptions→snapshot store | Retry attach до 60 с; PSE poll 75 мс; StrictMode включён (`frontend/src/main.tsx:118`) | ErrorBoundary PSE только логирует (`AgentApp.tsx:69`); WebView/JS failure требует отдельного восстановления |
| OOXML Player | Фактический viewer, animation/trigger/media state (`frontend/src/players/ooxml/OoxmlPlayer.tsx:34`) | WebView JS; Rust operations→adapter; observation→trusted host | `openPromise` и operation batch; Close→engine.close→Closed (`OoxmlPlayer.tsx:262`) | JS hang прекращает observation/Close; потерянный Open не получает внятный Failed во всех путях |
| Native PowerPoint COM | Host владеет worker/document identity/PID ownership (`src/engines/powerpoint/mod.rs:3520`) | Отдельный COM worker, **MTA**, normal + priority mpsc; IDispatch→PptEvent (`mod.rs:4792`) | Priority перед preview; COM retry до 5 с; синхронный Invoke не прерывается; restart ждёт 750 мс (`mod.rs:4076`) | Зависший Invoke удерживает worker и finishing; restart защищает чужие документы, но не создаёт независимый player process |
| PDF | Agent PdfRuntime владеет desired/shown/textures; Renderer владеет workers (`src/engines/pdf/agent.rs:64`) | Agent Runtime poll→PDF worker; wake capacity 1 и latest wanted; rendered frame→NativeStage | Stop ставит flag и join; renderer release внутри worker ждёт без внешнего force cancel (`agent.rs:263`) | Ошибка страницы локальна; зависший native renderer/Stop не даёт независимого восстановления |
| Video | VideoRuntime хранит intent/observed state; Video владеет backend (`src/engines/video/agent.rs:100`) | Agent Runtime→Video command channel/workers; events→AgentShow | Release watcher ждёт Closed до 30 с и не выдаёт timeout за успех (`agent.rs:487`) | Показ остаётся Closing/Failed; следующий материал ждёт finishing; native crash поражает процесс |
| Image / Raster | Runtime владеет frame/desired/shown; worker декодирует/resolve (`src/engines/image/agent.rs:15`, `raster.rs:114`) | Agent Runtime poll; wake/latest slot; кадр→NativeStage | Decode не прерывается; stop через join; Raster resolve делает blocking `recv()` в worker (`raster.rs:370`) | Ошибка decode может быть адресной; зависание worker не восстанавливается отдельно |
| Audio | AudioService владеет playlist/policy через AudioPort (`crates/presentator-application/src/audio.rs:77`) | Application Runtime→локальный audio worker; AudioEvent→Service | Stop/Shutdown отдельны; release_confirmed честно false при отсутствии доказательства (`audio.rs:222`) | Только локальный audio; не участвует в Fleet Player API показа |
| Scene | SceneService desired/confirmed/pending/scope/local timer (`scene.rs:287`) | Runtime→ControllerHandle; Agent Scene ACK→SceneService | Applied 5 с; reconnect delay 300 мс; Unconfirmed не повторяется автоматически (`scene.rs:20`) | Сохраняется desired scene, но подтверждение видимого фона зависит от AgentShow/NativeStage |
| Chairman | Coordinator владеет appointment/authority/epoch/transfer; AgentShow — capture/intents (`show_coordinator.rs:193`) | Agent input→authorized Fleet intent→Controller→group navigation | Authority 5 с, preparation 60 с, до 3 попыток; duplicate/late guards | Права Operator сохраняются; сбой player не должен требовать изменения Chairman, но сейчас делит его Runtime/ShowCoordinator |
| SyncService | Desired set, worker generation, per-Agent readiness (`crates/presentator-application/src/sync.rs:152`) | Runtime→unbounded std Input→fleet-sync/hash/network workers→snapshot/readiness | Stop 5 с в Runtime; внутренние join; FileCancel отдельный канал (`crates/presentator-fleet/src/sync.rs:546`) | Slow transfer не должен блокировать Start другого готового Agent; зависший manager может накапливать Input и удерживать shutdown |
| Offline import/export | Runtime владеет plan/generation/terminal state; OfflineHost/ImportJob владеет ZIP (`crates/presentator-application/src/offline.rs:122`, `429`) | Runtime command→worker progress/Finished; Agent import использует существующий SharedCache | Cancel по generation/best effort; запущенный ZIP после shutdown не считается завершённым (`offline.rs:147`) | Нет второго списка материалов; зависший worker не восстанавливается независимо |
| Recovery | RecoveryService + ActiveShowStore; текущий `open()` намеренно disabled (`recovery.rs:44`) | Runtime snapshot→bounded writer; RestoreSaved→ShowRuntime | Save debounce 700 мс/max 2 с в crate; текущий production prompt не создаётся | Автовосстановление Operator после перезапуска отсутствует; старый `--application-probe` несовместим и падает |
| Diagnostics | Глобальные JournalContext/FILE; RuntimeMetrics и Agent diagnostics (`crates/presentator-diagnostics/src/journal.rs:17`) | Любой поток→Mutex<File>→write+flush; metrics→snapshot | Нет async writer; rotation под тем же Mutex; ошибки записи пропускаются (`journal.rs:53`) | Медленный/блокирующий файл задерживает все логирующие потоки; heartbeat отдельных подсистем отсутствует |
| Shutdown | ShellState + ShutdownBarrier + per-service reports (`src/ui/shell.rs:76`) | Close/role switch→stop flags/worker ACK→confirmed/unconfirmed | Runtime 8 с, Agent внутренний 12 с/внешний 15 с; Sync 5 с; ряд join без общего deadline | Timeout не выдаётся за release; новая роль блокируется; зависший процесс не имеет внешнего владельца очистки |
| Vinteo | VinteoService владеет config/credentials/generation/pending/worker (`crates/presentator-application/src/vinteo.rs:341`) | Application Runtime→Vinteo HTTP worker→events; не зависит от Player/Fleet | До 256 events/tick; generation guards; stop→confirmed/unconfirmed; configured network timeouts | Ошибка ВКС должна оставаться локальной; блокирующий вызов в Service всё же может задержать общий Runtime |

### 3.3. Дублирование состояния и владельцы identity

| Элемент | Авторитетный владелец | Копии/дополнительные состояния и последствия |
|---|---|---|
| `RuntimeInstanceId` | ApplicationHandle / AgentRuntimeHandle (`runtime.rs:179`, `src/ui/agent/runtime.rs:431`) | API requests, frontend snapshots, PSE requests; stale identity отбрасывается |
| `GroupId` | `ActiveShow.group_id` | PlaybackRuntime identity, Stage lease, PSE operation; группа одна |
| `ShowId` | ShowCoordinator AgentSession после Start; process allocator `next_presentation_id` (`show.rs`) | AgentPresentation, PSE Lease, frontend session, retired map; Agent использует собственный `com_gen` для различения restart |
| `OperationId` | Создатель команды/Runtime OperationRegistry | AgentSession pending/recovery, group intent ledgers, emergency journal, Agent status/flights, PSE effect; `0` ещё используется как специальное значение Close/recovery |
| `SessionId` | Fleet session + FleetService registry | Coordinator.authorized, Participant.session_id, AgentHandle.current_session, AgentShow.last_command_session; копии требуют reconcile, а не независимого выбора |
| `EngineGeneration` | PlaybackRuntime локально; AgentShow.next_com_gen на Agent | ActiveShow.local_engine_generation, Stage lease, PSE lease/player operations; identity guards обязательны |
| Material identity | MaterialService SHA/size/name | ActiveShow.material, Participant.actual_material, AgentPresentation.file, PSE lease; SHA остаётся главным content identity |
| `AuthorityEpoch` | ShowCoordinator | ChairmanAuthorityState, AgentShow authority, PSE lease/interactions; не смешивать с intent_seq |
| `current/finishing/queued_open` | AgentShow | PseBridge lease/player и реальные windows создают дополнительные состояния; это источник нескольких подтверждённых дефектов |
| `retired` | `RetiredShows` (`show_coordinator/retired.rs`) | AgentSession хранит per-Agent recovery Close map; ShowRuntime dispatch, AgentShow.finishing и adapter ledger не владеют прикладной retired коллекцией | Release только по accepted evidence; удаление Agent очищает обе bookkeeping maps адресно |
| `desired/observed position` | ShowCoordinator.ActiveShow target и AgentSession observations | PlaybackRuntime target/position, AgentShow status, OOXML Adapter state; observation не должно само становиться новым пользовательским intent |
| Deadlines | Владелец соответствующей операции | ActiveShow.close, AgentSession pending/recovery, emergency journal, PlaybackRuntime, Agent flights/resets; timeout не освобождает ресурс |
| `active`, `stage_visible`, `bg_shown` | AgentShow | NativeStage.visible/painted и Win32 actual state; `is_painted` не равно доказанной видимости/отсутствию перекрытия |

Нельзя удалять identity guards ради упрощения. Нужно уменьшить число решений, принимаемых копиями:
transport сообщает session, AgentSession применяет observation, Player Supervisor подтверждает ресурс,
StageHost подтверждает кадр/видимость; ShowController только сравнивает desired и observed.

## 4. Потоки, очереди и блокирующие цепочки

### 4.1. Значимые очереди и политика перегрузки

«Input-driven» означает, что частота определяется пользователем/материалом/сетью и на текущем HEAD не
измерена. Для terminal results нельзя заменять переполнение успешным ACK: допустимы только адресный
`Unconfirmed`, явный `Busy` до принятия или разрыв с последующим resync.

| Очередь и производитель → потребитель | Ёмкость/частота | Full или остановленный потребитель | Порядок, устаревание, объединение | Последствия и приоритет Reset |
|---|---|---|---|---|
| Application Runtime input: API/adapters → Runtime | 256; input-driven (`runtime.rs:36`, `373`) | Full→Busy; Pending после caller timeout не означает отмену | FIFO, до 32 за итерацию; обычные команды не коалесцируются | Close/Reset могут ждать старые команды; нужны отдельные lifecycle/emergency входы |
| Material results → Runtime | 128; preparation/input-driven (`runtime.rs:477`) | Full возвращает команду; Tauri повторяет до 100 раз с паузой (`composition.rs:433`) | Terminal приоритетнее обычного input; generation защищает stale | Может задержать обычный Close при длинном drain, но Reset не должен зависеть от этого резерва |
| Runtime events → EventDispatcher/subscribers | 512; затем 512 Legacy и 1..1024 на подписку (`event_dispatch.rs:9`) | Full→EventGap; disconnected игнорируется | Intermediate можно потерять только с Gap; snapshot восстанавливает | Не блокирует Runtime напрямую; reset confirmation всё равно должен иметь адресный observed result |
| Platform effects → EffectHost; Stage commands → StageHost | 64/64; input-driven (`runtime.rs:41`, `stage.rs:101`) | Full→Failed/Unconfirmed и retained pending; stop может делать join | Effect FIFO; cancel/deadline перед началом; terminal backlog сначала | Close не имеет отдельного входа EffectHost; Open с синхронным analysis способен задержать его |
| Material jobs → 2 workers | 64; input-driven (`composition.rs:349`) | Full→identity/preparation error | Разные материалы можно переупорядочивать по готовности; stale generation отбрасывается | Не должен задерживать Reset; зависший worker сейчас удерживает EffectHost stop |
| Coordinator local navigation / Native actions | Local 32; Native global 32/per-Agent 4 (`show_coordinator.rs:25`) | Переполнение отклоняется, не превращается в GoTo | Последовательные Next/Previous сохраняют порядок; absolute recovery отменяет неприменимый backlog | Close очищает соответствующие pending; найденная ошибка `retain_show` нарушает это на Agent |
| ControllerReq → Fleet Controller | Tokio 128; input-driven (`controller.rs:844`) | `try_send` ошибка→rejection; Control queue 64 имеет отдельный dispatcher | FIFO с остальными presentation commands | ForceReset проходит этот общий req до per-session ACK queue |
| Fleet Internal/activity → Controller | 2048/256; network-driven (`controller.rs:1188`) | Internal send ожидает место; activity может теряться | Session/show/result identity сохраняется; heartbeat можно объединять | Критический FleetEvent overflow останавливает Controller; нужен per-Agent observed journal и resync вместо глобального отказа |
| Controller per-session ordinary/ACK → WSS | 32/32; network-driven (`controller.rs:2411`) | Full→PresentationRejected; ACK Full логируется/завершает запись с ошибкой | `biased select`: kick/reset→ACK→incoming→ordinary/data (`controller.rs:2599`) | Здесь приоритет ForceReset существует; не покрывает более ранние очереди |
| Agent ordinary/Reset → Agent Runtime | 16/16; network-driven (`agent.rs:910`) | Full→Failed через WSS, не ложный Idle | AgentApp сначала drain Reset, затем ordinary (`src/ui/agent/mod.rs:234`) | Приоритет сохраняется только до Agent Runtime; зависший `app.poll()` его не исполняет |
| Agent presentation watch / releases → WSS | Watch latest; releases **unbounded** (`agent.rs:912`) | `send()` результата игнорирует ошибку; offline backlog может расти | Watch коалесцирует intermediate; releases нельзя объединять по разным ShowId | Освобождения сохранены отдельно, но требуется bounded terminal journal с честным overflow |
| Agent rejections / cache jobs / cache results | Все **unbounded** (`agent.rs:914`, `916`, `951`) | Остановка producer/consumer обрабатывается неоднородно; cache join без deadline | Cache jobs не должны накапливать одинаковые Resolve/Verify; FileCancel имеет отдельную семантику | Нужны latest/cancel semantics и max outstanding; нельзя просто отбрасывать terminal |
| AgentShow event Rx / background / animation results | std unbounded (`show.rs:1430`, `1443`, `5477`) | Остановка отправителя теряет сообщение; `try_recv` drain без общего лимита | Ppt generation guards; одинаковые позиции можно коалесцировать | Зависший Agent Runtime делает накопление возможным; Close/Esc не должны стоять за telemetry |
| PSE operations/events | 32/64 (`pse.rs:18`) | Full→Err/Busy; attach drain забирает operations | Close находит/исполняет пакетный приоритет в TS; sequential operations нельзя коалесцировать | `force_reset` очищает operations, но не подтверждает фактический frontend release |
| PowerPoint normal/priority → COM worker | std unbounded оба (`mod.rs:3607`) | `send` почти везде игнорирует ошибку; worker hang оставляет очередь | Priority сначала; deferred preview уступает; sequential COM вызов нельзя отменить | Close priority только внутри worker; Reset не может прервать Invoke без process supervisor |
| PDF/Image/Raster/Video results и wanted | Result channels в основном unbounded; wake 1; wanted latest | Decode завершается поздно; release join/timeout по формату | Wanted/latest и stale generation корректны; terminal Closed нельзя вытеснять | После закрытия worker должен подтвердить release; очередь telemetry не должна расти бесконечно |
| Sync Input / hash results → fleet-sync | std **unbounded** (`crates/presentator-fleet/src/sync.rs:460`, `637`) | Send результата часто игнорируется; shutdown join | SetMaterials/limits можно latest-wins; Response/Stop нельзя молча терять | Sync не должен задерживать Reset; stop требует atomic flag + wake, не только место в Input |
| WSS file data / cancel / reset | Data 8; cancel/reset **unbounded** (`controller.rs:2572`) | Data backpressure; cancel не должен теряться | FileCancel обгоняет данные текущего transfer; cancelled ids bounded 128/TTL | Аварийный Reset не зависит от file data; сетевые writes ограничены 3 с |
| Journal write → файл | Глобальный Mutex, без очереди (`journal.rs:56`) | Каждый writer ждёт lock + metadata/open/write/flush | Порядок по lock, не по монотонному событию; одна запись=flush | Может задержать Runtime/COM/Fleet одновременно; нужен bounded async writer и dropped/gap counter |

### 4.2. Реальные блокирующие цепочки

1. **Close/Reset → общий Runtime input → ShowRuntime → ControllerReq → per-session ACK → WSS →
   Reset queue → Agent Runtime → AgentShow → player.** Только последние две сетевые/session очереди
   имеют приоритет. Зависший Runtime или Agent Runtime делает аварийный путь недоступным.
2. **PSE Open → AgentShow.start_pse → PseBridge.analysis → синхронный PPTX XML analysis**
   (`src/ui/agent/show.rs:4178`, `src/ui/agent/pse.rs:151`). В Controller тот же analysis выполняется в
   `tauri-effect-host` до захвата state (`src/ui/tauri/ooxml.rs:229`, `245`). Preview и trusted PSE input
   могут задержать показ/Reset, хотя чтение resource уже выгружено в `spawn_blocking`.
3. **Native Close → priority mpsc → IDispatch.Invoke.** Priority выбирается до вызова, но не прерывает
   уже выполняющийся вызов; `retry()` лишь ограничивает быстрый `RPC_E_CALL_REJECTED` до 5 с
   (`src/engines/powerpoint/mod.rs:4442`). Hard hang не имеет Cancel.
4. **PDF/Raster/Image release → join worker → NativeStage next Open.** AgentShow не начинает новый
   runtime при `finishing.is_some()` (`show.rs:3200`, `4925`). Это консервативная защита ресурсов,
   которая без supervisor превращается в блокировку мероприятия на одном Agent.
5. **Любой jlog → глобальный Mutex<File> → flush.** Блокировка общая для Runtime, COM, Fleet и UI;
   ошибки игнорируются, но время записи не ограничено.
6. **Sync/Cache stop → join.** `CacheWorker::drop()` делает join (`agent.rs:685`);
   `fleet::sync::Manager.run()` на остановке join активных transfers/hash (`sync.rs:701`). Runtime
   отмечает Unconfirmed по внешнему timeout, но зависший worker остаётся.
7. В проверенных Fleet session путях `std::sync::MutexGuard` через `.await` не удерживается; используется
   `tokio::sync::Mutex auth_gate` для сериализации authentication (`controller.rs:2354`). Это не
   доказательство отсутствия всех блокировок вне просмотренных путей. Отдельный `SecurityStore.inner`
   удерживается во время atomic file save (`trust.rs:608`, `1222`), поэтому медленный trust storage может
   задержать Controller commands и другие попытки auth.

### 4.3. Целевая политика по типам сообщений

| Тип | Политика |
|---|---|
| ForceReset / Stop process | Отдельный mailbox на сессию/активный target; повтор идемпотентен, одинаковый target коалесцируется, старый epoch отбрасывается. Full никогда не превращается в успех |
| Close | Отдельный lifecycle вход; один in-flight на ресурс; duplicate не продлевает старый deadline; отмена до dispatch адресна |
| Open | Только последняя не отправленная цель того же Agent; отправленный Open получает identity и terminal/timeout; нельзя silently заменить исполняемый материал |
| Next/Previous, triggers, hyperlinks, Restart | Одноразовые, bounded, без replay после timeout/reconnect; порядок сохраняется; переполнение отклоняет новое намерение |
| Absolute GoTo | Не отправленные можно заменить последней целью; отправленный получает terminal/Unconfirmed; автофазы PPTX не синтезируются из абсолютного номера |
| Video Play/Pause/Seek/Mute | Можно заменять только ещё не отправленное совместимое намерение; нет постоянного auto-seek/drift correction; explicit ACK сохраняется |
| Позиции/video telemetry/health | Latest-wins по полной identity; bounded и частота ограничена; статичный слайд не является heartbeat failure |
| Closed/Failed/Released/BackgroundVisible | Отдельный адресный terminal journal; переполнение→Unconfirmed/resync, никогда не успешное удаление записи |
| Preview/thumbnail/hash | Latest-wins по материалу/поколению; отмена до начала; worker crash не блокирует Fleet или остальные форматы |
| Log | Отдельный bounded writer, batching без flush на caller; overflow виден счётчиком и периодической записью; управление не ждёт файл |

## 5. Жизненный цикл показа на текущем HEAD

Фактические состояния не образуют одного enum:

- Fleet `PresentationPhase`: `Idle/Preparing/Starting/Shown/Closing/Failed`
  (`crates/presentator-fleet/src/protocol.rs:753`). `Closed` как отдельная фаза отсутствует: Idle нуждается
  в release identity.
- Local `PlaybackPhase`: `Idle/Preparing/Opening/Active/Closing/Failed/Unconfirmed`
  (`crates/presentator-engine-api/src/contracts.rs:120`).
- PSE: `Loading/Ready/Playing/Closing/Closed/Failed` (`crates/presentator-api/src/trusted.rs:302`).
- Native internal `PptPhase`: PreparingBackground, WaitingMainWindow, PreparingPowerPoint,
  WaitingSlideshow, Revealing, WaitingComActivation, ActivatingFocus, Shown, RestoreReveal
  (`src/main.rs:317`).
- Coordinator дополнительно хранит `RecoveryPhase`, `DisplayTransitionPhase`, ChairmanTransfer,
  VideoRecovery и RestoreOperation. Их нельзя механически свести в один глобальный статус.

### Проверка переходов

| Сценарий | Фактическая защита | Пробел/вывод |
|---|---|---|
| Duplicate Start | Одинаковые material/session/состав/mode → no-op; иной состав отклоняется (`runtime.rs:2403`, `2508`) | Сохранить идемпотентность, включая Preparing; Start не должен создавать второй Coordinator |
| Start во время Preparing | Повтор текущего → no-op; другой материал создаёт retirement/pending open | Ошибка открытия получает Failed, Operator остаётся в том же Runtime; PSE double attach может оставить неопределённость |
| Start во время Closing | Agent `open_decision_mode` ставит новый Open в одну `queued_open` (`show.rs:381`) | Зависший Closing бесконечно удерживает следующий материал до Reset; нужен контролируемый abandon через supervisor |
| Duplicate Close | Повторяет адресный Close, после CloseFailed разрешает новый dispatch (`show.rs:3470`) | Повтор не должен продлевать deadline бесконечно; op=0 и wildcard show=0 нужно постепенно заменить полной identity |
| Быстрый переход материалов | Agent хранит current + один finishing + один queued; Controller хранит active + retired | Нет свободного abandon зависшего finishing; очередь должна содержать только последнюю цель |
| Запоздалый Closed/Goto/Shown/Failed | Session/show/material/generation/operation guards (`show.rs:5149`, `show_coordinator.rs:9732`) | Существующие positive tests прошли; `close_finishing` и PSE resource proof остаются исключениями |
| Потерянное подтверждение | Timeout→Failed/Unconfirmed/retired, не Closed | Reset overflow нарушает инвариант и воспроизведён |
| Recovery после ошибки | Explicit Restore/Synchronize, recovery pump по readiness; новый ShowId при Restore | Не replay relative actions; ошибка одного Agent должна завершаться только его AgentSession |
| Reconnect | Session filter + reset последовательной навигации (`show.rs:3943`); absolute target | `force_reset_floor` не сбрасывается/не разграничивается по Controller/session |
| Повторное открытие того же материала | Тот же ShowId/material → Existing; тот же live player с новым ShowId→Conflict | Reattach PSE должен восстанавливать Open без дублирования одноразовых действий |
| Индивидуальный Reset | Exclude только Agent, сохраняет retired identity, reset_excluded по старому ShowId | Absent old Show не трогает новый (PASS); overflow и доказательство фона дефектны |
| Групповой Reset | Инвалидирует pending, отзывает Chairman, закрывает local + active/retired targets | Сохраняет Fleet/trust/cache/settings; пустой targets не должен означать release локального/PSE ресурса |
| Restore | Новый ShowId, актуальный material/absolute target, Unknown не выдаётся за Restored | Автофазы/triggers/media не повторять; после Reset старые команды отбрасываются |
| Смена Chairman | AuthorityEpoch + session/show/material + bounded attempts | Сохранить Operator rights и текущие capabilities; desired appointment не равно действующей authority |
| Старый player завершился после нового | `finishing` и generation guards отделяют события | Ошибка постановки Close прежнего PSE всё равно пишет общий status нового (REPRODUCED) |

## 6. Single points of failure

Приоритет: P0 — мероприятие/управление/корректность; P1 — существенный отказ подсистемы;
P2 — производительность/сопровождение/диагностика. Сложность указана ориентировочно от 1 до 10.

| ID, тип, приоритет/сложность | Место, условие и причина | Последствия и затронутые компоненты | Существующая защита и её недостаточность | Решение и автоматическая проверка |
|---|---|---|---|---|
| **AV3-01 REPRODUCED; P0; 3** | `PseBridge.attach/pending/detach`, `src/ui/agent/pse.rs:457`: второй attach заменяет player и drain забирает Open | Второй StrictMode player не получает Open; первый stale; AgentShow может ждать/сообщить неполный Failed | Identity generation есть; ownership операций отсутствует | Неразрушающий handoff lease + action-aware claims; второй attach всегда получает незавершённый Open; тест двойного mount и interleaving pending/detach |
| **AV3-02 REPRODUCED; P0; 2** | `AgentShow.close_finishing`, `src/ui/agent/show.rs:3536`: ошибка старого PSE Close пишет `self.status.phase/error` | Новый Image/PDF/PPTX получает Failed; Controller может применить ошибку не того lifecycle | Timeout ветка уже защищена тестом, но enqueue failure не защищён | Ошибка только в `finishing.failure`; общий status менять лишь при отсутствии current; regression probe становится постоянным тестом |
| **AV3-03 REPRODUCED; P0; 4** | `force_reset`, `show.rs:3320`: при 16 waits старейший удаляется и получает `push_released_absent` | Ложный Idle без release/фона; Controller `observe_emergency` может принять его за Confirmed (`show_runtime.rs:815`) | Полная identity у ACK есть; проверка занятости при overflow отсутствует | Коалесцировать повторы по target, не продлевать старый deadline; overflow только Unconfirmed/Busy; тест 17 Reset с busy current |
| **AV3-04 REPRODUCED; P0; 3** | `GotoSequence.retain_show`, `show.rs:312`, вызывается из Reset/Close (`3932`) | Остаются именно сбрасываемые show commands; при повторно используемом ShowId возможен replay | Pump отбрасывает другой ShowId, но того же ShowId недостаточно | Оставлять только записи с `request.show_id != target` (удалять target); добавить reset/reconnect/new ShowId tests; в target sequence содержит generation/reset epoch |
| **AV3-05 ARCHITECTURAL RISK; P0; 6** | `AgentShow.promote_queued/tick`, `show.rs:3200`, `4899`: любой finishing блокирует новый player | Зависший COM/PDF/Video Close блокирует смену формата на Agent; обычный Reset идёт через тот же Agent Runtime | Консервативный release не позволяет false Closed; нет независимого владельца Slot | Player Supervisor владеет Slot и ForceReset; новый Start после доказанного kill/background, иначе Unconfirmed. Fault-injection hung Close→Reset→new Start |
| **AV3-06 CONFIRMED; P0; 5** | Reset priority отсутствует в Application Runtime и ControllerReq (`runtime.rs:1070`, `controller.rs:1492`) | Обычная навигация/Open может задержать аварийное управление до player | Per-session ACK и Agent Reset queue приоритетны лишь на последних участках | Отдельные bounded emergency входы на всём маршруте; saturation test проверяет Reset до обычных команд без потери их terminal outcome |
| **AV3-07 CONFIRMED + NOT TESTED visual; P0; 6** | PSE `force_reset` стирает lease (`pse.rs:368`); `complete_force_resets` проверяет slots + `NativeStage.is_painted` (`show.rs:3332`; `native_stage.rs:220`) | ResourceReleased и BackgroundVisible не доказаны; desktop/Z-order физически не проверен | Identity и painted frame полезны, но не измеряют WebView release, foreground/background или перекрытия | Разделить ResourceReleased/BackgroundPainted/BackgroundVisible; PSE Closed либо owned process exit; Win32 visibility/Z-order + физический visual test |
| **AV3-08 ARCHITECTURAL RISK; P0; 9** | Application/Agent Runtime, Tauri/WebView и отсутствие production watchdog | Зависание основной цепочки оставляет Operator без обычного и аварийного управления | Runtime metrics и старый `src/platform/windows/watchdog.rs` не образуют production recovery | Player Supervisor + независимый Emergency Controller + watchdog heartbeat; fault suspend Runtime/UI и проверить управляемый Reset |
| **AV3-09 ARCHITECTURAL RISK; P0; 5** | `FleetController.emit`, `controller.rs:404`: невосстановимое событие при полном Event queue устанавливает global critical overflow и останавливает server | Burst/зависший Runtime может отключить управление всеми Agent | 1024 queue и snapshot reconciliation существуют; stop выбран ради честности, но слишком широк | Per-Agent terminal buffers/coalescing и snapshot resync; один slow Agent не закрывает server. Load 1/2/10/24/50 simulated sessions + paused Runtime |
| **AV3-10 CONFIRMED; P1; 3** | `force_reset_floor`, `show.rs:3260`, `3943`: глобальный порог не привязан к Controller/session | После смены Controller/отката часов валидный меньший operation_id отбрасывается; reconnect в той же сессии защищён | Session filter предотвращает старые команды, но порог продолжает действовать | Reset epoch в scope ControllerId+SessionId; на новой сессии старые команды отфильтрованы до сброса boundary; tests reconnect/controller change/clock rollback/restart |
| **AV3-11 ARCHITECTURAL RISK; P1; 3** | Глобальный synchronous журнал, `journal.rs:56` | Медленный storage блокирует Runtime/COM/Fleet и усугубляет переполнение очередей | Ошибки игнорируются, rotation 2 МиБ; нет timeout по самой природе blocking IO | Async bounded logger с batching/overflow metrics; paused-file fault не задерживает Close/Reset |
| **AV3-12 CONFIRMED; P1; 4** | PSE analysis и синхронный EffectHost (`pse.rs:151`, `ooxml.rs:245`) | Большой/блокирующий PPTX задерживает команды, Close и наблюдения | Resource read offload есть; analysis cancel отсутствует | Preparation worker с generation/cancel/deadline; EffectHost получает уже подготовленный immutable metadata; slow-analysis probe |
| **AV3-13 ARCHITECTURAL RISK; P1; 5** | Unbounded Agent/Sync/PPT channels и join-based shutdown (`agent.rs:910`, `sync.rs:460`, `composition.rs:104`) | Рост памяти, старые команды после timeout, зависший worker удерживает Shutdown/role switch | Большинство user-facing queues bounded, ShutdownReport честен; границы не полные | Семантические queue policies §4.3, high-water metrics, cancel-before-start и owned process cleanup только там, где вызов непрерываем |
| **AV3-14 ARCHITECTURAL RISK; P1; 7** | Stage/background принадлежат AgentShow; Controller StageState и Agent NativeStage имеют разные владельцы/evidence | Player crash может уничтожить фон или оставить WebView/PPT окно; desktop flash не гарантированно исключён | NativeStage уже имеет painted frame, TopMost, monitor/DPI helpers; PPT reveal проверяет Z-order | Persistent StageHost под Supervisor; переходы по first confirmed frame; физические монитор/DPI/focus tests |
| **AV3-15 REPRODUCED; P2; 1** | `--application-probe`, `crates/presentator-application/src/probe.rs:363` требует prompt; `RecoveryService.open` disabled (`recovery.rs:44`) | Диагностический вход всегда падает до остальных проверок | Отдельный `--application-api-probe` работает | В №15.1 удалить ожидание prompt из runtime probe и оставить recovery compatibility в точечных тестах; не возвращать удалённый prompt в production |
| **AV3-16 CONFIRMED; P2; 7** | ShowCoordinator 11 598 строк, AgentShow 7 029, PowerPoint 7 945, runtime 3 908; Start повторно клонирует snapshots на каждого seed (`show_runtime.rs:395`, `428`) | Высокая связанность, дублирование и риск регрессий; Start имеет лишние O(N²) клонирования | Чистые Coordinator tests и service boundaries уже есть | Декомпозиция по владению, не по числу строк; один snapshot на Start; scale probes 1/2/10/24/50 и сравнение snapshots |
| **AV3-17 CONFIRMED; P2; 5** | `presentator-engine-api` содержит DTO/ledger, но не общий driver contract; AgentShow и Tauri Stage/Ooxml dispatch содержат format matches | Новый формат меняет Core, API, Runtime, AgentShow, Fleet capabilities, Stage, frontend и recovery | EngineGeneration/observations/resource ledger можно переиспользовать | PlayerDescriptor/Capabilities + PlayerSlot adapters; HtmlPlayer checklist в §10.5 |

## 7. Обязательная проверка замечаний №14.4.7

| Пункт | Заключение и точные задачи для №15.1 |
|---|---|
| **7.1 `close_finishing()`** | **REPRODUCED.** При `finishing=PSE`, отсутствующем lease и новом Image `Shown`, `PseBridge.close` возвращает identity error, а `show.rs:3549` меняет новый статус на Failed. Нужен постоянный тест и запись ошибки только в старый lifecycle. Существующий timeout test остаётся PASS |
| **7.2 `attach/pending/detach`** | **REPRODUCED** для двойного attach: второй player получил `[]`. **CONFIRMED** для неатомарности: `pending()` вызывает `validate_player()` под отдельным lock, затем снова lock и drain (`pse.rs:490`); `detach()` аналогично (`496`). Между проверкой и изменением возможен attach другого player. Потоковая гонка **NOT REPRODUCED**. Нужны единый lock на validate+mutation, handoff операций и replay policy по action |
| **7.3 ForceReset подтверждения** | **REPRODUCED** ложный Idle при `force_resets.len()>=16`. **CONFIRMED**: absent old ShowId корректно не меняет новый material (существующий PASS), но `already_absent` доказывает только отсутствие в AgentShow; PSE Reset не ждёт Closed. `NativeStage.is_painted` означает visible flag + последний `frame_id`, не доказательство реально видимого foreground/background. Пустой `targets` даёт `all(confirmed)=true` в `emergency_state` (`show_runtime.rs:2394`), поэтому confirmed означает лишь «нет Agent targets», а не локальный release. Нужны отдельные evidence flags, coalescing waits и empty-scope semantics |
| **7.4 `force_reset_floor`** | **PARTIALLY CONFIRMED.** В той же сессии/port reconnect порог сохраняется и защищает от старых операций. При новой сессии `observe_command_session` очищает только navigation (`3943`), а floor остаётся; новый Controller/другие часы могут дать меньший ID и быть отклонены. Agent process restart создаёт floor=0. Controller process allocator монотонен только внутри процесса (`show.rs:25`), хотя wall-clock seed снижает вероятность collision. Нужны scoped reset epoch и тесты всех пяти переходов |
| **7.5 Маршрут аварийной команды** | **CONFIRMED**: React→Tauri→API→Runtime→ShowRuntime→ControllerReq используют обычные очереди. Controller session `ack_tx` имеет biased priority; Agent ForceReset queue 16 дренируется перед ordinary; PSE Reset напрямую очищает bridge. Итог: сквозного приоритета и работы при hung Runtime нет. Saturation и hung-runtime end-to-end — **NOT TESTED** |
| **7.6 Три coordinator FAIL** | **REPRODUCED** все 3. `agent_reporting_wrong_mode...`: переход Failed и отсутствие reopen loop выполнены, падает только ожидание слова «Картинки», фактическое сообщение Native→Raster корректно. `native_status_cannot...`: actual Native и OutOfSync выполнены, падает ожидание «PPTX» в error; `apply_status` создаёт сообщение Native/Raster (`show_coordinator.rs:11468`). `mixed_start...`: падает на строке 71 до rejoin: `start_with_modes` заполняет active mode (`3783`), но не `next_display_modes`; production вызывает `set_next_display_mode` отдельно (`runtime.rs:3278`). Первые два — устаревшие текстовые assertions, третий — противоречие теста и контракта persistence; нельзя закрывать его простым удалением |
| **7.7 application-probe** | **REPRODUCED.** `probe.rs:408` требует recovery prompt, но `RecoveryService.open` всегда disabled. В №15.1 probe должен проверять фактически доступный Runtime, не ожидать удалённый prompt и не восстанавливать прежний Operator show |

## 8. Целевая модель Desired / Observed

### 8.1. Владельцы и потоки

`ShowController` остаётся единственным владельцем долговременной цели мероприятия. Каждый
`AgentSession` владеет только observed state одного устройства и его pending operation identities.
`Player Supervisor` на Agent является единственным владельцем PlayerSlot; StageHost владеет только
окном/фоном/видимостью. Это не создаёт второй ShowCoordinator или параллельный список материалов.

```mermaid
flowchart TB
  UI[React / Tauri IPC] -->|UserCommand API 1| RT[Application Runtime: router only]
  RT --> D[ShowController: DesiredShowState]
  D -->|target revision / one-shot intent| AS[AgentSession per Agent]
  AS -->|ReconciliationPlan| FT[Fleet transport: existing Protocol 4]
  FT -->|authenticated session| SUP[Agent Player Supervisor]
  SUP --> SLOT[One PlayerSlot]
  SUP --> STAGE[Persistent StageHost]
  SLOT --> DRV[Native / PSE / PDF / Image / Video / Raster adapter]
  DRV -->|Opened / FirstFrame / Observation / Closed / Unconfirmed| SUP
  STAGE -->|BackgroundPainted / BackgroundVisible| SUP
  SUP -->|ObservedAgentState| FT
  FT --> AS
  AS -->|aggregate observed / diagnostics| D
  D -->|snapshot revision| UI
  EM[Emergency mailbox] -->|reset epoch| SUP
  WD[Watchdog: process + UI + Runtime + Player + Network] -.->|bounded recovery request| EM
```

AgentSession реализуется как **чистый state object на существующем Application Runtime**, с отдельными
bounded queues на Agent. Существующие Tokio session tasks продолжают сетевой IO. Создавать дополнительный
actor thread/task на каждый Agent на первом этапе не требуется: блокировка устраняется тем, что Runtime
не вызывает player/COM/файл синхронно, а не числом потоков. Глобальный Runtime fault выносится на уровень 3
recovery, а не маскируется многопоточностью.

### 8.2. Проектные данные

```rust
// Проектные типы, не готовый production API.
struct DesiredShowState {
    runtime_instance: RuntimeInstanceId,
    group_id: GroupId,
    revision: u64,                 // монотонно внутри RuntimeInstanceId
    reset_epoch: u64,              // новая граница после Reset; не wall clock
    material: Option<MaterialTarget>,
    position: ShowTarget,
    participants: BTreeMap<AgentId, ParticipantGoal>,
    chairman_appointment: Option<AgentId>,
}

enum ShowTarget {
    Background,
    Slide { slide: u32 },
    Single,
    Video { intent: VideoIntent }, // без drift/auto-seek reconciliation
    UnknownAnimation { slide: u32 },
}

struct ParticipantGoal {
    show_id: ShowId,
    display_mode: DisplayMode,
    participates: bool,
}

struct ObservedAgentState {
    controller_id: ControllerId,
    session_id: SessionId,
    show_id: Option<ShowId>,
    player_instance: Option<PlayerInstanceId>,
    generation: Option<EngineGeneration>,
    applied_revision: u64,
    reset_epoch: u64,
    resource: ResourceObservation,
    position: ObservedPosition,    // Unknown остаётся Unknown
    stage: StageObservation,
    capabilities: PlaybackCapabilities,
    health: HealthObservation,
    pending: Vec<PendingObservation>,
}

struct ReconciliationPlan {
    session_id: SessionId,
    desired_revision: u64,
    actions: Vec<ReconcileAction>,
    wait_for: Option<OperationId>, // не ждать других Agent
}
```

Долговременны только material/position/participation/mode/appointment и reset epoch. Pending in-flight,
HWND/COM, observed video time и player instance не являются durable desired state. ShowId назначается
каждому участнику, как сейчас; GroupId не заменяет его на wire. OperationId принадлежит одноразовой
операции, а DesiredRevision — сравнимому состоянию; их нельзя использовать взаимозаменяемо.

### 8.3. Что reconciliation может повторять

| Действие | Повтор/восстановление |
|---|---|
| Проверка кэша, pin, Prepare, Health | Идемпотентно, по SHA/generation; старый результат отбрасывается |
| Open того же ShowId/material/mode | Идемпотентно до подтверждённого Open/FirstFrame; duplicate не создаёт player |
| Показ фона / Stage visibility | Идемпотентно по Stage revision; требует нового observed evidence |
| Абсолютный Slide для PDF/Raster и поддержанного PPT | Допустим при capability и известной безопасной позиции; не повторять бесконечно при неизменном observation |
| Next/Previous, AnimationCompleted | Неидемпотентны; один intent один dispatch; timeout→Unconfirmed, автоматического replay нет |
| Hyperlink, LastViewed, trigger, ActivateMedia, Restart | Не повторять после reconnect/uncertain result; LastViewed не сводить к обычному GoTo |
| PPT automatic animations / Auto media | Не запускать повторно после Restore; `suppress_auto_media` сохранить; unknown phase не выдумывать |
| Видео Play/Pause/Stop | Можно сравнить с фактическим состоянием после явного intent; не исправлять статичное/паузу по таймеру |
| Seek / постоянная синхронизация времени | Не входит в automatic reconciliation; локальный файл, ручная синхронизация и mute сохраняются |
| Chairman authority | Appointment восстановимо, действующая authority выдаётся заново с новым epoch; старые captures не исполняются |

Цикл reconciliation останавливается, когда `applied_revision == desired.revision` и нет изменившегося
observed state. Ограничения: не более одной новой попытки на изменение revision/observation, экспоненциальный
backoff только для идемпотентного Open/Prepare, максимум 3 как в текущем recovery; одноразовые действия
не участвуют в retry. Повторяющееся одинаковое observation не создаёт новый plan.

### 8.4. Минимальный lifecycle

Глобальный desired lifecycle: `Idle` и `Open { revision }`; `Close` — новая цель `Idle` с увеличенным
reset epoch, а не долговременное «Closing». Остальное — наблюдаемый per-Agent lifecycle:

```text
Absent → Preparing → Opened → FirstFrame/Shown
   ↓         ↓           ↓
   └──── Failed/Unconfirmed → Retiring → Released → BackgroundPainted/BackgroundVisible
```

`Recovering` — отдельная операция AgentSession, `Unconfirmed` — результат/достоверность, а не доказательство
закрытия. `Closing` не смешивает несколько поколений: каждое поколение имеет собственный lease и deadline.
`Closed` (viewer сообщил), `ResourceReleased` (Supervisor подтвердил), `BackgroundPainted` (WM_PAINT/texture)
и `BackgroundVisible` (Win32/Z-order/physical evidence) — разные события. `Accepted`, `Dispatched`, `Opened`,
`Timeout` не имеют семантики Completed.

## 9. Независимые AgentSession и масштаб

AgentSession владеет session identity, последним observed snapshot, one-in-flight per operation class,
deadline, reconnect, bounded terminal history, локальными ошибками и диагностикой. ShowController отвечает
только за общую цель, состав, appointment/authority, общую навигацию и агрегированную проекцию.

- Start/Next/Close формирует план и выполняет неблокирующий `try_send` для каждого Agent. Нет группового
  ожидания самого медленного. Ошибка отправки меняет только соответствующую AgentSession.
- Групповая агрегация и publish — O(N) на изменение; snapshots/registration не должны повторно клонироваться
  на каждого seed, как сейчас в `ShowRuntime.start`. Observations от разных Agent коалесцируются по revision.
- Последовательные PPT actions не заменяются последним абсолютным слайдом; per-Agent backlog 32 сохраняет
  порядок и отклоняет overflow. Одно slow device не приостанавливает каналы остальных.

| Активных Agent | Проектная работа на групповую цель | Основные ограничения и проверка |
|---|---|---|
| 1 | Один Session, один PlayerSlot; O(1) | Hung player→Reset→background→new Start |
| 2 | 2 независимых dispatch; O(2) | Один не отвечает, другой продолжает Next/Close |
| 10 | O(10) на изменение, bounded per-session memory | Очередь одного заполнена, терминальные исходы остальных доставляются |
| 24 | O(24); publish не чаще установленного observation budget | CPU/allocation high-water, trust/cache и UI snapshots без quadratic cloning |
| 50 | O(50); существующий transport limit 256 сохраняется | Same-host simulated protocol/load + отдельная физическая приёмка; никакого вывода о 50 физических устройствах по симуляции |

Точные времена и байты очередей не измерены в №15.0. Цель — отсутствие ожидания между Sessions и ограниченная
сложность по N; производительность доказывается только поздними нагрузочными пакетами.

## 10. Единый Player API

### 10.1. Контракт

`presentator-engine-api` уже содержит EngineIdentity, EngineGeneration, EngineObservation,
EngineOperation, EngineResourceLedger и EngineObservationQueue (`crates/presentator-engine-api/src/contracts.rs`,
`lifecycle.rs`). Их следует развить в actor-oriented async contract, не добавляя постоянный второй API.
Для object safety не требуется `async_trait`: события возвращаются через sink, а `try_submit` подтверждает
только постановку.

```rust
// Технический проект; имена можно адаптировать к существующим DTO без изменения Application API 1.
struct PlayerIdentity {
    runtime_instance: RuntimeInstanceId,
    controller_id: ControllerId,
    session_id: SessionId,
    group_id: GroupId,
    show_id: ShowId,
    material_sha256: String,
    generation: EngineGeneration,
    reset_epoch: u64,
}

struct PlayerRequest {
    identity: PlayerIdentity,
    player_instance: PlayerInstanceId,
    operation_id: OperationId,
    deadline: Deadline,
    command: PlayerCommand,
}

enum PlayerCommand {
    Prepare(PrepareSpec),
    Open(OpenSpec),
    Show,
    Execute(Execution),
    Cancel { target: OperationId },
    Close,
    ForceReset,
    Health,
}

enum Execution {
    Navigate(NavigationCommand),       // Next/Previous/GoTo/LastViewed сохранены
    AudioVideo(AudioVideoCommand),     // Play/Pause/Stop/Restart/Seek/Mute
    Interactive(InteractiveCommand),   // hyperlink/trigger/embedded media
}

enum PlayerEventKind {
    Accepted,
    Prepared,
    Opened,                 // ресурс/документ открыт, ещё не первый кадр
    FirstFrame,             // доказан кадр конкретного player
    Executed(NavigationObservation),
    Observation(EngineObservation),
    Closed,                 // frontend/COM закрыл объект
    ResourceReleased,       // Supervisor подтвердил освобождение принадлежащих ресурсов
    Failed(ErrorInfo),
    Unconfirmed(ErrorInfo),
    Cancelled,
    Health(HealthObservation),
}

trait PlayerAdapter: Send {
    fn capabilities(&self) -> PlaybackCapabilities;
    fn try_submit(&mut self, request: PlayerRequest) -> Result<QueueReceipt, QueueError>;
    // Реализация получает PlayerEventSink; blocking platform call живёт только
    // в назначенном worker/process. Drop future сам по себе не означает Cancel.
}

trait StagePort: Send {
    fn try_submit(&mut self, command: StageCommand) -> Result<(), QueueError>;
    // Отдельные StageEvent: BackgroundPainted, BackgroundVisible, FirstFramePresented.
}
```

Capabilities описывают sequential next/previous, absolute slide, animation step, hyperlinks, LastViewed,
triggers, embedded media, video controls, seek, mute, local-file requirements, external HWND и поддержку
process isolation. Неизвестная возможность — `Unknown/Unsupported`, не скрытый fallback.

Правила:

- QueueReceipt/Accepted ≠ Completed; Opened ≠ FirstFrame; CloseRequested ≠ Closed;
  ResourceReleased ≠ BackgroundVisible; Timeout ≠ успех или физическая отмена.
- Cancel адресует OperationId и является best effort после начала native call. ForceReset сначала
  инвалидирует старые команды; Supervisor сообщает фактический outcome отдельно.
- Каждый callback содержит полную PlayerIdentity + PlayerInstanceId + OperationId/Generation/ResetEpoch.
  Поздний callback логируется как stale и не меняет новый Slot.
- PlayerAdapter не управляет Chairman, участием, Fleet trust, списком материалов, recovery или фоном.
  Эти решения остаются у соответствующих владельцев.

### 10.2. Разделение ответственности

| Область | Владелец |
|---|---|
| Prepare/Open/Close/ForceReset/health/lease | PlayerSlot + Player Supervisor |
| FirstFrame/Shown | Player adapter + StageHost observation |
| Навигация/absolute recovery | AgentSession/ShowController policy, adapter только Execute |
| Видео/аудио/интерактивность | Специализированные Execution variants по capabilities |
| Фон, монитор, DPI, fullscreen, cursor, clock/timer | StageHost |
| Процесс/Job Object/IPC | Windows PlayerProcess adapter |
| Fleet auth/session/capability | Существующий Fleet transport |

### 10.3. Условный HtmlPlayer

Текущая архитектура требует изменения как минимум:

1. `crates/presentator-core/src/material.rs` — MaterialKind/classification/remote policy.
2. `crates/presentator-engine-api/src/contracts.rs` — EngineKind/capabilities.
3. `crates/presentator-application/src/materials.rs`, `runtime.rs` — preparation, readiness и Start planning.
4. `crates/presentator-api/src/snapshots.rs`/DTO mapping — публичная проекция без изменения API version.
5. `crates/presentator-fleet/src/protocol.rs` — remote_show_materials/capability compatibility.
6. `src/ui/agent/show.rs` и `src/ui/tauri/stage.rs`/`ooxml.rs` — dispatch и реальный ресурс.
7. `src/ui/tauri/composition.rs` — preparation/preview route; `frontend/src/` — preview/Agent presentation.
8. Новый HTML adapter и tests/fixtures/docs.

В целевой архитектуре меняются MaterialDescriptor registration, `players/html.rs`, его Stage/preview
registration и capability declaration. ShowCoordinator, AgentSession policy, Chairman, generic recovery,
Sync и Shutdown не редактируются. Fleet ограничивается декларацией capability и compatibility test.
Расширение `MaterialKind`/wire list требует отдельного согласования владельца как изменение совместимости;
при его отсутствии HtmlPlayer сначала проверяется локально, без скрытого удалённого fallback.

## 11. Persistent StageHost

StageHost создаётся Agent Supervisor при запуске роли, может оставаться скрытым до первой сцены и
переживает замену/завершение player. Он владеет последним подтверждённым фоном, окном, монитором/DPI,
fullscreen, cursor, clock/timer, видимостью материала и Z-order. AgentShow перестаёт уничтожать фон в
`stop_async` (`src/ui/agent/show.rs:6416`); уничтожение StageHost принадлежит только остановке Agent role.

| Движок | Проект интеграции |
|---|---|
| Native PowerPoint | Сохранить внешний HWND и существующие `reveal_windows`/PID/document/focus guards (`powerpoint/mod.rs:4146`). StageHost находится под подтверждённым slideshow; SetParent не использовать |
| PSE | На первом этапе текущий WebView2 остаётся над NativeStage. После process isolation PSE имеет отдельный top-level window и сообщает FirstFrame; StageHost не встраивает WebView через SetParent |
| PDF/Image/Raster | Подготовленные кадры передаются существующему NativeStage; показанный старый кадр сохраняется до нового FirstFrame или подтверждённого фона |
| Video | Существующее native video HWND остаётся отдельным; StageHost учитывает его живость до Closed, не поднимает фон поверх видео и не забирает бесконечно фокус |

Переход: подготовить новый материал скрыто → если ресурсы конфликтуют, вывести подтверждённый фон и только
затем retire старый → получить FirstFrame новой identity → атомарно поменять material visibility/Z-order →
завершить release старого. При ошибке/Reset показывается последний исправный фон. Если фон ещё никогда не
существовал, это публикуется как Unknown/Unconfirmed, а не выдуманный BackgroundVisible.

Доказательства: `frame_id` + WM_PAINT; IsWindow/IsWindowVisible; целевой монитор/DPI; Z-order относительно
owned player HWND; foreground/focus отдельно. Аппаратное отсутствие desktop flash подтверждается физической
приёмкой, поскольку одной GDI texture недостаточно для доказательства отсутствия перекрытия.

## 12. Процессная изоляция

### 12.1. Сравнение

| Критерий | A: улучшенные потоки | B: процесс активного player | C: только Native + PSE Agent |
|---|---|---|---|
| Panic/native crash | Panic можно изолировать частично; native crash убивает процесс | Защищает все адаптированные форматы | Защищает два наиболее опасных маршрута; PDF/Video требуют fault evidence |
| COM hang/WebView hang | Invoke/JS не прерываются | Можно завершить owned child и получить release по process exit | То же для Native/PSE; Supervisor не ждёт COM |
| IPC hang | Отсутствует | Нужен deadline/heartbeat и owned process teardown | То же, но меньше границ для остальных форматов |
| Старт/переключение | Минимальная задержка | Новый process для каждого материала может увеличить задержку | Ленивый запуск только выбранного risky engine; prepare следующего до переключения |
| RAM/CPU/Windows 10 tablets | Минимум | Дополнительный runtime/WebView для всех форматов и сложнее Controller preview | Максимум один risky child на Agent; Controller embedded preview сохраняется на первом этапе |
| Диагностика | Текущие потоки | Единая модель, но больше IPC tracing | Нужны session/player/process IDs; небольшой набор границ |
| Распространение | Один EXE | Один EXE со служебным внутренним режимом | Один EXE со служебным внутренним режимом |
| Очистка/безопасность | Текущие ownership limits | Job Object + owned PID | Job Object для child + существующие PowerPoint document/PID ownership guards |

**Выбор: C после внедрения Supervisor/StageHost.** Сначала Native Agent, затем PSE Agent. Не запускать
по процессу на каждый формат заранее. PDF/Image/Raster/Video остаются в процессе до тех пор, пока fault
injection не докажет необходимость их переноса. Вариант B не выбран: он увеличивает стоимость на слабых
планшетах и усложняет встроенный Controller PSE, хотя унификация сама по себе не устраняет эту проблему.
Вариант A обязателен как промежуточная рабочая архитектура, но сам не защищает от native crash.

### 12.2. IPC и владение процессами

- Внутренний `--player <kind> --pipe <name> --instance <random>` — не новый пользовательский режим и не
  обязательный CLI contract; запуск только Supervisor. `--agent` продолжает существующую роль;
  `--watchdog` используется только после отдельного проектного согласования.
- Named Pipes через существующий Tokio Windows support (`tokio` уже собран с `net`); control messages
  ограничены и идентифицированы. Shared memory, видеопоток и полные материалы по IPC не нужны.
- IPC передаёт MaterialIdentity + проверенный локальный путь + capabilities + operations + observations.
  Child повторно проверяет SHA/size у объекта кэша; arbitrary path не принимается. Ни секреты, ни trust,
  ни DPAPI, ни tokens не передаются аргументами, environment или журналами.
- Job Object с `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` можно переиспользовать по образцу
  `src/fleet/lab.rs:69`; production реализация должна быть в Windows platform adapter, не в lab.
  Присваиваются только созданные Presentator процессы. Ошибка Assign/неподдерживаемое вложение — явный
  degraded/unconfirmed, не разрешение завершать чужой процесс.
- WebView child processes очищаются через принадлежащий Job. POWERPNT.EXE завершается только при
  доказанной ownership текущего managed PID и отсутствии пользовательских документов по существующей
  политике `restart_may_kill` (`powerpoint/mod.rs:4094`). Никакого завершения всех PowerPoint/WebView2.
- Close IPC имеет deadline; timeout → Unconfirmed. Только exit owned process + Job release даёт
  ResourceReleased; BackgroundVisible сообщает StageHost отдельно.

## 13. Emergency Controller и watchdog

### 13.1. Три уровня

| Уровень | Владелец, вызов и независимость | Очередь/deadline/подтверждение | Повтор, предел и отказ recovery |
|---|---|---|---|
| 1. Player/Agent recovery | AgentSession и Player Supervisor; ошибка ObservedAgentState не проходит через других Agent | Обычный per-Slot lifecycle; короткий Health/progress deadline; Prepared/FirstFrame/Closed по identity | Идемпотентный Open только при изменении state; не более 3 попыток/backoff; одноразовые действия не повторяются |
| 2. Force termination player | Agent Supervisor получает ForceReset напрямую от авторизованного Fleet network worker или локального emergency input, минуя зависший Agent Runtime | Отдельный bounded mailbox; цель 3 с после Supervisor accept; ResourceReleased и BackgroundVisible подтверждаются отдельно | Повтор того же target идемпотентен и не продлевает первый deadline; один active reset на target; failed kill→Unconfirmed, Fleet и остальные Agent продолжают работу |
| 3. Runtime/UI Operator recovery | Независимый Emergency Controller использует read-only cached reset plan и emergency transport; watchdog отдельно наблюдает процесс | Heartbeat/progress; UI/Runtime stuck не доказывается живым PID; Reset plan получает новый reset epoch; deadline/terminal result видны вне обычного Runtime | Один владелец emergency lease; обычный Runtime не исполняет старые команды после потери lease; повторные restart имеют backoff и лимит; при отказе watchdog остаётся диагностика/ручной выход |

Emergency Controller не становится вторым ShowController. Он только инвалидирует текущий reset epoch,
использует заранее опубликованный immutable список targets и возвращает наблюдения. Перед новым Start
ShowController принимает новый epoch и актуальный observed state. Старые queued commands имеют прежний
epoch и не могут перезапустить завершённый показ. Аутентификация остаётся существующей WSS/HMAC/pinning;
прямой emergency IPC не получает полномочий JS на произвольные действия.

### 13.2. Heartbeat и ложные срабатывания

Watchdog получает как минимум: process alive; UI frame/IPC response; Runtime iteration counter + текущий
command progress; Player operation generation + heartbeat/FirstFrame/Close progress; Network last read/write.
Heartbeat — это ответ цикла/прогресс, а не смена слайда. Статичный Shown, Pause и ожидание ввода не считаются
зависанием. Для большого Open heartbeat продолжается из Supervisor, а длительный worker имеет отдельный
progress/phase; 3-секундная цель относится к отсутствию ответа Supervisor, не к любому большому файлу.

Предлагаемый цикл: `Healthy → Suspect (подтверждение вторым heartbeat) → Recovering → Cooldown`.
Один Reset на target; после ограниченного числа неудач — Failed и прекращение restart loop. Независимая
аварийная горячая клавиша должна обрабатываться StageHost/Supervisor, но конкретная комбинация и её
глобальный/foreground scope требуют согласования владельца и физической проверки.

Старый `src/platform/windows/watchdog.rs:69` умеет лишь запускать дочерний EXE, проверять hung window и
делать backoff. Он не измеряет Runtime/player/network и не является готовым Architecture v3 watchdog.
Его process loop/backoff можно переиспользовать только после введения heartbeat и ownership-safe teardown.

## 14. Декомпозиция и удаление логики

| Модуль | Сохранить | Перенести/устранить после миграции |
|---|---|---|
| `show_coordinator.rs` | Единственный DesiredShowState, групповые решения, Chairman, identity guards | Agent observed/pending → AgentSession; display/recovery/video state machines → отдельные policy modules; агрегация → read-only projection. Не делить просто по строкам |
| `runtime.rs` | Один Application Runtime, command journal, scheduler, snapshots | Router не содержит detailed Start/Fleet/player policy; emergency/lifecycle входы разделены; sync file calls не блокируют цикл |
| `show_runtime.rs` | NavigationPlan dispatch и effect/ACK identity | Per-Agent pending → AgentSession; emergency cache/lease → Emergency Controller; один snapshot на Start вместо повторных clone |
| `AgentShow` | Один Agent playback authority до появления Supervisor | PlayerSlot + Supervisor; форматные matches → player registry; NativeStage → StageHost; PSE bridge → общий lease/claim lifecycle |
| Agent `pse.rs` | Identity checks, SHA resource, interaction metadata, events | Неразрушающий player handoff, action-aware claims; resource preparation вне Runtime; фактический Closed до Released |
| Tauri lifecycle/shell | Роль, frontend readiness, подтверждённый shutdown | Не создавать Runtime на retry; отдельный Supervisor не заменяется reload WebView; file dialog/I/O не попадают в общий Runtime |
| Fleet Controller/Agent | WSS/TLS/HMAC/trust/cache/reconnect/Protocol 4 | Session transport без show policy; per-Agent queue и observed delivery; глобальный critical overflow заменяется адресной деградацией |
| PowerPoint `mod.rs` | COM IDispatch, document/PID ownership, navigation, preview export | Разделить COM worker, document ledger, show navigation и preview worker по контрактам; не менять MTA/ownership без отдельного теста |
| Frontend OOXML adapter | Viewer, animations, triggers, LastViewed, embedded media | Только rendering + typed IPC lifecycle; отсутствие Open/Failed сообщается как ошибка, StrictMode handoff проверяется |
| Diagnostics/Shutdown | Journal, ShutdownBarrier, terminal reports | Async logger; heartbeat по подсистемам; join не является единственным доказательством/единственным механизмом очистки |

### Конечная структура без новых мелких crates

```text
crates/presentator-core/          # Material identity/descriptors, neutral ShowTarget
crates/presentator-engine-api/    # PlayerRequest/Event, Capabilities, Session/lease contracts
crates/presentator-application/
  runtime.rs                     # composition-neutral command router
  show_controller.rs             # desired state, participation, aggregate projection
  agent_session.rs               # observed state, per-Agent reconciliation
  navigation.rs                  # sequential/absolute/Chairman policy
  playback_runtime.rs            # standalone/local handoff
  material_*.rs, sync.rs, offline.rs, audio.rs, scene.rs, vinteo.rs
crates/presentator-fleet/         # Protocol 4, sessions, transfer/cache, security
crates/presentator-recovery/      # существующий durable store; политика восстановления отдельно
src/ui/agent/
  runtime.rs                     # Agent API projection
  supervisor.rs                  # единственный PlayerSlot owner
  stage.rs                       # persistent StageHost
  players/                       # Native/PSE/PDF/Image/Video/Raster adapters
src/ui/tauri/                    # IPC, Controller preview/stage hosts
src/platform/windows/            # process, Job Object, Named Pipes, HWND evidence
frontend/src/players/ooxml/      # rendering + typed IPC, без владения Fleet/show
```

Переносимые neutral contracts остаются в crates и могут тестироваться без GUI. Это создаёт возможность
повторного использования ядра на других платформах, но не добавляет Android/Linux реализации.

### Удаление/упрощение

- После введения reset epoch удалить `force_reset_floor`, только если reconnect/clock/restart tests
  доказывают эквивалентную защиту.
- Убрать дублирующие pending maps и global status writes старого lifecycle после перехода observations
  на AgentSession/PlayerSlot. Не удалять retired records до фактического release.
- Удалить transitional debug second Coordinator в snapshot после прекращения его вызовов.
- Привести `--application-probe` к текущему Runtime в №15.1; не возвращать recovery prompt ради него.
- Legacy UI и старые adapters удалять только после integrated parity и разрешения владельца. Старый
  network server/client, SetParent/PptHost, общий пароль и резервный сервер не возвращать.
- `presentator-recovery` не удалять механически: сначала владелец выбирает политику Operator Recovery.
  Текущее отсутствие автоматического восстановления прежнего Operator show остаётся поведением до такого
  решения.

## 15. Решения, требующие отдельного согласования

1. Точная комбинация и scope аварийной горячей клавиши; глобальный перехват не выбирается автоматически.
2. Автоматический перезапуск Operator/Agent и допустимый уровень восстановления прежнего показа после
   restart. Ни trigger, ни media, ни relative navigation не восстанавливаются автоматически.
3. Допустимый процессный режим PSE и изменение его окна/focus на физических устройствах.
4. Расширение MaterialKind/capability для удалённого HtmlPlayer; версии протоколов при этом не повышаются
   без отдельного задания.
5. Срок удаления Legacy adapters/UI после parity. До этого поведение `--ui legacy` сохраняется.
6. Аппаратные пороги для слабых планшетов, если измерения покажут невозможность 3-секундных целей без
   компромисса по безопасности/корректности.

Дорожная карта, критерии измерения, откат и приоритеты находятся в `ROADMAP_V3.md`.

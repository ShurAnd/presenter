# История значимых изменений Presentator

Документ группирует функциональные и архитектурные изменения. Подробности коммитов,
промежуточных исправлений и проверок доступны через Git; текущее состояние описано
в `PROJECT.md`, открытые задачи — в `docs/backlog.md`.
Последовательные FIX объединены по результату; несовместимые изменения протоколов
и форматов отмечаются отдельно.

## 3.2.0 — текущая линия

### Декомпозиция Recovery и DisplayTransition

- `RecoveryState` и обработка recovery observations выделены в `show_coordinator/recovery.rs`; `DisplayTransition` владеет полным Native↔PSE lifecycle в `display_transition.rs`. `RetiredShows` возвращает типизированное release evidence с ShowId, а решение о recovery transition принимает Recovery; Application Runtime и reconciliation policy остаются единственными в своих границах.
- Явный Restore после Close timeout/Failed сохраняет все известные блокирующие ShowId. Подтверждённый late Idle теперь освобождает последний ресурс и разрешает ровно один Open актуальной цели без промежуточного Shown; release одного из нескольких ресурсов не разрешает Open, duplicate Idle не создаёт повторных команд. Добавлены P01–P27 через production Harness; API 1, Protocol 4, deadlines 120/45 с и лимит трёх automatic Open сохранены.
- FIX 15.8.2.1: частичный release после Restore получает ограниченный 45-секундный Closing без продления телеметрией или reconnect; ручной retry сохраняет blockers. DisplayTransition принимает Shown/Failed текущего Open только с его OperationId и полной SHA-256+size identity, а доказанный Idle снимает только scoped pending. Добавлены X01–X24.

### Декомпозиция retired lifecycle

- `RetiredShows` стал единственным владельцем прежних ShowId, release evidence и bounded Close retry. Session/material/state_seq guards, reconnect/offline, cleanup и scoped pending routing инкапсулированы в `show_coordinator/retired.rs`; ActiveShow, решения replacement и групповые команды остаются в ShowCoordinator.
- Терминальный результат одного retired ShowId больше не завершает ожидание другого: Idle/Failed B сохраняет OperationId/deadline Close A, а Open актуального материала разрешается только после release всех блокирующих ресурсов. Добавлены M01–M16; поведение API 1, Protocol 4, Restore, ForceReset и Close сохранено.

### Desired/Observed reconciliation и Unified Recovery

- Добавлены read-only Desired/Observed projections и чистый identity-bound `ReconciliationPlan`. ShowCoordinator остаётся владельцем намерения, AgentSession — наблюдения; reconnect, явный Restore, recovery Open, DisplayTransition и VideoRecovery используют общую policy без второго Runtime или wire-протокола.
- Heartbeat/state_seq не перезапускают recovery, pending/backoff не расходуют попытки, автоматический Open ограничен тремя попытками. Reset/participation guards сохранены; чужой SHA при совпадающих SessionId/ShowId/OperationId больше не подтверждает desired Open, а неподтверждённый retired Idle не удаляет evidence.
- Добавлены D01–D36, измерение решений/команд для 1/3/10/24/50 simulated Agent и Visual Lab `reconciliation` с сохранением participation, честно обозначенным restart Agent, индивидуальным Reset/Restore и финальным release.
- FIX 15.7.1: reconnect сохраняет retry budget и исходный scoped Opening deadline; повторные Preparing/Starting, heartbeat и смена SessionId не продлевают восстановление. Automatic recovery при Shown исполняет только решение общей `reconcile()` policy. Terminal material conflict отменяет orphan pending и не превращается в retryable timeout. Известный прежний player закрывается до Open актуального материала; добавлен Visual Lab `automatic-reconciliation` без явного Restore.
- FIX 15.7.2: retired release принимается только из подтверждённого Idle, прошедшего session/show/material/state_seq guards; Failed и rejected observations не разрешают следующий Open. Terminal Close timeout больше не оживает от повторной телеметрии, поздний legitimate Idle сохраняет восстановление, а явный Restore повторно закрывает известный ресурс перед Open.

### Независимые AgentSession

- Состояние observed/show/session/navigation/recovery и ожидания Open/Close перенесены в per-Agent `AgentSession` внутри единственного Application Runtime. Общая `ShowRuntime::pending_presentations` удалена; Participant сохранён только как совместимый псевдоним проекции.
- Dispatch резервирует ограниченную операцию конкретного Agent до неблокирующей отправки, проверяет SessionId/ShowId/OperationId и локализует timeout/overflow/transport error. Reconnect отзывает stale network pending только этого Agent без replay одноразовых действий и без потери retired release evidence.
- Асинхронный `PresentationRejected` завершает matching Open/Close через ordinary, recovery или display-transition владельца; active Close остаётся Unconfirmed, retired Close получает ограниченный retry. Dispatch failure сопоставляется также по ShowId, включая одновременные active/retired `Close=0`. Pending снимается только подтверждённым статусом, принятым authoritative guards; R01–R18 закрепляют rejection, identity и независимость подключённого неотвечающего Agent.
- Групповой Start использует один planning snapshot, HashMap lookup и один батч адресных команд. Добавлены A01–A25, симуляции 1/2/10/24/50 и Visual Lab `agent-session` с disconnect, продолжением показа здоровых Agent, новой SessionId, Restore, индивидуальным Reset и подтверждённым Background.

### Два движка PowerPoint

- Raster как движок PPTX полностью удалён: production показ использует PSE (по умолчанию) или Native PowerPoint. Удалены подготовка и передача PNG-копий слайдов, отдельные readiness, runtime effects и элементы интерфейса Raster.
- Сохранённые настройки Raster идемпотентно мигрируют в PSE; остальные настройки, Native, Application API 1 и Fleet Protocol 4 сохранены. Старые Raster-команды диагностируемо отклоняются, новые offline-пакеты содержат только оригинальные материалы.
- Visual Test Lab по умолчанию запускает PSE, Native и второй независимый PSE; добавлен сценарий `dual-pse`, 100-переходный switching-stress сохранён.

### Стабильность памяти и PSE release

- Устранено накопление полноразмерных RGBA preview в headless Tauri `PreviewHost`: pending `TexturesDelta` забирается и освобождается каждую итерацию, дисковый кэш и texture LRU сохранены. Добавлен fail-first regression на повторные preview generations.
- PSE detach больше не подтверждает release через `finally`: frontend передаёт фактический cleanup result, ошибки destroy/media/constructor оставляют lease и дают Failed/Unconfirmed. Успешный React cleanup завершает matching Close ровно один раз; Application API 1 и identity guards сохранены. Agent синхронно скрывает PSE surface после identity check и до освобождения lease.
- Устранено удержание завершённых PSE поколений через `document.mousemove`: chrome cleanup теперь вызывает `presentationToolbar.dispose()`, снимая listener и auto-hide timer. Добавлены fail-first regression через production `buildViewerChrome` и сопровождаемый vendored patch с обновлённым dist.
- Visual Lab собирает process creation/name, GDI/USER counters и lifecycle snapshots, поддерживает Preview-only серии и согласованный StageHost primary после Reset; switching-stress дополнен initial/warm/switch-10 и idle-30/60 замерами.
- Синхронный отказ PSE-конструктора сохраняет неподтверждённый cleanup при повторных Close/detach, а load rejection обрабатывается без unhandled rejection и оставшегося 60-секундного timer. Независимый новый player сохраняет штатный Open/Close/release.
- Visual Lab разделяет намеренные duplicate Start, автоматические capture retries, process restarts и timeouts; прежние `repeated_commands`/`repeated_actions` сохранены с документированной семантикой, а отсутствие измерения retries отличается от нуля.

### Обслуживание репозитория

- Удалены накопленные review/evidence-артефакты и изолированный OOXML prototype.
- Production viewer перенесён в `frontend/vendor/ooxml/`, постоянные PPTX fixtures — в
  `tests/fixtures/`; результаты диагностики направлены в игнорируемые каталоги.
- Основная документация объединена по актуальным подсистемам; правила разработки
  отделены от истории пакетов. Единый экспорт — `scripts/export_project.ps1`.

### Show lifecycle и аварийное восстановление

- Повторный Start текущего материала стал идемпотентным на frontend, Runtime и Agent;
  GroupId, per-Agent ShowId, позиция и player lease сохраняются, включая Preparing.
- Close получил ограниченный lifecycle с Unconfirmed вместо бесконечного Closing.
  Старые PSE timeout/ACK/Failed и ошибки постановки Close изолированы от нового материала.
  PSE attach/pending/detach стали атомарными, Open/Close сохраняются при замене player, а
  одноразовые действия не повторяются после неопределённого результата. Release прежнего материала
  синхронизирует intent recovery после reconnect, не оставляя следующий PSE Open навсегда queued.
- Application API 1 получил `force_reset_show` и `force_reset_agent_show`; Protocol 4
  сохранён и расширен capability-gated `PresentationCommand::ForceReset`.
- Индивидуальный Reset отзывает только соответствующий показ/Chairman и подавляет
  auto-return старого ShowId; Restore и следующий материал восстанавливают участие.
- Аварийный сброс сохраняет Fleet Server, соединения, кэш, trust, настройки и права
  остальных участников. Подтверждение разделяет принятие команды и фактический release.
- Runtime/Controller emergency queues имеют приоритет и ограниченную ёмкость; повторные Reset
  коалесцируются без ложного Idle и продления deadline. Reset boundary привязан к handshake epoch;
  навигация прежнего ShowId удаляется без затрагивания следующего показа. Emergency mailbox
  проверяется также между командами ordinary batch, поэтому ожидающий Reset отменяет старый queued
  Start до его применения; debug queue probes используют подтверждение входа в DiagnosticHold.
- Active StartSelected mode отделён от next preference и сохраняется при scoped rejoin;
  auto rejoin после Video/Image/PDF использует авторитетное preference Agent вместо UI default Native;
  `--application-probe` обновлён для отключённого recovery prompt.
- Chairman reconciliation допускает только абсолютную correction и не повторяет один outcome;
  OOXML→Native Restore с неизвестной animation phase сообщает `Unconfirmed`.
- Native background остаётся под fullscreen PSE до готовности и при Close/Error. PSE Shown требует
  видимого HWND текущего lease после восстановления minimized viewer; StageHost применяет resize
  вместе с подготовленным кадром, не показывая старый размер в новом viewport. Video handoff
  учитывает фактически видимый Video surface и не запускает следующий engine до его release.
- Файловый журнал переведён на bounded asynchronous writer с отдельными normal/critical
  очередями, batching, диагностикой потерь и ограниченным shutdown; Runtime/UI не ждут disk.
- PSE interactive analysis выделен в generation-aware preparation worker с bounded queue,
  результатами и кэшем. Reset/Close и Image/PDF не ждут старый PPTX, ошибки анализа явные.
- Agent/Fleet/Sync/PowerPoint очереди получили bounded semantics; PresentationStatus coalesced,
  FileCancel не зависит от Cache/Sync progress, terminal overflow не выдаётся за успех.
- Preview failure отделён от remote Start допуска; добавлены monotonic queue/worker metrics.
- AgentShow и Sync получили зарезервированные bounded маршруты для terminal/completion событий;
  заполнение Progress/observations больше не приводит к молчаливой потере принятого результата.
- Reset отменяет устаревшие намерения по scoped monotonic boundary, сохраняя подтверждения
  старого retirement по identity. PowerPoint Close/Quit имеют явный bounded failure path.
- PSE preparation получил deadline, явную диагностику panic/зависшего worker, bounded tombstones
  и общий Arc для completed/cache; процессное recovery зависшего analyzer остаётся в roadmap.
- Введён единый `PlayerSlot` для Controller и Agent: identity-checked Start/Close/Reset,
  разделённые Opened/FirstFrame/Shown/Closed/Released evidence, bounded retirement и честный
  Unknown после timeout/panic. Все существующие движки подключены через два production adapters;
  повторный Start сохраняет lease, новый Start во время Closing остаётся queued. Sync worker
  retirement больше не блокирует управляющий поток неограниченным `join`, а Reset boundaries
  сохраняют более новые per-Agent ограничения.
- Physical PlayerIdentity сохраняется до фактического release после reconnect, а queued Start
  имеет один владелец решения и согласованный adapter-контекст. Cache pin получил scoped ownership
  для всех ранних выходов и отмен; `cancelled_queued` сохраняет точную identity. Operation-scoped
  acceptance/failure/timeout отделены от адресных physical release events.
- Введён единый внутренний Player API с typed requests, capabilities и registry. Семь production
  adapters используют существующие renderers/workers; EngineKind строго разрешается по
  MaterialKind × DisplayMode, а lifecycle остаётся у PlayerSlot. AgentShow разделён на
  тематические player modules; Controller Stage и PSE используют общий typed dispatch.
  PSE Agent исполняет абсолютный `GoToSlide` через `PseBridge` с сохранением semantic step;
  очередь Native COM используется только соответствующим Native adapter.
- Group embedded media Play больше не теряется при позднем Native media readiness: только ещё
  не отправленное намерение удерживается ограниченно по полной identity, готовые Agent не ждут,
  Stop/slide/session/authority отменяют pending, а отправленные действия не повторяются.
  Недоставленный Close получает честный Unconfirmed, scoped embedded mute отделён от video mute.
  PSE запускает embedded media только по подтверждённому режиму или явной команде: click-only
  объект не стартует от внутреннего viewer autoplay. Диагностические observations привязаны
  к MediaIdentity, а Native readiness и playhead подтверждаются до Close в media runner.
  Отмена просроченного/неприменимого pending media стала адресной: актуальная команда
  независимого объекта сохраняет порядок, deadline и отсутствие replay.
- Agent Player Supervisor стал единственным владельцем PlayerSlot, queued Start, retirement и
  lifecycle deadlines; авторизованный ForceReset поступает в отдельный mailbox независимо от
  AgentShow poll. Persistent StageHost сохраняет защитный Win32 фон, монитор/DPI/Z-order/cursor
  между движками и Reset, а PSE раскрывается после FirstFrame. Совместимый Start допускается при
  одном retiring backend без удаления Unknown resources; shutdown включает Supervisor/worker ACK.
  Повторный Start того же файла во время Closing занимает bounded queue и продвигается после release;
  активный другой ShowId сохраняет Conflict. Добавлены S01–S30 fault tests и controlled visual capture
  без сохранения desktop изображений.
- Добавлена Visual Test Lab для одновременного показа настоящего Operator и 1–3 Fleet Agent
  в раскладке 2×2: существующий LabManager, физические LabViewport, persistent StageHost,
  borderless PSE, windowed Native с COM-viewport identity и JSON manifest с фактической
  9-точечной видимостью. Исправлены циклы minimize/restore и WebView2 ZoomFactor в interactive
  probe. Повторный Native Close сохраняет честное `Unconfirmed` при зависшем COM Invoke.
- Visual Lab получила асинхронное размещение чужих окон, manifest/HWND ownership guards,
  раздельные readiness и `PASS/RECOVERED/FAIL/UNKNOWN` с bounded историей коррекций.
  Native Close использует managed HWND и актуальное состояние документа после `View.Exit`;
  group Reset сохраняет EngineKind effect и подтверждает локальный фон отдельным наблюдением.
- Visual Lab получила quick/render/lifecycle/full JSON-automation, Win32 PNG capture,
  render evidence, визуальные assertions, отрицательные Q01–Q18 и geometry G11–G24.
  Исправлены XYWH/LTRB размер PDF, программное масштабирование Image/Background через bounded
  worker, Expand/Restore primary surface и мерцание Native из-за конкурирующего StageHost Z-order.
- PSE Agent завершает matching Close после фактического frontend cleanup/detach, сохраняет lease до
  позднего Close и освобождает никогда не присоединённый Open без ложного ожидания frontend.
  Visual Lab получила per-Agent lifecycle diagnostics, точные status aggregation/counts, Q01–Q35,
  bounded flicker captures, switching-stress на 100 смен и повторяемые process/performance samples.
- Исправлены потеря активного Raster-слайда при смене preview target и вечный Starting после timeout;
  Image Restore корректно завершается для `ShowPosition::Single`. StageHost BackgroundPainted требует
  текущий painted frame, а Visual Lab синхронизирует DWM/render readiness и проверяет release каждого
  Agent. Добавлены адресные process faults Start/Close/switch с восстановлением через LabManager.

### Fleet, PSE и воспроизведение

- Agent получил PSE наряду с Native/Raster, сохраняемый engine preference и Operator
  forced mode для нового показа. PSE использует общий pinned viewer и typed lifecycle.
- Fleet Start/Stop и публикации snapshots учитывают фактические terminal states;
  прежний активный показ после перезапуска Operator не восстанавливается автоматически.
- PSE получил metadata-only prewarm, ограниченные metadata/negative caches и защиту
  lease/generation при Open/Close. Fleet принимает файлы до 10 ГиБ; PSE PPTX — до 256 МиБ.
- PPTX Next/Previous используют semantic outcomes и доказанный mapping на Native
  ClickIndex; automatic completion и неизвестная фаза не вызывают blind correction.
- Быстрые PDF/PPTX переходы coalesced по актуальной цели; stale renders и terminal
  callbacks отменяются по identity. Поддержаны цифры+Enter через absolute GoTo.
- Video Stop возвращает статический первый кадр Operator с учётом ориентации.
  Audio drag/drop и Agent Clock/Timer используют существующие application services.
- Fleet Setup GUI поддерживает server/bind/advertised, enrollment file/clipboard,
  invitations, pending/trust и безопасную замену сертификата без секретов в snapshots.

### Интерактивный PowerPoint

- PSE получил внутренние hyperlinks/action buttons с Material/Slide/Shape/action
  identity, hit-test по актуальной геометрии и security classification внешних ссылок.
- Добавлены scoped shape-click triggers с visibility/foreground guards и typed Fleet
  capability. Trigger без semantic step delta сохраняет отдельный Native dispatch и не
  подменяется absolute recovery. Native executor ограничен доказанными initial Appear
  groups; typed Chairman trigger input не рекламируется.
- Embedded PPTX video/audio получили MediaIdentity, Auto/Click, Play/Pause/Resume/
  Stop/Restart, cleanup и group/per-device mute с readback. Windows endpoint не глушится.
- Protocol 4 получил capability-gated explicit interactive intents для навигации,
  отдельные IntentId/sequence/operation identity, bounded dedup/ACK и recovery guards.
- Shared Chairman сохраняет постоянные права Operator, использует accepted outcomes
  и absolute correction без повторного пользовательского intent или feedback dispatch.

### Production PSE и синхронизация группы

- PSE интегрирован в центральную область Tauri через trusted resource/observation
  bridge; operator PowerPoint SlideShow для `.pptx/.ppsx` больше не требуется.
- Native Agent/Raster, COM export/thumbnails, старые PPT/PPS и diagnostic fallback
  сохранены. Raster остаётся статическим и не получает animation steps.
- Local-first semantic navigation разделяет OOXML step и Native ClickIndex.
  AnimationCompleted без цели не вызывает blind Native Next.
- Введены bounded local FIFO и per-Agent queues/backpressure; медленный Agent не
  блокирует Operator и других участников. SlideChanged отменяет stale relative actions.
- Reconnect/Restore используют актуальный material и absolute position, публикуют
  неизвестную animation phase и не replay старые относительные команды.
- Close получил приоритет над навигацией, отдельный critical reserve и подтверждённое
  освобождение lease/player по совпадающей operation/resource identity.

### Tauri, React и Application API

- Production Controller и Agent переведены на Tauri 2, React/TypeScript и WebView2;
  Legacy egui остаётся явным `--ui legacy`. Обе роли собираются в один EXE.
- Windows execution host подключил StageHost, PreviewHost, EffectHost и OfflineHost
  к существующим PDF/Image/Video/PPTX, thumbnails, Raster и offline workers.
- Application API v1 добавил typed UserCommand/secret inputs, Runtime-planned Start,
  JS-safe string identities, correlation/cancellation, EventSeq/subscriptions/EventGap,
  stable snapshots/readiness, resources и trusted lifecycle contracts.
- SnapshotStore получил monotonic revisions, resync после gap/unknown subscription,
  bounded pending requests и Blob URL cleanup. Release встраивает frontend и не требует
  запущенного Vite; frontend readiness подтверждает реальный IPC.
- Смена Controller/Agent использует ShellState, подтверждённый shutdown, сохранение
  роли и readiness новой роли. Политика `show_enabled` принадлежит Application Runtime.
- Встроенный PDF/Image/Video player работает без Agent; standalone handoff в группу
  использует тот же playback resource. PSE стал production player для PPTX/PPSX.

### Cargo Workspace и разделение приложения

- Модули сгруппированы в `core`, `materials`, `engines`, `platform/windows`, `storage`,
  `diagnostics`, `network` и `ui`; приложение сохранено в одном EXE.
- Создан Cargo Workspace с независимыми Core/PPTX, затем Storage/Diagnostics/Vinteo/
  Platform, Fleet/Recovery, Engine API/Materials/Engines, Application и API crates.
- Application Runtime стал владельцем Material/Event, Playback, Show, Preview, Raster,
  Sync, Offline, Audio, Scene и Vinteo. GUI отделено от прикладных state machines.
- `ShowCoordinator` закреплён как единственный владелец группы, участников, Chairman,
  recovery и Restore. Второй Runtime/Coordinator не создавался.
- Preview/Raster/Offline получили application-owned lifecycle, generation/cancel и
  terminal outcomes; durable ActiveShowStore выделен в Recovery.
- Нейтральные engine contracts отделены от Windows COM/HWND/PDFium/libmpv adapters.
- Ранняя OOXML/Tauri feasibility работа подтвердила контролируемый пилот и привела
  к source-built vendored viewer; production решение реализовано позже через PSE.

### Fleet и мультимедиа foundation

- Controller/Agent объединены в одном EXE с изолированными профилями, CLI и Lab.
- Fleet Protocol 4 ввёл WSS/TLS, certificate pinning, приглашения, индивидуальные
  HMAC-секреты, heartbeat, reconnect и session-bound команды.
- Синхронизация материалов получила SHA-256 cache, pin, cancel, parallel/rate limits,
  докачку и offline `.presentatorpack`; `.fleet` обновлён до версии 2.
- Реализованы удалённые Native PowerPoint, PDF, Image и Video, фактические позиции,
  одна группа, Selective Sync, Force Finish, retired runtime и Restore.
- Добавлены Native-анимации, embedded media, Chairman Lock, групповой video controls,
  Raster PowerPoint, фон/часы/таймер и ShutdownBarrier.
- Межпроцессный SetParent/PptHost и старый сетевой GUI удалены; Controller не стал
  демонстрационным участником Fleet.

## 3.1.0 — Vinteo

- Добавлена интеграция с ВКС Vinteo ГТ2-1080: подключение, вызовы, завершение,
  диагностика, reconnect, favorites и DPAPI-хранение пароля.
- Vinteo отделён от Fleet и показа; transport/models/worker находятся в отдельном crate.
- Подробности: `docs/design/VINTEO_INTEGRATION.md`, `docs/testing/VINTEO_TESTING.md`,
  `docs/releases/3.1.0.md`.

## 3.0.x — интерфейс и совместимость

- 3.0.0: обновлённый интерфейс, светлая/тёмная темы, разделение состояния App.
- 3.0.1: более компактные шапка, список материалов и предпросмотр.
- 3.0.2: исправления тёмной темы плеера, курсора и молчащих соединений.
- 3.0.3: раздельные временные файлы настроек и дополнительная стабилизация.
- Примечания: `docs/releases/`.

## Ранние этапы

- Сформированы локальный показ PowerPoint/PDF/Video/Image, аудиоплеер, фон, таймер,
  часы, мониторы, клавиатурное управление и одно-EXE packaging.
- Добавлены preview/cache, оконный Operator, Native-анимации и медиа, затем Fleet,
  Raster, Chairman и аварийное восстановление.
- Исторические отчёты и патчи не являются описанием текущего поведения; при
  расхождении используются исходники, `PROJECT.md` и актуальная профильная документация.

# Presentator — актуальное устройство проекта

## Назначение и версии

Presentator — переносимое Windows 10/11 x64 приложение для подготовки и показа
материалов на компьютере оператора и управляемых устройствах. Оно объединяет
встроенные проигрыватели, аудиоплеер, Fleet и управление ВКС Vinteo.

Текущая версия — **3.2.0**, рабочая ветка — `v3.2`. Результат сборки — один
`presentator.exe`; на пользовательском компьютере не нужны Python, Node.js или Vite.
Application API имеет версию **1**, Fleet Protocol — **4**, `.fleet` — **2**,
`.presentatorpack` — **1**.

## Режимы

### Controller и Operator

Controller владеет материалами, аудио, мероприятием, настройками, Fleet Server и
единственной активной группой. React GUI содержит вкладки «Презентации», «Плеер»,
«ВКС», «Агенты» и «Настройки».

Оператор может добавлять и упорядочивать материалы, просматривать миниатюры,
воспроизводить PPTX/PDF/video/image в центральной области, выбирать Agent,
запускать и закрывать показ, выполнять Next/Previous/GoTo и видеооперации,
синхронизировать и восстанавливать участников. Доступны фон, часы, таймер,
Native/PSE по устройству, Shared Chairman, Selective Sync, Force Finish и
аварийный ForceReset группы или отдельного Agent.

Controller не становится удалённым участником Fleet. Локальный показ без Agent
использует внутренний standalone playback и при появлении группы выполняет
управляемый handoff через тот же Runtime.

### Agent

Agent подключается к Controller по WSS/TLS, регистрируется по приглашению или
сохранённому доверию и исполняет команды авторизованной сессии. Материалы попадают
в локальный кэш только после SHA-256 проверки. Agent подтверждает фактическое
состояние, поддерживает reconnect, Restore, смену движка и возврат к native background.

Production Agent использует Tauri/React для управления и Win32/native surfaces для
сцены. PSE выполняется в WebView2; его Ready проходит через проверку фактически видимого
собственного HWND и текущей identity. Native использует PowerPoint COM, PDF/Image — подготовленные кадры,
Video — libmpv/MFPlay. Resize StageHost применяется вместе с готовым кадром.

### Visual Test Lab

Developer-only `presentator-test-lab.exe` показывает настоящий Tauri Operator и 1–3 настоящих
Fleet Agent в неперекрывающейся раскладке 2×2. Controller использует существующий LabManager,
поэтому профили, DPAPI/invite, WSS/HMAC, cache, file sync, Application Runtime, ShowCoordinator
и Player Supervisor остаются общими. Запуск и штатное завершение описаны в
`docs/testing/VISUAL_TEST_LAB.md`; production EXE от Test Lab не зависит.

`DisplayTarget::LabViewport` задаёт физические rect/DPI/session/participant/generation только
явно запущенным участникам. Persistent StageHost использует viewport без `extra_h`, PSE —
borderless WebView без fullscreen/TopMost, Native — настоящий windowed slideshow с COM-viewport
identity, Video — существующий `VCmd::SetRect`. Host проверяет manifest/HWND ownership и
использует асинхронное размещение чужих окон с coalescing и ограниченными коррекциями. JSON
manifest содержит раздельные readiness, `PASS/RECOVERED/FAIL/UNKNOWN`, rect до/после и bounded
историю нарушений. Native Close проверяет состояние документа после `View.Exit` и не вызывает
`Saved/Close` для подтверждённо закрытого документа; реальный зависший COM остаётся Unconfirmed.

`run_visual_tests.ps1` запускает quick/dual-pse/agent-session/render/lifecycle/full JSON-сценарии через Application API;
стандартный состав — PSE, Native, PSE.
Lab-only capture сохраняет PNG и render evidence с material/show/generation/page/frame identity;
assertions дополняют видимость проверками содержимого, качества и generation. `results.json`,
`summary.md` и `performance.json` сохраняют PASS/FAIL/RECOVERED/UNCONFIRMED/UNKNOWN/SKIP/NOT_TESTED,
их счётчики и раздельные production/infrastructure/external категории. `switching-stress` выполняет
100 смен с identity/resource checkpoints, а performance suite — три повторяемых idle измерения.
Diagnostics сохраняет per-Agent lifecycle и ограниченные failure captures с собственными deadlines.
PDF/Image используют размер реального StageHost, а подготовка BGRA выполняет один
асинхронный Lanczos3 resize с кэшем по кадру и геометрии. Production вне Visual Lab capture
и лабораторную диагностику не выполняет.

### Classic и Legacy

Classic — локальная функциональность Controller; `--mode classic` сохранён как alias.
Отдельного Classic runtime нет. Прежний egui GUI обеих ролей доступен только явным
`--ui legacy`. Старые `--server`, `--connect` и `--net` не запускают транспорт.

## Материалы и движки

| Материал | Controller | Agent |
|---|---|---|
| PPTX/PPSX | PSE в центральной области Tauri | PSE (по умолчанию) или Native PowerPoint |
| PPT/PPS | Native PowerPoint diagnostic/legacy route | Native PowerPoint |
| PDF | PDFium или Hayro | PDFium/Hayro |
| PNG/JPEG/BMP/GIF/WebP | Встроенный decoder/renderer | Встроенный renderer; animated — первый кадр |
| Видео | libmpv/MFPlay | libmpv/MFPlay, групповые controls и Seek |
| Аудио | Локальный playlist/player | Удалённый аудиопоказ не реализован |

PSE использует закреплённый `pptx-vanilla-viewer` с локальными исходниками, patches,
dist и лицензиями в `frontend/vendor/ooxml/`. Поддерживаются слайды и шаги, Next/Previous/GoTo,
поддержанные внутренние hyperlinks/action buttons, scoped triggers и embedded media.
Внешние HTTP/HTTPS требуют явного подтверждения; остальные внешние маршруты блокируются.

Native сохраняет PowerPoint-анимации и поддерживаемые embedded media. Соответствие
semantic step и Native ClickIndex устанавливается только по подтверждённым observations;
неизвестная фаза остаётся UNKNOWN/LIMITED. PSE и Native не выполняют автоматический
fallback друг в друга; отсутствие PowerPoint диагностируется только для Native.

PDFium 7881 встраивается в EXE; Hayro остаётся альтернативным renderer. Изображения
декодируются `image`. Видео и embedded media имеют identity материала/поколения;
Stop, Close и поздние callbacks не должны влиять на следующий материал.

## Runtime и жизненный цикл

`presentator-application` содержит единственный Application Runtime. Прикладные
владельцы разделены на Material/Event, Playback, Show, Preview, Sync, Offline,
Audio, Scene и Vinteo services. GUI отправляет команды и читает snapshots/events,
но не владеет COM, Fleet, файлами или показом.

`ShowCoordinator` — единственный владелец активной группы, desired position,
состава участников, Chairman и групповых Restore/Reset решений. `Recovery`
(`show_coordinator/recovery.rs`) владеет recovery transitions, Open/Close deadlines и retry budget;
`DisplayTransition` (`display_transition.rs`) — подготовкой, Close/Open и подтверждением смены Native/PSE.
`RetiredShows` (`retired.rs`) владеет прежними runtime records, release evidence и собственным Close retry;
типизированный результат observation содержит ShowId, а решение о recovery transition принимает Recovery.
Терминальный статус одного ShowId не завершает ожидание другого; явный Restore сохраняет известные
блокирующие ShowId, поэтому непосредственный late Idle последнего ресурса разрешает один Open.
`AgentSession` (`agent_session.rs`) принадлежит каждому участнику и хранит его SessionId/ShowId,
online/phase, фактические material/mode/position, navigation/recovery, Open/Close deadlines и ошибку.
Общей изменяемой pending-map в ShowRuntime больше нет; snapshots остаются read-only projections.
`reconciliation.rs` сравнивает read-only Desired/Observed projections и возвращает identity-bound план
без IO. Recovery Open и VideoRecovery используют общий policy; содержательная observed revision не зависит
от heartbeat/state_seq, автоматический Open ограничен тремя попытками, а Reset/Close имеют monotonic epoch.
Чужой material не завершает desired Open, неподтверждённый retired Idle не удаляет resource evidence.
Локальный FIFO и per-Agent bounded queues отделяют быстрый ввод от медленных устройств.
Absolute recovery используется вместо replay устаревших relative actions. Групповой Start принимает
решение по одному planning snapshot и отправляет адресные Open одним планом без ожидания ACK.

Повторный Start текущего материала идемпотентен. Close ограничен по времени и может
завершиться честным Unconfirmed. ForceReset инвалидирует старый lifecycle, отзывает
соответствующий Chairman и сохраняет Fleet, кэш, trust и настройки. Runtime и Fleet Controller
используют ограниченные emergency входы; повторный Reset коалесцируется, а boundary действует
только внутри текущего авторизованного handshake/epoch. Accepted не считается фактическим
закрытием: требуется подтверждение release и фонового кадра либо явный partial/unconfirmed
результат.

Active StartSelected mode не перезаписывает next preference. Scoped rejoin сохраняет режим
текущего показа; при новом Start планировщик учитывает авторитетное предпочтение Agent. Auto rejoin
вычисляет override/preference непосредственно в ShowRuntime и не принимает UI default Native за выбор.

Все callbacks проверяются по session/group/show/material/generation/operation identity.
Timeout не доказывает закрытие COM или worker. Смена роли ждёт подтверждённого shutdown;
при Unconfirmed новая роль не создаётся. Фоновые workers входят в ShutdownBarrier.
После Reset устаревшие пользовательские намерения отменяются по monotonic scoped boundary,
а подтверждения исполнения сохраняются и применяются по identity, независимо от CommandId.

`PlayerSlot` в `presentator-engine-api` — единый детерминированный lifecycle текущего,
queued и retiring players. Он разделяет phase, operation и resource ownership, проверяет
runtime/session/group/show/generation/player/material identity и ограничивает retired records.
`PlaybackRuntime` подключает Controller Stage/PSE; на Agent единственный `PlayerSlot` принадлежит
отдельному Player Supervisor. Supervisor исполняется в собственном постоянном context с bounded
normal/emergency mailboxes, владеет запуском, queued Start, retirement и lifecycle deadlines.
AgentShow и production adapters передают ему команды и evidence, но не владеют вторым lifecycle.
Opened, FirstFrame, Shown, Closed, ResourceReleased, BackgroundPainted и BackgroundVisible являются
отдельными evidence; Accepted, timeout и ошибка не подтверждают release.
Повторный Start сохраняет lease, новый Start во время Closing остаётся queued intent, а Unknown
resources не удаляются при смене показа. Physical identity сохраняется до release после reconnect;
PlayerSlot выбирает queued Start, adapter хранит только согласованный platform-контекст и владеет
одним cache pin на каждый принятый Open, включая отказы и отмены.

`presentator-engine-api` дополняет PlayerSlot typed `PlayerRequest`/`PlayerCommand`, capabilities,
receipts и registry. Production execution разделён на adapters Image, PDF, Video,
Native PowerPoint, PSE Agent и PSE Controller. `EngineKind::resolve` строго различает
MaterialKind, DisplayMode и выбранный backend; недопустимые сочетания получают явную ошибку.
Adapter подтверждает только постановку ограниченного задания, completion приходит отдельным
событием. `PlayerSlot` остаётся единственным владельцем lifecycle, а Platform/COM/HWND handles
не попадают в нейтральный контракт. Тематические execution methods вынесены из AgentShow в
`src/ui/agent/players/`; typed adapters получают узкий `AgentPlayerExecution` context.
Controller использует Tauri player adapters.

Persistent Agent StageHost находится в том же Supervisor execution context и владеет Win32
window/message pump, монитором/DPI, Z-order, видимостью, cursor policy и фоном. Скрытое окно
создаётся при запуске Agent role, не пересоздаётся при смене материала и переживает Open ошибки,
Close, Reset, reconnect и retiring workers. Безопасная непрозрачная заливка предшествует загрузке
пользовательского фона; загрузка выполняется одним lazy bounded worker. BackgroundPainted относится
только к запрошенному текущему кадру, а не к прежнему painted surface. Перед первым Open
требуются StageCreated/Positioned/BackgroundPainted/BackgroundVisible, а первый reveal
дополнительно синхронизируется с DWM composition через `DwmFlush`. PSE WebView раскрывается
только после FirstFrame/Shown и скрывается под StageHost во время подготовки, Close и Reset.

Production overlap ограничен одним active и одним retiring backend. Совместимые PDF/Image,
PSE или Video переходы могут продолжаться при старом release; Native, повторный PSE и повторный
Video ждут фактического освобождения конфликтующего ресурса. Неизвестные ресурсы сохраняются,
а следующий Start после подтверждённого release использует тот же StageHost. Цель показа берётся
из ShowCoordinator, а не из запоздалого preview observation. Restore одиночного Image
сравнивает `ShowPosition::Single` напрямую и получает терминальный результат после фактического Shown.

Авторизованный Fleet ForceReset поступает в отдельный Supervisor mailbox до обычного Agent Runtime
poll. Supervisor устанавливает scoped boundary, коалесцирует повторы без продления 3-секундного
deadline, возвращает StageHost фон и отдельно публикует release/background результат через
существующий Fleet channel. AgentShow исполняет backend Close при работающем poll, но не дублирует
managed Reset ACK. Shutdown coordinator сначала получает фактические backend ACK, затем ограниченно
останавливает Supervisor/StageHost и фоновый loader.

AgentShow разделяет заменяемые observations, operation completions и terminal lifecycle:
обычная очередь не может вытеснить Closed/CloseFailed/Error или результат принятой операции
без явного Unconfirmed. Sync отделяет terminal transfer/session events от Progress; переполнение
критического пути завершает затронутую session/transfer и не останавливает остальные Agent.
Отменённые file workers не объединяются в общем потоке Sync: bounded retirement учитывает их
в worker budget, stale results отбрасываются по identity, а shutdown подтверждается только после
фактического завершения transfer/hash workers. Групповой Reset не удаляет более новые per-Agent
reset boundaries, а устаревшие Reset не изменяют их.

PSE interactive analysis выполняется в отдельном generation-aware worker с bounded queue,
results и кэшем; Close/Reset и независимые материалы не ждут ZIP/XML. Активный анализ имеет
120-секундный deadline, panic превращается в явный Failed; результаты и кэш делят один Arc.
Навсегда зависший in-process analyzer требует процессной изоляции из будущего roadmap.
Файловый журнал использует отдельный bounded asynchronous writer с batching и не делает
disk I/O в Runtime/UI.

## Application API и GUI

`presentator-api` отделяет frontend DTO/UserCommand от внутренних AppCommand,
observations и trusted platform effects. Большие `u64` передаются строками JSON;
requests имеют API version, RuntimeInstanceId и correlation id. Подписки используют
EventSeq/EventGap, bounded queues и повторную синхронизацию.

Production GUI — Tauri 2, React, TypeScript и WebView2. Release встраивает
`frontend/dist` через custom protocol. `StageHost` исполняет локальные effects,
`PreviewHost` — preview/thumbnails, `OfflineHost` — пакеты оригинальных материалов. Preview bytes
передаются как resources с ограниченным lifecycle и освобождением Blob URL. Headless PreviewHost
забирает и освобождает `TexturesDelta` каждую итерацию: RGBA старых поколений не накапливаются,
а полезные disk cache и ограниченные texture metadata сохраняются.
PSE detach получает фактический cleanup result: Closed/Released допускается только после успешного
destroy/media cleanup; ошибка сохраняет lease и возвращает Failed/Unconfirmed. Agent синхронно
скрывает PSE surface после identity check и до освобождения lease.
При уничтожении PSE `ViewerChrome.dispose()` освобождает presentation toolbar: его `dispose()`
снимает `document.mousemove` и auto-hide timer, не удерживая старое поколение WebView2.
Agent имеет отдельный Runtime/API 1; смена роли использует общий `ShellState`.

## Fleet, синхронизация и форматы

Fleet — единственный удалённый транспорт: WSS с TLS 1.2/1.3, закреплённый сертификат
Controller, приглашения и индивидуальный HMAC-SHA256 секрет каждого Agent. Секреты
и приватный ключ защищаются DPAPI и не попадают в snapshots или журналы.

JSON control messages ограничены 64 КиБ; файлы передаются блоками с `session_id` и
`transfer_id`. Поддержаны отмена, backpressure, parallel/rate limits, докачка `.part`,
heartbeat/reconnect и полный SHA-256 перед публикацией объекта. Кэш Agent не является
вторым списком материалов Controller.

`.fleet` v2 переносит параметры подключения и публичный сертификат.
`.presentatorpack` v1 — ZIP с `manifest.json` и объектами по SHA-256 для offline import.
Offline import использует тот же кэш, но не смешивается с сетевыми partial transfers.
Действующие правила: `docs/design/FLEET_SECURITY.md` и `docs/design/OFFLINE_PACK.md`.

## Vinteo и Scene

`presentator-vinteo` реализует HTTP-протокол ГТ2-1080, модели и worker;
`VinteoService` владеет lifecycle, reconnect, favorites и credentials. Пароли передаются
через отдельный secret input и хранятся с DPAPI. Команды действующей конференции
выполняются только по явному заданию.

`SceneService` владеет desired/confirmed Background/Clock/Timer, scope Agent,
pending/reconnect и локальным таймером. Win32/GDI и графические ресурсы остаются
в платформенных adapters.

## Rust workspace и карта модулей

Workspace содержит корневой binary `presentator` и libraries `core`, `pptx`, `storage`,
`diagnostics`, `vinteo`, `platform-windows`, `fleet`, `recovery`, `engine-api`,
`materials`, `engines`, `application`, `api`. Все собираются в один EXE; общий lockfile —
`Cargo.lock` в корне.

- `src/main.rs`, `src/bootstrap.rs`, `src/ui/shell.rs` — composition, CLI, роли.
- `src/ui/tauri/`, `frontend/src/` — production shells, IPC, hosts и players.
- `src/ui/agent/` — Agent runtime, native stage и PSE bridge.
- `src/engines/` — Windows/COM/media adapters; neutral contracts — в `crates/`.
- `src/materials/` — desktop preview/cache adapters; общие компоненты — в Materials.
- `src/storage/profile.rs` — профили и пути; `%APPDATA%\presenter\profiles\<profile>`.
- `tests/fixtures/` — постоянные входы; `scripts/` — сборка и диагностика.
- `assets/` — фон и иконки; `vendor/` — PDFium, libmpv и OOXML.

## Ограничения и приёмка

- Одновременные независимые группы не реализованы; удалённое аудио и точная
  временная синхронизация video playhead отсутствуют.
- Произвольные animation/auto phases, сложный Previous, SmartArt/Morph и полная
  визуальная идентичность PSE не гарантированы. Неизвестное не становится synced.
- Native Chairman trigger/media typed input не поддержан; PSE Chairman keyboard
  требует отдельной физической проверки.
- Несколько физических Agent, DPI 125/150 %, мониторы, звук и длительный soak
  требуют приёмки владельца. Same-host Lab не заменяет её.
- Fullscreen сохраняет риски первоначального фокуса; TopMost не гарантирует ввод.
- Синхронный Media Foundation `ReadSample` может зависнуть без принудительной отмены.
- Same-host Visual Lab проверяет фактический capture и offenders, но не заменяет аппаратную
  приёмку независимых устройств и перекрытий. Внешние зависимости PPTX автоматически не переносятся.
- Текущие дефекты, FAIL и отложенные решения перечислены в `docs/backlog.md`.

## Документация и сборка

Начало: `README.md`; правила: `AGENTS.md`; навигатор: `docs/README.md`.
Архитектура и контракты — `docs/architecture/`, сборка и профильные решения —
`docs/design/`, ручные проверки — `docs/testing/`, примечания — `docs/releases/`.

```powershell
cargo check --locked --workspace --all-targets
npm --prefix frontend run build
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Release, полный тестовый прогон и аппаратные стенды выполняются по правилам задания.

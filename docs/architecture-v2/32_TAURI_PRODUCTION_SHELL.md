# 32. Пакет №10.1 — Production Tauri 2 Controller: Windows execution host, preview/Raster и handoff №11

Дата: 2026-12-12. Ветка: `v3.2`. Исходный HEAD пакета: `c1f8266`.

Статус: **технически завершён в проверенном объёме, физическая приёмка PENDING**.
Пакет №10.1.1 стабилизировал execution host по внешнему ревью: фактическое
закрытие PDF/Image, target/observed PPTX/PDF, PowerPoint visibility, video
generation/identity/telemetry, terminal results/Ledger и SnapshotStore lifecycle.
Отчёт: `32B_TAURI_EXECUTION_HOST_STABILIZATION.md`. Пакет №10.1.2 добавил
production custom protocol без Vite, фактический React readiness probe, поздний
видео Closed, устойчивый preview lifecycle и проверку PowerPoint Close по HWND:
`32C_TAURI_PRODUCTION_READINESS.md`.
Пакет №10.1 закрывает исполнительные блокеры №10: локальный Windows stage, operator
preview/thumbnail preparation, RasterPreparation, standalone playback без Agent и
фактическое состояние участия Agent. Финальный React GUI, production OOXML и
исправление анимаций №13 не начинались.

## 1. Что изменилось относительно №10

№10 создал Tauri shell, IPC/events/resources и Application API, но не подключил
реальные Windows executors. №10.1 добавляет поверх той же архитектуры:

- `StageHost` — отдельный production Windows thread для локального operator stage:
  PowerPoint COM, PDF, image и video; terminal effect results и
  `LocalEngineObservation`.
- `PreviewHost` — отдельный headless thread для существующего `PreviewEngine`,
  `PreviewWorker`, `PdfPreview`, `ThumbnailStore`, COM export новых PPTX,
  image/video миниатюр и `RasterPreparation`.
- `EffectHost` больше не является заглушкой: локальные `PlatformEffect` направляются
  в `StageHost`; material effects продолжают исполняться bounded workers.
- `PlaybackRuntime` включён для Tauri Controller. `StartShow` без Fleet/Agent и при
  всех отключённых Agent использует существующий standalone playback, а не пустую
  сетевую группу.
- `ShowRuntime::pump_recovery` проверяет фактическую готовность Raster PNG перед Open.
- Snapshot участия разделяет желаемое и фактическое состояние: `close_pending`,
  `close_confirmed`, `close_unconfirmed`, `actual_state_known`; target slide больше
  не выдаётся за observed slide.
- `ParticipationService` ограничен по памяти, не хранит избыточный `explicit_enabled`
  и отклоняет неизвестный AgentId по авторитетному registry/истории.
- Frontend foundation содержит полные TypeScript DTO, типизированный client и
  bounded `SnapshotStore`; окончательный GUI не реализован.

Один Application Runtime, один `ShowCoordinator`, один EXE, Fleet Protocol 4,
`.fleet` v2, `.presentatorpack` v1 и recovery v1 сохранены.

## 2. Владение и bootstrap

Один `presentator.exe`:

```text
presentator.exe --mode controller --ui tauri    # production Tauri Controller
presentator.exe --mode controller --ui legacy   # default до №11
presentator.exe --mode classic                  # alias Controller (legacy)
presentator.exe --mode agent                    # egui Agent
```

`ControllerState::start` создаёт единственный `ApplicationHandle` до WebView и
передаёт его в существующий `ApplicationRuntimeOwner::start_with_handle`. Tauri
managed state содержит `Arc<ApplicationApi>`, bounded event registry и handles
execution hosts; бизнес-правила в IPC не дублируются.

Composition создаёт один общий `engines::powerpoint::Host` и распределяет его события:

- `PreviewOpened`/`PreviewExported`/`PreviewClosed` → `PreviewHost`;
- остальные события → `StageHost`.

Reload WebView не создаёт второй Runtime и не меняет `RuntimeInstanceId`.
При отсутствии WebView2 Tauri ещё не запускал Runtime, поэтому fallback в legacy
Controller безопасен.

## 3. Windows execution host

### 3.1 StageHost

`src/ui/tauri/stage.rs`, named thread `tauri-windows-stage`.

Владеет:

- plain Win32 GDI window для PDF/image (создаётся и уничтожается на этом же thread,
  message pump в цикле host);
- PowerPoint COM через существующий общий `ppt::Host` (сам COM worker принадлежит
  движку, как в legacy);
- libmpv/MFPlay video worker через существующий `engines::video::Video`;
- PDF renderer (`presentator-engines`, Hayro/PDFium) и page state;
- terminal `EffectResult` и `LocalEngineObservation` очередями.

Поддержаны:

- `LocalOpen` для PowerPoint, PDF, image и video; Open завершается только по
  фактическому `Ready`/готовой странице/первому кадру;
- `LocalStep` для PPTX/PDF;
- `LocalClose`, `CloseLocalGroup` с подтверждённым освобождением ресурса;
- `LocalVideoControl` и `VideoControl` (start/pause/resume/stop/restart/seek/mute);
- `RasterRecheck` (передаётся в существующий Sync route) и `SceneMaterialStarted`
  (terminal Completed: SceneService уже владеет переходом).

Close не выдаётся за Completed до фактического подтверждения:

- PPTX — до `PptEvent::Closed`; ошибка/таймаут → `Unconfirmed`;
- PDF — до подтверждения остановки renderer;
- video — до `VideoEvent::Closed`;
- image — детерминированно `Completed` (нет внешнего worker);
- никогда не созданный/уже освобождённый ресурс классифицируется
  `EngineResourceLedger` (`NeverCreated`/`AlreadyReleased`).

Повторный Close того же ресурса добавляется в ожидающее подтверждение первого Close,
а не создаёт второй lifecycle. Поздние события другого generation отбрасываются.
Deadline доставленных эффектов завершается `Unconfirmed`, а не выдуманным успехом.

### 3.2 EffectHost

`EffectHost::start` поднимает назначенный adapter thread и
`TrustedEffectDispatcher`. Platform executor:

- проверяет cancellation/deadline непосредственно перед исполнением;
- для локальных playback effects передаёт `PlatformEffect` в `StageHost` и
  возвращает deferred; terminal result приходит из StageHost через
  `ApplicationHandle`;
- `RasterRecheck` конвертирует в существующий `SyncCommand::RecheckRaster`;
- `SceneMaterialStarted` завершает Completed.

Исправление backpressure №10 сохранено: effect забирается по одному, уже извлечённый
effect не теряется при Busy terminal result, backlog ограничен.

### 3.3 Thread affinity

- COM apartment, HWND ownership и message pump не переносятся на Tauri async workers.
- PDF/image окно создаётся, используется и уничтожается на StageHost thread.
- Video engine worker создаётся на StageHost thread и владеет своим media worker.
- Material workers (SHA/preparation) не владеют COM/HWND.
- Frontend render, React effects и IPC threads не управляют платформенными ресурсами.
- Unsafe `Send`/`Sync` для обхода thread affinity не добавлялись.

## 4. Operator preview и thumbnails

`PreviewHost` (`src/ui/tauri/preview_host.rs`, thread `tauri-preview-host`) использует
существующие компоненты, а не второй cache:

- `PreviewEngine` + `PreviewWorker` + `PdfPreview` + существующий дисковый
  `preview-cache` (`PreviewKey`, `PREVIEW_CACHE_VERSION`);
- `ThumbnailStore`/`ThumbnailManifest` для комплекта миниатюр;
- существующий COM preview export для PPTX;
- image decoder;
- существующий Media Foundation `VideoThumbnailer` для видео;
- `RasterPreparation` (см. ниже).

`PreviewService` остаётся прикладным владельцем выбранного материала, target slide,
приоритетов и thumbnail needs. PreviewHost только читает snapshot и исполняет.

PPTX без кэша:

1. материал получает SHA-256 и число слайдов в существующем material runtime;
2. PreviewService публикует thumbnail need;
3. PreviewHost открывает документ через COM preview (`PreviewOpened`);
4. экспортирует все слайды в `PreviewKey` 320×180 JPEG и сохраняет manifest;
5. выбранный слайд экспортируется в 1920×1080;
6. при смене target/material используется generation/request identity, поздние
   результаты отклоняются;
7. после подготовки документ preview закрывается, engine перепривязывается к
   активному показу по подтверждённому SHA-256.

Подготовка идёт на отдельном host thread, React UI не блокируется. Во время
синхронного COM-экспорта комплекта миниатюр центральное preview этого материала
временно приостанавливается, затем обновляется; другие материалы и прикладные
сервисы Runtime продолжают работать.

PDF image bytes по-прежнему имеют source fallback через authoritative source и
существующий neutral renderer. PDF-комплект всех миниатюр заранее не вычисляется:
это не требуется для корректности, ресурс запрашивается по требованию. Это
ограничение зафиксировано, а не выдаётся за готовую предварительную подготовку.

## 5. RasterPreparation

Подключён существующий pipeline:

`RasterService intent` → `RasterPreparation` → COM PNG export → validation →
`RasterManifest`/metadata → SharedCache publication → Selective Sync →
Agent readiness → actual Raster Open.

- `RasterCommand::PrepareItem` выбирает тот же материал в `PreviewService`, чтобы
  preparation использовал актуальный engine target.
- PreviewHost тикает `RasterPreparation`, публикует `UpdateRasterReadiness`.
- `ShowRuntime::pump_recovery` не отправляет Raster Open, пока
  `SyncSnapshot::raster_slide` для нужного Agent/слайда не `Ready`; `Failed`
  превращается в явную ошибку recovery.
- SHA-256, export version, generation, priority, cancellation, manifest и cleanup
  остаются в существующих компонентах. Второй Raster pipeline не создан.

## 6. Standalone playback и StartShow без Agent

`PlaybackRuntime` в Tauri включён: StartShow — явное намерение оператора.
При этом selection preview сам по себе не открывает физический stage.

`plan_auto_start`:

- строит удалённый plan только для online/authorized Agent с `show_enabled`,
  readiness и активным Fleet/Sync;
- если удалённых участников нет (нет Agent, все вручную отключены, Fleet не
  запущен) и локальный playback разрешён, открывает существующий standalone
  `PlaybackRuntime` для выбранного материала;
- не создаёт пустую сетевую группу и не требует Fleet для локальной работы;
- при отсутствии и удалённых участников, и локального разрешения возвращает явную
  ошибку.

`CloseShow`/`ForceFinish` при отсутствии активной группы закрывают локальный
standalone playback через существующий `CloseCurrent`. Второй `PlaybackRuntime`
не создан.

## 7. Автоматическое участие Agent

`ParticipationService` внутри Application Runtime остаётся авторитетным владельцем
`show_enabled`:

- online authorized Agent с `show_enabled` автоматически входят в Start plan;
- ручное OFF выполняет scoped Close и retired lifecycle только для этого Agent;
- ON при активном показе добавляет participant в существующую группу и использует
  recovery pump; Open отправляется только после readiness;
- ручное исключение сохраняется при reconnect, смене материала и RestoreAll в
  рабочей сессии;
- `SetAllAgentsShowEnabled` идемпотентен и не создаёт policy entries для неизвестных id;
- память всех participation maps ограничена; неизвестный AgentId отклоняется по
  registry/активной группе/retired истории.

Snapshot различает:

- `show_enabled` — политика оператора;
- `participating` — Agent входит в активную группу;
- `showing`/`phase` — подтверждённый фактический показ;
- `close_pending` — Close отправлен/ожидает;
- `close_confirmed` — retired отсутствует и показ фактически прекращён;
- `close_unconfirmed` — фактическое состояние Close не подтверждено;
- `actual_state_known` — есть active/retired observation;
- `current_slide` — только observed позиция, не target.

## 8. Recovery и позднее присоединение

Цепочка `ParticipationService → include_participant → Restore → recovery pump`
использует существующий ShowCoordinator:

- Open не отправляется до material/agent readiness;
- Native/Raster capability и фактическая готовность PNG проверяются до Open;
- используется текущий материал и актуальный target slide;
- остальные Agent не перезапускаются;
- исключённый Agent не возвращается сам;
- ошибка восстановления остаётся видимой в participant/recovery state.

Видео при восстановлении подготавливается заново и остаётся в Ready без
автоматического запуска; оператор запускает его явно. Автоматическое
восстановление конкретной позиции playhead не реализовано и не выдаётся за
готовое. Известное визуальное отставание фазы PPTX-анимаций при быстрых Next
по-прежнему отложено до №13.

## 9. Shutdown

Порядок Tauri Controller:

1. прекращаются новые операции;
2. закрываются playback resources через application lifecycle;
3. terminal results доставляются;
4. Fleet/Sync, recovery, audio и Vinteo завершаются существующими owners;
5. `PreviewHost` останавливается (preview workers/renderers отменяются);
6. `StageHost` останавливается и освобождает окно/video/PDF;
7. общий PowerPoint COM bridge останавливается с подтверждением;
8. `EffectHost` останавливается;
9. процесс завершается.

`LifecycleStatusDto` разделяет runtime thread stopped, resources confirmed и
Unconfirmed. Ошибка startup host threads не маскируется: composition возвращает
ошибку вместо `Running`. Ошибка/неподтверждённый shutdown логируется и не
заменяется exit code 0 без проверки подтверждения. Физический Vinteo-разговор
при выходе не завершается принудительно.

## 10. Security и resources

- Tauri capability остаётся минимальной (`core:default`); shell/fs plugins и
  произвольный filesystem access не добавлены.
- CSP разрешает только local assets и IPC; CDN/external origins отсутствуют.
- Preview/thumbnail bytes передаются raw Tauri responses, не base64 в JSON.
- Проверяются RuntimeInstanceId, generation, material identity/SHA-256, page/slide,
  engine generation и size limit 16 MiB.
- Произвольные path из WebView не принимаются; source выбирает trusted workflow.
- Secret inputs не попадают в snapshot/events/логи; `SecretString` redacted.
- Node.js остаётся build dependency; production работает без Vite и интернета.

## 11. Frontend foundation №11

`frontend/` содержит:

- `src/types.ts` — полные контракты Snapshot, materials, event, preview, navigation,
  playback, participation, fleet, sync, audio, scene, timer, Vinteo, offline,
  recovery, operations, readiness, shutdown, receipts/events;
- `src/api.ts` — единый типизированный client: snapshot/subscribe/poll/sequence,
  команды всех основных workflows, preview/thumbnail raw resources, file pickers,
  shutdown;
- `src/store.ts` — bounded `SnapshotStore`: initial snapshot + subscription,
  StateChanged pull, EventGap resync, unsubscribe;
- `src/App.tsx` — диагностическая компоновка, не финальный дизайн.

React не должен самостоятельно: выбирать участников перед StartShow, формировать
ParticipantSeed/GroupId/ShowId/SessionId, считать SHA-256, определять Native/Raster,
запускать COM/PDF/video workers или реализовывать Fleet transport. Полный handoff:
`32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.

## 12. Проверки №10.1

Выполнено на текущем рабочем дереве (все изменения не закоммичены):

| Проверка | Результат |
|---|---|
| `cargo metadata --no-deps` | PASS, 14 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| feature `presentator/stage761-test-driver` | PASS |
| frontend `npm ci` (build script) | PASS |
| frontend `npm run selftest:store` | PASS |
| `npm run typecheck` | PASS |
| `npm run build` | PASS, JS 233.24 kB / gzip 72.49 kB |
| два Debug `--application-probe` | PASS / PASS |
| Debug `--application-api-probe` | PASS, 39 scenarios |
| Debug `--tauri-shell-probe` | PASS |
| Debug `--tauri-executor-probe` image | PASS |
| Debug executor PDF | PASS, Next/Previous |
| Debug executor video (WebM) | PASS |
| Debug executor PPTX local stage | PASS, Next/Previous |
| Debug executor PPTX cache-miss preview + thumbnails | PASS |
| Debug executor PPTX Raster preparation | PASS, `raster=true` |
| Debug executor PDF/PPTX target slide 5 | PASS, observed state + reopen |
| Debug executor PDF/Image/PowerPoint visibility + Close | PASS |
| Debug executor video telemetry + Pause/Seek/Resume/Mute/Stop | PASS |
| Debug executor Offline export image | PASS, `.presentatorpack` |
| Debug executor Offline export PPTX + Raster | PASS, WaitingForRaster → Done |
| Debug Tauri Controller `--tauri-auto-close` | exit 0 |
| `scripts/build_release.ps1 -SkipTests` | PASS |
| Release `--application-probe` | PASS |
| Release `--application-api-probe` | PASS, 37 scenarios; startup failure debug-only |
| Release `--tauri-shell-probe` | PASS |
| Release executor image | PASS |
| Release executor PDF/PPTX local + Next/Previous | PASS |
| Release executor PDF/PPTX target slide 5 | PASS |
| Release executor video telemetry + commands | PASS |
| Release executor Offline export image | PASS |
| Release executor Offline export PPTX + Raster | PASS |
| Release executor PPTX preview + Raster | PASS |
| Release Tauri Controller `--tauri-auto-close` | exit 0 |
| Release legacy Controller | старт и graceful close, exit 0 |
| Release Agent | старт и graceful close, exit 0 |
| `--webview2-check` | PASS, 159.0.4402.55 |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |

Не запускались по запрету: `cargo test`, Clippy, audit, Fleet Lab, Vinteo smoke.

Точные строки probes, метрики и Release hash находятся в итоговом отчёте пакета и
`32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.

## 13. Ограничения

- Физическая приёмка на реальных Agent, мониторах, DPI и оборудовании PENDING.
- Локальный operator stage использует windowed operator windows; отдельная
  fullscreen/monitor/TopMost policy для Tauri StageHost не добавлялась.
- PPTX visual animation phase при быстрых Next отложена до №13.
- PDF-комплект всех миниатюр не подготавливается заранее (source fallback).
- Восстановление видео готовит материал заново без автозапуска и без восстановления
  playhead.
- `--tauri-shell-probe` headless; `--tauri-executor-probe` проверяет реальные
  production executors, но не заменяет WebView interaction и физическую приёмку.

## 14. Physical acceptance checklist (владелец)

1. Запуск Tauri Controller.
2. Добавление нового PPTX без кэша.
3. Появление миниатюр.
4. Центральное preview и переключение слайдов.
5. Работа без Agent (операторский preview и standalone при явном включении).
6. Подключение двух Agent.
7. StartShow без выбора Agent.
8. Индивидуальное отключение одного Agent.
9. Продолжение показа на втором.
10. Включение первого на актуальном слайде.
11. Смена материала.
12. Reconnect.
13. RestoreAll.
14. Native/Raster.
15. PDF.
16. Видео, пауза и seek.
17. Изображения.
18. Фон, таймер, часы.
19. Shutdown (confirmed или явный Unconfirmed).
20. Legacy fallback `--ui legacy`.

Физическая приёмка не заменяется headless probes, auto-close или executor diagnostic.

## 15. Handoff

- Детальная архитектура execution host, карта workflows и инструкции для №11:
  `32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.
- Application API: `31_APPLICATION_API.md` и
  `31_APPLICATION_API_CONTRACT.json`.
- Финальный React GUI, production OOXML и №12/№13 не начинались.

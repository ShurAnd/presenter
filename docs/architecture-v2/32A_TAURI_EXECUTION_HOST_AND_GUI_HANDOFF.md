# 32A. Пакет №10.1 — Windows execution host и handoff для React GUI №11

Дата: 2026-12-12. Ветка: `v3.2`. Исходный HEAD: `c1f8266`.

Статус: **технически завершён в проверенном объёме; физическая приёмка PENDING**.
Актуализация №11.4: production PDF/Image больше не создают отдельный StageWindow, а видео
использует дочернюю native surface. Действующая схема:
[36_EMBEDDED_OPERATOR_PLAYER.md](36_EMBEDDED_OPERATOR_PLAYER.md).
Документ фиксирует фактическую архитектуру после №10.1 и является рабочим
handoff для разработчика операторского интерфейса в пакете №11.
Стабилизация №10.1.1: `32B_TAURI_EXECUTION_HOST_STABILIZATION.md`.
Production readiness №10.1.2 (запуск без Vite, React readiness, поздний видео
Closed, preview lifecycle, HWND Close probe): `32C_TAURI_PRODUCTION_READINESS.md`.

## 1. Главный результат

После №10.1 разработчику GUI не нужно подключать Rust engines, COM export,
PreviewEngine, ThumbnailStore, RasterPreparation, Windows stage или исправлять
прикладную политику участия Agent. Frontend вызывает стабильный Application API v1,
читает snapshot и raw resources, отправляет типизированные команды.

Границы сохранены:

- один `presentator.exe`;
- один Application Runtime и один `ApplicationHandle`;
- один `ShowCoordinator`;
- один `PlaybackRuntime`, один `AudioService`, один Fleet transport;
- один существующий preview cache и один Raster pipeline;
- Agent остаётся на egui; legacy Controller остаётся default до №11;
- Fleet Protocol 4, `.fleet` v2, `.presentatorpack` v1 и recovery v1 не менялись.

## 2. Карта процессов и потоков

```text
Tauri event loop / WebView2 (React)
  │  IPC: snapshot, events, commands, raw resources
  ▼
presentator-api (Application API v1)
  │  bounded queues, correlation, subscriptions
  ▼
Application Runtime (presentator-application)
  ├─ ShowCoordinator / ShowRuntime / ParticipationService / Recovery
  ├─ PlaybackRuntime (desired/observed local playback)
  ├─ PreviewService / RasterService / SyncService / SceneService / VinteoService
  └─ MaterialService / EventService / AudioService / OfflineExportService
  │
  ├─ TrustedEffectDispatcher (adapter thread)
  │    ├─ material workers (bounded, no COM/HWND)
  │    └─ TauriPlatformExecutor
  │         └─ StageSender ──► StageHost thread
  │
  ├─ PreviewHost thread ──► PreviewEngine/PreviewWorker/PdfPreview/ThumbnailStore
  │    ├─ VideoThumbnailer (MF)
  │    └─ RasterPreparation
  │
  ├─ OfflineHost thread ──► existing fleet offline ZIP worker
  │
  └─ shared engines::powerpoint::Host (COM worker)
       ├─ preview events ──► PreviewHost
       └─ stage events ────► StageHost
```

### Владение потоками

| Ресурс | Владелец / поток | Правило |
|---|---|---|
| `ApplicationHandle` | process composition | один на Controller |
| `ShowCoordinator` | Application Runtime thread | только через AppCommand |
| PowerPoint COM | `engines::powerpoint::Host` worker | COM apartment и lifetime движка |
| Stage GDI window | `StageHost` thread | create/use/destroy на одном thread |
| PDF renderer | `StageHost` (stage) и `PreviewHost` (preview) | разные экземпляры, без Send-обхода |
| Video engine | `StageHost` | libmpv/MFPlay worker создаётся и освобождается там |
| Video thumbnail | `PreviewHost` | существующий MF worker |
| PreviewEngine/cache | `PreviewHost` | один существующий дисковый cache |
| RasterPreparation | `PreviewHost` | существующий pipeline |
| Offline ZIP export | `OfflineHost` + existing `ExportJob` | один существующий worker, без второго плана |
| Material jobs | `EffectHost` workers | bounded queue, без COM/HWND |
| Tauri IPC | Tauri runtime threads | только API-вызовы, без платформенных ресурсов |

StageHost никогда не вызывается из React render/IPC и не связан с частотой
перерисовки интерфейса.

## 3. Windows execution host

### 3.1 Файл и запуск

`src/ui/tauri/stage.rs`, named thread `tauri-windows-stage`. Запускается один раз в
`ControllerState::start`; при ошибке создания потока composition возвращает ошибку,
а не сообщает `Running`.

### 3.2 Что реально исполняется

| Effect | Реализация | Terminal confirmation |
|---|---|---|
| `LocalOpen` PPTX | `ppt::Host::open_operator` | `PptEvent::Ready`, затем Open Completed |
| `LocalOpen` PDF | neutral PDF renderer + Stage GDI window | готовая страница, затем Completed |
| `LocalOpen` image | image decoder + Stage GDI window | кадр показан, затем Completed |
| `LocalOpen` video | `Video::start_operator` + `set_visible` | `VideoEvent::Ready`, затем Completed |
| `LocalStep` PPTX | `ppt.native_action` | `NativeActionCompleted`/`NextCompleted` |
| `LocalStep` PDF | renderer page request | `PdfEvent::Page` |
| `LocalClose` PPTX | `ppt.close_generation` | `PptEvent::Closed`; timeout → Unconfirmed |
| `LocalClose` PDF | renderer stop | подтверждение остановки |
| `LocalClose` image | нет внешнего ресурса | Completed |
| `LocalClose` video | `Video::stop_async` | `VideoEvent::Closed` |
| `LocalVideoControl`/`VideoControl` | существующий `Video` API | следующее подтверждённое состояние видео |
| `CloseLocalGroup` | scoped Close текущей группы | как Close |
| `RasterRecheck` | `SyncCommand::RecheckRaster` | существующий Sync route |
| `SceneMaterialStarted` | уже обработан SceneService | Completed |

Close повторно того же generation/resource не создаёт второй lifecycle: effect
добавляется к ожидающему подтверждению. Поздние события другого generation,
material identity или operation id отклоняются. `NeverCreated`/`AlreadyReleased`
определяются существующим `EngineResourceLedger`. Deadline доставленных эффектов
завершается `Unconfirmed`.

### 3.3 Window policy

Stage GDI window создаётся скрытым и показывается только при фактическом image/PDF
Open. PowerPoint открывается в существующем operator-windowed режиме движка.
Fullscreen/monitor/TopMost policy для Tauri StageHost отдельно не добавлялась:
текущая реализация повторяет windowed operator runtime и не выдаёт себя за
полноценный physical fullscreen.

### 3.4 Video identity и telemetry

- События `Video` передаются в StageHost с generation конкретного ресурса;
  поздние Ready/Pos/Stopped/Error/Closed старого поколения игнорируются.
- `LocalVideoControl` проходит те же group/material/generation проверки, что и
  Fleet `VideoControl`.
- Pause/Resume подтверждаются фактическим Pos/playing, Stop — явным
  `Stopped`/stop_seq, Seek — наблюдаемой позицией с допуском 1.0 с, SetMuted —
  подтверждением backend; иначе эффект остаётся Unconfirmed/Failed.
- `PlaybackDto.video` публикует `position_seconds`, `duration_seconds`,
  `playing`, `stopped`, `muted`, `seek_available`. Периодический Pos
  ограничен 250 мс; смена playing/ожидающая команда публикуется немедленно.
  Desired Seek не подменяет observed position.

## 4. PreviewHost и подготовка preview/thumbnails

`src/ui/tauri/preview_host.rs`, thread `tauri-preview-host`.

Используются существующие компоненты:

- `crate::materials::preview::PreviewEngine`;
- `PreviewWorker` (decode/verify);
- `crate::engines::pdf::preview::PdfPreview`;
- `PreviewCache` и `PreviewKey` (`PREVIEW_CACHE_VERSION`);
- `ThumbnailStore`/`ThumbnailManifest`;
- COM preview open/export/close;
- image decoder;
- `VideoThumbnailer`;
- `RasterPreparation`.

### 4.1 Поток нового PPTX без кэша

1. Material runtime получает SHA-256 и число слайдов.
2. `PreviewService` публикует target и thumbnail needs в snapshot.
3. PreviewHost открывает документ через `ppt.preview_open(generation, request, path, sha)`.
4. Для каждого отсутствующего слайда вызывает `ppt.preview_export(... 320×180 JPEG)`
   в `PreviewKey` путь; manifest обновляется порциями и в конце.
5. Для выбранного слайда PreviewEngine запрашивает 1920×1080; PreviewHost выполняет
   COM export и decode.
6. `ThumbnailStore` проверяет наличие/размер файлов через существующий cache.
7. Документ preview закрывается, engine `rebind_document_for_active_show` привязывает
   preview к активному показу по SHA-256.
8. Поздние результаты другого generation/request/material отклоняются.

Проверено на `fidelity-showcase.pptx` (1 слайд) и `many-slides.pptx` (35 слайдов):
созданы все миниатюры и large preview, `pptx_preview=verified`.

### 4.2 Image, PDF, video

- Image preview декодируется из authoritative source; thumbnail создаётся в
  существующий JPEG cache.
- PDF preview рендерится существующим neutral renderer; resource fallback работает
  без предварительного комплекта миниатюр.
- Video thumbnail извлекается существующим Media Foundation worker и сохраняется в
  тот же cache/manifest.

### 4.3 Поведение при подготовке

PreviewHost живёт независимо от React. IPC не ждёт COM export. При синхронном
экспорте комплекта миниатюр центральное preview этого материала временно
приостанавливается и обновляется после завершения; это осознанный компромисс
одного COM preview document, а не блокировка интерфейса.

## 5. Raster pipeline

Полный существующий маршрут:

```text
RasterService (application intent)
  → RasterPreparation (PreviewHost tick)
  → COM PNG export
  → PNG validation / dimensions / SHA identity
  → RasterManifest + metadata
  → SharedCache publication
  → Selective Sync
  → per-Agent raster_slide readiness
  → Raster Open
```

Ключевые свойства:

- `RasterCommand::PrepareItem` выбирает материал и в `PreviewService`, чтобы
  подготовка использовала актуальный engine target;
- PreviewHost публикует `MaterialCommand::UpdateRasterReadiness`;
- recovery pump проверяет `SyncSnapshot::raster_slide` для конкретного Agent и слайда;
- `Failed` Raster asset даёт явную ошибку recovery, а не Open без ресурса;
- generation, priority, cancellation, export version, manifest и cleanup остаются
  в существующих компонентах;
- второй Raster pipeline/cache не создан.

Проверено: `TAURI_EXECUTOR_PROBE ... pptx_preview=verified raster=true`, а также
`... local_open=active local_close=idle nav=true` для двухстраничного PDF и
многослайдового PPTX local stage (Next и Previous с подтверждением observed slide).

### 5.1 Offline export execution host

`src/ui/tauri/offline_host.rs`, thread `tauri-offline-host`:

- читает application `OfflineExportPlan` и не создаёт второй план;
- запускает существующий `presentator_fleet::offline::start_export`;
- передаёт `Progress`/`Finished` в `OfflineExportService`;
- при `WaitingForRaster` выдаёт `RasterCommand::PrepareItem` и ждёт готовый
  набор из PreviewHost; после `ReadyToExport` запускает ZIP worker;
- отмена/`Cancelled` останавливает worker; shutdown отменяет экспорт и ждёт
  завершения worker в пределах bounded timeout;
- Offline import остаётся Agent-only.

Проверено: `PRESENTATOR_PROBE_OFFLINE=1` для image (без Raster) и нового PPTX
(полный `WaitingForRaster → ReadyToExport → Running → Done`) — файл
`.presentatorpack` создан.

## 6. Standalone playback и StartShow без Agent

`PlaybackRuntime` включён в Tauri composition. Это означает, что явный StartShow
может открыть operator stage; один preview selection физический stage не открывает.

`plan_auto_start`:

- remote plan требует online/authorized Agent с `show_enabled`, readiness,
  активного Fleet/Sync;
- если remote plan пуст и local playback разрешён, используется существующий
  `PlaybackCommand::OpenStandalone`;
- пустая сетевая группа не создаётся;
- Fleet не требуется для локальной работы;
- при отсутствии и remote, и local участников возвращается явная ошибка.

`CloseShow`/`ForceFinish` без активной группы закрывают standalone playback через
`CloseCurrent`. `SetLocalPlaybackEnabled` остаётся доступной командой API и
отражается в `playback.local_playback_enabled`.

Проверено: Debug API probe сценарии `37_start_show_without_fleet_or_agents` и
`38_all_agents_disabled_uses_local`.

## 7. Автоматическое участие Agent

### 7.1 Политика

`application::participation::ParticipationService` — единственный владелец
`show_enabled`. Он не заменяет AgentRegistry и не хранит capabilities/readiness.

- новый/известный Agent по умолчанию `show_enabled = true`;
- StartShow не принимает targets и не требует выбора устройств;
- OFF выполняет scoped Close только этого Agent;
- ON при активном показе использует существующий recovery/Restore;
- решение сохраняется при reconnect, смене материала и RestoreAll в рабочей сессии;
- между перезапусками процесса политика не сохраняется (форматы не менялись);
- память disabled/pending/errors ограничена;
- неизвестный AgentId отклоняется по registry/активной группе/retired истории;
- `SetAllAgentsShowEnabled` идемпотентен.

### 7.2 Фактическое состояние в snapshot

`ParticipationAgentDto`:

| Поле | Смысл |
|---|---|
| `connected`, `authorized`, `ready`, `readiness_state` | соединение и готовность |
| `show_enabled` | политика оператора |
| `participating` | входит в активную группу |
| `showing`, `phase` | подтверждённый показ |
| `close_pending` | Close/восстановление ожидает подтверждения |
| `close_confirmed` | retired отсутствует, показ фактически прекращён |
| `close_unconfirmed` | retired не подтвердил Idle/связь потеряна |
| `actual_state_known` | есть active/retired observation |
| `current_slide` | только observed slide, не target |
| `pending_change` | enabling/disabling |
| `restore_available` | доступен существующий Restore route |

Frontend не должен выводить «экран точно выключен» только из `show_enabled=false`.
Нужно учитывать `close_pending/close_confirmed/close_unconfirmed/actual_state_known`.

## 8. Recovery и late join

Используется существующий маршрут:

```text
ParticipationService
  → ShowRuntime::include_participant
  → ShowCoordinator::include_participant
  → ShowCoordinator::restore
  → ShowRuntime::pump_recovery
  → Open только после readiness
```

Проверяется:

- актуальный материал и SHA-256;
- Native/Raster capability;
- фактический Raster PNG readiness через Sync;
- target slide/click;
- session/show/operation/generation identity;
- video: материал открывается заново и остаётся Ready без автозапуска;
- остальные Agent не перезапускаются;
- исключённый Agent не возвращается сам;
- ошибка остаётся явным состоянием.

Не реализовано и не заявлено готовым: восстановление конкретной позиции playhead
видео при повторном включении. Оператор запускает видео явно. PPTX visual animation
phase при быстрых Next отложена до №13.

## 9. Shutdown

Порядок:

1. запрет новых операций;
2. закрытие playback resources через application lifecycle;
3. доставка terminal results;
4. Fleet/Sync shutdown;
5. recovery flush;
6. audio shutdown;
7. Vinteo shutdown;
8. остановка PreviewHost (preview workers/renderers);
9. остановка StageHost (window/video/PDF);
10. остановка общего PowerPoint COM bridge;
11. остановка EffectHost;
12. завершение процесса.

`LifecycleStatusDto`:

- `confirmed_stopped` — runtime thread завершён;
- `shutdown_confirmed` — платформенные ресурсы подтверждены;
- `unconfirmed` — есть неподтверждённые ресурсы;
- `shutdown.unconfirmed_reasons` — причины.

Startup failure execution host возвращается как ошибка composition. Tauri не
сообщает `Running` при отсутствующем executor. Ошибка shutdown не скрывается за
exit code 0: `begin_exit` проверяет подтверждение и логирует Unconfirmed.

## 10. Карта пользовательских workflows

| Workflow | API команды | Что происходит |
|---|---|---|
| Добавить материалы | `add_materials` + `pick_material_files` | SHA/preparation workers, registry |
| Подготовить материал | `prepare_material`, `retry_material_preparation`, `cancel_material_preparation` | material runtime |
| Выбрать preview | `select_preview_material` | PreviewService target, PreviewHost |
| Посмотреть preview | `preview_resource_bytes` | identity-checked raw bytes |
| Миниатюры | `thumbnail_resource_bytes` | cache/manifest, inactive materials |
| Начать показ | `start_show { material_id }` | auto participants или standalone |
| Следующий/назад | `next`, `previous` | ShowCoordinator или standalone |
| Перейти к слайду | `go_to_slide` | та же identity policy |
| Отключить Agent | `set_agent_show_enabled false` | scoped Close/retired |
| Включить Agent | `set_agent_show_enabled true` | include + restore |
| Все экраны | `set_all_agents_show_enabled` | идемпотентная политика |
| Закрыть показ | `close_show`, `force_finish` | group close или local CloseCurrent |
| Восстановить | `restore_all`, `restore_device` | существующий Restore |
| Видео | `video_control` | Agent group и/или local stage |
| Raster | `prepare_raster`, `cancel_raster_preparation`, `recheck_raster` | full pipeline |
| Offline export | `offline_export`, `cancel_offline_export` | plan/progress/terminal |
| Offline import | `offline_import` | Agent-only, explicit Unsupported в Controller |
| Сцены | `show_scene`, `close_scene`, `set_local_scene` | SceneService |
| Таймер | `set_timer`, `run_timer`, `reset_timer` | SceneService/Timer |
| Fleet | `start_fleet`, `stop_fleet`, sync/limits/trust | Fleet owners |
| Vinteo | connect/call/hangup/ack/settings/favorites/secrets | VinteoService |
| Recovery | `continue_recovery`, `discard_recovery` | Application Runtime |
| Shutdown | `request_shutdown` | confirmed/Unconfirmed lifecycle |

## 11. TypeScript foundation

Файлы:

- `frontend/src/types.ts` — DTO;
- `frontend/src/api.ts` — client;
- `frontend/src/store.ts` — snapshot/subscription store;
- `frontend/src/App.tsx` — диагностическая проверка routes;
- `frontend/src/styles.css` — минимальные стили.

### 11.1 DTO, покрытые TypeScript

`Snapshot`, `MaterialsDto`, `Material`, `ActiveShow`, `Participant`,
`ParticipationDto`, `ParticipationAgent`, `PlaybackDto`, `VideoTelemetryDto`, `Position`,
`NavigationDto`, `PreviewDto`, `PreviewRef`, `ThumbnailMetadata`, `FleetDto`,
`AgentDto`, `SyncDto`, `AudioDto`, `AudioTrack`, `SceneDto`, `SceneTarget`,
`TimerDto`, `VinteoDto`, `OfflineDto`, `OfflineProgress`, `RecoveryDto`,
`OperationDto`, `ShutdownDto`, `InterfaceReadiness`, `Readiness`, `ApiError`,
`CommandReceipt`, `EventEnvelope`, `EventBatch`, `SubscriptionStart`,
`LifecycleStatus`.

u64 identities передаются canonical decimal strings (`JsId`), не JS number.

### 11.2 Client

`ApplicationClient`:

- `snapshot`, `initial_snapshot`, `snapshot_and_subscribe`, `poll_events`,
  `unsubscribe_events`, `lifecycle_status`;
- `submit`, `command_result`, `cancel_command`, `submit_secret`;
- `startShow`, `startShowSelected`, `setAgentShowEnabled`,
  `setAllAgentsShowEnabled`, `closeShow`, `forceFinish`;
- `next`, `previous`, `goToSlide`, `synchronize`, `restoreAll`, `restoreDevice`;
- `videoControl`, scene/timer, `prepareRaster`, `selectPreviewMaterial`,
  `setLocalPlaybackEnabled`;
- `startFleet`, `stopFleet`, recovery;
- `offlineExport`, `cancelOfflineExport`;
- `previewResource`, `thumbnailResource`;
- `pickMaterialFiles`, `pickSavePath`, `requestShutdown`.

`SnapshotStore`:

- initial snapshot и subscription согласованы backend;
- `state_changed` вызывает pull snapshot, не полный snapshot на каждое событие;
- `event_gap`/`resync_required` выполняет полный resync;
- `stop()` освобождает Rust subscription;
- ошибки доставляются отдельным listener.

## 12. Команды разработки

Frontend:

```powershell
cd frontend
npm ci
npm run typecheck
npm run selftest:store
npm run build
npm run dev        # Vite 1420 для Tauri dev
```

Rust checks:

```powershell
cargo check --locked
cargo check --locked --workspace
cargo check --locked --workspace --all-targets
cargo check --locked --features stage761-test-driver
```

Probes:

```powershell
.\target\debug\presentator.exe --application-probe
.\target\debug\presentator.exe --application-api-probe
.\target\debug\presentator.exe --tauri-shell-probe
.\target\debug\presentator.exe --tauri-executor-probe
```

Executor diagnostic env:

```text
PRESENTATOR_PROBE_FILE=<image|pdf|pptx|video>
PRESENTATOR_PROBE_LOCAL=1      # PPTX как local stage, не preview
PRESENTATOR_PROBE_RASTER=1     # подготовить Raster
PRESENTATOR_PROBE_OFFLINE=1    # выполнить offline export и проверить Done
PRESENTATOR_PROBE_TARGET_SLIDE=5 # прямой StageHost target + observed + reopen
PRESENTATOR_PROBE_PPTX=<path>  # legacy alias для PRESENTATOR_PROBE_FILE
```

Release:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build_release.ps1 -SkipTests
```

Результат: `target\release\presentator.exe`. Один EXE; frontend dist встроен,
Node.js нужен только на машине сборки. PDFium/libmpv payload не менялся.

## 13. Результаты проверок №10.1

Ключевые фактические строки (два последовательных Debug application probe PASS,
ниже второй прогон):

```text
APPLICATION_PROBE OK instance=117771799281008641 revision=432 commands=256
deadlines=1100 snapshots=432 cancelled=256 state_removed=true
vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING
scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close
scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory
media_device=not_required

APPLICATION_API_PROBE OK scenarios=39 instance=117771801343688705
restart_instance=117771801965625346 json_roundtrip=true start_show=accepted
navigation=next_previous event_gaps=1234 secret_redacted=true
shutdown=confirmed startup_failure=checked

TAURI_SHELL_PROBE OK api=1 instance=117771801974996993 subscription=1 events=0
resync=false lifecycle=Stopped shutdown_confirmed=true

TAURI_EXECUTOR_PROBE OK material=1 local_open=active local_close=idle
raster=false nav=false offline=false runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 local_open=active local_close=idle
raster=false nav=true offline=false runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 stage_target=5 runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 local_open=active local_close=idle
raster=false nav=false offline=false runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 pptx_preview=verified raster=true
nav=false offline=false runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 local_open=active local_close=idle
raster=false nav=false offline=true runtime_stopped=true

TAURI_EXECUTOR_PROBE OK material=1 pptx_preview=verified raster=false
nav=false offline=true runtime_stopped=true

TAURI_CONTROLLER_EXIT=0
```

Release:

```text
APPLICATION_PROBE OK instance=117771805618536449 revision=275 commands=194
deadlines=461 snapshots=275 cancelled=0 state_removed=true vinteo_checked=0
vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0
scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0
scene_unconfirmed=0
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory
media_device=not_required

APPLICATION_API_PROBE OK scenarios=37 instance=117771806130176001
restart_instance=117771806659969026 json_roundtrip=true start_show=accepted
navigation=next_previous event_gaps=453 secret_redacted=true shutdown=confirmed
startup_failure=debug_only

TAURI_SHELL_PROBE OK api=1 instance=117771806671175681 subscription=1 events=0
resync=false lifecycle=Stopped shutdown_confirmed=true
TAURI_EXECUTOR_PROBE OK material=1 pptx_preview=verified raster=true
nav=false offline=false runtime_stopped=true
TAURI_EXECUTOR_PROBE OK material=1 pptx_preview=verified raster=false
nav=false offline=true runtime_stopped=true
```

Release EXE:

```text
path:  target\release\presentator.exe
size:  97 505 792 bytes
sha256: 7B33D8236B4E96B1E413477E00D942E6EAE64BE5C98D2B7E634C42A59DBF8C7F
```

Frontend production build:

```text
dist/index.html                   0.41 kB
dist/assets/index-*.css          1.95 kB
dist/assets/index-*.js         233.24 kB / gzip 72.49 kB
```

Не запускались: `cargo test`, Clippy, audit, Fleet Lab, Vinteo smoke.

## 14. Оставшиеся ограничения и точные блокеры

1. **Физическая приёмка PENDING.** Headless probes, executor diagnostics и
   auto-close не заменяют проверку на реальных Agent, WebView2 interaction,
   мониторах, DPI и оборудовании.
2. **Fullscreen/monitor/TopMost policy StageHost.** Реализованы windowed operator
   windows. Для полноценного physical fullscreen нужен отдельный согласованный
   дизайн policy и полей PlatformEffect; сейчас это не выдаётся за готовое.
3. **Видео rejoin.** Повторное включение готовит материал заново и оставляет Ready
   без автозапуска; конкретная позиция playhead не восстанавливается.
4. **PDF thumbnails.** Комплект всех миниатюр заранее не вычисляется; используется
   существующий source fallback по требованию. Это корректный, но не предварительно
   прогретый путь.
5. **PPTX visual animation phase.** Известное отставание при быстрых Next отложено
   до №13.
6. **Physical Vinteo.** Headless Vinteo scenarios PASS; физический разговор
   PENDING.
7. **Non-Windows checks.** Application/Fleet/Vinteo non-Windows остаются PENDING по
   OpenSSL/toolchain, как и ранее.

Ни один из этих пунктов не переводится в №11 как скрытая техническая интеграция:
№11 — React GUI и визуальные требования владельца.

## 15. Физическая приёмка владельцем

1. Запуск Tauri Controller.
2. Добавление нового PPTX без кэша.
3. Появление миниатюр.
4. Центральное preview и переключение слайдов.
5. Работа без Agent.
6. Подключение двух Agent.
7. StartShow без выбора Agent.
8. Отключение одного Agent.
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
19. Shutdown.
20. Legacy fallback.

Физическая приёмка остаётся PENDING до проверки владельцем.

## 16. Handoff №11

Разработчик GUI работает преимущественно в `frontend/`:

1. `types.ts` уже содержит контракты; новые DTO добавлять только при изменении
   `presentator-api`.
2. `api.ts` — единственная точка IPC; не вызывать Tauri invoke напрямую из компонентов.
3. `store.ts` — основа подписки; не создавать второй polling/subscription loop.
4. StartShow принимает только `material_id`; участники выбираются Runtime.
5. OFF/ON Agent — только `set_agent_show_enabled`; не формировать Close/Open вручную.
6. Preview/thumbnail — только resource methods с identity из snapshot.
7. При `event_gap`/`resync_required` — полный snapshot resync.
8. Не показывать target slide как observed; использовать `current_slide`/`observed`.
9. Не выводить фиктивные локальные окна; локальный stage — explicit StartShow.
10. Физическую приёмку не заменять `npm run build` или headless probes.

Вне frontend в №11 не требуется: Fleet transport, COM, PDF renderer, video worker,
PreviewEngine, RasterPreparation, ParticipantSeed/ShowId/GroupId/SessionId/SHA-256.

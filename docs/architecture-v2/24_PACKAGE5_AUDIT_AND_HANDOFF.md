# 24. Пакет №5 — аудит владельцев и handoff №6

Статус: итоговый аудит №5 выполнен; физическая приёмка принята владельцем на
Controller и двух Agent. Известная анимационная фаза при быстрых Next отложена до №13.
Документ фиксирует фактические production routes, допустимую задолженность и
границы для структурной работы Kimi в №6. Новый Cargo Workspace здесь не
создаётся.

## 1. Карта прикладных владельцев

| Владелец | Production entrypoint | Commands / events | Result / snapshot | Платформенные зависимости | Остаточное ограничение |
|---|---|---|---|---|---|
| `RuntimeState` | `application::runtime::run_runtime` | `RuntimeInput` | `ApplicationSnapshot` | нет | composition root |
| `Scheduler` | тот же loop | `ScheduledTask` | deadlines | нет | интервалы подобраны эмпирически |
| `FleetService` | `FleetCommand::Attach` | `FleetEvent` | registry/generation | существующий WSS transport | receiver один |
| `AgentRegistry` | Fleet poll/commands | upsert/offline/activity | `FleetSnapshot.registry` | нет | read-only GUI snapshot |
| `ShowRuntime` | `AppCommand::Show` | `ShowCommand` | `ShowSnapshot`, `PlatformEffect` | ControllerHandle, recovery | Native/Raster adapters в GUI |
| `ShowCoordinator` | внутри ShowRuntime | NavigationPlan/OpenCommand | participant/retired state | нет | единственный координатор |
| `MaterialRuntime` | `AppCommand::Material` | `MaterialCommand` | `MaterialSnapshot` | file hashing/workers | платформенные preview engines |
| `EventService` (`material_runtime`) | `AppCommand::Event` | `EventCommand` | event list/snapshot | нет | часть material view |
| `RecoveryService` | `AppCommand::Recovery`, scheduler | RecoveryCommand | `RecoveryView`, durable file | файловый store | flush в shutdown |
| `PlaybackRuntime` | `AppCommand::Playback` | PlaybackCommand/LocalEngineObservation | `PlaybackSnapshot`, effects | operator adapter, COM/HWND | платформенные движки |
| `AudioService` | `AppCommand::Audio` | AudioCommand | `AudioSnapshot` | libmpv/player adapter | платформенный player |
| `SyncService` | `AppCommand::Sync` | SyncCommand | `SyncSnapshot` | существующий Fleet sync worker | transport не переписан |
| `PreviewService` | scheduler/commands | PreviewCommand | `PreviewSnapshot` | PreviewEngine/PDFium/image | texture ownership в GUI |
| `RasterService` | scheduler/commands | RasterCommand | `RasterSnapshot` | RasterPreparation/PNG export | GPU/texture adapter |
| `OfflineExportService` | `AppCommand::OfflineExport` | Export/Started/RasterReady/Progress/Finished/Cancel | `OfflineExportSnapshot` | ZIP/PNG workers | worker execution в adapter |
| `OfflineImportService` | Agent import path | start/poll/cancel | `OfflineImportSnapshot` | SharedCache | Agent Runtime отдельный |
| `VinteoService` | `AppCommand::Vinteo` | VinteoCommand | `VinteoSnapshot` | HTTP worker/DPAPI | физический Vinteo PENDING |
| `SceneService` | `AppCommand::Scene` | SceneCommand | `SceneSnapshot` | SceneTransport/ControllerHandle | окна/GPU в GUI |
| `OperationRegistry` | command handlers | operation id/finish | operation views | нет | bounded |
| `ShutdownBarrier` | `main.rs` | thread/flag/done | `ShutdownReport` | OS/process resources | физический timeout PENDING |

## 2. Фактические production workflows

- UI → `ApplicationHandle::submit(AppCommand)` → Runtime → owner → snapshot →
  `application_pump` → GUI adapter.
- Fleet → Transport receiver → `FleetCommand::Attach` → `FleetService::poll` →
  `ShowRuntime`/`SceneService`/`FleetService` → snapshot/effects.
- Show → `ShowCommand` → `ShowRuntime` → `ShowCoordinator` → plan/dispatch →
  `PlatformEffect` → GUI/platform adapter → `EffectResult` → Runtime.
- Playback → `PlaybackCommand`/`LocalEngineObservation` → `PlaybackRuntime` →
  effects → operator adapter.
- Preview/Raster/Offline → Runtime services планируют; существующие
  PreviewEngine/COM/PDFium/PNG/ZIP workers исполняют.
- Vinteo → `VinteoCommand` → `VinteoService` → HTTP worker events → snapshot.
- Scene → `SceneCommand` → `SceneService` → `SceneTransport::send_scene`/status →
  snapshot; `SceneTick` выполняет reconnect/elapsed.
- Shutdown → `begin_shutdown`/service shutdown → bounded waits → `ShutdownReport`
  → final snapshot.

## 3. Остаточные GUI-зависимости

### A. Допустимое визуальное состояние

Selection, dialogs, viewport, zoom, scroll, hover, egui rendering, operator
forms, Vinteo form, scene adapter `StageState.screen/timer`.

### B. Допустимые платформенные адаптеры

COM/PowerPoint, HWND/stage, TopMost/focus/monitor, GPU/textures, PDFium/Hayro,
libmpv/Media Foundation, preview/image workers, PNG export, ZIP worker,
Controller/Fleet WSS transport, Agent windows.

### C. Архитектурная задолженность (№6–9)

`App` types в legacy UI, `ui_fleet`/`ui_operator` размер, operator adapter,
часть платформенных полей в `StageState`, синхронные файловые операции,
transitional wrappers, размещение платформенных workers рядом с GUI.

### D. Блокирующие нарушения

В production routes не обнаружено двух authoritative владельцев, повторного
выполнения команд, вечного Pending без deadline или прикладных решений,
зависящих только от GUI repaint. Физические окна/сеть не проверены.

## 4. Готовность к Tauri/React

При замене egui Controller потребуется переписать/добавить только:

- Controller UI и Tauri commands/bridge;
- WebView2 integration и окно оператора;
- platform adapter wiring: effects/results, stage windows, video input;
- OOXML player adapter;
- визуализацию snapshot/forms (React).

Не требуется заново реализовывать Fleet, ShowCoordinator, MaterialService,
EventService, Recovery, Playback lifecycle/authority, Sync policy, Audio
lifecycle, Offline workflows, Vinteo и Scene management: они уже application
owners. В №6 следует выделить платформенные адаптеры из `main.rs`,
`ui_operator.rs`, `operator_runtime.rs`, `ppt.rs`, `stage.rs`, `render.rs`,
`preview.rs`, `video.rs`.

## 5. Handoff для Kimi (№6)

Текущая структура: один Rust binary crate, `src/application/*` — прикладные
владельцы, `src/fleet/*` — транспорт/протокол, `src/ui_*`/`main.rs` — egui и
window adapters, `src/pptx_analysis.rs`, `src/preview*`, `src/raster*` —
платформенные/вспомогательные workers.

Крупнейшие production-модули для структурного разбора: `src/ui_fleet.rs`,
`src/ui_operator.rs`, `src/main.rs`, `src/operator_runtime.rs`, `src/ppt.rs`,
`src/agent_show.rs`, `src/show_coordinator.rs`, `src/fleet/controller.rs`.

Предлагаемый порядок №6:

1. Зафиксировать границы platform adapters и effect result contracts.
2. Выделить window/stage/COM adapter из `main.rs`/`operator_runtime.rs`.
3. Выделить Fleet transport adapter, не меняя Protocol 4.
4. Переместить preview/video/audio platform workers в отдельные модули.
5. Только после стабильных границ решать вопрос Cargo Workspace/crates.

Опасные границы: единственный `ShowCoordinator`, Fleet session/HMAC/TLS,
durable recovery save, DPAPI/credentials, SHA-256/cache publication, Native/
Raster metadata, output windows/focus. Сохраняемые форматы: Fleet Protocol 4,
`.fleet` v2, `.presentatorpack` v1, recovery, cache, Vinteo config/DPAPI,
CLI/режимы и один `presentator.exe`. Скрипт Release:
`scripts/build_release.ps1`; vendored PDFium/libmpv не переписывать.

## 6. Итог аудита

- App больше не владеет authoritative RemoteScene/Vinteo lifecycle.
- GUI использует commands и read-only snapshots для Show, Fleet, Playback,
  Audio, Sync, Preview, Raster, Offline, Vinteo и Scene.
- Scheduler обслуживает прикладные deadlines без repaint.
- Оставшаяся задолженность категории C относится к №6–9, а не к текущему
  пакету.

## 7. Метрики пакета №5

Единая методика: `git ls-tree` по `src/**/*.rs`, строки считаются по blob;
test-only — пути `tests/`, `flow_tests/`, `regression_tests/`, `test_support/`,
`*_tests.rs`; App fields — поля `struct App` глубины 1 в `src/main.rs`.

| Метрика | 79cb293 (до №5) | ce38f5f (до №5.7) | №5.7 HEAD |
|---|---:|---:|---:|
| Rust-файлов | 163 | 191 | 191 |
| Production Rust lines | 102 958 | 126 559 | 127 420 |
| Test-only Rust lines | 28 014 | 28 158 | 28 158 |
| Application files | 0 | 28 | 28 |
| Application lines | 0 | 22 641 | 23 414 |
| Полей App | 57 | 63 | 63 |
| Прикладных владельцев | 0 (GUI) | 12 | 12 |
| GUI-dependent business ticks | многие | 0 authoritative | 0 authoritative |
| Прямые прикладные мутации из GUI | многие | 0 authoritative | 0 authoritative |

Bounded queues: Fleet forward 256 + backlog 512, Show pending effects,
Playback pending/retired, Audio terminal, Sync pending, Vinteo 256 events/tick,
Scene targets map, Offline terminal/progress. ShutdownReport содержит Show,
Playback, Audio, Sync, Preview, Raster, Offline, Vinteo, Scene и recovery/flush
outcomes; NeverStarted/Cancelled/StopPosted/Completed/Released/Unconfirmed
различаются, timeout не выдаётся за Released.
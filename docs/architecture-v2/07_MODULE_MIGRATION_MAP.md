# 07. Карта переноса модулей

Это карта назначения, а не инструкция переименовать всё одним коммитом. Запись
«split» означает сначала выделить указанные блоки, затем перенести. Все тестовые
файлы остаются до переноса их уникальных assertions. Пути назначения соответствуют
документу 06.

## 0. Фактически выполнено в пакетах №5/5.3

`src/application/` уже содержит `commands`, `events`, `fleet`, `snapshot`,
`operations`, `scheduler`, `runtime`, `recovery`, `materials`,
`material_runtime`, `material_snapshot`, `event_session` и переходный `legacy`.
`RecoveryService` владеет `ActiveShowStore` и сроками; `FleetService` — authoritative
`Receiver<FleetEvent>` и `AgentRegistry`; `MaterialService`/`EventService` —
авторитетным списком материалов и состоянием мероприятия. `ShowRuntime` получает
материал по `MaterialId`. `ui_fleet` читает snapshots и bounded `FleetForward`.
Preview/thumbnail workers, Raster export, COM, offline и операторские движки пока
остаются платформенными адаптерами GUI. Остальные строки карты ниже — **план**.
Подробности: [17_APPLICATION_SEPARATION.md](17_APPLICATION_SEPARATION.md),
[18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md),
[19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

## 1. Корень приложения, Classic и GUI

| Текущий файл / блок | Целевое расположение | Действие |
|---|---|---|
| `src/main.rs`: `main`, CLI, AppShell | `apps/desktop/src/main.rs` | Сохранить режимы/ShutdownBarrier; eframe/Tauri lifecycle проверить в №2 |
| `main.rs`: `App`, Session, Show, Ui, Net, PptState | `application`, `engines`, `legacy-ui` | Split выполняется: materials/event в `application`; `Session.items` — проекция; Classic/Ui/engines остаются |
| `main.rs`: PreviewHashJob/Verified/GroupSource | `application::preview` | Сохранить SHA и snapshot ownership; preview пока GUI/platform |
| `src/commands.rs`: act/apply, Classic show, list | `application::classic`, `application::catalog` | Список и event routes уже через MaterialCommand/EventCommand; Classic show остаётся |
| `commands.rs`: tick_ppt/focus/zoom | `application::classic_show` + `engines::powerpoint` | Сохранить локальную демонстрацию, не смешивать с operator A |
| `src/operator_runtime.rs`: generic lifecycle | `application::local_show` | Сохранить release/pending latest material для всех движков |
| `operator_runtime.rs`: OperatorPpt/suppression/HWND | `engines::powerpoint::legacy_operator`, затем удалить | DEFER_DELETE №17; общие generation правила вынести заранее |
| `operator_runtime.rs`: egui viewport/draw | `legacy-ui::operator_runtime_view` | Временный adapter; исчезает со старым Controller |
| `src/ui.rs` | `legacy-ui::{widgets,classic}` | Сохранить Classic; старые network окна разобрать в №3 |
| `src/ui_operator.rs` | `legacy-ui::operator` → `apps/controller-ui` | Бизнес-методы сначала в application; React не получает прямой Fleet |
| `src/ui_fleet.rs`: fleet_poll/start/dispatch/recovery | `application::{fleet_controller,show,recovery}` | Сохранить проверки сессий/операций, убрать egui |
| `ui_fleet.rs`: panels/security forms | `legacy-ui::fleet` → React | Только визуальное состояние и AppCommand |
| `src/ui_fleet_agent.rs`: AgentApp poll/connect/cache | `application::agent` | Независимый loop, events и jobs |
| `ui_fleet_agent.rs`: panels/update | `apps/agent-ui` | Сохранить egui Agent |
| `src/ui_player.rs`, `src/ui_preview.rs`, `src/ui_settings.rs`, `src/ui_vinteo.rs` | `legacy-ui::*` | Временно сохранить; Controller заменяется после соответствующих API |
| `src/ui_net.rs` | Нет | **Удалён в №3** вместе с объявлением из `main.rs`; вкладку «Сеть» не переносить |
| `src/theme.rs`, `src/dashboard.rs` | `legacy-ui`; дизайн-токены React отдельно | Не переносить egui Painter в TypeScript; визуальные контракты переписать |
| `src/stage.rs` | `apps/agent-ui::stage` + `application::stage` | Сохранить фон/TopMost/minimize/Escape; Win32 за platform port |
| `src/screen.rs`: Timer/LocalTime | `core::scene` | Монотонная логика отделена от отрисовки |
| `screen.rs`: draw_clock/draw_timer | `apps/agent-ui::scene` | egui drawing сохранить |

## 2. Fleet, сеть и хранение

| Текущий файл / блок | Целевое расположение | Действие |
|---|---|---|
| `src/fleet/protocol.rs` | `crates/fleet/src/protocol.rs` | KEEP Protocol 4; compatibility tests перенести |
| `src/fleet/controller.rs` | `crates/fleet/src/controller.rs` | KEEP sessions/WSS/control queues; GUI статусы удалить из API |
| `src/fleet/agent.rs` | `crates/fleet/src/agent.rs` | KEEP reconnect/cache/chairman; Windows diagnostics вынести |
| `src/fleet/sync.rs` | `crates/fleet/src/sync.rs` | Split scheduler и session IO; сохранить resume/rate/parallel |
| `src/fleet/transfer.rs`: chunks | `crates/fleet/src/transfer.rs` | Сохранить binary framing |
| `transfer.rs`: Cache/Incoming/VerifiedObject | `crates/storage/src/cache.rs` | Сохранить SHA/pin/partial/publish; убрать зависимость от `net` |
| `src/fleet/trust.rs` | `crates/fleet/src/trust.rs` + storage port | Сохранить HMAC/invites/pending; DPAPI через SecretStore |
| `src/fleet/tls.rs`, `auth.rs`, `enrollment.rs` | `crates/fleet/src/{tls,auth,enrollment}.rs` | KEEP `.fleet` 2, certificate pin и identity |
| `src/fleet/registry.rs` | `crates/fleet/src/registry.rs` | KEEP known/online/ready различие |
| `src/fleet/offline.rs` | `crates/fleet/src/offline.rs` | Pack v1/jobs сохранить; ExportUi перенести в application |
| `src/fleet/recovery.rs` | `crates/storage/src/recovery.rs` | DTO/durable store сохранить; mapping показа в application |
| `src/fleet/raster.rs` | `crates/fleet/src/raster.rs` | Сохранить manifest query/capability |
| `src/fleet/lab.rs` | `crates/fleet/src/lab.rs` + `platform-windows::jobs` + `apps/desktop::lab` | Сохранить CLI/lab; процессы/JOB за platform boundary |
| `src/fleet/config.rs` | `crates/storage/src/fleet_config.rs` | Секреты через порт; секционные записи сохранить |
| `src/fleet/mod.rs` | `crates/fleet/src/lib.rs` + `core::AppMode` + application state | Убрать `ControllerUi`/`AgentUi` из транспортного crate |
| `src/net.rs`: Cmd/StateMsg/DTO | `crates/core::compat` или `application::classic` | Сохранить Classic без старого transport; не использовать как новый API |
| `net.rs`: old WebSocket/upload | `legacy-ui::legacy_network`, затем DEFER_DELETE | Не смешивать с Fleet |
| `src/network.rs` | `legacy-ui::legacy_network` | DEFER_DELETE после выноса общих helpers |
| `src/config.rs` | `crates/storage/src/config.rs` | Сохранить совместимость JSON и atomic writer |
| `src/profile.rs`, `src/lockfile.rs` | `crates/storage/src/{profile,lockfile}.rs` | Максимально переносимые; named mutex в platform adapter |
| `src/registry.rs` | `crates/platform-windows/src/registry.rs` | Изолировать HKCU/PowerPoint diagnostics |

## 3. Материалы и движки

| Текущий файл / блок | Целевое расположение | Действие |
|---|---|---|
| `src/material.rs` | `crates/core/src/material.rs` | KEEP MaterialKind/ShowPosition/DisplayMode/navigation availability |
| `src/pptx_analysis.rs` | `crates/materials/src/pptx_analysis.rs` | KEEP без Windows/COM |
| `src/pptx_analysis_app.rs` | `crates/application/src/pptx_analysis.rs` | Worker scheduling/cache events; без egui |
| `src/preview.rs`: cache/queue/worker/decode | `crates/materials/src/preview.rs` | Разделить диск/RGBA и presentation; сохранить request identity |
| `preview.rs`: TextureHandle/LRU | `legacy-ui` или отдельный UI render adapter | Не переносить GPU типы в core |
| `src/preview_app.rs` | `crates/application/src/preview.rs` | Active material policy и snapshot lifecycle; projection разрешена, preview engine позже |
| `src/material_prep.rs` | `crates/materials/src/preparation.rs` + `application::material_prep` | Прикладная очередь/status уже в `material_runtime`; COM/PDF/video workers пока adapter |
| `src/thumbnails.rs` | `crates/materials/src/thumbnails.rs` + `storage::thumbnail_manifest` | Сохранить SHA identity и cleanup |
| `src/preview_temp.rs` | `crates/storage/src/preview_temp.rs` + platform file adapter | Сохранить reparse/ownership правила |
| `src/raster.rs` | `crates/materials/src/raster_preparation.rs` + `application::raster` | Сохранить profile/version/readiness; readiness observation идёт в MaterialService |
| `src/ppt.rs`: Host/bridge/COM | `crates/engines/src/powerpoint.rs` + `platform-windows::com` | Сохранить B/C, удалить A только после OOXML |
| `ppt.rs`: Win32/HWND/focus/Esc | `crates/platform-windows/src/{window,powerpoint}.rs` | Разделить Agent/Classic и operator-only |
| `src/agent_show.rs` | `crates/application/src/agent_show.rs` + engine registry | Командная машина и статусы отдельно от egui scene |
| `src/agent_pdf.rs`, `src/pdf_preview.rs` | `crates/engines/src/pdf/{runtime,preview}.rs` | Общий backend, разные presentation contracts |
| `src/render.rs` | `crates/engines/src/{pdf,image}.rs` + UI texture adapter | Сохранить PDFium/Hayro; убрать egui из render core |
| `src/agent_image.rs`, `src/background.rs` | `crates/engines/src/image.rs` + `application::scene` + Agent UI | Bounded decode общий; animated background сохранить |
| `src/agent_raster.rs` | `crates/engines/src/raster.rs` | KEEP pin/latest desired/actual shown; RGBA без egui |
| `src/video.rs`, `src/mpv.rs` | `crates/engines/src/video.rs` + `platform-windows::media` | Сохранить libmpv/MFPlay и z-order |
| `src/agent_video.rs` | `crates/engines/src/video_runtime.rs` | KEEP absolute operation/seek/mute state machine |
| `src/video_thumb.rs` | `crates/materials/src/video_thumb.rs` + platform media | Первый кадр без видимого окна/звука |
| `src/audio.rs`, `src/player.rs` | `crates/engines/src/audio.rs` + `application::player` | Сохранить локальный плеер, хотя удалённое аудио не добавлять |
| `src/pdfium_bundle.rs` | `crates/platform-windows/src/pdfium_bundle.rs` | Сохранить одно-EXE extract/SHA |

## 4. Vinteo и инфраструктура

| Текущий файл | Целевое расположение | Действие |
|---|---|---|
| `src/vinteo/client.rs`, `protocol.rs`, `wire.rs`, `models.rs` | `crates/vinteo/src/...` | KEEP HTTP/security/serde |
| `src/vinteo/worker.rs` | `crates/vinteo/src/worker.rs` | KEEP backoff/cancel/state machine |
| `src/vinteo/config.rs` | `crates/vinteo/src/config.rs` + storage | Сохранить настройки; секрет через порт |
| `src/vinteo/credentials.rs` | `crates/platform-windows/src/dpapi.rs` | Убрать обратную зависимость Fleet→Vinteo; base64 консолидировать |
| `src/vinteo/mod.rs`: API/state | `crates/vinteo/src/lib.rs` | Сохранить независимый worker API |
| `vinteo/mod.rs`: `impl App` | `crates/application/src/vinteo.rs` | AppCommand/AppEvent вместо egui poll |
| `src/vinteo/mock.rs` | `crates/vinteo/src/mock.rs` под cfg(test) или test_support | KEEP deterministic fake |
| `src/journal.rs` | `crates/diagnostics/src/journal.rs` | Logging trait + sink, не глобальный GUI callback |
| `src/health.rs` | `crates/diagnostics/src/health.rs` + `platform-windows::health` | Модель/assessment отдельно от sampler |
| `src/watchdog.rs` | `apps/desktop/src/watchdog.rs` + `platform-windows::{process,registry}` | Сохранить CLI; старый автозапуск разобрать отдельно |

## 5. Тесты

| Текущий файл | Целевое расположение | Класс |
|---|---|---|
| `src/commands_flow_tests.rs` | `tests/{classic,application,storage,fleet}` | Split/REWRITE; 279 тестов не переносить одним файлом |
| `src/show_coordinator.rs` inline tests | `crates/application/src/show/*tests` + `tests/{navigation,restore,media}` | KEEP/PARAMETERIZE |
| `src/agent_show.rs`, `operator_runtime.rs`, `ui_operator.rs` inline tests | Соответствующие application/engine tests | Split PPT A от общего lifecycle; DEFER только A |
| `src/ppt.rs` inline tests | `crates/engines` tests + `tests/platform` | KEEP B/C/D, DEFER A |
| `src/ppt_flow_tests.rs` | `tests/integration/powerpoint_host.rs` | KEEP/PARAMETERIZE generic Host |
| `src/ppt_stage12_native_tests.rs` | `tests/native-windows/powerpoint.rs` | KEEP Native/preview/Raster; явный opt-in |
| `src/fleet/tests.rs`, `presentation_tests.rs` | `tests/fleet`, `tests/integration` | KEEP; общие Sandbox helpers |
| `src/vinteo/tests.rs`, `http_tests.rs` | `tests/vinteo` | KEEP/REWRITE App-specific |
| `src/net_loopback_tests.rs`, `src/tests.rs`, `net.rs` tests | `tests/legacy-network` | DEFER_DELETE вместе с transport |
| `src/regression_tests.rs` | Тематические `tests/*` | Разобрать по инвариантам, не удалять по возрасту |
| `src/{audio,commands,net,player,video}_flow_tests.rs` | `tests/{audio,classic,legacy-network,player,video}` | Перенос по реальному содержимому |
| `src/video_stage12_native_tests.rs` | `tests/native-windows/video.rs` | KEEP native |
| Остальные inline tests | Рядом с новым модулем или публичный `tests/<domain>` | KEEP/REWRITE по таблице документа 04 |

## 6. Сборка, скрипты, документы

| Текущее | Целевое | Действие |
|---|---|---|
| Корневой `Cargo.toml`/lock | Workspace root | Изменяется только в №7; до этого не создавать параллельный манифест |
| `build.rs` | `apps/desktop/build.rs` | Windows icon/version; PDFium rules сохранить |
| `scripts/build_release.ps1`, `prepare_pdfium.ps1` | `scripts/` | Обновить пути после Workspace; не требовать Tauri bundler |
| Текущие test/lab scripts | `scripts/` по доменам | Сохранить полезные native runners; старые stage runners разобрать в №4 |
| `assets/`, `vendor/` | Без смены назначения | Пути include_bytes обновить при переносе; лицензии сохранить |
| `docs/design`, `docs/history`, `docs/testing` | Без изменения | Исторические документы не удалять |
| `PROJECT.md`, `AGENTS.md`, `docs/README.md` | Корень/docs | Всегда содержат текущий Architecture v2 status и ссылки |

Карта покрывает все 91 текущих Rust-файлов: каждый либо назван отдельно, либо входит
в явно перечисленную группу/шаблон последнего раздела. Ни один файл не должен
исчезнуть из переноса только потому, что не попал в TOP-30.


## 5.5. Отделение движков и Operator authority

Пакет №5.5 добавил `application/playback.rs`: EngineKind/capabilities,
PlaybackAuthority, TargetOrigin, generation, desired/observed position и
bounded NativeAction sequence. Operator остаётся владельцем desired position,
пока управление явно не передано Chairman или Recovery. Платформенные
adapter'ы (COM/HWND, PDFium, mpv/MFPlay, GPU, preview workers) не переносились.
Полный жизненный цикл OperatorRuntime остаётся adapter'ом egui до пакета №5.6.
HEAD кода: `e321afd`.


## 5.6.1. Application-owned playback lifecycle

Пакет №5.6.1 завершил перенос прикладного жизненного цикла локального движка
из egui App в Application Runtime.

| Было | Стало |
|---|---|
| `operator_runtime_tick` решал `group_changed`/`no_active_group` и вызывал open/close | `PlaybackRuntime::tick` сравнивает `ShowSnapshot` с текущей identity и отправляет `LocalOpen`/`LocalClose` |
| `operator_runtime_open_current`/`close_material` вызывались из GUI | production-вызовов 0; методы сохранены только как `#[cfg(test)]` |
| `operator_runtime_open_material_now` сам назначал generation | `PlaybackRuntime` назначает generation; adapter подтверждает `PendingOpen.generation` |
| standalone показ открывался GUI | `PlaybackCommand::OpenStandalone` → runtime → effect |
| Close A мог конкурировать с Open B | runtime сохраняет pending B и открывает его только после `Idle` A |
| timeout считался завершением | `Unconfirmed`; отправка Close не равна освобождению |

Код HEAD: `8889562`. Полные маршруты и ограничения:
[20_ENGINE_OPERATOR_SEPARATION.md](20_ENGINE_OPERATOR_SEPARATION.md).

Остаются платформенными: COM/HWND/PDF/video/image/GPU, PreviewEngine и
thumbnail workers, Raster export, Fleet sync handle/audio, offline import/export.
Standalone NativeAction и локальный video transport всё ещё идут через
`OperatorRuntime`; групповые команды уже используют `ShowRuntime`/effects.


## 5.6.2. Playback stabilization, Audio и единый desired set

- `PlaybackRuntime` исправил terminal Close/Open delivery, ReopenCurrent,
  CloseCurrent suppression, backpressure и stale LocalOpen cancellation.
- `PlaybackCommand::Step`/`VideoControl` заменили прямые standalone GUI-вызовы.
- `src/application/audio.rs` владеет audio playlist/policy; `audio.rs`
  остаётся libmpv-адаптером.
- `MaterialRuntime` публикует единственный `SyncMaterials` с материалами
  `i:` и аудио `a:`; GUI больше не вызывает `sync.set_materials`.
- PreviewEngine, Vinteo lifecycle и Offline jobs остаются GUI/platform;
  точные маршруты: [21_REMAINING_SERVICES_SEPARATION.md](21_REMAINING_SERVICES_SEPARATION.md).

HEAD кода: `bb5d578`.

## Стейт №5.7 (итоговый аудит)

Пакет №5 технически завершён: прикладные владельцы RuntimeState, ShowRuntime,
PlaybackRuntime, AudioService, SyncService, PreviewService, RasterService,
OfflineExportService, VinteoService и SceneService проверены по production
routes. GUI использует commands и read-only snapshots; SceneService исправлен
для closing-групп, per-target сцен, точной session/operation correlation и
bounded Applied deadline; Vinteo получил command validation, mode guard,
stale-generation probe и разделённый shutdown. Offline получил generation-aware
cancel, нормализацию destination и Raster orchestration state; terminal
Finished повторяется bounded. Физическая приёмка и Release probe описаны в
`23_PACKAGE5_ACCEPTANCE.md`; карта владельцев и handoff №6 — в
`24_PACKAGE5_AUDIT_AND_HANDOFF.md`. Физические окна, сеть, COM/GPU и Vinteo
остаются PENDING до проверки владельцем.
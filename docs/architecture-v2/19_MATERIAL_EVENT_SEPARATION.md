# 19. Материалы и мероприятия: прикладной владелец

Статус: **пакет №5.4 выполнен в границах текущего среза.** Авторитетный список
материалов и состояние мероприятия принадлежат Application Runtime. Существующий
egui Controller читает `MaterialSnapshot`/`EventSnapshot`, отправляет
`AppCommand::Material`/`AppCommand::Event` и исполняет только платформенные
эффекты подготовки, identity, Raster и Fleet sync. Полный перенос preview,
thumbnail/COM workers, offline и Tauri/React — следующие пакеты.

Исходный HEAD: `4b74722b96a824d235f857eda5d9de77c0f07564`.
Итоговый HEAD кода: `334c329`.

## 1. Владельцы состояния

| Состояние | Владелец после №5.4 | GUI |
|---|---|---|
| Порядок материалов, `MaterialId`, имя, путь, kind | `application::materials::MaterialService` | проекция `Session.items` |
| SHA-256, размер, preparation generation | `MaterialService` + `MaterialRuntime` | hash worker возвращает observation |
| Состояние подготовки, Native readiness | `MaterialRuntime`/`MaterialSnapshot` | отображает status |
| Raster readiness/progress | `MaterialService` + существующий `RasterPreparation` | передаёт readiness effect/результат |
| Transfer state/progress | `MaterialService` из `fleet::sync::Snapshot` | отображает status |
| Мероприятие: путь, dirty, saved revision, open/save state | `application::event_session::EventService` | file dialogs и status |
| Активный материал | `MaterialService` (Start/Close Show, local SetActive) | selection/preview остаются визуальными |
| Preview textures, COM, HWND, viewport, scroll, hover | GUI/platform | не входят в snapshots |
| SharedCache, transfer workers, sync Handle | существующие Fleet/storage | не дублируются |

`Session.items` больше не источник истины. Это read-only проекция
`MaterialSnapshot`, обновляемая в `application_pump`. Единственная production
запись `Session.items` — замена проекции (`application::legacy`); production
операции списка идут через `MaterialCommand`.

## 2. Материалы и мероприятие

`MaterialService` хранит `MaterialRecord` с монотонным `MaterialId`, order,
метаданными и generation подготовки. `MaterialRuntime` владеет:

- очередью подготовки (не более 4 одновременных platform effects; разные типы
  не блокируют друг друга);
- generation `PreparationFinished`: поздний результат удалённого/отменённого
  материала игнорируется;
- identity generation: старый hash result не применяется после retry/removal;
- terminal `SyncMaterials` для Fleet adapter;
- `MaterialTick` (250 мс): autosave, повторная публикация effects при занятой
  очереди, обработка terminal results без GUI frame.

`EventService` читает/пишет существующий `list_<port>.json` (fallback
`list.json`) без изменения формата. Запись атомарная через `.json.tmp`.
`dirty` выставляется только структурными изменениями (add/remove/rename/reorder/
repeat/clear). Ошибка загрузки не очищает текущий список. `EventCommand::Save`
с необязательным путём используется как Save As; `New`/`Close` очищают
прикладное состояние.

## 3. Команды

Реализованы `AppCommand::Material`:

`AddMaterials`, `RemoveMaterial`, `RenameMaterial`, `MoveMaterial`,
`SetRepeat`, `PrepareMaterial`, `RetryPreparation`, `CancelPreparation`,
`PreparationFinished`, `IdentityReady`, `IdentityObserved`, `IdentityFailed`,
`UpdatePages`, `UpdateRasterReadiness`, `UpdateTransferState`,
`SetActiveMaterial`, `ClearMaterials`.

И `AppCommand::Event`:

`Load`, `Save` (Save As через путь), `New`, `Close`.

GUI передаёт намерение и не изменяет авторитетный список. Длительная подготовка
имеет `CommandId`/`MaterialId`/preparation generation; terminal result содержит
identity generation. `Accepted` означает принятие команды, а не готовность
материала.

## 4. ShowRuntime и readiness

`ShowCommand::Start` принимает `material_id`, а runtime сам разрешает
`FileMeta`, SHA-256, kind и `pages` из `MaterialService`. GUI-копия метаданных
больше не является источником для Open. Recovery hint использует source/pages
материала из runtime; recovery asset lookups, требующие GUI-платформы, остаются
адаптером.

Перед dispatch Start проверяются наличие материала, `Ready` и подтверждённый
SHA-256. Raster Open получает authoritative slide count. Проверка готовности
конкретного Agent к Native/Raster по-прежнему использует Fleet sync snapshot и
остаётся GUI preflight; это не второй список материалов.

## 5. Подготовка, кэш и Fleet sync

`MaterialEffect::PrepareMaterial`/`HashMaterial` исполняются существующими
render/preview workers. `SyncMaterials` — только adapter effect для существующего
`fleet::sync::Handle`; transfer workers, resume, pinning, SHA validation и
SharedCache не переписывались. `fleet_publish_materials` теперь строит желаемый
набор из `MaterialSnapshot`, а не из GUI-списка.

Fleet snapshot передаёт в MaterialService только observations:
`IdentityObserved`, `UpdateTransferState`. Это не создаёт второй кэш и не
запускает передачу из GUI. Selective Sync и его ограничения сохранены.

Thumbnail/preview подготовка (`material_prep.rs`, `preview*`, `raster.rs`)
остаётся платформенным adapter'ом. Runtime владеет её прикладным статусом и
identity, но COM/PDFium/GPU workers по-прежнему требуют UI event loop; это
явное ограничение, а не заявление о полном headless-движке.

## 6. Pending Start и shutdown

- Terminal `ShowAccepted` содержит `revision` опубликованного snapshot. Journal
  записывается после публикации, GUI ждёт revision и не считает Start устаревшим
  из-за старого snapshot.
- `cancel_command` позволяет отменить ещё не применённую Pending Start до
  авторитетного `Close`; после Close поздний Start не открывает материал.
- `ShutdownReport.material_save_error` сохраняет ошибку финального сохранения
  материалов. Остановка workers и ShutdownBarrier не заменяются успешным
  `Accepted`.

## 7. Метрики относительно `4b74722`

| Метрика | До | После |
|---|---:|---:|
| Строки рабочего Rust-кода (git, без target/vendor) | 108 771 | 111 604 |
| Строки тестового Rust-кода | 30 003 | 30 008 |
| Rust-файлы (рабочие / тестовые) | 105 / 77 | 109 / 77 |
| `src/application` (файлы / строки) | 15 / 8 132 | 19 / 10 550 |
| Поля `App` | 55 | 61 |
| Авторитетные прямые мутации списка материалов из GUI | 15 | **0** |
| Прикладные material tick/commands в GUI | 0 | 2 adapter ticks + commands |
| GUI-dependent readiness observations | несколько | 2 (`sync` readiness/transfer) |
| GUI-dependent recovery source lookups | несколько | source/pages предпочитаются из MaterialSnapshot |

Остающиеся вхождения `session.items.push/iter_mut` находятся в
`#[cfg(test)]` legacy helper'ах/тестах и в `Out::Prepared` test fallback; production
путь их не использует. Проекция списка (`session.items = ...`) не является
второй моделью.

## 8. Проверки

Выполнено: `cargo check`, `cargo check --all-targets`,
`cargo check --all-targets --features stage761-test-driver`, debug/release
`--application-probe`, `git diff --check`, `scan_ui_symbols.py`.

Probe проверяет production MaterialService/EventService: создание мероприятия,
несколько типов материалов, стабильные MaterialId, reorder/rename, preparation
result/error/cancel/retry/поздний result, SHA/transfer/Raster observations,
autosave без GUI repaint, сохранение/повторное открытие list JSON,
несовместимость повреждённого файла с текущим списком, StartShow по
`material_id`, active material, Pending Start cancellation/Close, snapshot
revision, существующий Show lifecycle и shutdown report.

Debug probe: `APPLICATION_PROBE OK ... revision=60 commands=51 deadlines=30
snapshots=60 cancelled=256 state_removed=true`. Release probe:
`APPLICATION_PROBE OK ... revision=52 commands=47 deadlines=13 snapshots=52
cancelled=0 state_removed=true`.

Release EXE: `target/release/presentator.exe`, **83 135 488 байт**, SHA-256
`E92B5ECDD3A77FE90E0D0AC378C2DA0C8C6272249A741D5B5F137212B741B972`.

Не выполнялись: `cargo test`, `cargo test --list`, Clippy, `cargo audit`,
Fleet Lab, Vinteo smoke. Физическая приёмка PowerPoint/Fleet, WSS/TLS, нескольких
Agent, DPI/мультимонитора и длительной нагрузки — **PENDING**.

## 9. Платформенные зависимости, оставшиеся сознательно

- UI-thread workers: COM/PowerPoint, PDFium/Hayro preview, Raster export,
  thumbnail generation и часть file dialogs.
- `fleet::sync::Handle` и transfer workers остаются в Fleet/GUI adapter;
  runtime владеет desired set и observations, но не переписывает transport.
- `preview_selected`, scroll/hover, textures и selection — визуальное состояние.
- Offline `.presentatorpack` v1 exporter/importer не переписан; GUI по-прежнему
  выбирает файлы и показывает progress, material preparation использует
  существующий pipeline. Полное отделение offline lifecycle — №5.6.
- `CRITICAL_OVERFLOW` остаётся process-global.


## 10. Пакет №5.5 — preparation hardening

`MaterialRuntime` освобождает зависший preparation slot по deadline 120 с и
выдаёт явный статус неизвестного результата. `IdentityObserved` содержит
`hash_generation` и не восстанавливает SHA-256 предыдущей подготовки после
Retry. Legacy result queue ограничена, коалесцирует observation одного
MaterialId+вида и не перезапускает worker. Preview/thumbnail orchestration
остаётся платформенной; второй cache не создавался. Fleet material
publication всё ещё имеет два маршрута из-за audio tracks; объединение
отложено до №5.6 без изменения transport.


## 11. FIX №5.5.1 — доставка terminal results

Application Runtime получил отдельный резервный канал material results
(`MATERIAL_RESULT_CAPACITY = 128`), который не конкурирует с GUI-командами.
Legacy adapter использует его первым; при заполнении сохраняются bounded
coalescing и deadline 120 с. `MaterialRecord.prep_terminal_generation`
запрещает повторное применение одного terminal result. `IdentityObserved`
привязывается к generation, зафиксированной в момент запуска sync-набора.
Worker повторно не запускается, GUI не блокируется.


## 12. Пакет №5.6.1 — terminal results и sync generation

Material result contract усилен без изменения форматов:

- legacy coalescing использует `MaterialId + вид + generation`; результат
  старого поколения не заменяет новый;
- terminal preparation/identity results имеют резерв 32 записи и не
  вытесняются progress/transfer-обновлениями;
- при исчерпании hard cap фиксируется явная ошибка доставки с id/видом/
  generation в журнале; очередь остаётся bounded;
- fallback-канал Application Runtime на 128 записей сохранён, worker повторно
  не запускается;
- `MaterialEffect::SyncMaterials` публикует generation вместе с набором и
  обновляет `sync_material_generations` тем же effect; GUI заполняет только
  отсутствующие ключи;
- Retry/замена файла публикует новый набор, старый sync/hash result
  отвергается; окончательное объединение Fleet material publication, audio и
  sync handle — №5.6.2.

Подготовка активного материала получает приоритет над фоновой FIFO-очередью.
Readiness/transfer строки Agent и PreviewEngine остаются GUI/platform
наблюдениями, но не дают GUI права открывать/закрывать движок.


## 13. Пакет №5.6.2 — audio и единый SyncMaterials

Application Runtime теперь владеет audio playlist/policy (`AudioService`) и
публикует единый material+audio desired set. `MaterialEffect::SyncMaterials`
содержит `i:` материалы с generation и `a:` аудио; `RepublishSync`
восстанавливает набор после старта sync handle.

`fleet_publish_materials` больше не является вторым публикатором: GUI только
наблюдает sync snapshot и передаёт IdentityObserved/UpdateTransferState в
MaterialService. Terminal material results, generation-aware coalescing и
bounded fallback сохранены.

Sync handle, transfer scheduling/readiness и Vinteo/Offline jobs остаются
внешними адаптерами; см. документ 21.

## 14. Пакет №5.6.3 — result identity и application-owned readiness

`MaterialEffect::SyncMaterials` и GUI-публикатор удалены. Единственный desired
set композирует `MaterialRuntime::desired_sync_sources`, а применяет
`application::sync::SyncService` в потоке Application Runtime. GUI не вызывает
`sync.set_materials` и не передаёт IdentityObserved/UpdateTransferState из
sync snapshot.

Hash/sync correlation:

- generation фиксируется в момент создания hash/sync request;
- sync worker хранит generation источника в `MaterialStatus.generation`, а
  внутренний `hash_token` инвалидирует поздний результат Retry;
- повторная публикация того же пути с новой generation сбрасывает прежний SHA
  и запускает новый hash;
- `SyncService` публикует `IdentityObserved`/`UpdateAgentReadiness` только при
  совпадении поколения worker'а и desired set;
- `MaterialView.agent_ready` — единственный production-источник per-Agent
  готовности; GUI launch/recovery/transition читают его из runtime snapshot.

Audio остаётся частью того же desired set; удаление трека и изменение списка
материалов публикуются одним полным набором. Terminal results материалов,
generation-aware coalescing и bounded fallback сохранены.

## 15. Пакет №5.6.4 — Preview/Raster/Offline

Application Runtime получил `PreviewService`, `RasterService`,
`OfflineExportService`. GUI больше не определяет preview target/priority,
Raster request и план offline export; он читает соответствующие snapshots и
исполняет платформенные worker'ы. `OfflineImportService` является независимым
прикладным компонентом Agent и использует переданный SharedCache.

Подробности: [22_PREVIEW_RASTER_OFFLINE_SEPARATION.md](22_PREVIEW_RASTER_OFFLINE_SEPARATION.md).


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
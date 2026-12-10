# 21. Оставшиеся прикладные службы после №5.7

Статус: **пакет №5 технически завершён; физическая приёмка PENDING.**
PlaybackRuntime, Audio, Sync, Preview/Raster/Offline, Vinteo и сцены показа
имеют application-владельцев. Платформенные окна, текстуры и Win32 остаются
адаптерами.

Ветка: `v3.2`.

- Исходный HEAD №5.7: `ce38f5ff6e1480daae685888e5b7ff8ea47f02ed`.
- HEAD кода №5.7: `2840d03bca625718f4484d1c34f94acc9d8293dc`.
- Не начинались: №6, Cargo Workspace, Tauri, React, production OOXML.
- Не менялись: Fleet Protocol 4, `.fleet` v2, `.presentatorpack` v1, recovery,
  credentials, кэш, внешний вид GUI, vendored OOXML.
- Новые итоговые документы: `23_PACKAGE5_ACCEPTANCE.md`,
  `24_PACKAGE5_AUDIT_AND_HANDOFF.md`.

## 1. Исправления PlaybackRuntime

### 1.1. Terminal Close больше не зависит от ветки tick

`operator_runtime_poll_release` при `ReleasePoll::Confirmed` и
`ReleasePoll::Failed` формирует `LocalEngineObservation` из сохранённых
`generation/group_id/SHA/kind` **до** очистки closing. Наблюдение попадает в
ограниченную очередь `pending_engine_observations` (8) и доставляется через
`try_submit_material_result`; при `runtime_busy` повторяется на следующем tick.
Периодический `publish_engine_state` дополнительно вызывается в начале
`operator_runtime_tick`, поэтому Disabled/Closing/standalone/отсутствие
Fleet-группы не скрывают OpenCompleted/OpenFailed/CloseCompleted/CloseFailed.

Отправка Close не считается освобождением. Платформенный `Closed`/`ReleasePoll`
остаётся единственным подтверждением, а timeout даёт `Unconfirmed`.

### 1.2. ReopenCurrent и CloseCurrent

- `ReopenCurrent` сохраняет standalone intent до очистки и повторно
  использует его; повторное открытие после ошибки/потери окна снова проходит
  через application lifecycle.
- `CloseCurrent` запоминает `OpenSuppression` для текущей identity. Пока
  группа остаётся активной, tick не открывает тот же материал самопроизвольно.
  Новый OpenStandalone, ReopenCurrent или SetEnabled(true) снимают suppression.
- `SetEnabled(false)` закрывает движок; `SetEnabled(true)` разрешает открыть
  авторитетный материал снова.
- Закрытие только локального окна не завершает ActiveShow: suppress относится к
  локальной identity, а не к существованию группы.

### 1.3. Backpressure

- `LocalOpen` при заполненной очереди effects возвращается в `pending_open` с
  уже назначенной generation и повторяется позже.
- `LocalClose` при `Full` возвращает current без ложного закрытия; следующий
  tick повторяет Close, потому что pending B уже существует.
- `Disconnected` даёт явный `Failed`/`Unconfirmed`, не фиктивное
  подтверждение.
- `ensure_open` при уже существующем pending B и всё ещё открытом A повторно
  инициирует Close A.
- Предел pending effects остаётся bounded.

### 1.4. Устаревший LocalOpen

Application Runtime ведёт bounded `CancelledEffectSet`. При замене/закрытии
поколения `PlaybackRuntime` отменяет его незавершённый `LocalOpen`; adapter
проверяет `take_effect_cancelled(id)` **до** внешней операции. Поздний
completion удалённого effect игнорируется. `complete_effect` проверяет
generation до удаления pending record.

### 1.5. Standalone engine commands

Добавлены `PlaybackCommand::Step { Next/Previous }` и
`PlaybackCommand::VideoControl`. Production-маршрут:

`GUI intent → PlaybackCommand → PlatformEffect::LocalStep/LocalVideoControl →
OperatorRuntime adapter → effect result → ApplicationSnapshot`.

`Step` для PowerPoint вызывает NativeAction, для PDF/Image — обычную
навигацию. Старые прямые GUI-вызовы `operator_runtime_native_action` и
`operator_runtime_video_control` в standalone-маршрутах заменены. Групповое
управление остаётся у `ShowRuntime`; второго группового маршрута нет.

### 1.6. Shutdown

`PlaybackShutdownReport` и `AudioShutdownReport` входят в общий
`ShutdownReport`: active/closing retired, cancelled pending opens/effects,
подтверждённые retired, unconfirmed/error, audio tracks и stop posted.
Отправка Stop/Close не выдаётся за физическое освобождение.

## 2. Audio owner

Добавлен `src/application/audio.rs`. `AudioService` внутри Runtime владеет
единственным `player::Player`:

- списком и порядком треков;
- активным main/insert треком;
- Playing/Paused/Stopping/Stopped;
- repeat/list mode, volume, position/duration, ошибками;
- pending/terminal событиями аудиодвижка через канал наблюдений.

`audio::Audio`/libmpv остаётся платформенным движком. GUI получает
`ApplicationSnapshot.audio` и отправляет `AppCommand::Audio`. Production
`App.player.engine` удалён; test-only legacy объект сохранён только под
`cfg(test)` для существующих тестов.

Сохранены: `audio_<port>.json`, атомарная запись, ленивый запуск audio engine,
insert/resume, repeat, удаление только файлов внутри `work_dir`. События
доставляются в Runtime, а не через egui `Out::Audio`.

## 3. Единый Fleet desired set

`MaterialRuntime` теперь публикует один `SyncMaterials`, содержащий:

- материалы `i:<MaterialId>` с `hash_generation`;
- аудио `a:<TrackId>` из application-owned `AudioService`.

GUI `fleet_publish_materials` больше не вызывает `sync.set_materials`; он
только переносит sync snapshot в MaterialService. После старта/перезапуска
sync handle Runtime получает `MaterialCommand::RepublishSync` и публикует
полный набор заново. Generation фиксируется тем же effect, который публикует
набор; поздний результат старого поколения не получает generation нового.

Ключи, SHA-256, Selective Sync, pinning, resume, SharedCache и Protocol 4 не
изменялись. Sync handle, transfer workers и per-Agent readiness остаются
GUI-owned; это следующая граница, не выданная за перенесённую.

## 4. Preview

Уже принадлежит Application Runtime:

- активный материал группы и `ShowSnapshot.target_slide/target_click`;
- standalone target через `PlaybackSnapshot`;
- MaterialService identity/native/raster readiness;
- active-material priority для native preparation.

Остаётся GUI/platform:

- `PreviewEngine` (cache, queue, request priority, generation, COM/PDF/image
  dispatch, TextureHandle);
- viewport, zoom, scroll, hover, visible thumbnail range;
- `ThumbnailPrep`, `RasterPreparation`, actual PNG/JPEG export.

Это исполнение и визуальный ввод, а не второй application lifecycle.
Application не публикует TextureHandle и не создаёт второй PreviewCache.
Полный перенос queue/priority в Runtime не выполнен; причина — очередь
неразрывно использует платформенные COM/PDF/image workers и egui textures.

## 5. Vinteo — перенесён в №5.6.5A

Владелец lifecycle: `application::vinteo::VinteoService` в существующем
Application Runtime. Сервис владеет cfg/cfg_path, сессионным секретом,
generation, requested/diagnostic, worker handle/rx, availability/auth/call,
freshness/params, pending и unresolved по origin, op_seq, reconnect, active
device key, closing workers, favorites, status/error и shutdown lifecycle.
Платформенный транспорт не переписывался: `vinteo::spawn`,
`vinteo::worker::run`, HTTP API 2.9.7.1/ГТ2-1080, DPAPI и формат credentials
сохранены.

GUI `VinteoState` содержит только черновик формы, password_input, dial_edit,
fav_edit, локальное уведомление и read-only проекцию `VinteoSnapshot`; поля
`App.vinteo` больше не являются вторым изменяемым состоянием. Production GUI
отправляет `AppCommand::Vinteo(VinteoCommand)`: Connect,
ConnectWithPassword, Disconnect, CheckOnce, Call, HangUp, Acknowledge,
SetEnabled, ApplyConfig, SetProtocol, SaveFavorite, RemoveFavorite,
ClearCredentials. Пароль передаётся только в приватном `VinteoPassword`;
Debug, snapshot, журнал команд, события и ошибки не содержат ни открытого
пароля, ни DPAPI-blob.

`ScheduledTask::VinteoTick` обслуживает события worker'а, сроки и reconnect
независимо от egui repaint. `poll_vinteo`/`vinteo_sync` остались только
тестовыми путями и не вызываются из production update. Сохранены: отсутствие
автоподключения при старте, отсутствие HangUp при Disconnect/shutdown,
отсутствие автоматического повтора неоднозначных Call/HangUp, сброс
credentials/pending при смене устройства, origin-aware unresolved,
generation/operation id, freshness/reconciliation и разовая диагностика без
постоянного опроса. Shutdown различает NeverStarted, Running, StopPending,
ConfirmedStopped и Unconfirmed; stop-posted и потеря receiver не считаются
подтверждением освобождения.

Unit-тесты подготавливают состояние через runtime-поток
(`App::vinteo_test`), а не через второй VinteoState. Probe использует
production `VinteoService` с `MockApi`: проверено 19 сценариев, stale
generation помечен PENDING; физическая проверка Vinteo остаётся PENDING.

## 5A. Сцены показа — перенесены в №5.6.5B

Владелец прикладного состояния сцен — `application::scene::SceneService` в
существующем Application Runtime. Он хранит desired `SceneState`, зафиксированный
набор Agent, per-Agent desired/confirmed/pending/locally_closed/error, revision,
operation_id/session_id, reconnect deadlines, локальный экран и таймер.
`RemoteScene` больше не находится в `App`; GUI получает read-only
`ApplicationSnapshot.scene` (`SceneSnapshot`) и отправляет `AppCommand::Scene`.

Команды: `Show { Background/Clock/Timer }`, `Close`, `SetLocal`, `SetTimer`,
`RunTimer`, `ResetTimer`. Production GUI не вызывает `send_scene` напрямую.
Закрытие материала и переключение сцены выполняет Runtime: scope фиксируется до
`ShowCommand::Close`, Close идёт первым, Rejected Close не запускает Scene,
Accepted/Pending сохраняют адресное намерение. `SceneMaterialStarted` больше не
меняет `RemoteScene` в legacy GUI: SceneService обрабатывает результат Start и
снимает сцену только с участников нового материала. `FleetEvent::SceneStatus`
обрабатывается в Runtime до GUI forwarding; проверяются Agent, session,
operation/revision, scope, Accepted/Applied и локальное закрытие operation_id=0.

Reconnect reconciliation и таймер обслуживает `ScheduledTask::SceneTick`
независимо от egui repaint. Совпадающее фактическое состояние не отправляется
повторно; работающий таймер не требует секундной рассылки; пауза/возобновление
и elapsed восстанавливаются по существующему `screen::Timer`. `StageState.screen`
и `StageState.timer` — adapter-проекция, а не второй authoritative timer.
Preview/Controller Window/COM/Win32, фоновая текстура, GPU, TopMost, монитор,
курсор и Escape остаются платформенными. Classic и Agent local path сохранены.

Shutdown не отправляет дополнительные Scene-команды. `SceneShutdownReport`
фиксирует remote/targets/pending/locally_closed/message; отправленная команда не
считается применённой. Probe использует production commands/service и recording
transport: 24 сценария проверены, `13_pending_close` и `14_rejected_close`
остаются PENDING, физическая приёмка окон/сети — №5.7.

## 6. Offline — не перенесён

Controller export lifecycle остаётся в `ui_operator.rs`/`ExportJob`;
Agent import — в `AgentApp`/`ImportJob`. ZIP core, manifest v1, SHA validation,
path traversal protection, SharedCache publication и workers уже headless, но
job ownership, raster orchestration, progress/cancel/terminal и shutdown
остаются GUI.

Не перенесено в этом пакете. Блокер: raster export использует
`PreviewEngine`/`RasterPreparation`/COM, а Agent import вообще не имеет
Application Runtime. Перенос только job poll в Runtime не дал бы единого
владельца. `.presentatorpack` v1 и SharedCache не менялись.

## 7. Probe

Расширен существующий production probe:

- real/shared `release_observation` для CloseCompleted;
- CloseCurrent при активной группе + отсутствие самопроизвольного reopen;
- ReopenCurrent;
- Disable/Re-enable OperatorShow;
- отмена queued LocalOpen до adapter execution;
- standalone open/close/reopen, standalone Step;
- audio Add/SetVolume/Remove, единый material+audio SyncMaterials, audio
  revision;
- active/unconfirmed playback и audio outcomes в ShutdownReport;
- Vinteo: 19 проверенных сценариев через production `VinteoService` и
  `MockApi`, stale generation — PENDING;
- Scene: 24 проверенных сценария через production SceneService/commands и
  recording transport; `13_pending_close` и `14_rejected_close` — PENDING.

Финальный debug probe №5.6.5B:

`APPLICATION_PROBE OK instance=117761192837709825 revision=418 commands=251 deadlines=1081 snapshots=418 cancelled=256 state_removed=true vinteo_checked=19 vinteo_scenarios=20 vinteo_pending=18_stale_generation vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=0 scene_locally_closed=0`

Probe использует production Runtime и имитаторы внешних ресурсов; он не
заменяет физическую приёмку COM/WSS/GPU/Vinteo. `MockApi` не является
подтверждением совместимости с реальным кодеком.

## 8. Метрики относительно `dfe4de0`

| Метрика | Исходный HEAD | №5.6.2 |
|---|---:|---:|
| Rust-файлов в `src` | 184 | 185 |
| Строк Rust | 145 744 | 146 997 |
| Строк в test-only файлах | 20 293 | 20 294 |
| Файлов application | 21 | 22 |
| Строк application | 13 828 | 14 847 |
| Полей `App` | 62 | 62 |
| GUI-dependent lifecycle decisions | 0 | 0 |
| Прямых standalone engine routes | 0 | 0 |
| Preview decision routes в GUI/platform | 34 | 34 |
| GUI-dependent readiness observations | 2 | 2 |
| Fleet publication routes | 2 | 1 (`SyncMaterials`) |
| Audio owner | GUI `Player` | `AudioService` |
| Vinteo owner | GUI `VinteoState` | `application::vinteo::VinteoService` (№5.6.5A) |
| Scene owner | GUI `App.remote_scene` | `application::scene::SceneService` (№5.6.5B) |
| Scene timer owner | GUI `StageState.timer` | `SceneService`; `StageState.timer` — adapter |
| Offline owner | GUI/Agent jobs | GUI/Agent jobs (не перенесён) |
| Перенесённых production workflows | 0 | 10 |

Метрика считает реальных владельцев состояния. Уменьшение GUI-метрик не
достигнуто объединением всего в одну структуру.

## 9. Проверки

Выполнены:

- `cargo check`;
- `cargo check --all-targets`;
- `cargo check --all-targets --features stage761-test-driver`;
- debug `--application-probe`;
- `python scripts/scan_ui_symbols.py`;
- `git diff --check`.

Не запускались `cargo test`, `cargo test --list`, Clippy, `cargo audit`,
Fleet Lab, Vinteo smoke, Release. Физическая приёмка остаётся PENDING.

## 10. Пакет №5.6.3 — закрытые маршруты и остаток

Закрыто в этом пакете:

- PlaybackRuntime: Close никогда не созданного/уже освобождённого поколения,
  terminal observation queue, LocalStep/PDF/Image/VideoControl outcomes,
  собственные deadline недоставленных эффектов, разделённый ShutdownReport.
- Политика коррекции локального движка (`PlaybackSnapshot.correction`) и
  terminal подтверждения adapter'а.
- Fleet Sync owner: `application::sync::SyncService` в Application Runtime,
  generation-aware identity/readiness, sync shutdown confirmation.

Остаток и точные блокеры:

- PreviewEngine queue/priority, viewport/zoom/scroll, `ThumbnailPrep`,
  `RasterPreparation` и платформенный PNG/JPEG export остаются GUI/platform.
  Application не хранит `TextureHandle` и не владеет PreviewCache.
- Vinteo worker и UI остаются GUI; блокер — DPAPI/секреты, worker wake и
  application-форма, а не отсутствие DTO.
- Offline Controller export и Agent import остаются GUI/Agent job; блокер —
  raster export через PreviewEngine/COM и SharedCache publication.
- Raster readiness на уровне конкретного PNG по-прежнему вычисляется
  платформенной подготовкой; application-owned является material generation,
  transfer/readiness по Agent и SHA. Полный Raster orchestration — №5.6.4.
- Физическая приёмка COM/WSS/GPU/Vinteo/multi-Agent — №5.7.

Probe №5.6.3 дополнительно проверяет: cancelled Open + Close NeverCreated,
Close уже освобождённого ресурса, Unknown, переполнение/coalescing
observations, terminal LocalStep/VideoControl, late completion, Full при
Open/Close, deadline недоставленного эффекта, отменённый effect после смены
поколения, shutdown с unconfirmed release, operator authority против
запоздалой телеметрии, Fleet Sync без GUI repaint, единый desired set,
повторную публикацию того же пути, stale hash после Retry, Native/Raster
readiness, устаревший session_id, selective sync и shutdown sync worker.
Имитируются только внешние ресурсы/транспорт; исправляемая прикладная логика
исполняется production-кодом.

## 11. Метрики №5.6.3 относительно `a6a963e`

| Метрика | `a6a963e` | №5.6.3 |
|---|---:|---:|
| Rust-файлов в `src` | 185 | 186 |
| Строк Rust | 140 145 | 142 713 |
| Строк в test-only файлах | 19 166 | 19 168 |
| Файлов application | 22 | 23 |
| Строк application | 14 170 | 15 822 |
| Полей `App` | 62 | 61 |
| GUI-dependent lifecycle decisions | 0 | 0 |
| GUI-dependent native readiness observations | 2 | 0 |
| Fleet publication routes | 1 | 0 (runtime `SyncService`) |
| Sync worker owners | GUI handle | Runtime `SyncService` |
| Перенесённых production workflows | 10 | 11 (Fleet Sync) |

Строки считаны тем же способом, что и в предыдущем пакете (сумма строк
Rust-файлов). Метрика не включает vendored OOXML и `target`.

## 12. Пакет №5.6.4 — Preview/Raster/Offline ownership

Перенесены прикладные решения:

- `PreviewService`: selected intent, активный target, generation, desired
  slide, priority, thumbnail plan, errors.
- `RasterService`: active need, item, explicit prepare/cancel, recovery target,
  Selective Sync `target_agents`.
- `OfflineExportService`: export request/plan, warnings, progress/terminal,
  cancel/shutdown.
- `OfflineImportService`: независимый Agent import lifecycle на существующем
  SharedCache.

Остаются платформенными: PreviewEngine cache/queue, COM/PDFium/Hayro/image
decoder, TextureHandle/viewport, PNG/JPEG export, ZIP worker и Vinteo.
Точный блокер — физическая приёмка и №5.6.5/№5.7.

## 13. Метрики №5.6.4 относительно `ada8166`

| Метрика | `ada8166` | №5.6.4 |
|---|---:|---:|
| Rust-файлов в `src` | 186 | 189 |
| Строк Rust | 142 713 | 144 571 |
| Строк в test-only файлах | 19 168 | 19 168 |
| Файлов application | 23 | 26 |
| Строк application | 15 822 | 17 574 |
| Полей `App` | 61 | 66 |
| GUI-dependent Preview target decisions | 1 | 0 |
| GUI-dependent Raster request decisions | 1 | 0 |
| GUI-owned Offline workflows | 2 | 0 (lifecycle; worker исполнение остаётся adapter'ом) |
| Реальных владельцев нового состояния | 0 | 4 (Preview/Raster/Export/Import) |

Строки считаны суммой строк Rust-файлов; тестовые строки не изменились.

## 14. Probe №5.6.4

Дополнительно проверяются:

- Preview A → active A + selected B → завершение показа → selected B;
- standalone preview и поздний result старой generation;
- видео без слайдовой семантики;
- thumbnail plan и приоритет active/selected;
- Raster explicit/cancel;
- реальный Controller export маленьких файлов через production archive code;
- Raster plan/include-raster и Cancel;
- external dependency warning;
- Agent import `.presentatorpack` в реальный SharedCache через
  `OfflineImportService`;
- terminal/shutdown offline export.

Финальный debug probe №5.6.4:

`APPLICATION_PROBE OK instance=117760623577464833 revision=267 commands=188 deadlines=345 snapshots=267 cancelled=256 state_removed=true`

Физическая приёмка COM/PDFium/PNG/GPU не заявляется.

## 15. Пакет №5.6.5 — исправления Offline/Preview/Raster/Sync

Исправлены конкретные замечания №5.6.4:

- Offline Export Pending: CommandId и точное намерение сохраняются в
  `pending_offline_export`; запуск worker'а продолжается только по Accepted
  этого CommandId. Rejected/Cancelled не запускают ZIP.
- Offline Cancel направляется `OfflineExportService`; Cancel адресован
  generation. Cancel до запуска фиксирует `cancelled_before_start`, Cancel
  работающего worker'а лишь запрашивает отмену. Поздние Started/Progress не
  возвращают Cancelled в Running; duplicate/late Finished не переписывает
  Done/Failed. Второй Export не перезаписывает активный lifecycle; неуспешная
  валидация очищает старый план. Shutdown не объявляет выполняющийся export
  отменённым до старта.
- Preview ObserveLocalSlide привязан к MaterialId, SHA-256 и EngineGeneration;
  позднее наблюдение старой generation не меняет target. GUI отмечает
  наблюдение доставленным только после Accepted, а не после Busy/Rejected.
- Raster Cancel вызывается при удалении материала и отмене offline export;
  `all_agents` явно различает фоновую подготовку для всех совместимых Agent и
  адресный набор (включая пустой — никто).
- Sync Start запрещён при StopPending/Unconfirmed; Stop во время Pending
  Start обрабатывается очередью команд и последующим Stop.

Vinteo перенесён в №5.6.5A (см. раздел 5), сцены показа — в №5.6.5B
(см. раздел 5A). Background/Timer/Clock/BlackScreen как прикладные сцены
принадлежат `SceneService`; платформенные окно, текстуры, Win32, TopMost,
монитор, курсор и Escape остаются адаптерами. Физическая приёмка Vinteo,
окон и сети не выполнялась.

Метрики №5.6.5B: Rust-файлов 191, application 28 файлов, строк Rust 147 470
(включая тестовые пути), полей `App` 66 (удалён `remote_scene`), прямой
GUI `send_scene` — 0, GUI scene ticks — 0.

Финальный debug probe:
`APPLICATION_PROBE OK instance=117761192837709825 revision=418 commands=251 deadlines=1081 snapshots=418 cancelled=256 state_removed=true vinteo_checked=19 vinteo_scenarios=20 vinteo_pending=18_stale_generation vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=0 scene_locally_closed=0`.



## 16. Пакет №5.7 — итоговая стабилизация

Исправлены/закрыты:

- SceneService: closing ActiveShow не считается новым материалом; поздний Close
  не перекрывает Clock/Timer/Background; scope других Agent сохраняется;
  per-target desired scenes независимы; Timer обновляется только Timer-target;
  SceneStatus проверяет registry session, operation correlation, unknown future
  op, duplicate Accepted после Applied; добавлен bounded Applied deadline →
  Unconfirmed; reconnect с совпадающим actual обновляет confirmed.
- Vinteo: command validation → Rejected вместо Accepted; Controller-only mode
  guard до создания worker; begin/finish shutdown после остальных результатов;
  NeverStarted не ошибка; stale-generation probe через production apply_event.
- Offline: Cancel связан с generation/намерением, не отменяет другой export;
  destination нормализуется; Raster WaitingForRaster/ReadyToExport и next id
  принадлежат OfflineExportService; terminal Finished повторяется bounded.
- Probe: Scene late close/per-target/deadline/duplicate/future statuses;
  Vinteo stale generation/rejected command/never-started shutdown; Offline
  Raster flow/generation mismatch.

Оставшиеся PENDING: физические окна/сеть/COM/GPU/Vinteo; `13_pending_close` и
`14_rejected_close` — нет реального ControllerHandle/отказа ShowRuntime Close
в headless probe. Release build и Release probe выполнены; см. отчёт пакета.
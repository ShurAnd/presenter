# 18. Fleet и ShowCoordinator: фактическая граница пакетов №5.3/5.3.4

Статус: **5.3.4 выполнен в границах текущего этапа.** ShowService принадлежит
Application Runtime и выполняется в его потоке. App больше не содержит
ShowService, не вызывает его mutable API и получает immutable `ShowSnapshot`
внутри `ApplicationSnapshot`. Production `transitional_mut()` из GUI — **0**.
Закрытие/открытие/transition/recovery сетевые команды исполняет runtime;
платформенные effects возвращаются legacy adapter с явным completion.
Материалы/Raster readiness и часть recovery asset lookup пока используют
GUI-наблюдения; полный перенос материалов — пакет №5.4. Физическая приёмка
PowerPoint/Fleet, реальный WSS/TLS и несколько физических Agent — **PENDING**.

Исходный HEAD пакета: `8a97bab5c1eb91b13d050ce101a437cc5a5d2ac8`.
Итоговый HEAD кода 5.3.4: `2765715`.

Коммиты 5.3.4:

- `22e1713` — `refactor(application): finish show application boundary`
  (контрольная точка A);
- `e2e1999` — `refactor(application): move show service into runtime`
  (контрольная точка B);
- `dbbca31` — `docs(architecture-v2): document show runtime ownership`;
- `85f5604` — `fix(application): classify pending show commands`;
- `ed269b7` — `refactor(application): remove test-only show mutability from production`;
- `fa55c02` — `fix(application): publish show view revisions with effect state`;
- `18c8c92` — `fix(application): notify show owner on Controller disconnect`;
- `2765715` — `fix(application): pass material slide count to initial raster open`.

## 0. Пакет №5.3.4

### 0.1. Что перенесено

| Компонент | Владелец 5.3.4 |
|---|---|
| ShowService / ShowCoordinator | `application::show_runtime::ShowRuntime` внутри `RuntimeState` |
| ShowSnapshot | `ApplicationSnapshot.show` |
| Show commands | `AppCommand::Show(ShowCommand)` |
| Show Fleet events | `ShowRuntime::handle_fleet_event` до GUI-forward |
| Сетевой dispatch | `ShowRuntime::dispatch_plan` → `execute_actions` |
| Show deadlines | `ScheduledTask::ShowTick` (100 мс) |
| Recovery observation/finish | runtime из authoritative ShowSnapshot |
| Платформенные effects | `PlatformEffect` → legacy adapter → `EffectResult` |

GUI отправляет Start/Close/ForceFinish/Next/Previous/GoTo/Native/Synchronize/
Restore/Chairman/Video/Media/display mode/local observation командами. Решение
о доступности принимает ShowService; ответ `Accepted` означает принятие
команды, а не подтверждение Agent. Отправка в транспорт и подтверждение
исполнения по-прежнему различаются.

### 0.2. Платформенные effects

`application::effects::PlatformEffect` содержит id, generation и типизированные
параметры. Legacy adapter исполняет effect на UI-потоке и возвращает
`PlatformEffectResult`; runtime хранит pending effects, игнорирует поздний
результат другого generation и отражает ошибку в `ShowSnapshot.platform_error`.
Очередь ограничена 64 эффектами; переполнение даёт явную ошибку, а не молчаливую
потерю.

### 0.3. Recovery

`ShowTransaction` сохранён. Start/Close/ForceFinish выполняют durable
`RecoveryService::save_critical` до отправки Open/Close и до закрытия локального
движка. При ошибке записи состояние откатывается, внешние команды не
отправляются. Recovery observation и finish строятся runtime из ShowSnapshot;
формат `fleet_active_show.json` и ActiveShowStore не менялись.

### 0.4. Что осталось transitional

- Material/Raster readiness: GUI проверяет sync snapshot и готовность PNG,
  затем отправляет `RecoveryOpen`/`RecoveryNoteError`.
- Управляемый Native ↔ Raster transition: GUI проверяет готовность и отправляет
  `TransitionOpen`/`TransitionClose`/`TransitionFailed`; сетевой dispatch и
  состояние остаются в runtime.
- Локальные COM/PowerPoint/OperatorRuntime effects и preview/material subsystem
  остаются на UI thread; это пакет №5.4/№8.
- `CRITICAL_OVERFLOW` остаётся process-global, хотя причина остановки
  сохраняется.

### 0.5. Метрики и проверки 5.3.4

| Метрика | 5.3.3 | 5.3.4 |
|---|---:|---:|
| Владелец ShowService | App | Application Runtime |
| Production `transitional_mut()` из GUI | 40 | **0** |
| Поле `App.show_service` | есть | удалено |
| Прямые ShowService/ShowCoordinator API вызовы GUI | ~176 | 0 mutable; чтение через ShowSnapshot |
| `src/application` файлов | 13 | 15 |
| `src/application` строк | 4 156 | 7 838 |
| Новые модули | — | `show_runtime.rs`, `effects.rs` |

Release EXE: `target/release/presentator.exe`, **83 061 248 байт**, SHA-256
`CDE8AD99C9C433FE79C6CC1FD7519BED65CD6DE568DD5429D2D3B7F1FAC07C6A`.
Release probe: exit 0,
`APPLICATION_PROBE OK ... revision=23 commands=19 deadlines=6 snapshots=23
cancelled=0 state_removed=true`. SHA-256 review-архива — в итоговом отчёте и
`hashes.txt`.

Выполнено: `cargo check`, `cargo check --all-targets`,
`cargo check --all-targets --features stage761-test-driver`, debug probe,
`git diff --check`, `scan_ui_symbols.py`. Debug probe:
`APPLICATION_PROBE OK ... revision=29 commands=21 deadlines=18 snapshots=29
cancelled=256 state_removed=true`. Probe проверяет сквозной runtime-маршрут
StartShow/Next/GoTo/Chairman/Close/ForceFinish и direct recording sink для
фактических команд. Не выполнялись: cargo test, Clippy, audit, Fleet Lab,
Vinteo smoke. Физическая приёмка PENDING.

## 0.6. FIX №5.3.4.1 — стабилизация ShowRuntime

Исходный HEAD FIX: `9d2d5e19cc85a6fe5d36f6a3f99e7463a84b41a4`.
Итоговый HEAD кода FIX: `5eeb609`.

| Дефект | Причина | Исправление |
|---|---|---|
| Effect мог примениться к новому показу | effect содержал только Controller generation | `VideoControl`/`RasterRecheck` получили group/material identity; `SceneMaterialStarted` — group; `CloseLocalGroup` всегда закрывает именно свою group |
| Completion мог потеряться | `try_submit` результата игнорировался | bounded `pending_effect_results` в GUI, повтор без повторного effect, deadline/unconfirmed в runtime |
| Pending Start запускал локальные действия | Pending считался успехом | CommandId сохраняется; локальное закрытие/открытие выполняется только после `ShowAccepted` |
| Chairman video исполнялся дважды | GUI самостоятельно вызывал local video | решение и `local_video` effect формирует ShowService/ShowRuntime; GUI не управляет из FleetForward |
| Операция показывала Completed после отправки | dispatch считался завершением показа | `Dispatching`/`Partial`/`Failed`; `ShowAccepted` возвращает sent/failed |
| Recovery hint терялся при rollback Start | hint менялся до durable commit | предыдущий hint восстанавливается при ошибке записи |

Effect statuses: `Queued`, `Dispatched`, `Completed`, `Failed`, `Cancelled`,
`Unconfirmed`. Локальные движки без подтверждения дают `Dispatched`, после
deadline — `Unconfirmed`, а не `Completed`.

Проверки FIX: `cargo check`, `cargo check --all-targets`,
`cargo check --all-targets --features stage761-test-driver`, debug probe,
`git diff --check`, `scan_ui_symbols.py`. Debug probe:
`APPLICATION_PROBE OK ... revision=29 commands=21 deadlines=18 snapshots=29
cancelled=256 state_removed=true`. Probe проверяет runtime-маршрут,
эффект `SceneMaterialStarted`, его completion и повторный completion.

Оставшиеся ограничения: material/Raster readiness и Native↔Raster readiness
остаются GUI-orchestrated; ControlResult для ещё не перенесённых визуальных
подсистем может ждать GUI backlog; `CRITICAL_OVERFLOW` остаётся process-global.

## 0.7. FIX №5.3.4.2 — стабилизация жизненного цикла показа

Исходный HEAD FIX: `de776fed9667dad9efcf2e1016ecdf02835cd2cf`.
Итоговый HEAD кода FIX: `8eb3899`.

| Дефект | Причина | Исправление |
|---|---|---|
| Close A отменял pending_open B | `operator_runtime_close_for_group` вызывал общий `close_material`, который очищал любое ожидающее открытие и мог закрыть чужой материал | `OperatorClosing` хранит `group_id` и `material_sha256`; Close адресный, pending другой группы сохраняется, повторный Close идемпотентен; retired-ресурс освобождается даже при смене generation/deadline |
| Effect мог управлять не тем локальным движком | проверялся только активный ShowSnapshot; generation и deadline не проверялись перед исполнением | управляющие effects имеют `expires_at`; legacy adapter проверяет Controller generation, shutdown, deadline, активную группу/материал и фактический локальный видео-движок по `group_id` + SHA-256; `CloseLocalGroup` исполняется независимо от generation и освобождает именно свою группу |
| Pending Start терял identity запуска | хранились только CommandId и item id; поздний результат мог открыть старый материал | `StartCommitContext` хранит GroupId, SHA-256 материала, item id, generation и параметры запуска; перед post-commit действиями identity сверяется с авторитетным snapshot; new Start/Close/ForceFinish/standalone инвалидируют ожидание |
| Close старой группы маскировал неудачные Open новой | `ShowRuntime::start()` суммировал Close и Open в одни счётчики | `ShowDispatch` разделяет `open_sent/open_failed` и `close_sent/close_failed`; операция Start оценивается только по Open, локальное открытие следует принятому Start, а не сумме отправок |
| `Dispatching` противоречил OperationRegistry | состояние не считалось активным, попадало в историю и не могло перейти в Completed | реестр явно обозначен как dispatch-phase registry; терминальное `Dispatched` означает завершённую отправку, но не подтверждение Agent; `Partial`/`Failed` отражают фактический dispatch |

Диагностика:

- Probe Start без Controller: `open_sent=0`, `open_failed=2`, операция `Failed`;
  замена группы проверяет, что Close прежних участников не превращает
  неудачные Open в успешный Start.
- Probe проверяет identity `SceneMaterialStarted` (group + material) и deadline
  effect, а также completion и повторный completion без повторного действия.
- Добавлены сфокусированные тесты для Close A/pending B, identity локального
  видео и терминальной семантики OperationRegistry. Они компилируются в
  `cargo check --all-targets`; запуск `cargo test` запрещён ограничением задания.
- Effect statuses остаются `Queued`, `Dispatched`, `Completed`, `Failed`,
  `Cancelled`, `Unconfirmed`; просроченный или отменённый управляющий effect
  не исполняется.

Выполнено: `cargo check`, `cargo check --all-targets`,
`cargo check --all-targets --features stage761-test-driver`, debug probe,
Release probe, `git diff --check`, `scan_ui_symbols.py`. Debug probe:
`APPLICATION_PROBE OK ... revision=29 commands=22 deadlines=17 snapshots=29
cancelled=256 state_removed=true`. Release probe:
`APPLICATION_PROBE OK ... revision=24 commands=20 deadlines=6 snapshots=24
cancelled=0 state_removed=true`. Fleet Protocol 4, форматы данных и OOXML не
менялись. Не выполнялись: `cargo test`, Clippy, `cargo audit`, Fleet Lab,
Vinteo smoke (ограничение задания).

Release EXE: `target/release/presentator.exe`, **82 898 944 байта**, SHA-256
`95F5D15B80AB5BBEF0D5195E05B5C05F86767080B95E00AEB1B259CB517B730D`.

Оставшиеся ограничения: material/Raster readiness и Native↔Raster readiness
по-прежнему GUI-orchestrated; часть ControlResult ждёт GUI backlog;
`CRITICAL_OVERFLOW` остаётся process-global; физическая приёмка PowerPoint/Fleet,
реального WSS/TLS и нескольких Agent — **PENDING**.

## 0.8. Пакет №5.4 — материалы в ShowRuntime и Pending Start

Исходный HEAD №5.4: `4b74722b96a824d235f857eda5d9de77c0f07564`.
Итоговый HEAD кода: `334c329`.

- `ShowCommand::Start` больше не принимает GUI-копию `FileMeta`. Он содержит
  `MaterialId`, а `RuntimeState` разрешает SHA-256, имя, kind и slide count из
  `MaterialService`; Start отклоняется без `Ready` и подтверждённой identity.
- Recovery observation/finish предпочитают source/pages материала из
  `MaterialService`, а GUI-наблюдение остаётся fallback для ещё не перенесённых
  asset lookups.
- `MaterialRuntime` отдаёт authoritative slide count для Raster Open через
  recovery hint/runtime; readiness конкретного Agent по-прежнему проверяет GUI
  по Fleet sync snapshot перед dispatch.
- Pending Start: `ShowAccepted` содержит revision опубликованного snapshot;
  journal пишется после публикации. `cancel_command` отменяет ещё не применённую
  Start-команду до авторитетного Close. Поздний Start не открывает материал,
  а Start A → Close → Start B не затрагивает B благодаря group-targeted Close.
- Ошибка сохранения материалов входит в `ShutdownReport.material_save_error`.

Release EXE №5.4: `target/release/presentator.exe`, **83 135 488 байт**,
SHA-256 `E92B5ECDD3A77FE90E0D0AC378C2DA0C8C6272249A741D5B5F137212B741B972`;
Release probe `revision=52 commands=47 deadlines=13 snapshots=52 cancelled=0`.
Подробная карта владельцев, команд и metrics — в
[19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

## 0.9. FIX №5.4.1 — PPTX intent echo и video recovery

Исходный HEAD: `25c278e3f20038b2dd6457c283dec06fb1c4ef27`.

### PPTX

Причина цикла: `operator_runtime_process_intent` отправлял
`LocalOperatorClick`, runtime публиковал новую цель, но `App.show` обновлялся
только в следующем `application_pump`. Завершающий `operator_runtime_follow_group`
видел старый target_slide и отправлял локальный PowerPoint назад; обратная
телеметрия снова становилась «намерением оператора».

Исправление: `submit_show` при `Accepted`/`ShowAccepted` сразу синхронизирует
адаптерный `ShowSnapshot` из уже опубликованной revision. Для `Pending`
LocalOperatorClick сохраняется `PendingLocalOperatorClick` с CommandId,
GroupId, SHA-256, PPT generation, slide/click и bounded command deadline;
`follow_group` не использует старую цель до terminal result, после Accepted
проверяет target/revision, после Rejected/Cancelled возвращает право
коррекции. Пока pending не завершён, новое локальное намерение не ставится в
очередь повторно; при неизвестном результате через deadline восстанавливается
групповая цель. Программные переходы по-прежнему подавляются
`catch_up`/`suppress_until`; Chairman Lock и Restore не обходятся. Добавлены диагностические события
`OPERATOR_NAV_INTENT`/`PENDING`/`CONFIRMED`/`STALE` и
`OPERATOR_FOLLOW_GROUP`.

### Video

Причина: GUI формировал `total_slides=Some(1)` из `MaterialView.pages` для
любого материала; runtime fallback повторял это из `record.pages`, а recovery
helper использовал hint/snapshot total. Валидатор `SavedActiveShow` для Video
требует отсутствия position/single/total.

Исправление: `MaterialView::slide_total()`/`MaterialRecord::slide_total()`
возвращают счётчик только для PowerPoint/PDF. Video получает `None` на всём
маршруте MaterialService → ShowCommand::Start → ShowRuntime → recovery snapshot →
OpenCommand. `recovery_snapshot` для Video канонически очищает position, single,
total, click_index/count; Image остаётся `Single` с total 1. `update_total`
игнорирует не-слайдовые материалы. Валидатор recovery не ослаблен.

Application probe проверяет video Start через production Runtime, активный
ShowSnapshot без слайдовой позиции и durable recovery без position/single/total.
Итоговый HEAD кода FIX: `8c87327`.

Release EXE FIX: `target/release/presentator.exe`, **83 144 192 байта**,
SHA-256 `BEADFC7D0517CE5521F5AF2891F3B02C4B2AFB4ED5119A66E2AD7DF1CBD32A5A`.
Debug probe: `revision=66 commands=59 deadlines=28 snapshots=66 cancelled=256`;
Release probe: `revision=61 commands=55 deadlines=13 snapshots=61 cancelled=0`.

Подробности и итоговые артефакты — в отчёте FIX и
[19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

## 0.10. FIX №5.4.2 — capabilities при создании группы

Исходный HEAD: `76d95c22e5f9a4dda4431c8347a1cf2511b41c71` (код `8c87327`).

### Причина

`ShowRuntime::start` вызывал `start_with_modes` и `authorize_session`, но не
применял расширенные capabilities из авторитетного `AgentRegistry`.
`authorize_registry` с нужным набором обновлений существовал только для
Restore. Поэтому новый `Participant` сохранял безопасные значения по умолчанию
(`chairman_video`, `video_seek`, `animation_sync`, `absolute_click`,
`native_action`, `embedded_media` = false) до следующего `AgentUpsert`.
Отсюда отказ группового Seek, слайдовый fallback вместо NativeAction и потеря
шага анимации.

### Исправление

Выделен единый `ShowRuntime::apply_agent_capabilities`; `authorize_registry`
переиспользует его. При обычном Start capabilities применяются после создания
участников и до durable recovery save, публикации ShowSnapshot и dispatch.
Применяются только реальные значения `supports_*` для записи registry, которая
одновременно `Online` и имеет тот же `session_id`, что и `ParticipantSeed`.
Устаревшая сессия, Offline-запись, отсутствующая запись и действительно
несовместимый Agent сохраняют прежний fallback. Повторный Start без
переподключения не сбрасывает capabilities, пока актуальная запись registry
доступна. Добавлены `SHOW_PARTICIPANT_CAPABILITIES` (один раз на участника при
Start) и `SHOW_CAPABILITIES_SKIPPED` с конкретной причиной.

Для Pending `LocalOperatorClick` `operator_runtime_follow_group` теперь явно не
применяет старый target того же group/material до terminal result. Chairman,
Restore и смена группы/материала не блокируются; искусственных задержек нет.

### Диагностика

Application probe использует production `ShowRuntime` и настоящий registry:
полный набор capabilities до Start, значения в ShowSnapshot, animation-step
Next, прямой `NativeAction::Next`, повторный Start без reconnect, устаревший
`session_id`, несовместимый Agent, Native/Raster и групповой
`VideoControl::Seek` после подтверждённого `Ready`. Debug probe:
`revision=78 commands=64 deadlines=31 snapshots=78 cancelled=256
state_removed=true`. Release probe: `revision=72 commands=60 deadlines=15
snapshots=72 cancelled=0 state_removed=true`. Probe не является физической
приёмкой PowerPoint.

### libmpv / MFPlay

Встроенный ZIP проверен: DLL `120 797 184` байта, SHA-256
`d2d081547efea8a1530f4ba0bf58a0d72069b25c40d8b2a7071cea5aa82381c6`
совпадает с константой; рабочий кэш Controller также проходит проверку.
Ошибка Agent `corrupt deflate stream` не воспроизведена. Такая ошибка возникает
при чтении уже повреждённых байтов встроенного архива (например, усечённого
EXE), а не из-за корректного cache-файла: валидный кэш проверяется по SHA-256
до распаковки и не удаляется. Распаковка усилена: временный файл проверяется по
размеру и SHA-256 до atomic rename, а при ошибке copy удаляется. Движок и
зависимость libmpv не менялись. Fallback на MFPlay сохранён; его Seek использует
`SetPosition`, но фактическая перемотка MFPlay требует отдельной физической
проверки.

Release EXE FIX: `target/release/presentator.exe`, **83 219 456 байт**,
SHA-256 `8A8EAB87264DDA69BB09D1C3CFA5E36C1B2BE3AA888E3127DF6A4B84BFF04440`.
Итоговый HEAD кода FIX: `b9a592c`. Физическая приёмка анимаций, NativeAction,
Seek и MFPlay — **PENDING**; протокол Fleet 4 и форматы не изменялись.

## 1. Что изменено в 5.3.3

> Исторический раздел 5.3.3. Актуальное состояние пакета 5.3.4 — в разделе 0.

| Область | Изменение |
|---|---|
| Fleet P0 | критический overflow больше не теряет `server_error` после `ServerStopped`/detach |
| Исполнение плана | media, native action, video, GoToSlide и GoToClick выполняет `application::show_dispatch`, а не `App` |
| Результат dispatch | `DispatchResult` различает отправку, stale session, отсутствие соединения, invalid target и transport error |
| Raster | исполнитель получает узкий `RasterDispatchPort`, production-адаптер вызывает существующую повторную проверку Raster |
| ShowService | добавлены production-обёртки Close/ForceFinish/Restore/Chairman/Video/Media/display mode/local position |
| ShowSnapshot | добавлен монотонный `revision` |
| Recovery | добавлена явная транзакционная граница `ShowTransaction` для Start/Close/ForceFinish |
| transitional_mut | production call sites: **58 → 40** |
| Probe | проверяет фактические команды recording sink, уникальные OperationId, stale session, Chairman Lock, Restore, Close и ForceFinish |

ShowService остаётся единственным authoritative владельцем ShowCoordinator.
Второй координатор, `Arc<Mutex<App>>`, `Arc<Mutex<ShowCoordinator>>` и
`unsafe impl Send/Sync` не создавались.

## 2. Архитектура исполнения NavigationPlan

```text
ShowCoordinator (внутри ShowService, egui thread)
  → принимает прикладное решение
  → формирует NavigationPlan
          ↓
App::dispatch_navigation_plan (переходный GUI-адаптер)
  ├─ close/open/transition_open → существующие GUI/platform маршруты
  ├─ собирает DispatchView (участники, registry sessions, PowerPoint/closing)
  ├─ ControllerHandle → FleetCommandSink
  ├─ AppRasterDispatch → RasterDispatchPort
  └─ show_dispatch::execute_actions
          ├─ media_control
          ├─ native_action
          ├─ video_control
          ├─ go_to_slide / go_to_click
          └─ DispatchResult / DispatchFailure
          ↓
GUI: логирование, video failure callback, пользовательский status
          ↓
существующие Fleet events / ControlResult / подтверждения Agent
```

`execute_actions` не принимает `&mut App`, не импортирует egui, Context,
TextureHandle, HWND или COM и не выполняет платформенные эффекты. Отправка в
очередь транспорта не считается подтверждённым исполнением Agent.

### 2.1. Новые интерфейсы

`src/application/show_dispatch.rs`:

- `FleetCommandSink` — минимальный transport-интерфейс с методами
  `media_control`, `native_action`, `video_control`, `go_to_slide`,
  `go_to_click`. Production-реализация — существующий `ControllerHandle`.
- `DispatchView` — read-only контекст: `ppt_closing`, признак PowerPoint,
  участники с display mode/animation sync и актуальные registry sessions.
- `RasterDispatchPort` — только повторная проверка активного Raster перед
  навигацией. Полный Raster/material subsystem не передаётся.
- `DispatchResult` — `sent`, `stale_session`, `no_connection`, `invalid`,
  `failures`.
- `DispatchFailure` — kind, agent_id, operation_id, show_id, error и признак
  video failure для существующего callback.
- `execute_actions` — исполнение media → native → video → navigation в
  детерминированном порядке.

Классификация результата:

| Состояние | Где представлено |
|---|---|
| отправлено в транспорт | `DispatchResult.sent` |
| не отправлено | `failures`/`no_connection`/`stale_session`/`invalid` |
| устаревшая сессия | `stale_session` + failure |
| нет подключения | `no_connection` + failure |
| несовместимые capabilities | отсекается ShowCoordinator при формировании плана; dispatch получает только допустимых получателей |
| не готов ресурс | существующая Raster-подготовка/повторная проверка; dispatch не объявляет ресурс готовым |
| ожидается подтверждение Agent | существующие Fleet events/ControlResult; `sent` не означает Shown |
| подтверждённое исполнение | существующие presentation status/ControlResult |
| неизвестный результат | Pending/поздний результат существующего CommandJournal; не выдаётся за успех |

Новые wire-команды и поля Fleet Protocol 4 не добавлялись.

### 2.2. Реально перенесённые production-маршруты

- `MediaControl` — `show_media`.
- `NativeAction` — `show_native_action` и навигационные native actions.
- `VideoControl`, включая Seek — `fleet_video_control`/`fleet_video_seek`.
- `GoToSlide` — Next/Previous/GoTo/Synchronize и восстановление позиции.
- `GoToClick` — существующий animation click маршрут при Native PowerPoint.
- Проверки session_id, show_id, operation_id, generation-контекста,
  актуальности registry-сессии, Native/Raster и animation sync сохранены.

### 2.3. Что пока остаётся в GUI

- `dispatch_close_targets` и `fleet_close_presentations`.
- `dispatch_recovery_open` и `dispatch_transition_open`.
- `fleet_display_transition_tick`, `show_control_tick`, recovery observation.
- Локальные video/COM/PPT effects, OperatorRuntime и материалы.
- Обработка части Fleet events, подтверждений, отклонений и ошибок через
  `transitional_mut()`.

Это переходная граница. Нельзя называть весь Controller headless.

## 3. ShowService и транзакционная граница

`ShowService` остаётся единственным владельцем `ShowCoordinator`:

- `Deref<Target = ShowCoordinator>` — read-only представление; `DerefMut`
  отсутствует.
- `transitional_mut()` — явный переходный mutable-доступ; production
  call sites сокращены с 58 до 40.
- `ShowSnapshot` содержит `revision`; ревизия увеличивается при каждом
  прикладном/переходном изменении. Снимок согласован на текущем потоке, но не
  заменяет authoritative-проверки координатора.
- `ShowTransaction` — прикладная граница подготовки изменения: временный
  снимок координатора, `commit` после успешной durable-записи, `rollback` при
  ошибке до отправки внешних команд.

Транзакция используется в production Start, Close и ForceFinish. Она не
создаёт второй authoritative координатор: рабочая копия живёт только до
commit/rollback на потоке GUI. Восстановление клона не применяется для отмены
уже отправленного на Agent действия.

Добавленные production-обёртки ShowService:

- `close_active`, `force_finish_active`;
- `request_display_mode`;
- `video_control`, `media_control`;
- `begin_chairman_transfer`, `cancel_chairman_transfer`, `capture_control`;
- `restore`, `observe_local_native_position`, `local_operator_click`;
- `set_animation_expectations`, `on_status_reconciled`,
  `video_command_failed_at`.

Это не отдельная реализация бизнес-логики: обёртки вызывают существующие
методы ShowCoordinator и нужны как явный application API.

## 4. Fleet P0: причина аварийной остановки

Исправлена цепочка критического overflow:

1. `emit` не блокирует async runtime; recoverable telemetry overflow
   учитывается, критический overflow останавливает Controller для
   reconciliation.
2. `snapshot_server_failed` записывает причину в `ControllerSnapshot`.
3. `snapshot_server_stopped` больше не очищает `server_error`.
4. `FleetService::apply(ServerStopped)` и `detach` сохраняют причину до нового
   `Attach`.
5. Новый `Attach`/`snapshot_server_started` очищает прежнюю ошибку.
6. GUI fallback показывает `ошибка: <server_error>`, а не общее
   «сервер остановлен».
7. Debug-only `diagnostic_abnormal_stop_preserves_error` проверяет сохранение
   причины и вызывается application probe.

`CRITICAL_OVERFLOW` остаётся process-global `AtomicBool`, а не флагом
конкретного экземпляра Controller. Это известное ограничение: одновременные
Controller instances в одном процессе не поддерживаются, а причина остановки
теперь сохраняется. Перенос флага в экземпляр Controller рекомендован до
появления параллельных Controller runtime.

## 5. Сохранённые гарантии

Не изменялись:

- Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1;
- wire-команды, DTO и форматы данных;
- OOXML-прототип и операторский PowerPoint;
- Native/Raster, PDFium/Hayro, видео, изображения и аудио;
- Chairman Lock, Restore, ForceFinish, Selective Sync;
- generation/session filtering, last-slide guard, OperationId, ShowId;
- Controller как необязательный участник;
- закрытие материалов, video Seek, ShutdownBarrier;
- существующий внешний вид GUI.

## 6. Probe

`cargo run --quiet -- --application-probe` использует production runtime,
production ShowService и реальный `execute_actions` с recording sink.

Проверяется:

- recovery store/prompt, scheduler deadlines, snapshot revision;
- Pending и поздний `command_result`, переполнение очереди, shutdown;
- Fleet Attach через настоящий `sync_channel<FleetEvent>`, generation,
  AgentUpsert/Activity/Offline/Removed/Rejected/Detach;
- ShowService Start с двумя Agent, Next, Previous, GoToSlide;
- `ShowSnapshot.revision` увеличивается при изменении состояния;
- recording sink получает 5 фактических команд: media (operation 201),
  native action (202), video (203), GoToSlide для двух Agent (101/102);
- stale command 103 не попадает в транспорт, классифицируется как
  `navigation`/`stale_session`;
- OperationId уникальны, session_id/show_id сохранены;
- Open подтверждается статусами Shown; Chairman Lock и cancel;
- Restore формирует действия; Close формирует закрытие двух Agent;
- ForceFinish освобождает active и переносит два показа в retired;
- debug-only проверка сохранения причины критического overflow.

Фактический вывод debug probe:

```text
APPLICATION_PROBE OK instance=<id> revision=16 commands=12 deadlines=9
snapshots=16 cancelled=256 state_removed=true
```

Probe не является физической приёмкой: реальный WSS/TLS, реальный
ControllerHandle control result, COM/PowerPoint, несколько физических Agent и
Vinteo не проверяются.

## 7. Оставшиеся transitional_mut

Production: **40** call sites, все в `src/ui_fleet.rs`.

| Группа | Примеры | Причина |
|---|---|---|
| Fleet event errors/rejects | `on_recovery_open_error`, `on_reject`, `video_command_rejected`, `on_open_error`, `on_retired_close_failed` | обработчик одновременно владеет event context, pending/UI status и coordinator state |
| Status reconciliation | `on_status_reconciled`, `request_return` | нужен Fleet status/intent и последующая отправка плана |
| Chairman authority/ack | `on_chairman_navigation`, `on_chairman_video_command`, `on_chairman_media_command`, `on_chairman_authority_delivered`, `on_chairman_ack_reconciled` | epoch/sequence/ack и передача управления связаны с Fleet event |
| Restore/retired | `restore_retired_show`, `restore_participant`, `restore_video_desired_mute`, `restore_active_state_elapsed_click` | нужен material/asset lookup и recovery observation |
| Transition | `begin_transition_open`, `begin_transition_close`, `fail_transition`, `transition_close_failed` | GUI владеет platform transition lifecycle |
| Recovery assets | `recovery_note_error`, `recovery_asset_request`, `recover_open` | asset request и material identity строятся в GUI/материалах |

Эти вызовы оставлены явными, а не заменены десятками тонких обёрток. Для их
устранения нужны application-owned event router, material identity view,
recovery asset port и typed local-effect contract.

## 8. Метрики 5.3.3

Методика: tracked `src/**/*.rs`, production без inline `#[cfg(test)] mod tests`;
baseline измерен на HEAD `42ceeae` тем же скриптом.

| Метрика | 5.3.2 / исходный HEAD | 5.3.3 |
|---|---:|---:|
| Production `transitional_mut()` | 58 | **40** |
| Test `transitional_mut()` | 10 | 10 |
| `src/application` файлов | 12 | 13 |
| `src/application` строк | ~3 651 | 4 156 |
| `show_dispatch.rs` | — | 473 строки |
| ShowService read/API call sites из GUI | ~176 | ~176 (часть reads заменена application-обёртками) |
| Прямые `show_service.clone()` rollback в GUI | 3 | 0 |
| ShowSnapshot revision | нет | есть |
| ShowTransaction | нет | Start/Close/ForceFinish |
| Новые wire-команды | — | 0 |

Уменьшение transitional_mut достигнуто переносом Close/ForceFinish,
Chairman/Restore/Video/Media/display mode/local position маршрутов на
production-методы ShowService. Счётчик не уменьшался пустыми обёртками вокруг
event handlers.

## 9. Проверки

Выполнено:

- `cargo check` — PASS.
- `cargo check --all-targets` — PASS.
- `cargo check --all-targets --features stage761-test-driver` — PASS.
- `cargo run --quiet -- --application-probe` — PASS, вывод ниже.
- `python scripts/scan_ui_symbols.py` — PASS.
- `git diff --check` — PASS.
- `show_dispatch.rs` не импортирует App/egui/eframe/Context/TextureHandle/
  HWND/COM.
- Fleet Protocol 4, форматы данных, OOXML, операторский PowerPoint и wire-DTO
  не изменялись.
- Release `scripts/build_release.ps1 -SkipTests` — собирается; Release probe
  запускается с кодом 0.

Не выполнялось по решению владельца: `cargo test`, `cargo test --list`,
Clippy, `cargo audit`, Fleet Lab, Vinteo smoke.

## 10. Риски и рекомендации перед 5.3.4

1. ShowService всё ещё на egui-потоке. Перенос в application-runtime thread
   требует command/reply API, application-owned event router и typed
   local-effect port; нельзя использовать `Arc<Mutex<ShowCoordinator>>`.
2. `CRITICAL_OVERFLOW` process-global; вынести флаг в экземпляр Controller до
   параллельных Controller runtime.
3. Close/Open/transition/recovery dispatch и Raster/material preparation
   остаются в GUI; это следующая вертикаль, а не уже выполненный перенос.
4. `ShowSnapshot.revision` подготовлен, но GUI ещё не переведён на snapshot
   для основных блоков; authoritative решения должны и дальше использовать
   coordinator/plan.
5. Реальный WSS/TLS, control results, несколько физических Agent, COM,
   многомониторность и DPI требуют отдельной физической приёмки.
6. Не начинать пакет №6 без отдельного задания на 5.3.4.

## 11. Артефакты 5.3.3

- Исходный HEAD: `42ceeae43ecdb296ac49dca41b8c8b15507d242b`.
- Коммиты кода:
  - `d861d0f` — `fix(fleet): preserve abnormal shutdown reason`;
  - `c48a59f` — `refactor(application): extract show plan execution`.
- Документация: отдельный коммит после `c48a59f`.
- Release EXE: `target/release/presentator.exe`, **82 799 616 байт**, SHA-256
  `9FB18E999C768544363A3B09F5BEEF4C088F917B62A021DE8ADB20BED36B06AB`.
- Debug probe: exit 0; Release probe: exit 0
  (`revision=15 commands=10 deadlines=3 snapshots=15 cancelled=0`).
- Архив ревью: формируется отдельно; включает полный diff от `42ceeae`,
  изменённые исходники, документы 17/18, probe output и хэши. `target`,
  `node_modules`, секреты и неизменённый vendored OOXML не включаются.


## 0.11. Пакет №5.5 — operator authority и playback contract

Исходный HEAD: `3ad2566`. HEAD кода: `e321afd`.

Добавлен `PlaybackSnapshot`/`LocalEngine` observation и application-owned
TargetOrigin. При Operator authority локальное наблюдение не перезаписывается
запоздалым Agent confirmation; NativeAction хранится в ограниченной FIFO
(32, operation id + intent seq), дубликаты и старые confirmation не влияют на
новую цель. Chairman handshake и возврат управления проверены probe.
Preparation получила deadline/identity generation/coalescing. Физическая
приёмка PowerPoint/анимаций/Seek/MFPlay остаётся PENDING.
Release EXE: **83 159 552 байта**, SHA-256
`900D55C2FD6A4E00710EFA2163EEF5BA6A7D6EE70ED030DD2100850E708742D9`.


## 0.12. FIX №5.5.1 — стабилизация управляющего контура

Исходный HEAD: `f13df42`. HEAD кода FIX: `1a72387`.

- Каждая `NativeActionTracking` имеет deadline 5 с. `ShowCoordinator::expire`
  освобождает очередь, публикует `last_operation_outcome` и не повторяет
  действие автоматически. Позднее подтверждение игнорируется.
- Offline Agent, смена session_id, Chairman/CaptureControl и замена группы
  отменяют относящиеся к ним ожидания.
- Локальные `LocalNativeObservation`/`LocalOperatorClick` содержат GroupId,
  SHA-256, engine generation и authority epoch; проверка выполняется в
  ShowRuntime до применения.
- `operator_runtime_follow_group` не откатывает локальный PowerPoint по
  старому target и после исчерпания очереди: явная команда оператора должна
  быть новее локального наблюдения.
- Операторский и Agent-side COM tracking используют ограниченные FIFO вместо
  единственного Option; completion сопоставляется по request/operation id.
- Close/ForceFinish при Pending Start отправляются в runtime даже при
  устаревшем GUI snapshot; поздний Start A не остаётся открытым и не закрывает B.
- `IdentityObserved` получает generation, зафиксированную при запуске
  sync-набора, а не текущую generation MaterialSnapshot.
- Terminal results материалов доставляются отдельным резервным каналом
  Application Runtime; повторный terminal result не применяется второй раз.

Probe проверяет timeout очереди, offline, reconnect, stale local observation,
10 быстрых Next, out-of-order/duplicate completion, chairman authority,
Start A → Close → Start B, stale hash generation и duplicate preparation result.


## 0.12. Пакет №5.6.1 — local engine и correlation

Application Runtime теперь назначает generation локального движка и передаёт
её через `LocalOpen`; adapter подтверждает identity, а не выбирает
актуальность. `LocalEngine(Idle)` закрытого поколения не уничтожает новый
движок, `Active` старого поколения не открывает его повторно.

В AgentShow `status.operation_id` публикуется только terminal completion
конкретного `request_id`. Промежуточная позиция предыдущего действия больше
не может подтвердить новое. OperatorPpt и AgentShow имеют bounded FIFO по 32
записи с индивидуальным deadline 5 с и явным `Unconfirmed`; слепой повтор
Next/Previous запрещён.

`ShowCoordinator::on_offline` отменяет NativeAction только для текущего
participant/authorized session. Поздний Offline старой сессии не затрагивает
новое подключение.

Fleet Protocol 4, WSS/TLS и форматы не менялись. Полный Fleet material
publication/sync handle остаётся в №5.6.2.


## 0.13. Пакет №5.6.2 — единый desired set

`MaterialRuntime` стал единственным композитором Fleet desired set: материалы
`i:<MaterialId>` и application-owned audio `a:<TrackId>` публикуются одним
`SyncMaterials`. `fleet_publish_materials` больше не вызывает
`sync.set_materials`; он только переносит sync observations в MaterialService.
При старте нового sync handle Runtime получает `RepublishSync`.

Generation материала входит в source и обновляет `sync_material_generations`
тем же effect. Sync handle, transfer workers, per-Agent readiness и ControlResult
пока остаются GUI-owned; их перенос не заявляется. Fleet Protocol 4 не менялся.

## 0.14. Пакет №5.6.3 — Fleet Sync owner и result identity

Владельцем синхронизации стал `application::sync::SyncService` внутри
Application Runtime:

- lifecycle `fleet::sync::Handle` (start/stop, Controller generation binding);
- единый desired set материала+аудио с generation публикации;
- transfer progress/retry/cancel и сетевые лимиты;
- per-Agent readiness и session identity;
- shutdown confirmation worker'а.

GUI `fleet_controller_start` больше не создаёт handle: он отправляет
`SyncCommand::Start`, получает sender существующего worker'а из
`ApplicationHandle::sync_sender()` и передаёт его Controller server. Все
наблюдения (`IdentityObserved`, `UpdateTransferState`, `UpdateAgentReadiness`)
применяет runtime, поэтому GUI repaint не участвует в readiness.

Внутренний контракт sync worker расширен `SetMaterialsWithGenerations` и
`MaterialStatus.generation`; Fleet Protocol 4, WSS/TLS и форматы не менялись.
Повторная публикация того же пути с новой generation пересчитывает SHA, а
`HashJob`/`HashDone` несут внутренний token: поздний результат Retry или старого
поколения не становится актуальным. `SyncSnapshot` не публикует готовность, пока
поколение worker'а не совпало с desired set. Платформенный Raster export и полная
Preview orchestration остаются в №5.6.4.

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
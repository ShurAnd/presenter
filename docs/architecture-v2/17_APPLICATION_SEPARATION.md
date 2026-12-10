# 17. Отделение прикладной логики от GUI (пакет №5)

Статус: **5.3 и 5.4 реализованы в согласованных границах; компиляция и
headless-probe PASS; физическая приёмка PENDING.** Авторитетный список материалов
и состояние мероприятия перенесены в Application Runtime; GUI читает snapshots
и отправляет команды. Preview/thumbnail workers, COM, Raster export, offline,
Vinteo и операторские движки пока остаются платформенными адаптерами egui.
Причины и точные границы перечислены ниже и в
[19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

> **Обновление пакетов №5.3/5.3.2.** Приём Fleet events и Agent registry
> принадлежат `application::fleet::FleetService`; GUI получает read-only
> `FleetSnapshot` и bounded `FleetForward`. ShowCoordinator принадлежит
> `application::show::ShowService`, выполняемому на legacy egui-потоке.
> App больше не содержит поля `ShowCoordinator`; навигация идёт через
> ShowService, остальные **58** mutate call sites используют явный
> `transitional_mut()`. Подробности —
> [18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md).
>
> **Обновление пакета №5.3.3.** Исполнение media/native/video/GoTo/GoToClick
> вынесено в `application::show_dispatch` с `FleetCommandSink`,
> `RasterDispatchPort` и структурированным `DispatchResult`. Причина
> аварийной остановки Fleet сохраняется после `ServerStopped`/detach.
> ShowSnapshot получил `revision`, Start/Close/ForceFinish используют
> `ShowTransaction`. Production `transitional_mut()` сокращены с 58 до 40.
> ShowService по-прежнему выполняется на legacy egui-потоке; перенос в
> application-runtime — следующий пакет.
>
> **Обновление пакета №5.3.4.** ShowService перенесён в существующий
> Application Runtime; App больше не содержит ShowService и читает
> `ShowSnapshot` только через `ApplicationSnapshot`. Production
> `transitional_mut()` из GUI — **0**. Команды показа идут через
> `AppCommand::Show`, Fleet show-события обрабатываются до GUI-forward,
> прикладные сроки показа обслуживает `ShowTick`, а платформенные effects
> возвращаются в legacy adapter типизированным контрактом. Подробности ниже и
> в [18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md).
>
> **FIX №5.3.4.1.** PlatformEffect получил group/material identity; completion
> доставляется через bounded retry-очередь, имеет deadline и статусы
> Queued/Dispatched/Completed/Failed/Cancelled/Unconfirmed. Pending Start не
> запускает локальные действия до `ShowAccepted`; Chairman video исполняется
> только через application effect. Операции различают Dispatching/Partial/
> Failed. Итоговый HEAD кода FIX: `5eeb609`.
>
> **Обновление пакета №5.4.** `MaterialService`/`EventService` стали
> авторитетными владельцами списка материалов и мероприятия; `App.session.items`
> — только проекция `MaterialSnapshot`. ShowRuntime получает материал по
> `MaterialId` и authoritative SHA/pages. Подготовка имеет generation/очередь и
> terminal effects; Fleet sync публикует desired set из snapshot, а transfer/
> identity observations идут в MaterialService. Pending Start дополнительно
> связан с revision snapshot и может быть авторитетно отменён до Close.
> Итоговый HEAD кода: `334c329`. Подробности —
> [19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

## 1. Исходное состояние

- Ветка `v3.2`, исходный HEAD `79cb29380d3684f8fdd2793a3c2c90f5c6897b8a`.
- Один binary crate, `eframe::App::update` вызывал все прикладные tick'и.
- `App` содержал 57 полей, включая `ActiveShowStore`, prompt восстановления,
  `ShowCoordinator`, `FleetState`, `OperatorRuntime`, `VinteoState`, движки и
  визуальное состояние.
- `ActiveShowStore` создавался в GUI, его writer lock и 250-мс расписание
  принадлежали `ui_fleet`; без перерисовки окна запись и обработка сроков
  останавливались.

## 2. Фактически реализованная архитектура

```text
egui App (legacy adapter)
  ├─ application_pump(): события runtime, только адаптер
  ├─ recovery_observation(): снимок показа по запросу runtime
  ├─ команды Recovery*: submit → CommandReply
  └─ snapshot: readonly RecoveryView / operations / metrics
          │
          ▼
Application Runtime (поток `application-runtime`)
  ├─ RecoveryService  ← единственный владелец ActiveShowStore и prompt
  ├─ Scheduler        ← 100 мс store tick, 250 мс observation, 500/1000 мс finish
  ├─ Command queue    ← ограниченная, FIFO, CommandId
  ├─ Event queue      ← ограниченная, EventGap, snapshot авторитетен
  ├─ OperationRegistry← Accepted → Running → Completed/Failed
  └─ Snapshot cell    ← RwLock<Arc<ApplicationSnapshot>>, revision
          │
          ▼
платформенный wake callback → egui Context::request_repaint()
```

Runtime не импортирует `egui`, `eframe`, `TextureHandle`, `Context`, HWND, COM
или worker handles. `application/legacy.rs` — единственный переходный файл,
которому разрешено знать про `App`; он будет удалён после подключения нового
Controller GUI.

### 2.1. Владение состоянием

| Состояние | Прежний владелец | Новый владелец | Примечание |
|---|---|---|---|
| `ActiveShowStore`, writer lock | `App.active_show_store` | `application::recovery::RecoveryService` | перемещено |
| prompt восстановления, load error | поля `App` | `RecoveryService` + `RecoveryView` | перемещено |
| `finish_pending`, material/chairman hint, source error | поля `App` | `RecoveryService` | перемещено |
| расписание сохранения 250 мс / store tick | `eframe::update` | `application::scheduler` | перемещено |
| операции восстановления | не было | `OperationRegistry` | новое |
| `ShowCoordinator` | `App.show_control` | пока `App` (legacy) | не перемещён |
| `FleetState`, Controller/Agent handles | `App.fleet` | пока `App` | не перемещён |
| `Session.items`, `Show`, `PptState` | `App` | пока `App` | см. §5 |
| `OperatorRuntime`, `VinteoState` | `App` | пока `App` | см. §5 |
| preview/render/player/textures | `App` | пока `App` | GUI/engine слой |

`App` уменьшился с 57 до 48 полей: удалены 10 полей восстановления, добавлено
одно поле `application`.

## 3. Модель потоков

- Один поток `application-runtime` — единственный писатель прикладного
  состояния восстановления.
- GUI остаётся владельцем egui/окон/COM/движков; он не получает mutable
  references на runtime state.
- Все команды идут через ограниченный `SyncSender` (256 сообщений).
- Наблюдения о показе идут тем же каналом, но при заполнении безопасно
  пропускаются: следующий срок попросит новое.
- `snapshot` публикуется как `Arc<ApplicationSnapshot>` под коротким
  `RwLock`; GUI читает копию указателя, а не mutable state.
- `wake` — это только `Context::request_repaint()`. Он не вычисляет сроки и не
  выполняет прикладную логику.
- COM, HWND, PowerPoint worker, video surface и texture upload остаются на
  своих существующих потоках. Runtime не делает `unsafe impl Send/Sync` и не
  перемещает `App` целиком.

## 4. Команды, события и snapshot

### 4.1. Команды

Реализованный предварительный контракт:

```rust
AppCommand::Recovery(RecoveryCommand)

RecoveryCommand::Reload
RecoveryCommand::SaveCritical { saved, active }
RecoveryCommand::Flush { saved, active }
RecoveryCommand::TakePrompt
RecoveryCommand::Discard
RecoveryCommand::CancelPending
RecoveryCommand::SetEnabled(bool)
RecoveryCommand::SetFinishPending(bool)
RecoveryCommand::SetMaterialHint { source, item_id }
RecoveryCommand::SetChairmanHint(Option<String>)
RecoveryCommand::SetSourceError(Option<String>)
```

`CommandReply` различает `Accepted`, `Rejected`, `Prompt`, `Saved` и
`Discarded`. `Accepted` не означает завершение длительной операции.
`SaveCritical` синхронно возвращает результат записи, потому что вызывающий
код обязан отменить Open/Close при ошибке; это существующая семантика, а не
новая блокировка GUI.

`CommandId` присваивается runtime-клиентом. Сетевые `operation_id`, `show_id`,
`session_id`, `generation` и `transfer_id` не заменяются и не переупаковываются.

### 4.2. События

`ApplicationEvent`: `CommandRejected`, `StateChanged`, `RecoveryObservationDue`,
`RecoveryFinishDue`, `OperationFinished`, `EventGap`, `RuntimeStopped`.

Очередь событий ограничена 512 сообщениями. При переполнении ставится
`EventGap`; терминальные результаты операций остаются в snapshot, поэтому
критическое подтверждение не теряется в визуальном канале. GUI всегда может
перечитать snapshot по revision.

### 4.3. Snapshot

`ApplicationSnapshot` содержит:

- `revision`, `instance_id`, `mode`, `shutting_down`;
- `RecoveryView`: prompt/load error/finish pending/hints/write disabled/store
  error/last saved/tracking;
- `OperationView`: id, kind, label, state, message;
- `RuntimeMetrics`: iterations, commands, observations, deadline fires,
  snapshots, event gaps.

Snapshot не содержит COM/HWND/egui textures/worker handles/секретов. Он
заменяется целиком; revision монотонна в пределах runtime instance. Метрики
могут отставать до 1 секунды, если состояние не менялось; команда, меняющая
состояние, публикует snapshot до ответа.

## 5. Scheduler и независимость от перерисовки

`application::scheduler::Scheduler` — `BTreeMap<(Instant, seq), Task>`.
`run_runtime` ждёт `recv_timeout` до ближайшего срока или до 1 с без сроков;
busy loop и минимальный sleep отсутствуют. За одну итерацию обрабатывается не
более 32 входов и 64 сроков; при переполненной очереди итерация не спит, чтобы
сохранить справедливость.

Сроки:

| Срок | Интервал | Что делает |
|---|---:|---|
| `RecoveryTick` | 100 мс | `store.tick`, результат фоновой записи, 250-мс observation, ошибки store |
| `RecoveryObservationDue` | 250 мс, только active/retired | просит адаптер прислать новый снимок показа |
| `RecoveryFinishPoll` | 500 мс | при `finish_pending` и активном Controller просит адаптер повторить Close |

Частота `eframe::update` не участвует в этих интервалах. Если окно не
перерисовывается, store продолжает забирать результаты записи и хранить
последнее наблюдение; GUI догоняет состояние по snapshot/EventGap. Полное
прикладное восстановление ShowCoordinator по-прежнему требует GUI-адаптера,
потому что ShowCoordinator ещё не перемещён.

Headless-проверка без окна:

```powershell
cargo run --quiet -- --application-probe
# APPLICATION_PROBE OK instance=... revision=4 commands=5 deadlines>=1 snapshots>=4 state_removed=true
```

Probe пишет только во временный каталог, не использует профиль пользователя и
проверяет загрузку prompt, `TakePrompt`, `Discard`, `SetEnabled`, `Flush`,
публикацию snapshot, сроки и подтверждённую остановку.

## 6. Shutdown lifecycle

Порядок для Controller:

1. `begin_shutdown_controller` запрещает новые действия и запускает остановку
   preview/thumbnail/operator/Vinteo/Fleet; `fleet_recovery_flush` отправляет
   финальный `Flush` в runtime и ждёт подтверждения записи.
2. После остановки Fleet/движков `application.request_shutdown()` ставит
   `Shutdown` в очередь; `barrier.add_flag("ApplicationRuntime", done_flag)`.
   Runtime останавливается последним, чтобы поздние события закрытия уже не
   меняли восстановимое состояние.
3. Runtime завершает цикл, делает `shutdown_flush`, публикует финальный
   snapshot, ставит `done` и только затем поток выходит.
4. Барьер считает runtime завершённым только по `done`. Timeout не является
   подтверждением и не разрешает новый runtime.
5. Синхронная ветка `shutdown_controller` вызывает `shutdown_blocking`, который
   ждёт `done` (не более 8 с) и join; timeout считается FAIL, а не успехом.

`Drop` runtime использует неблокирующую доставку `Shutdown`, чтобы не
задерживать GUI, если поток занят диском.

## 7. Маршруты восстановления

```text
Старт Controller
  → ApplicationHandle::start
  → RecoveryService::open + recovery::load
  → snapshot.recovery.prompt

GUI update
  → application_pump
      → RecoveryObservationDue → recovery_snapshot_for_observation → observe
      → RecoveryFinishDue     → fleet_close_presentations → SetFinishPending(false)
      → CommandRejected/EventGap/RuntimeStopped → journal/status

Оператор: «Продолжить/Завершить»
  → recovery_take_prompt (runtime очищает prompt)
  → существующий fleet_recovery_continue восстанавливает ShowCoordinator
  → SetEnabled(true), SetFinishPending, hints
  → SaveCritical

Закрытие/запуск группы
  → fleet_recovery_save_critical требует disk-ack
  → при ошибке ShowCoordinator откатывается, команды Agent не отправляются
```

## 8. Что осталось в GUI и почему

| Подсистема | Состояние | Причина | Следующий шаг |
|---|---|---|---|
| `fleet_poll`, Fleet events, registry | **5.3: receiver+registry в runtime**, `fleet_poll` только Forward | `FleetSnapshot` и bounded bridge | №6–8 |
| `show_control_tick`, navigation, restore | **5.3.4: ShowService в Application Runtime; команды через `AppCommand::Show`, события/сроки/dispatch — в runtime** | GUI получает `ShowSnapshot`; production `transitional_mut` = 0 | 5.4 (материалы/preview) |
| `Session`/материалы | в `App` | `Item` смешивает domain, статусы подготовки и engine ids; `add_local` запускает renderer/PPT worker | 5.4 |
| `Offline` export/import | в `App`/`ui_operator` | оркестрация Raster, `PreviewEngine` и file dialogs; сам worker уже фоновый | 5.6 |
| `OperatorRuntime` | в `App` | COM/окно/сцена/PPT worker и UI-thread ownership | 5.6 + №8 |
| `Vinteo` | в `App`/`vinteo` | worker уже независим, но state/форма/секреты и UI сильно связаны | 5.6 |
| preview/render/player | в `App` | egui textures, PDFium/mpv/COM, GPU resources | №8 |
| `journal_tick`/health/keep_awake | в `ui` | Win32-политика и отображаемые строки | 5.7 |

`fleet_recovery_state_tick` удалён из `update`; его работу выполняет runtime.
Остальные перечисленные tick'и пока вызываются из GUI и не выдаются за
перенесённые.

## 9. Смешанные структуры и карта переноса

| Структура | Категории | Решение пакета №5 |
|---|---|---|
| `Session` | domain (items, next_id), application (dirty, saved_list), engine (show, show_gen) | не переносить целиком; items/next_id — кандидат 5.4 |
| `StageState` | platform (HWND/visible), domain (screen, timer), GUI (cursor, focus) | оставить; №8 |
| `PptState` | engine/platform (COM, HWND, phases), application (pending_open) | оставить; №8 |
| `Net` | infrastructure/legacy transport | не трогать; legacy |
| `RenderState` | engine + GPU textures | GUI/engine adapter; №8 |
| `PlayerState` | engine/audio | оставить; №8 |
| `Ui` | GUI (tab, hover, dialogs, status) | остаётся в GUI |
| `FleetState` | infrastructure + application registry/UI status | разделять после Fleet port |
| `OperatorState` | GUI (layout/selection) | остаётся в GUI |
| `OperatorRuntime` | engine/platform + application intents | не переносить без UI-thread контракта |
| `ShowCoordinator` | domain/application | единственный владелец; не дублировать |
| `PreviewEngine` | engine + cache | оставить; №8 |

## 10. Временные адаптеры

- `src/application/legacy.rs` — `impl App` для snapshot, команд, observation и
  pump. Явно помечен как переходный; удалить после подключения нового GUI.
- `App::application_pump` — вызов из `eframe::update`; это адаптер доставки
  событий, а не прикладной tick.
- `ApplicationHandle::test_*` (`#[cfg(test)]`) — детерминированная подмена
  store/prompt/enabled для существующих recovery-тестов. В production
  недоступны и не являются вторым владельцем.
- `ActiveShowStore::disabled` — явный runtime без writer lock для Agent/тестов;
  не маскирует ошибку: `write_disabled` и причина видны в snapshot.

## 11. Метрики

Методика: tracked `src/**/*.rs`; test-only файлы и inline `#[cfg(test)] mod
tests` считаются отдельно; baseline измерен на HEAD `79cb293` тем же скриптом.
Абсолютные значения отличаются от таблицы пакета №4 примерно на 578 строк из-за
границы inline test regions; сравнение «до/после» выполнено одной методикой.

| Метрика | До | После |
|---|---:|---:|
| Строки рабочего Rust-кода | 86 738 | 88 441 (после 5.3.2: 90 037) |
| Строки тестового Rust-кода | 44 236 | 44 232 |
| Исходные Rust-файлы | 163 | 173 |
| Поля `App` | 57 | 48 |
| Прикладные структуры состояния | 0 | `RecoveryService`, `ApplicationSnapshot`, `OperationRegistry`, `Scheduler`, `RuntimeState` |
| GUI-зависимые прикладные маршруты | 14 tick-входов | 13; recovery tick удалён, остальные перечислены в §8 |
| Прикладные вызовы из GUI update | 14 | 13 + адаптерный `application_pump` |
| Независимые application workflows | 0 | 3: recovery persistence, scheduler, shutdown |
| Временные legacy adapters | 0 | 1 (`application/legacy.rs`) + 2 тестовых хука |
| Подавления `dead_code` | 47 | 47 |

Дополнительно: 9 полей удалено из `App` (10 recovery-полей, 1 `application`);
новых `unsafe` нет; `allow(dead_code)` не добавлены.

### 11.1. Пакет №5.3.3

| Метрика | 5.3.2 | 5.3.3 |
|---|---:|---:|
| Production `transitional_mut()` | 58 | 40 |
| Прямые `show_service.clone()` rollback в GUI | 3 | 0 |
| `src/application` файлов | 12 | 13 |
| `src/application` строк | ~3 651 | 4 156 |
| Новый независимый модуль | — | `application/show_dispatch.rs`, 473 строки |
| ShowSnapshot revision | нет | есть |
| ShowTransaction | нет | Start/Close/ForceFinish |

### 11.2. Пакет №5.3.4

| Метрика | 5.3.3 | 5.3.4 |
|---|---:|---:|
| Владелец ShowService | App (egui thread) | Application Runtime |
| Поле `App.show_service: ShowService` | есть | удалено |
| Production `transitional_mut()` из GUI | 40 | **0** |
| Команды показа | прямые вызовы ShowService | `AppCommand::Show(ShowCommand)` |
| ShowEvents | GUI + ShowService | runtime до GUI-forward |
| Show deadlines | GUI tick | `ScheduledTask::ShowTick` |
| Платформенные effects | прямые UI-вызовы | `PlatformEffect` + completion |
| ShowSnapshot | отдельный | внутри `ApplicationSnapshot` |

Коммиты 5.3.4: `22e1713` (граница A), `e2e1999` (владелец B),
`dbbca31` (документация), `85f5604` (pending/timeout fix),
`ed269b7` (test-only mutability cleanup), `fa55c02` (effect view revision),
`18c8c92` (disconnect notification), `2765715` (raster total).
Итоговый HEAD кода: `2765715`.

## 12. Проверки пакета

Выполнено:

- `cargo check` — PASS.
- `cargo check --all-targets` — PASS.
- `cargo check --all-targets --features stage761-test-driver` — PASS.
- `cargo run --quiet -- --application-probe` — PASS, вывод:
  `APPLICATION_PROBE OK ... revision=29 commands=21 deadlines=18 snapshots=29 cancelled=256 state_removed=true`.
- Сквозной runtime-маршрут probe: StartShow → Next → GoTo → Chairman →
  Close → ForceFinish через `AppCommand::Show`; snapshot содержит ShowSnapshot.
- `App` не содержит поля ShowService; production `transitional_mut()` из GUI
  отсутствует, direct `execute_actions` вызывается только из runtime и probe.
- `git diff --check` — PASS.
- Проверка module declarations/dependency direction — `application` не содержит
  egui/eframe/COM/HWND; `legacy.rs` — единственный адаптер к `App`;
  `show_dispatch.rs` не импортирует App/egui/Context/TextureHandle/HWND/COM.
- Production `transitional_mut()` измерены тем же скриптом: 58 на `42ceeae`,
  40 после 5.3.3; изменений Fleet Protocol 4 и форматов данных нет.
- Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1, форматы мероприятий,
  OOXML-прототип и старый операторский PowerPoint не изменялись.
- Release `presentator.exe` собран `scripts/build_release.ps1 -SkipTests`
  (тесты не запускались): `target/release/presentator.exe`, 83 061 248 байт,
  SHA-256 `CDE8AD99C9C433FE79C6CC1FD7519BED65CD6DE568DD5429D2D3B7F1FAC07C6A`.
  Release-EXE с `--application-probe` завершился с кодом 0
  (`revision=23 commands=19 deadlines=6 snapshots=23 cancelled=0`).

Не выполнялось по решению владельца: полный/частичный `cargo test`,
`cargo test --list`, Clippy, `cargo audit`, Fleet Lab, Vinteo smoke.

## 13. Риски и ограничения

- Перенесён только recovery и сетевое исполнение основных NavigationPlan;
  Close/Open/transition/recovery dispatch, платформенные эффекты и часть
  Fleet event handlers всё ещё в GUI. Нельзя называть всё ядро headless или
  кроссплатформенным.
- ShowService выполняется на egui-потоке; `ShowSnapshot.revision` и
  `ShowTransaction` подготовлены, но не заменяют будущий command/reply API.
- `CRITICAL_OVERFLOW` остаётся process-global; причина остановки сохраняется,
  но флаг не привязан к экземпляру Controller.
- Материалы/Raster readiness и recovery asset lookup всё ещё частично
  используют GUI-наблюдения; полный перенос материалов — пакет №5.4.
- Платформенные effects имеют completion, но реальное закрытие COM/локального
  окна по-прежнему подтверждается существующими platform events.
- `SaveCritical` синхронно ждёт disk-ack; это сохраняет прежнюю семантику
  отмены Open/Close, но GUI-поток может ждать записи.
- `--application-probe` проверяет инфраструктуру восстановления, а не
  физический показ, COM, Agent, Vinteo или сеть.
- Snapshot recovery содержит локальный путь материала (`material_source`) как
  и прежний recovery-файл; это не секрет, но путь не должен попадать в
  публичный API без решения пакета №9.
- При переполнении event-канала GUI получает `EventGap`; обязательный переход
  на snapshot реализован, но полноценный EventSeq/reconnect — пакет №9.
- Runtime не переживает падение процесса; durable state остаётся в
  `fleet_active_show.json` с прежним форматом.
- Расхождение пакета №4: отчёт содержит 68 DEFER_DELETE, машинный реестр — 59;
  списки не являются разрешением на удаление. Зафиксировано в `docs/backlog.md`.

## 14. Физическая приёмка пакета №5

Проверить вручную (PENDING):

1. Запуск Controller и Agent, подключение Agent.
2. Синхронизация материалов и запуск PPTX Native/Raster.
3. PDF, изображения, видео и Seek.
4. Фон, таймер, часы.
5. Restore, reconnect, Chairman Lock, Force Finish.
6. Vinteo: подключение, вызов, завершение, отсутствие автоподключения.
7. Сохранение мероприятия, закрытие приложения, смена режима.
8. Свёрнутое окно: сетевые события и recovery-сроки продолжают обрабатываться.
9. Фоновые операции без непрерывной перерисовки.
10. Повторный запуск `--application-probe` и отсутствие пользовательских
    файлов после него.

Критерий независимости runtime от GUI: при свёрнутом/неперерисовываемом окне
recovery store продолжает `tick`, а после возобновления GUI получает
актуальный snapshot и `EventGap`, если события были пропущены. Полный перенос
Fleet/ShowCoordinator ещё не выполнен и отдельно проверяется в следующих
пакетах.

## 15. Рекомендации перед пакетом №6

1. Не считать `application/legacy.rs` постоянной архитектурой; удалить после
   появления Tauri-адаптера.
2. Следующим вертикальным срезом сделать **Fleet transport event intake**:
   вынести приём `ControllerEvent`/`AgentEvent` и registry в application, а
   GUI оставить отображение и отправку intents. Без этого ShowCoordinator
   нельзя безопасно переносить.
3. Для ShowCoordinator сначала определить `FleetCommandSink`/`ShowEffectSink`
   порты и синхронные use cases; не создавать второй координатор и не
   копировать generation/show_id.
4. Материалы переносить вместе с `Out::Prepared` и engine ids, но без
   `TextureHandle`; preview описывать `ResourceId + revision`.
5. Vinteo переносить только после отделения формы/секретов; сохранить
   `DPAPI`, отсутствие автоподключения и «не трогать разговор на кодеке».
6. Пакет №6 (папки/модули) начинать после стабилизации этих портов; не
   смешивать его с изменением semantics.
7. Для пакета №9 добавить EventSeq/reconnect, snapshot materials/devices,
   явный `Accepted != Completed` и отмену длительных операций.

## 16. Обновление пакета №5.4

Пункты 2–4 предыдущего раздела частично выполнены: Fleet ingress уже в
`FleetService`, ShowCoordinator — в `ShowRuntime`, авторитетные материалы — в
`MaterialService`/`MaterialRuntime`, мероприятие — в `EventService`.
`Session.items` — проекция `MaterialSnapshot`. Оставшиеся платформенные
зависимости (preview/thumbnail/COM/Raster workers, offline, sync Handle) явно
перечислены в [19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).
Перед №6 следует стабилизировать эффекты этих workers и физическую приёмку
5.3/5.4, а не создавать второй runtime.


## 5.5. OperatorRuntime boundary

Прикладные решения operator authority, desired/observed position,
NativeAction ordering и engine identity/generation перенесены в
ShowCoordinator/PlaybackSnapshot. OperatorRuntime остаётся платформенным
adapter'ом для COM/HWND/PDF/video/image/texture и фактического open/close;
его application-lifecycle перенос — пакет №5.6. `App` не получил новых полей.


## 5.6.1. Граница OperatorRuntime

`operator_runtime.rs` больше не владеет прикладным решением об
open/close/замене материала. Его production-роль — платформенный adapter:

- исполняет `LocalOpen`/`LocalClose` на UI-потоке;
- подтверждает application-assigned `generation` в `PendingOpen`;
- публикует `LocalEngineObservation` только как факт;
- по-прежнему владеет COM/HWND/PDF/video/image worker'ами и их release.

`PlaybackRuntime` живёт в Application Runtime, входит в существующий
Scheduler (`PlaybackTick`) и публикует lifecycle snapshot без GUI repaint.
GUI-вызовы `operator_runtime_open_current`/`close_material` в production
отсутствуют; остались тестовые обёртки. `App` не вырос (62 поля).

Границы, которые ещё не перенесены: PreviewEngine/TextureHandle/viewport,
standalone NativeAction, standalone video transport, sync handle и строка
Agent readiness (№5.6.2). Подробности: документ 20.


## 5.6.2. Audio и остаточные границы

`AudioService` внутри Runtime владеет списком треков и playback policy;
`App.player.engine` в production удалён (test-only legacy сохраняется для
существующих тестов). GUI читает `ApplicationSnapshot.audio` и отправляет
`AppCommand::Audio`.

`PlaybackRuntime` доставляет terminal Close/Open независимо от ветки
`operator_runtime_tick`, удерживает CloseCurrent suppression и отменяет
stale LocalOpen. Standalone Step/VideoControl идут через effects.

Остаются GUI/platform: PreviewEngine и TextureHandle, VinteoState и worker
start с DPAPI secret, Offline ExportJob/ImportJob и raster orchestration.
Точные маршруты и блокеры: документ 21.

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
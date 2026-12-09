# 18. Fleet и ShowCoordinator: фактическая граница пакетов №5.3/5.3.2

Статус: **5.3.2 выполнен в границах текущего этапа.** ShowCoordinator перенесён
в `application::show::ShowService`; App больше не владеет координатором.
ShowService выполняется на legacy egui-потоке, не в application-runtime thread.
Основные команды навигации идут через ShowService; остальные mutate-маршруты
явно помечены `transitional_mut()` и должны быть перенесены в 5.3.3/5.4.
Полный независимый ShowService runtime ещё не реализован — это следующий этап.

## 1. Что перенесено

| Компонент | Владелец | Примечание |
|---|---|---|
| `Receiver<FleetEvent>` | `application::fleet::FleetService` | единственный authoritative consumer |
| `AgentRegistry` | `FleetService` | GUI получает `Arc<AgentRegistry>` read-only snapshot |
| server state (running/address/error) | `FleetService` | публикуется в `FleetSnapshot` |
| `ControlResultRecord` drain | `FleetService` | обычный поток; GUI не читает очередь |
| Fleet event application для registry | `FleetService` | AgentUpsert/Activity/Offline/Rejected/Removed/CommandResult |
| Fleet → GUI forwarding | bounded `FleetForward` bridge | `AgentUpsert` с `was_online`, остальные события |
| command timeout/Pending | `ApplicationHandle` + `CommandJournal` | поздний результат по `CommandId` |
| shutdown | stop flag + final `ShutdownReport` | отдельно от `done` |
| operation limits | `OperationRegistry` | active 32 / history 128 |
| recovery store/prompt/сроки | `RecoveryService` | из пакета №5 |
| `ShowCoordinator` | `application::show::ShowService` | 5.3.2; тот же поток, что egui |
| Show read-only view | `ShowService` (`Deref` + `ShowSnapshot`) | без `DerefMut` |
| Navigation commands | `ShowService::{next,prev,go_to,native_action,synchronize}` | реальные production-маршруты |
| Остальные mutate show | `transitional_mut()` | 58 production call sites; 5.3.3/5.4 |

GUI больше не читает `controller.rx`; поле удалено. `ControllerHandle` стал
`Arc<ControllerHandle>` — это thread-safe service handle, а не второй владелец
прикладного состояния. Runtime использует его для reconcile/control results,
GUI — для отправки намерений.

## 2. ShowService (5.3.2)

`src/application/show.rs`:

- `ShowService` — единственный владелец `ShowCoordinator`, не зависит от `App`
  и не импортирует egui/eframe/TextureHandle/Context.
- `Deref<Target = ShowCoordinator>` — read-only представление; `DerefMut`
  отсутствует.
- `transitional_mut()` — явный переходный доступ для ещё не перенесённых
  mutate-маршрутов. В production осталось **58** таких call sites (baseline
  оценивается в **117**), плюс 8 navigation/start call sites через
  ShowService.
- `ShowSnapshot` — компактный immutable снимок: group/material/kind/target,
  participants desired/confirmed/online/phase/slide/click, selected targets,
  control source, chairman hint, navigation availability, restore/closing.
- Навигация `Next`, `Previous`, `GoToSlide`, `NativeAction`, `Synchronize`
  реально вызывается из `show_next`, `show_prev`, `show_go_to`,
  `show_native_action`, `show_synchronize`.
- `start_with_modes` также вынесен в ShowService для production Start.
- ShowService выполняется на том же потоке, что и legacy GUI; это осознанное
  промежуточное состояние. Application-runtime thread не используется.

### Что не перенесено

- `dispatch_navigation_plan`, `dispatch_recovery_open`,
  `dispatch_transition_open`, `fleet_display_transition_tick`.
- `sync::Handle`, Raster-подготовка и material lookup.
- `OperatorRuntime`/локальные engine effects.
- Recovery observation о текущей группе (строится в GUI из ShowCoordinator).
- Start/Close/Restore/Chairman/video/media/status/recovery/transition/deadlines:
  остаются через `transitional_mut` (58 production call sites).

### Блокирующие зависимости ShowCoordinator

1. **Чтение состояния:** 111 обращений `show_control.active()` и ещё десятки
   read-only методов в `ui_fleet`, `ui_operator`, `operator_runtime`, recovery,
   preview и tests.
2. **Мутации:** около 50 вызовов, возвращающих `NavigationPlan`/`StartPlan`/
   `CloseSummary`, а также `&mut next: impl FnMut() -> u64`.
3. **Эффекты:** `dispatch_navigation_plan` одновременно обращается к
   `ControllerHandle`, `sync`, Raster, OperatorRuntime, материалам и UI status.
4. **Платформа:** локальные video/COM/PPT effects требуют UI thread; их нельзя
   выполнять в scheduler напрямую.
5. **Rollback:** восстановление после ошибки durable-записи использует
   `show_control.clone()` и замену координатора; для application-owned
   координатора нужен явный transaction/replace protocol, а не второй владелец.
6. **Recovery:** `fleet_recovery_snapshot` использует Session/ShowCoordinator;
   без application snapshot материалов и show effect ports нельзя формировать
   observation полностью в runtime.

Поэтому создание `Arc<Mutex<ShowCoordinator>>` или второй копии запрещено и не
выполнялось.

## 3. Fleet event route

```text
WSS worker
  → SyncSender<FleetEvent>
  → FleetService::poll (runtime thread)
      ├─ registry apply
      ├─ server/control-result state
      └─ FleetForward bridge (bounded 256 + backlog 512)
              ↓
          GUI application_pump/fleet_poll
              ├─ ShowService (тот же поток)
              │    ├─ navigation → NavigationPlan
              │    └─ transitional mutate
              └─ панели/статусы
```

`emit` больше не вызывает блокирующий `SyncSender::send` внутри async
сетевого loop. `AgentActivity` — coalescible telemetry; `ControlResult` имеет
отдельную очередь. Если не удаётся доставить другое критическое событие,
`CRITICAL_OVERFLOW` останавливает текущий Controller, `ControllerSnapshot`
содержит причину, runtime помечает registry offline, GUI показывает ошибку и
выполняет reconciliation. Неизвестный результат не выдаётся за успех.
Overflow явно считается в `event_overflows`. Shutdown не блокируется
переполненной очередью.

### Generation

`FleetService` присваивает новый `generation` при каждом `Attach`. Detach не
меняет поколение, чтобы финальные terminal `ControlResult` остановленного
Controller дошли до того же GUI-поколения. Forward-события несут generation;
GUI игнорирует события старого поколения. Старый `ServerStopped` после нового
Attach не влияет на новый сервер. `FleetSnapshot.generation` доступен GUI.

### ControlResult

Production GUI больше не вызывает `drain_control_results`; единственный
потребитель — `FleetService`. При Detach runtime забирает оставшиеся результаты
в bounded backlog до освобождения service handle. Terminal results не
очищаются без учёта их поколения/операций.

## 4. FleetSnapshot

`ApplicationSnapshot.fleet` содержит:

- `registry: Arc<AgentRegistry>` (agents, session_id, capabilities, state,
  last_seen/last_result, rejections);
- `attached`, `generation`, `server_running`, `server_address`, `server_error`;
- `pending_forward`, `backpressure`, `forwarded_events`, `event_overflows`.

Не содержит секретов, TLS-ключей, DPAPI, worker handles и COM/egui-типов.
Registry обновляется runtime; GUI не мутирует его. Тестовый
`test_registry_mut` доступен только под `cfg(test)`.

## 5. P0: команды и shutdown

### Timeout

`ApplicationHandle::submit` больше не превращает timeout в `Rejected`.
`FleetCommand::Attach` при `Pending` не останавливает уже запущенный сервер:
GUI хранит `CommandId` и проверяет результат в `fleet_poll`; повтор Attach не
выполняется.

- команда не принята до постановки в очередь → `Rejected`;
- команда в очереди/исполняется дольше срока ожидания → `Pending { command }`;
- результат ищется через `command_result(CommandId)`;
- `CommandReply::Cancelled { command }` — команда была в очереди при shutdown;
- автоматический повтор не выполняется.

`CommandJournal` хранит до 256 последних результатов. Критический
`SaveCritical` при `Pending` считается неизвестным результатом: Open/Close
отменяется, durable-запись не объявляется успешной.

### Shutdown

- `stop: AtomicBool` и отдельный `Wake`; `request_shutdown` не блокирует GUI.
- Runtime проверяет stop flag не позднее ближайшего 100-мс срока/пробуждения.
- Новые команды после stop отклоняются.
- Команды, оставшиеся в очереди, получают `Cancelled`, не исполняются.
- `done` выставляется только после `shutdown_flush`.
- `ShutdownReport` отдельно содержит `flush_error`, `cancelled_commands`,
  `unflushed_forward_events`; ошибка финальной recovery-записи журналируется и
  видна в snapshot, а не игнорируется.
- ShutdownBarrier ждёт `done`; timeout не является подтверждением.

### OperationRegistry

- `MAX_ACTIVE_OPERATIONS = 32`; активная операция не вытесняется.
- `MAX_OPERATION_HISTORY = 128`; завершённые записи ограничены.
- `begin` возвращает явную ошибку при переполнении; команда получает
  `Rejected(operation_limit)`.
- Очередь команд ограничена 256; `try_submit` возвращает `runtime_busy`.

## 6. Probe

`--application-probe` использует production runtime и временный store.

Проверяется:

- загрузка/`TakePrompt`/`Discard`/`SetEnabled`/`Flush`;
- публикация snapshot, scheduler deadlines;
- **Pending** после timeout и поздний `command_result`;
- заполнение очереди (`runtime_busy`) и shutdown при заполненной очереди;
- `Cancelled` и `ShutdownReport`, отказ новой команде после stop;
- Fleet `Attach` через настоящий `sync_channel<FleetEvent>`;
- `ServerStarted`, `AgentUpsert`, session identity, capabilities;
- устаревший `AgentOffline` не меняет новую сессию;
- `FleetForward` конкретного generation;
- повторный Attach меняет generation;
- актуальный offline, `AgentRemoved`, `FleetForward`, `Detach`;
- ShowService без egui: Start с двумя Agent, Next, Previous, GoToSlide,
  immutable `ShowSnapshot`, material identity и 2 участника;
- отсутствие пользовательского профиля/файлов после probe.

Не проверяется probe:

- реальный WSS/TLS транспорт и настоящий Agent;
- `ControlResultRecord` через реальный ControllerHandle;
- ShowCoordinator/effect ports;
- физическая приёмка GUI.

Release probe проверяет Fleet/recovery/snapshot, но debug-only сценарии
timeout/queue выполняются только в debug-сборке (`cfg(debug_assertions)`).

## 7. Оставшиеся GUI-вызовы

`App::update` по-прежнему вызывает:

```text
application_pump
fleet_poll            ← теперь дренаж FleetForward, не authoritative rx
fleet_publish_materials
show_control_tick     ← ShowCoordinator ещё в GUI
operator_tick
operator_runtime_tick
offline_export_tick
poll
preview_tick
media_thumbnail_tick
poll_vinteo
vinteo_sync
journal_tick
```

Это означает, что Fleet registry/server application processing уже не зависит
от repaint, но show navigation, raster/operator effects и recovery observation
всё ещё зависят от GUI. Нельзя называть весь Controller headless.

## 8. Временные адаптеры

- `application/legacy.rs` — snapshot/command/event pump.
- `FleetForward` — ограниченный мост Fleet events к legacy ShowCoordinator.
- `App::fleet_poll` — обработка Forward и панелей; registry не мутирует.
- `ControllerHandle` Arc — shared service handle, не владелец registry.
- GUI-дренаж control results при stop — только терминальная страховка shutdown.
- `test_registry_mut` — test-only.

Все адаптеры подлежат удалению после ShowCoordinator/effect-port переноса.

## 9. Метрики и проверки

Методика — как в документе 17 (tracked `src/**/*.rs`, inline tests отдельно).

| Метрика | До 5.3 | После |
|---|---:|---:|
| Рабочий Rust | 88 441 | 90 037 |
| Тестовый Rust | 44 232 | 44 244 |
| Rust-файлы | 173 | 175 |
| Поля `App` | 48 | 49 (pending Attach; ShowService вместо ShowCoordinator) |
| Application-модуль, строк | 1 602 | 2 942 |
| Fleet ingress/registry | в GUI | runtime (`FleetService`) |
| Прямые ShowCoordinator mutate из GUI | ~117 | 58 `transitional_mut` + 8 ShowService navigation/start |
| ShowCoordinator read | ~175 | 176 через read-only ShowService |
| `cargo check --all-targets` | PASS | PASS |
| `cargo check --features stage761-test-driver` | PASS | PASS |
| `--application-probe` debug | PASS | PASS: `APPLICATION_PROBE OK ... commands=12 cancelled=256` |
| Release probe | PASS (5.2) | PASS, exit 0 |
| `cargo test`/Clippy/audit | не запускались | не запускались |

Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1, OOXML и форматы данных не
изменялись.

## 10. Риски и следующий срез

- Полный перенос ShowCoordinator требует:
  1. `ShowSnapshot` (immutable) и command/reply API;
  2. `FleetCommandSink` для network effects;
  3. `ShowEffectSink`/`LocalEngineCommandSink` с явным UI-thread контрактом;
  4. material identity snapshot для raster/OpenRaster;
  5. transaction/replace protocol для rollback после ошибки durable-записи;
  6. application-owned recovery observation.
- Пока эти порты не введены, `fleet_poll` остаётся переходным мостом, а
  ShowCoordinator — единственным владельцем show state в GUI. Второй
  координатор не создавался.
- Backpressure моста означает, что при очень долго не работающем GUI новые
  show-события задерживаются; критические события не выбрасываются.
- `ControlResult`/`CommandResult` имеют существующие ограниченные очереди;
  runtime увеличивает буфер, но не делает его бесконечным.
- Реальный WSS/TLS, reconnect и физический GUI требуют отдельной приёмки.

## 11. Артефакты 5.3

- Release: `target/release/presentator.exe`, **82 769 920 байт**, SHA-256
  `71BAB24120BF890E7497D24A391AE1FF68B6111F2D379A1140F49D2DB6F8BE98`.
- Release probe: exit 0.
- HEAD кода: `7087cf8`; итоговый HEAD с документацией фиксируется в ответе
  пакета.
- Архив внешнего ревью формируется отдельно; в него входят `src/application/*`,
  изменённые Fleet/Show-исходники, тесты, полный Git diff и документы 17/18.

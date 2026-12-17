# 31. Пакет №9 — стабильный Application API и frontend boundary

Статус: **технически завершён; ожидается внешнее ревью**. Ветка `v3.2`, исходный
HEAD `3c00e5b0588d177fee7957c242425d4fd142f68d`, итоговый HEAD кода
`6a86086`. Пакет №10, Tauri, React, production OOXML, Android/Linux Agent, PPTX
Merger и исправление анимационной фазы не начинались.

Application API имеет самостоятельную версию **1**. Версия приложения остаётся
3.2.0, Fleet Protocol — 4, `.fleet` — 2, `.presentatorpack` — 1, recovery — 1.

## 1. Реальная архитектура

Workspace содержит 14 packages: корневой `presentator` и 13 production libraries.
Новый crate `presentator-api` используется корневым CLI
`--application-api-probe` и находится в production dependency tree одного EXE.

```text
presentator-application (единственный Runtime и прикладные владельцы)
        ↑
presentator-api (stable DTO, commands, subscriptions, trusted adapters)
        ↑
presentator (один EXE, CLI, egui/будущий Tauri composition)
```

API crate не зависит от egui, eframe, Tauri, React, App, COM, HWND и concrete
Windows media engines. Второй Runtime, ShowCoordinator, FleetService, PreviewService
и второй список материалов не создаются.

Три уровня строго разделены:

1. **Frontend DTO** — `UserCommand`, `SecretCommandRequest`, snapshots, receipts,
   event envelopes, lifecycle и preview references.
2. **Trusted Rust composition** — `UserWorkflowAdapter`, `TrustedEffectDispatcher`,
   `PlatformEffectExecutor`, `MaterialEffectExecutor`, AudioPort/Clock/secrets/locks,
   Fleet transport composition и preview bytes.
3. **Internal Runtime** — `AppCommand`, internal observations, `ParticipantSeed`,
   workers, raw recovery, ControllerHandle и platform/material effects. Они не
   сериализуются для JavaScript.

## 2. Идентификаторы и совместимость

`JsId` сериализует все потенциально большие `u64` только как каноническую
десятичную JSON string. Это относится к RuntimeInstanceId, CommandId, OperationId
(instance + sequence), EventSeq, SnapshotRevision, GroupId, ShowId, MaterialId,
EngineGeneration, AuthorityEpoch, SessionId, EffectId, SubscriptionId и generation/
revision полям. Числа JSON/f64 не используются. Проверены `2^53` и `u64::MAX`.

API version обязателен в каждом request/response. Неизвестная версия отклоняется
`invalid_version`; нельзя пытаться разобрать payload по более новой схеме.
`runtime_instance_id` обязателен: после restart старый id возвращает
`stale_identity`, а frontend обязан сбросить snapshots, subscriptions и pending
request identities.

В версии 1 поля, перечисленные в DTO, обязательны, кроме полей `Option`, которые
опускаются при `None`. Совместимое расширение — добавление нового optional поля;
frontend игнорирует неизвестные поля snapshot/event DTO. Requests используют
`deny_unknown_fields` там, где свободный ввод мог бы скрыть ошибку. Новые enum
variants и изменение смысла существующих полей требуют новой API version.

## 3. Каталог пользовательских команд

Serde representation: `{"type":"snake_case_name","params":{...}}`; unit-команды
не имеют `params`. Каталог также находится в
`31_APPLICATION_API_CONTRACT.json`.

| Область | `UserCommand` variants |
|---|---|
| Материалы | `add_materials`, `remove_material`, `rename_material`, `move_material`, `set_material_repeat`, `prepare_material`, `retry_material_preparation`, `cancel_material_preparation`, `select_preview_material`, `prepare_raster`, `cancel_raster_preparation` |
| Мероприятие | `new_event`, `open_event`, `save_event`, `save_event_as`, `close_event` |
| Показ | `start_show`, `close_show`, `force_finish`, `force_reset_show`, `force_reset_agent_show`, `next`, `previous`, `go_to_slide`, `synchronize`, `restore_all`, `restore_device`, `set_chairman`, `cancel_chairman`, `capture_control`, `set_forced_display_mode`, `discard_recovery`, `continue_recovery` |
| Цели/режимы | `set_target_selected`, `select_all_targets`, `set_display_mode` |
| Локальный показ | `open_standalone`, `close_standalone`, `reopen_standalone`, `set_local_playback_enabled` |
| Видео/медиа | `video_control`, `embedded_media_control`; VideoControl: `start`, `pause`, `resume`, `stop`, `restart`, `set_muted`, `seek` |
| Аудио | `audio_add`, `audio_remove`, `audio_move`, `audio_clear`, `audio_play`, `audio_insert`, `audio_end_insert`, `audio_toggle`, `audio_stop`, `audio_next`, `audio_previous`, `audio_seek`, `audio_set_mode`, `audio_set_volume` |
| Сцена/таймер | `show_scene`, `close_scene`, `set_local_scene`, `set_timer`, `run_timer`, `reset_timer` |
| Fleet/Sync | `start_fleet`, `stop_fleet`, `forget_agent`, `rename_agent`, `start_sync`, `stop_sync`, `retry_sync`, `set_sync_limits`, `recheck_raster` |
| Offline | `offline_export`, `cancel_offline_export`, `offline_import`, `cancel_offline_import` |
| Vinteo | `vinteo_connect`, `vinteo_disconnect`, `vinteo_check_once`, `vinteo_call`, `vinteo_hang_up`, `vinteo_acknowledge`, `vinteo_set_enabled`, `vinteo_apply_settings`, `vinteo_set_protocol`, `vinteo_save_favorite`, `vinteo_remove_favorite`, `vinteo_clear_credentials` |
| Secret input | `vinteo_connect_with_password`, `vinteo_apply_settings` с `password`; только `SecretCommandRequest`, не обычный `UserCommand` |

`start_show` принимает только `material_id`, список `{agent_id, display_mode?}`.
Frontend не передаёт GroupId/ShowId/ParticipantSeed/SessionId/capabilities/recovery
hint/FileMeta/SHA-256/Controller generation. `plan_selected_start` в
`presentator-application/src/runtime.rs` использует Material/Fleet/Sync snapshots,
проверяет readiness, online/offline участников, capabilities и lifecycle, создаёт
обычный Start и вызывает тот же `ShowRuntime::start`, что и desktop.

Повторный Start текущего материала — идемпотентный no-op и для `start_show`, и для
эквивалентного `start_show_selected`: GroupId, per-Agent ShowId, позиция, animations/media
и player lease сохраняются. StartSelected с другими целями проходит обычную проверку
участников, а не принимается как эквивалентный повтор. После нормального Close новый Start
создаёт новую корректную identity.

`force_reset_show` приоритетно инвалидирует текущую группу и pending operations, а
`force_reset_agent_show` делает это только для одного Agent. Protocol 4 использует
capability-gated `PresentationCommand::ForceReset` с отдельной bounded очередью. Accepted
означает лишь приём команды: фактический результат публикуется в `snapshot.emergency`
после подтверждения освобождения и фонового кадра либо честного partial/unconfirmed.
Сетевые подключения, материалы, cache, trust, engine preferences и `show_enabled` сохраняются.
Индивидуальный reset подавляет автоматическое возвращение только к сброшенному ShowId;
явный `restore_device` создаёт новый ShowId, следующий материал восстанавливает обычную
политику участия. Старый `force_finish` сохранён для совместимости.

`next`/`previous` — одна семантическая команда. В runtime-потоке она выбирает
групповой Show либо standalone Playback. Frontend не отправляет пару local+Fleet
команд и не выбирает алгоритм PowerPoint-анимаций.

Запрещённые для frontend команды отсутствуют в enum: Fleet Attach, EffectResult,
material identity observations, LocalNative/LocalEngine observations, raw recovery,
ParticipantSeed, TestAgentUpsert, DiagnosticHold и mock injection. Их JSON имена
отклоняются serde.

## 4. Submission и correlation

Пример запроса:

```json
{
  "api_version": 1,
  "runtime_instance_id": "117768609158135809",
  "request_id": "operator-start-0001",
  "command": {
    "type": "start_show",
    "params": {
      "material_id": "42",
      "targets": [{"agent_id": "agent-7", "display_mode": "native"}]
    }
  }
}
```

Первый ответ после неблокирующего `try_submit`:

```json
{
  "api_version": 1,
  "runtime_instance_id": "117768609158135809",
  "request_id": "operator-start-0001",
  "command_id": "549",
  "status": "queued"
}
```

Последующий `command_result` по тем же version/instance/request_id:

```json
{
  "api_version": 1,
  "runtime_instance_id": "117768609158135809",
  "request_id": "operator-start-0001",
  "command_id": "549",
  "status": "accepted",
  "operation": {
    "runtime_instance_id": "117768609158135809",
    "sequence": "3"
  },
  "dispatch": {
    "sent": 1,
    "failed": 0,
    "open_sent": 1,
    "open_failed": 0,
    "close_sent": 0,
    "close_failed": 0
  },
  "snapshot_revision": "512"
}
```

Статусы: `queued`, `pending`, `accepted`, `rejected`, `cancelled`,
`runtime_stopped`, `busy`, `result_unavailable`, `unknown_command`.

- Queued означает только запись в bounded input.
- Accepted означает применение команды Runtime, не физическое завершение.
- Operation `dispatched` означает сетевую отправку, не подтверждение Agent.
- `busy` не сохраняет request как принятый; повтор возможен после освобождения.
- При `result_unavailable` нельзя автоматически повторять Next/Previous, Call,
  HangUp, StartShow, Offline export или ForceFinish: сначала сверить snapshot.
- Exactly-once после перезапуска процесса не обещается.

Request history и CommandJournal ограничены 256 записями каждый; tombstones
также bounded. Duplicate request id с тем же payload возвращает исходный CommandId
и актуальный/неопределённый результат без повторного действия. Другой payload с
тем же id отклоняется. Secret duplicate сравнивает только public identity; пароль
и его hash в history не сохраняются.

## 5. Cancellation

`cancel` принимает version, RuntimeInstanceId и CommandId. Ответы:
`requested`, `cancelled`, `already_applied`, `unknown_command`,
`result_unavailable`, `runtime_stopped`.

`requested` — только просьба отменить ещё не применённое намерение. Фактической
отменой является последующий command receipt `cancelled`. Уже завершённую работу
нужно завершать явными CloseShow/StopSync/CancelOfflineExport и другими workflow.
CommandId регистрируется до queue send, поэтому произвольный id не попадает в
cancelled set. Pending/cancelled/history память ограничена.

## 6. Events и восстановление после gap

Envelope:

```json
{
  "api_version": 1,
  "runtime_instance_id": "117768609158135809",
  "sequence": "814",
  "snapshot_revision": "512",
  "event": {"type": "state_changed", "params": {"revision": "512"}}
}
```

Типы: `command_rejected`, `state_changed`, `operation_finished`, `event_gap`,
`runtime_stopped`. EventSeq монотонно увеличивается внутри Runtime; попытки,
отброшенные из-за переполнения, тоже расходуют последовательность. Snapshot
revision имеет отдельное назначение и не заменяется EventSeq.

`EventDispatcher` — единственный consumer исходного receiver. Legacy `drain_events`
и каждая подписка получают независимые копии. Очередь Runtime — 512, subscriber
queue выбирается в диапазоне 1..1024, batch — до 256. Медленный subscriber не
блокирует Runtime или других клиентов и получает `event_gap`, даже если после
переполнения больше нет событий.

Жизненный цикл:

1. `snapshot_and_subscribe(capacity)` атомарно возвращает полный snapshot и cursor;
   новые события после снимка попадают уже в подписку.
2. Дубликаты и старые out-of-order события (`sequence <= cursor`) пропускаются.
3. Пропуск sequence или явный `event_gap` выставляет `resync_required`.
4. При gap frontend прекращает применять дельты, заново вызывает
   `snapshot_and_subscribe`, заменяет state и продолжает с нового cursor.
5. При смене RuntimeInstanceId старая подписка и request identities сбрасываются.

Platform/material effects по этому каналу не передаются: у них trusted consumer.

## 7. Snapshot schema

`ApplicationSnapshotDto` — read-only projection, не derive Serialize внутреннего
`ApplicationSnapshot`. Пути исходников, Arc/Mutex, Instant, handles, HWND/COM/GPU,
SecretProtector, channels и debug mutable state отсутствуют. Instant преобразуется
в elapsed/remaining milliseconds; monotonic timestamp процесса не передаётся.

| Поле | Содержимое |
|---|---|
| `api_version`, `runtime_instance_id`, `revision`, `lifecycle`, `mode` | Contract identity, Starting/Running/StartupFailed/ShuttingDown/Stopped/Unconfirmed, Controller/Agent |
| `materials` | revision, items, active_material_id; id/name/kind/status/pages/repeat/SHA/size/generation/readiness/transfer/per-Agent state; исходный path не входит |
| `event` | мероприятие, dirty/save state и selected material |
| `active_show` | group/material identity, target, elapsed, participants, session/show ids, modes, actual phase, pending/recovery/errors |
| `selected_targets` | цели следующего показа, отдельно от участников активного |
| `playback` | group/material/engine/generation/authority, lifecycle, desired/observed position, pending, current/last semantic navigation, bounded history и per-Agent navigation progress |
| `navigation` | next/previous/go_to readiness и total slides |
| `preview` | selected material, фактический target, generation/page/readiness, thumbnail metadata и optional opaque resource |
| `fleet` | lifecycle, registry, per-Agent capabilities/session/state; transport handles отсутствуют |
| `sync` | worker lifecycle/generations, desired count, transfers/errors/agents и stop confirmation |
| `audio` | tracks/current/state/position/duration/mode/volume/readiness |
| `scene` | desired/confirmed per-Agent scene, local screen/timer, pending/unconfirmed/errors |
| `vinteo` | public settings, favorites, has_password flags, auth/call/pending/stale/can_*; пароля/DPAPI нет |
| `offline` | export generation/state/plan/warnings/progress/cancel; import availability |
| `recovery` | prompt/enabled/finish/write/tracking/error/material hints без raw SavedActiveShow |
| `emergency` | bounded аварийные reset identity/state и per-Agent targets: running/confirmed/partial/unconfirmed/unavailable/failed |
| `operations` | bounded id/kind/label/state/message |
| `shutdown` | confirmed outcome и ошибки/неподтверждённые ресурсы по подсистемам |
| `readiness` | can_start/close/next/previous/seek/restore/synchronize/call/hang_up с reason code |
| `metrics` | iterations/commands/observations/deadlines/snapshots/event_gaps как strings |

`ReadinessStateDto`: `disconnected`, `preparing`, `transferring`, `ready`,
`showing`, `sync_required`, `error`, `unconfirmed`, `not_participating`.
«Ready» не выводится из факта отправки команды. Причины недоступности:
`no_active_show`, `no_ready_material`, `no_targets`, `fleet_not_running`,
`recovery_pending`, `preparing`, `unsupported`, `busy`, `not_connected`,
`not_participating`, `already_running`, `closing`, `navigation_boundary`,
`operation_pending`.

Выбранный список, активный материал, preview target, участники активного показа
и цели следующего показа являются разными полями. Выбор следующего файла не
меняет активный показ.

## 8. Preview resource delivery

JSON snapshot содержит только `PreviewResourceRef`: resource id, RuntimeInstanceId,
preview generation, optional MaterialId, lowercase SHA-256, page, kind и optional
EngineGeneration. Путь и пиксели отсутствуют.

`preview_resource(request)`:

1. проверяет API version/instance и целостность opaque id;
2. сравнивает всю identity с актуальным preview target;
3. отклоняет A прежнего поколения как `stale_identity`;
4. вызывает `UserWorkflowAdapter::preview_resource` только после совпадения;
5. проверяет identity ответа, width/height, PNG/JPEG signature и размер
   1 байт..16 MiB.

Возвращаемые bytes идут отдельным trusted resource call, не Base64 в каждом
snapshot. HTTP server и произвольный resource path отсутствуют. Thumbnail plan
содержит material id, kind, SHA, expected pages и priority; фактическую выдачу
изображений подключает Tauri resource protocol в №10.

## 9. Trusted platform contracts

- `PlatformEffectExecutor` / `MaterialEffectExecutor` — только назначенный Rust
  adapter thread, не JavaScript invoke.
- `TrustedEffectDispatcher::pump` — неблокирующий scheduling независимо от React
  render; cancelled/deadline checks, bounded backlog, retained terminal results,
  отдельный material result reserve.
- `effect_identity` — EffectId, generation, group/material, kind и вычисленный
  deadline remaining. Stale completion обрабатывает существующий Runtime.
- `AudioPort`/`AudioPortFactory`, `Clock`, `SecretProtector`,
  `FileLockProvider`/`ConfigFileLockProvider`/`FileSafety` — прежние contracts.
- `UserWorkflowAdapter` — slides root, Fleet composition, Agent offline import,
  Continue Recovery и preview bytes. Default `unsupported` явно обозначает
  неподключённый legacy workflow.
- `OoxmlPlayerObservation` — ограниченный production контракт с player instance,
  material/group/generation/authority и expected EffectId. JavaScript не передаёт
  произвольный EffectResult; trusted bridge проверяет операцию и формирует terminal
  result сам. PPTX bytes идут через `OoxmlResourceRequest` с полной resource identity.
  Архитектура пакета №12: `37_PRODUCTION_OOXML_PLAYER.md`.
- №14.1 добавляет `OoxmlPlayerInteractionRequest` только в trusted IPC: Material/Slide/
  Shape/action identity, player/show/group/generation/epoch guards, bounded activation dedup
  и explicit external-link confirmation. Обычный `UserCommand` не исполняет arbitrary region.
  Контракт и security boundaries: `45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md`.

COM ownership, HWND/window ownership, thread affinity и release confirmation не
переносятся на произвольный async worker. Реальные Windows executors остаются в
`src/ui/legacy.rs` и `src/ui/controller/runtime.rs`; recording executors в probe
заменяют только внешние операции.

## 10. Startup, shutdown и secrets

`ApplicationRuntimeOwner::start_with` возвращает существующий API при повторном
открытии frontend window и не вызывает фабрику второй Runtime. При неподтверждённой
остановке запуск запрещён. Lifecycle различает Starting, Running, StartupFailed,
ShuttingDown, Stopped и Unconfirmed. Ошибка thread spawn не выдаётся за Running.

`request_shutdown` только ставит Stop request. Подтверждение — `confirmed_stopped`
и `ShutdownDto` с recovery/material errors и per-service unconfirmed flags.
`shutdown_blocking` остаётся для legacy, но frontend event loop им не блокируется.

Секретные входы существуют только в `SecretCommandRequest`. Они не имеют
Serialize, имеют redacted Debug и очищают собственный String buffer после
передачи в существующий `VinteoPassword`. Пароли, Agent secrets, enrollment tokens,
private keys, DPAPI blobs, session secrets и Authorization headers не попадают в
snapshots/events/journal/error payloads. Общие diagnostics не возвращают пути
исходников; file-picker/export пути существуют только в явных workflow.

Стабильные `ApiErrorCode`: `invalid_version`, `invalid_request`, `unsupported`,
`not_ready`, `busy`, `stale_identity`, `invalid_scope`, `operation_limit`,
`access_denied`, `cancelled`, `timeout`, `unconfirmed`, `internal_error`,
`runtime_stopped`, `result_unavailable`, `unknown_command`,
`unknown_subscription`, `resource_not_found`.

## 11. Диагностика

CLI:

```text
presentator.exe --application-probe
presentator.exe --application-api-probe
```

API probe использует настоящий production Runtime и 29 Debug сценариев:
startup без egui, initial snapshot, JSON, JS-safe u64, invalid version/command,
Queued/Pending/Accepted, Busy, duplicate, eviction, cancel до/после, unknown id,
overflow, gap без активности, reconnect, две подписки, медленный subscriber,
restart/stale ids, Start без seeds, Rejected Start, Next/Previous, effect identity,
stale effect, preview validation, secret redaction, запрет internal commands,
shutdown confirmed/unconfirmed и startup failure. Release выполняет 28 сценариев;
принудительный startup failure доступен только в Debug. Все существующие
Application probe scenarios сохраняются.

## 12. Workflows, которым ещё нужен legacy adapter

| Workflow | Что подключить в №10 |
|---|---|
| Fleet Controller start/stop | `fleet_controller_start`/`fleet_controller_stop` в `src/ui/controller/fleet.rs`; создать единственный transport, затем `FleetCommand::Attach/Detach` через `UserWorkflowAdapter`, сохранить Sync Start continuation и done flags |
| Fleet manual policy, enrollment, trust/credentials | `fleet_apply_manual_policy`, `fleet_export_enrollment` и SecurityStore composition; secrets только отдельным trusted channel |
| Agent start/stop и offline import/cancel | `fleet_agent_start`/`fleet_agent_stop`, существующий `OfflineImportService` и SharedCache в Agent composition; Controller Runtime вторым не создавать |
| Continue Recovery | `fleet_recovery_continue(finish)`: TakePrompt, RestoreSaved/RecoveryCleanup, source checks, actual engine release и finish policy; команда уже есть, без adapter возвращает `unsupported` |
| Preview/thumbnail bytes | существующие PreviewEngine/thumbnail store и texture-free PNG/JPEG delivery; `UserWorkflowAdapter::preview_resource` с identity validation |
| File dialogs/roots | `work_dir.join(SLIDES_DIR)` и существующие file pickers; frontend получает path только выбранного файла |
| Windows effects | перенести вызовы `apply_platform_effects`, `apply_material_effects`, terminal/observation routes из `src/ui/legacy.rs` в executors назначенного thread |
| Pending desktop Start post-commit | `poll_pending_show_start`, animation expectations, operator source/preview policy; использовать Runtime identity, не повторный Start |
| Vinteo credentials/settings forms | существующий `VinteoService` уже подключён; Tauri должен лишь передать public/secret inputs и отобразить snapshot |
| Scene windows/GPU/background | SceneService уже подключён; сохранить StageState adapter, monitors и window ownership |

## 13. Конкретный план пакета №10

1. Tauri composition и сохранение одного `ApplicationRuntimeOwner` между окнами.
2. Versioned IPC bridge для commands/results/snapshots и секретный input channel.
3. Tauri event dispatcher на базе `snapshot_and_subscribe`, reconnect/gap handling.
4. Назначенный local platform effect thread и перенос Windows executors.
5. Opaque resource protocol и thumbnail/preview delivery без Base64 snapshots.
6. Window close semantics, nonblocking shutdown и mode switch после release.
7. Один EXE с offline React assets, embedded PDFium/libmpv и прежними resources.
8. WebView2 detection/fallback только Controller; Agent не должен зависеть от него.
9. Подключение оставшихся legacy workflows из таблицы выше с физической приёмкой.

Tauri/React и production OOXML в рамках этого handoff не начинаются.

## 14. Проверки и итоговые метрики

Проверки выполнялись последовательно. `cargo test`, `cargo test --list`, частичные
тесты, Clippy, cargo audit, Fleet Lab и Vinteo smoke не запускались. `cargo update`
не выполнялся. Первый Release API probe выявил недетерминированный Busy сценарий;
причина устранена задержкой внешнего recording AudioPort, финальные Debug/Release
прогоны приведены ниже. Linux check остановлен на отсутствующем OpenSSL sysroot и
является PENDING, а не PASS.

| Проверка | Результат |
|---|---|
| Baseline `cargo check` и Debug application probe | PASS |
| `cargo metadata --no-deps --format-version 1` | PASS, 14 members |
| `cargo check --locked` / `--workspace` / `--workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| `presentator-api` и `presentator-application` all-target checks | PASS |
| Dependency trees API/Application/workspace/desktop | PASS, сохранены |
| Два последовательных Debug application probe | PASS / PASS |
| Debug application API probe | PASS, 29/29 |
| `scripts/build_release.ps1 -SkipTests` | PASS |
| Release application probe | PASS |
| Release application API probe | PASS, 28/28; startup failure — Debug-only |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |
| Linux `x86_64-unknown-linux-gnu` API check | PENDING: `openssl-sys 0.9.118`, отсутствует sysroot |

Финальный Debug API probe:

```text
APPLICATION_API_PROBE OK scenarios=29 instance=117768695195893761 restart_instance=117768695357505538 json_roundtrip=true start_show=accepted navigation=next_previous event_gaps=89 secret_redacted=true shutdown=confirmed startup_failure=checked
```

Финальные Release probes:

```text
APPLICATION_PROBE OK instance=117768652539428865 revision=269 commands=194 deadlines=438 snapshots=269 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory media_device=not_required
APPLICATION_API_PROBE OK scenarios=28 instance=117768653042089985 restart_instance=117768653208485890 json_roundtrip=true start_show=accepted navigation=next_previous event_gaps=95 secret_redacted=true shutdown=confirmed startup_failure=debug_only
```

Release EXE:

```text
path=C:\rust\presenter-v3\target\release\presentator.exe
size=87233536 bytes
sha256=2BFA51288F19F301F7D58A6AF0720A2FE880A64116F9A6E10D6C103F44691E23
```

Методика совпадает с №8.4: Git blob `.rs` в `src` + `crates`, строки по LF;
test-only — `tests`, `flow_tests`, `regression_tests`, `test_support`, `*_tests.rs`,
`tests.rs`, `regression_tests.rs`; inline tests остаются в production файлах.
Сравнение строго с `3c00e5b`:

| Метрика | Исходный HEAD | Итог кода |
|---|---:|---:|
| Workspace members | 13 | **14** |
| Production libraries | 12 | **13** |
| Rust-файлов | 250 | **264** |
| Production/test-only файлов | 169 / 81 | **183 / 81** |
| Production Rust lines | 126 790 | **132 648** |
| Test-only Rust lines | 30 894 | **30 894** |
| Desktop production/test lines | 66 366 / 22 765 | **66 381 / 22 765** |
| Libraries production/test lines | 60 424 / 8 129 | **66 267 / 8 129** |
| API production lines / bytes | 0 / 0 | **5 200 / 187 475** |
| External UserCommand variants | 0 | **84** |
| Secret command variants | 0 | **2** |
| Stable serde DTO types | 0 | **88** |
| Frontend event types | 0 | **5** |
| Diagnostic scenarios Debug/Release | 0 / 0 | **29 / 28** |
| Third-party version changes | — | **0** |
| Собственные dependency cycles | 0 | **0** |

В `Cargo.lock` добавлен только собственный package `presentator-api 3.2.0`;
сторонние packages и версии не изменились. `sha2` используется уже существующей
версией через Workspace dependency. Production dependency graph приведён в разделе 1;
API не содержит GUI/Tauri/concrete Windows adapters.

Функциональные изменения ограничены новым API boundary: Runtime получил StartSelected
и единый Navigation/Video route, CommandJournal регистрирует pending/expired identities,
event delivery получил EventSeq/fan-out и гарантированный EventGap, thread spawn failure
виден в lifecycle. Существующие desktop Start/Pending Start и GUI routes сохранены.
Network protocol, пользовательские форматы, движки, визуальный GUI и анимационные
алгоритмы не менялись. Самостоятельная физическая приёмка не выполнялась.

## 15. Артефакты и остановка

- Review ZIP: `review_packages/Presentator_application_api_20261211_195056.zip`.
- Полный Git diff: `review_packages/Presentator_application_api_20261211_195056.diff`.
- Фактические SHA-256 и размеры ZIP/diff: одноимённые `.sha256` sidecars и
  `Presentator_application_api_20261211_195056.hashes.txt`.
- ZIP содержит изменённые исходники/документы, manifests/lock, полный diff,
  metadata, Workspace/dependency trees, checks/probe logs и metrics. EXE, target
  целиком, node_modules, секреты, credentials, private keys, пользовательские
  материалы и unchanged vendored OOXML не включаются.

Push, merge и tag не выполнялись. Пакет остановлен для внешнего ревью.

## 16. Пакет №10 — изменения API (2026-12-11)

- `StartShow { material_id }` — основной автоматический запуск: Runtime сам формирует
  участников из registry + show_enabled + readiness. `StartShowSelected` сохранён для
  legacy/scoped workflows.
- Добавлены `SetAgentShowEnabled { agent_id, enabled }` и
  `SetAllAgentsShowEnabled { enabled }`.
- Snapshot содержит `participation`: connected/authorized/ready/show_enabled/participating/
  showing/pending_change/pending/phase/display_mode/current_position/current_slide/
  playback_state/position_seconds/muted/error/restore_available.
- `CommandRequest`/`SecretCommandRequest` принимают optional `frontend_session_id` и
  `client_sequence`; Tauri client всегда передаёт оба. Sequence монотонна в пределах
  session и защищает от replay после вытеснения request history/tombstones. Exactly-once
  между перезапусками процесса не обещается.
- `TrustedEffectDispatcher::pump` забирает effects по одному и не теряет уже извлечённый
  effect при Busy terminal result; pending backlog bounded.
- `LifecycleStatusDto` разделяет `confirmed_stopped` (thread завершён),
  `shutdown_confirmed` (ресурсы подтверждены) и `unconfirmed`; `ShutdownDto` содержит
  `resources_confirmed` и `unconfirmed_reasons`. `ApplicationRuntimeOwner` не запускает
  новый Runtime поверх Unconfirmed ресурсов.
- Добавлен `ThumbnailResourceRequest`/`ThumbnailResource`; preview/thumbnail bytes
  передаются raw Tauri response, не base64.
- Машинный contract обновлён: `31_APPLICATION_API_CONTRACT.json`.
- Подробный handoff shell: `32_TAURI_PRODUCTION_SHELL.md`.

## 17. Пакет №10.1 — изменения API и исполнения (2026-12-12)

- `StartShow { material_id }` при отсутствии удалённых участников (нет Agent, все
  вручную отключены, Fleet не запущен) использует существующий standalone
  `PlaybackRuntime`, если локальный playback разрешён. Пустая сетевая группа не
  создаётся. `CloseShow`/`ForceFinish` без активной группы закрывают локальный
  playback через `CloseCurrent`.
- `PlaybackDto` содержит `local_playback_enabled`; для standalone playback
  публикуются engine/generation/desired/observed без фейкового group participant.
- `ParticipationAgentDto` дополнен `close_pending`, `close_confirmed`,
  `close_unconfirmed`, `actual_state_known`. `current_slide` — только observed
  позиция; target slide не выдаётся за подтверждённый.
- `ParticipationService` не хранит избыточный `explicit_enabled`, ограничивает все
  map по памяти и отклоняет неизвестный AgentId по registry/активной группе/retired
  истории. `SetAllAgentsShowEnabled` идемпотентен.
- Windows execution host — desktop composition (`src/ui/tauri/stage.rs`,
  `preview_host.rs`), не часть `presentator-api`. API остаётся transport-neutral:
  effects/results/observations не сериализуются в WebView.
- Preview/thumbnail resource requests сохраняют identity/generation/SHA/page и
  size limit; bytes идут raw response. Новый PPTX без кэша получает миниатюры и
  large preview через существующий COM export.
- Raster Open в recovery ожидает фактическую готовность PNG через существующий
  SyncSnapshot; второй Raster pipeline не создан.
- TypeScript foundation: полные DTO и единый client в `frontend/src/types.ts` и
  `frontend/src/api.ts`, `SnapshotStore` в `frontend/src/store.ts`.
- `--tauri-executor-probe` проверяет реальные production executors image/PDF/video/
  PPTX/Raster. Это не WebView interaction и не физическая приёмка.
- Фактические diagnostics текущего пакета: Debug API probe — 39 scenarios,
  Release — 37 (startup failure — Debug-only). Машинный contract обновлён.
- Подробный handoff: `32_TAURI_PRODUCTION_SHELL.md` и
  `32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.

## 18. Пакет №10.1.1 — стабилизация execution host (2026-12-12)

- `PlaybackDto` дополнен `video: VideoTelemetryDto | null`:
  `position_seconds`, `duration_seconds`, `playing`, `stopped`, `muted`,
  `seek_available`. Данные приходят из фактических
  `LocalEngineObservation`/`VideoEvent` production StageHost, а не из последнего
  запрошенного Seek. Периодическая публикация ограничена 250 мс, важные смены
  состояния публикуются немедленно.
- Видео события теперь связаны с generation ресурса на платформенном канале;
  поздние Ready/Pos/Error/Closed предыдущего видео не меняют текущий lease.
  `LocalVideoControl` проходит ту же identity/generation проверку, что и Fleet
  `VideoControl`. Seek подтверждается наблюдаемой позицией с допуском 1.0 с.
- PPTX/PDF target slide больше не публикуется как observed. PPTX observed slide
  берётся из COM Click/Telemetry, PDF — из фактически отрисованной страницы.
  Целевой переход выполняется существующими `goto_checked`/`goto_click_checked`;
  без подтверждения Open завершается Unconfirmed/Failed, а не Completed.
- PPTX visibility запрашивается через существующий `operator_visibility` и
  подтверждается `VisibilityConfirmed`; Ready сам по себе больше не подтверждает
  ни Open, ни видимость.
- PDF/Image Close скрывает GDI-окно и очищает кадр до/во время подтверждённого
  освобождения; повторный Close классифицируется через
  `EngineResourceLedger`.
- `PlatformEffect` Open/Close terminal results очищают pending state; deadline
  после успешного Open не порождает повторный terminal result.
- `SnapshotStore` — единый источник snapshot для диагностического App:
  идемпотентные start/stop, защита от поздних snapshot, EventGap retry/backoff,
  освобождение Blob URL. Добавлен `npm run selftest:store`.
- Подробный отчёт: `32B_TAURI_EXECUTION_HOST_STABILIZATION.md`.

## 19. Пакет №11.4 — встроенный операторский проигрыватель

- `StartShow { material_id }` не зависит от `local_playback_enabled`, Fleet или наличия
  готовых Agent. Legacy variants сохранены в API, но production React их не вызывает.
- `PlaybackDto.material_id` и `PreviewDto.presented` — новые optional-compatible проекции.
  Standalone PDF поддерживает `go_to_slide` через тот же `PlaybackRuntime`.
- `preview_resource_presented` принимает только актуальный `PreviewResourceRequest` после
  `img.onload`; это не произвольный `EffectResult` и не подтверждение Open движка.
- `update_video_surface` проверяет RuntimeInstanceId, material/SHA/group/generation,
  mount identity и координаты. Видео исполняется существующим libmpv/MFPlay на дочернем
  HWND главного Tauri window; видеокадры через JSON/Base64 не передаются.
- `LocalRebind` сохраняет поколение и decoder при standalone→group. Поздние Agent
  используют прежний recovery; отключение всех Agent не останавливает проигрыватель.
- `40_standalone_group_handoff_preserves_engine` проверяет late join, disable all и
  re-enable без смены generation. Debug probe — 40 сценариев, Release — 38.
- Машинный contract обновлён в `31_APPLICATION_API_CONTRACT.json`; версия API остаётся 1.

## 20. Пакет №13.2 — multi-Agent navigation projection

`PlaybackDto` получил optional-compatible поля `current_navigation`,
`last_navigation`, `navigation_history`, `pending_local_navigation` и
`agent_navigation`. Первое описывает последнее принятое намерение, второе —
последний применённый в авторитетном FIFO outcome оператора. История ограничена
64 terminal записями.

`AgentNavigationDto` публикует operation/intent identity, session/show, queue
depth, observed Native position, ACK latency внутри Controller, correction
attempts, `visual_phase_unknown` и `requires_reconciliation`. Совпадение номера
слайда не является подтверждением соответствия OOXML semantic step и PowerPoint
ClickIndex; `semantic_native_mapping_known=false` делает это ограничение явным.
Версия Application API остаётся 1, Fleet Protocol 4 не изменён.

## 21. Пакет №13.4 — Shared Chairman и статический PPTX preview

- Operator сохраняет навигацию при активном Chairman; назначение не отзывается
  Operator actions. `ActiveShowDto` получил optional `chairman_agent_id/status`.
- Chairman observation синхронизирует OOXML absolute correction без создания
  второго пользовательского intent. OOXML operation содержит AuthorityEpoch,
  назначенный при её создании; существующий PlayerInstance сохраняется.
- `SelectPreviewMaterial` получил optional `slide`: отсутствие поля сохраняет
  прежний вызов, а явный статический слайд не создаёт Fleet navigation.
- PreviewService владеет выбранным static slide и generation; PreviewHost
  подтверждает LARGE только по читаемому cache resource с dimensions.
- Машинный contract обновлён в `31_APPLICATION_API_CONTRACT.json`; Protocol 4,
  application version и API version не изменены. Полный отчёт:
  `42_SHARED_CHAIRMAN_CONTROL.md`.


## 22. Пакет №14.0 — explicit interactive intent projection

- Application API остаётся версией **1**. `NavigationOutcomeDto` получил optional-compatible
  поля `source`, `source_agent_id`, `intent_id`, `source_sequence`, `controller_sequence`
  и `target_revision`; все u64 по-прежнему сериализуются как decimal strings.
- Operator и Chairman Explicit используют существующий semantic navigation lifecycle и
  `ShowCoordinator`. Сетевой ACK означает admission, а не физический результат участников.
- Agent API 1 проецирует фактический `chairman.input_mode`, bounded `pending_intents` и
  последний публичный intent result без клавиш, credentials или platform handles.
- Fleet остаётся Protocol 4 с двусторонне согласованными capabilities. Подробный wire contract,
  compatibility matrix, проверки и ограничения:
  `44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md`.


## 23. FIX №14.4.2 — PPTX resync projection и Fleet Setup trusted IPC

Application API остаётся версией **1**, Fleet Protocol — **4**, `.fleet` — **2**.

- `ActiveShowDto` получил optional-compatible `restore_results: BTreeMap<AgentId, RestoreResultDto>`.
  Каждый результат содержит `outcome` (`already_healthy`, `restored`, `in_progress`, `unavailable`,
  `impossible`, `unconfirmed`) и `detail`. Это фактический per-Agent Restore/Synchronize lifecycle,
  включая LIMITED/UNKNOWN для недоказанной automatic phase. Сетевые ACK и ClickIndex сами по себе
  не объявляются полной визуальной синхронизацией.
- Существующий `UserCommand::synchronize` теперь использует accepted OOXML position и подтверждённые
  semantic step → Native ClickIndex mappings. Повтор с тем же intent watermark не создаёт конкурирующую
  recovery. Новый материал, generation, authority или intent делает прежнюю recovery устаревшей.
- Добавлены trusted Tauri IPC `fleet_setup_snapshot` и `fleet_setup_execute` поверх существующего
  `UserWorkflowAdapter`. Оба принимают `ApiVersioned` и проверяют `runtime_instance_id`.
  Snapshot содержит server/bind/advertised/IPv4, public certificate fingerprint/expiry, invitations
  без token hash, pending/trust без individual secrets. Приватные ключи, enrollment token, DPAPI-blob
  и Agent HMAC в snapshot не входят.
- `FleetSetupCommand` покрывает `save_server`, `set_manual_approval`, `export_enrollment`,
  `revoke_invite`, `revoke_all_invites`, `approve_pending`, `reject_pending`, `rename_device`,
  `set_device_blocked`, `remove_device`, `replace_certificate`. Start/stop Fleet продолжают использовать
  существующие `UserCommand::start_fleet/stop_fleet` и единственную transport composition.
- `export_enrollment` выполняется только по явному действию и возвращает outcome/snapshot, а не token.
  Destination либо `.fleet`, либо native Windows clipboard выбирается ровно один. Отмена file picker
  не создаёт приглашение; build/write/clipboard ошибка удаляет созданное приглашение. Содержимое файла
  остаётся `.fleet` v2 с Protocol 4 и совместимо с существующим Agent text import.
- Async `ControllerHandle` rename/disconnect/remove публикуют отправку операции, а не ложный terminal
  success. TLS replacement требует остановленный server и явное подтверждение, использует backups и
  rollback. Fleet Registry/Runtime/transport остаются единственными.

Подробности, проверки и ограничения: `50_FLEET_SETUP_AND_PLAYBACK_POLISH.md`.


## 24. Пакет №14.4.5 — PSE Agent и выбор движка

Application API остаётся версией **1**, Fleet Protocol — **4**.

- `DisplayModeDto` добавляет `Pse`; существующие Native/Raster значения и serde representation
  сохранены. `StartShowSelected.display_mode` продолжает быть optional explicit per-target choice.
- `UserCommand::set_forced_display_mode { mode }` принимает `Native/Pse/Raster` или `null` для
  режима «По настройкам агентов». Команда меняет только следующий PPTX Start и не перезапускает
  активный player. `PlaybackDto.forced_display_mode` публикует этот выбор.
- `AgentNavigationDto.display_mode` публикует фактически выбранную модель участника. PSE observed
  position использует semantic step/count/running, а не PowerPoint ClickIndex или COM mapping.
- Agent API 1 получил сохраняемое `device.pptx_display_mode`, `presentation.engine_generation` и
  `pse_runtime_instance_id`. Trusted Agent PSE IPC использует те же typed OOXML requests, но
  отдельный transport и RuntimeInstanceId; frontend не получает локальные paths или cache handles.
- PSE resource bytes проверяются по полной identity и повторному SHA-256. Close/reopen требует
  фактический Closed; stale player после Closed отклоняется.

Матрица, guards, проверки и физические ограничения: `53_PSE_AGENT_ENGINE_SELECTION.md`.


## 25. Пакет №14.4.6 — Fleet/Runtime stability и PSE preparation

Application API остаётся версией **1**, Fleet Protocol — **4**.

- `start_fleet` не принимает `expected_revision` и не требует его. Успешное сохранение server
  settings не является подтверждением running server; receipt описывает принятие workflow,
  фактические running/address/error читаются из FleetSetup/Application snapshots. Повторный Start
  не создаёт второй ControllerHandle, Stop ждёт фактический `finished` перед Detach.
- Recovery DTO и legacy commands сохранены для совместимости, но прежний показ после перезапуска
  Operator не загружается и не записывается. `recovery.prompt/load_error` не создаются и не
  блокируют Fleet/StartShow. Reconnect и Restore внутри текущего Runtime не затронуты.
- Snapshot revision растёт только после начальной публикации и реальных изменений. Fleet reconcile,
  ShowService/ShowRuntime ticks и metrics не создают периодические identical snapshots. Probe
  `02_idle_revision_stable` проверяет отсутствие изменения после начальной публикации; Debug API
  probe теперь содержит **41 сценарий**.
- Application API и Runtime журналируют command type, CommandId, RuntimeInstanceId, rejection/
  transport/mapping/submission reason без чувствительных payload. Frontend отображает исходный
  текст ошибки вместо общего timeout.
- `go_to_slide` используется и для нового цифрового ввода `digits + Enter` в React. Второго канала
  Preview/Native navigation не создаётся. PSE Open ждёт Closed прежнего lease, bounded stale
  recovery не подменяет identity.
- `PsePrepare` — capability-gated совместимое расширение Protocol 4 для metadata-only preparation
  выбранного PPTX. Оно не содержит ShowId, не создаёт player lease и не меняет видимое состояние
  Agent. Отправка ограничена PSE-capable, online, show_enabled Agent с подтверждённым cache.
  Application API frontend contract не меняется.
- `MAX_FILE_BYTES = 10_737_418_240` применяется к одному файлу включительно. Ограничение PSE
  `MAX_RESOURCE_BYTES = 256 MiB` самостоятельное и не увеличено.

Подробности и честные NOT TESTED/BLOCKED: `54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md`.

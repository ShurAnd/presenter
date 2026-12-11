# 30. Пакет №8.4 — Application Runtime и окончательные platform boundaries

Статус: **технически завершён; ожидается внешнее ревью**. Это перенос существующей
прикладной архитектуры №5 в реально используемую library, а не новый Runtime и не
публичный frontend API. Пакет №9, Tauri/React, production OOXML, Android/Linux Agent,
PPTX Merger, GUI redesign и исправление анимаций не начинались.

- Ветка: `v3.2`.
- Исходный HEAD: `241426c16b8f6d3093fea428ca40b7d52076d7b8`.
- Исходный HEAD рабочего кода №8.3: `99209870504d90b02b33dc3ea175ff3cbe3b402e`.
- Итоговый HEAD кода: `03690b31ea6267ba718acf30e7a58df332686c02`.
- Итоговая документация завершается отдельным commit
  `docs(architecture): complete application crate handoff`.
- Приложение 3.2.0, Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1,
  recovery/cache/event/config/credentials/DPAPI formats и один EXE сохранены.
- Известное отставание визуальной фазы анимации при быстрых Next остаётся в №13.

## 1. Контрольные коммиты

1. `086c8a7` — ApplicationDependencies, AudioPort/factory и Vinteo Clock/secrets/path.
2. `9d6729a` — нейтральные FileLock/ConfigFileLock/FileSafety contracts и Windows adapters.
3. `1e2ef52` — desktop legacy adapter, neutral queue/ledger и ImageBuffer invariants.
4. `2683df8` — реальная `presentator-application` и production wiring.
5. `0dbb1f3` — разделение headless и desktop application probe.
6. `03690b3` — удаление неиспользуемой direct dependency Application→Materials.

После контрольных точек выполнялся `cargo check`; итоговый комплекс приведён ниже.
Baseline до изменений: `cargo check` PASS и Debug application probe PASS, Vinteo 20/20.
Существующие untracked backup directories и `review/` сохранены.

## 2. Workspace и единственные владельцы

Workspace содержит **13 members**: корневой binary package `presentator` и
**12 production libraries**:

```text
crates/
  presentator-application/
  presentator-core/
  presentator-diagnostics/
  presentator-engine-api/
  presentator-engines/
  presentator-fleet/
  presentator-materials/
  presentator-platform-windows/
  presentator-pptx/
  presentator-recovery/
  presentator-storage/
  presentator-vinteo/
src/application/mod.rs            # один compatibility re-export, не вторая реализация
src/ui/legacy.rs                  # прежний App adapter и platform effect execution
src/diagnostics/application.rs    # egui projection и реальный PlayerAudioPortFactory
```

`src/application/` больше не содержит production owners. Desktop использует
`presentator-application` через один тонкий re-export. Сохранены единственные
Application Runtime, Scheduler, FleetService, AgentRegistry, ShowRuntime,
ShowCoordinator, MaterialService, MaterialRuntime, EventService, RecoveryService,
PlaybackRuntime, AudioService, SyncService, PreviewService, RasterService,
Offline services, VinteoService, SceneService, Operations registry и ShutdownBarrier.
Второго production/headless Runtime нет: probe запускает тот же ApplicationHandle и те
же владельцы, подменяя только внешние ports.

Собственный production dependency graph:

```text
presentator-core ──→ presentator-pptx
       ├────────────→ presentator-diagnostics
       ├────────────→ presentator-engine-api ──→ presentator-engines
       │                         └──────────────→ presentator-materials
       ├────────────→ presentator-storage
       └────────────→ presentator-platform-windows

presentator-fleet    → core + diagnostics + storage
presentator-recovery → core + storage
presentator-vinteo   → diagnostics + storage
presentator-application → core + diagnostics + engine-api
                         + fleet + recovery + storage + vinteo
presentator (desktop, один EXE) → все 12 libraries
```

Циклических Cargo dependencies нет. Общий `Cargo.lock` сохранён; `cargo update` не
выполнялся.

## 3. A — Runtime composition, Audio и Vinteo

`ApplicationDependencies` содержит только используемые composition ports:
`Arc<dyn Clock>`, `Arc<dyn AudioPortFactory>`, `Arc<dyn SecretProtector>`,
`Arc<dyn FileLockProvider>`, `Arc<dyn ConfigFileLockProvider>` и явный путь Vinteo
configuration. Recovery path остаётся отдельным аргументом ApplicationHandle::start.
Это не service locator: dependencies передаются одному существующему Runtime.

`AudioService` больше не знает concrete Player. `AudioPort` исполняет существующие
AudioCommand, возвращает AudioInfo/read-only track projection/message и принимает
нейтральный AudioEvent. `PlayerAudioPortFactory` вызывается **внутри
`application-runtime` thread**: Player не создаётся в GUI и не переносится между
потоками. Unsafe Send/Sync для libmpv/MF/COM не добавлялись.

Сохранены единственный Player и его playlist, Add/AddMany, Remove/Move/Clear,
Play/Insert/EndInsert/Toggle/Stop/Next/Previous/Seek, list/repeat/volume, removal
revision/batches, Sync sources, EOF/decks/fade/worker lifecycle и Classic mapping.
Snapshot tracks — проекция того же Player, не второй список. AudioShutdownReport по-
прежнему различает Stop posted и `release_confirmed = false`.

VinteoService получает Clock, SecretProtector и config path явно. Прямые Windows
`local_time()` и desktop credentials/config вызовы удалены. Локальное календарное
время, Instant deadlines, generation/freshness/operation identity/unresolved,
Connect/Disconnect/Call/HangUp/Acknowledge/Reconcile/shutdown и запрет физического
HangUp при Disconnect/shutdown сохранены. HTTP worker, endpoints и retry policy не
менялись. Пароли отсутствуют в snapshots/Debug/журналах.

Все три entrypoint — `src/main.rs`, application probe и `src/test_support/app.rs` —
используют один ApplicationHandle и один production Runtime.

## 4. B — File locks, filesystem и secrets

`presentator-storage::ports` содержит компактные раздельные contracts:

- `FileLockProvider`/`FileLockGuard` — существующий Windows named mutex и limited CI
  fallback, без переноса guard между потоками;
- `ConfigFileLockProvider`/`ConfigFileLockGuard` — отдельный Vinteo PID-aware lock;
- `FileSafety` — plain directory/reparse checks и optional disk free space.

Windows crate реализует их через прежние `FileLock`, `ConfigFileLock` и file_safety.
Сохранены path normalization/mutex names, WAIT_ABANDONED/WAIT_TIMEOUT, RAII,
ReleaseMutex/CloseHandle, timeout, PID stale policy, atomic writes, cache publication,
safe temporary files и non-Windows `free_space = None`.

Recovery writer теперь захватывает mutex **и освобождает его в одном writer-потоке**.
Startup handshake сохраняет прежний `write_disabled` при ошибке. Постоянная writer
lock, durable create_new/write_all/sync_all/rename, sequence gate, critical save before
external effects, debounce/retry и shutdown flush сохранены. Guard не обязан быть
Send/Sync.

Normal dependencies Fleet/Recovery/Vinteo больше не содержат
`presentator-platform-windows`. Windows implementations выбираются desktop composition;
dev-only tests используют их через dev-dependencies. Полные normal trees находятся в
review `verification/tree-{fleet,recovery,vinteo}-production.txt`.

Единственный DpapiSecretProtector сохранён; параллельной DPAPI нет. Старые blobs
совместимы, plaintext fallback отсутствует. `getrandom 0.3.4` по-прежнему fail-closed:
при отказе CSPRNG вызывается panic. Перевод `generate_agent_id` и связанных config/TLS/
auth results в `Result` потребовал бы широкого security refactoring; он не скрыт и
оставлен для отдельной стабилизации. Нулевые/предсказуемые секреты не возвращаются.

## 5. C — Legacy, lifecycle и ImageBuffer

`src/application/legacy.rs` перенесён в `src/ui/legacy.rs` без изменения production
methods/routes. App, Item/Status, PendingShowStart, LocalControlOutcome, egui, COM/HWND,
GUI dialogs и concrete media execution остались в desktop. Adapter отправляет
AppCommand, читает ApplicationSnapshot, исполняет PlatformEffect/MaterialEffect и
возвращает EffectResult/фактические observations. Pending/Accepted/Rejected сохранены.

`EngineObservationQueue` и `EngineResourceLedger` имеют одну реализацию в
`presentator-engine-api::lifecycle`. Desktop OperatorRuntime и headless probe используют
её через тот же тип. Сохранены capacities 8/16/64, terminal delivery/coalescing,
generation/group/material checks, NeverCreated/AlreadyReleased/Unknown, release
confirmation, stale completion и handoff. Физические ресурсы остаются у
OperatorRuntime/AgentShow.

`ImageBuffer` получил private fields, checked constructors, `validate`, read-only
accessors и consuming `into_data`. RGB/RGBA, straight/premultiplied alpha, dimensions,
row stride, identity, padded rows и checked arithmetic сохранены. Packed RGBA не
копируется дополнительно; padded packing выполняется прежним одним проходом. Desktop
`ui/common/image.rs` повторно валидирует buffer и использует checked offsets, поэтому
malformed input отклоняется без panic. PDF rendering, цвета и orientation не менялись.

## 6. D/E — Application crate, public surface и probe

`presentator-application` содержит все существующие прикладные modules, включая neutral
probe. Public contracts нужны текущему desktop composition: ApplicationHandle/
Dependencies, AppCommand/CommandReply, ApplicationEvent/Snapshot, PlatformEffect/
MaterialEffect/EffectResult, identity/snapshot/result types и Audio/Raster ports.
RuntimeState и внутренние service fields не стали публичным mutable API; snapshot
остаётся `Arc<ApplicationSnapshot>`. Стабильный frontend API, Tauri handlers и JSON DTO
не создавались.

`--application-probe` теперь выполняет две части:

1. **Headless Application probe** — настоящие Runtime/Scheduler/commands/snapshots/
   EventGap/Fleet/Recovery/material/playback/audio/sync/preview/raster/offline/
   Vinteo/scene/shutdown. Recording AudioPort создаётся в runtime thread; fixed Clock,
   diagnostic SecretProtector/lock/file safety подменяют только внешние ports.
2. **Desktop diagnostics** — прежние padded RGBA и premultiplied egui projections,
   ImageBuffer rejection и реальный `PlayerAudioPortFactory` с Add/configure/Remove.
   Физическое media execution не требуется и не имитируется.

Сохранены unit/integration/ignored/fixtures, Stage761 driver, Debug Vinteo mock и Scene
scenarios. Inline `cfg(test)` modules остаются test-only. Hooks, вызываемые через
dependency boundary desktop tests/probe, используют `any(test, debug_assertions)` и
исключены из обычного Release.

## 7. Dependency boundaries

Полный tree: review `verification/tree-application.txt`; production-only:
`tree-application-production.txt`; workspace/desktop:
`tree-workspace.txt`/`tree-desktop.txt`.

Production dependencies Application не содержат:

- egui/eframe/Tauri/desktop package;
- concrete Windows COM engine/HWND/Win32 UI;
- concrete Player/GPU textures;
- `presentator-platform-windows` direct или transitively.

Application использует neutral libraries и их transport/filesystem contracts. Транзитивные
target-specific `windows-sys`, `windows-link`, `windows-registry`, `windows-result` и
`windows-strings` принадлежат существующим third-party trees (Tokio, native-tls, ZIP);
это не Application-owned Windows adapter и не архитектурное нарушение. Dev-dependencies
отделены от normal trees.

## 8. Кроссплатформенная проверка

| Crates | Windows checks | Linux `x86_64-unknown-linux-gnu` |
|---|---|---|
| core, diagnostics, engine-api, materials, engines, pptx, storage | PASS | **PASS** |
| platform-windows, recovery | PASS | **PASS** с documented fallbacks |
| application, fleet, vinteo | PASS | **PENDING** |

Application Linux check остановлен на `openssl-sys 0.9.118`: отсутствует Linux OpenSSL
development/sysroot. В окружении также нет `x86_64-linux-gnu-gcc` для ring и нет WSL
distribution. TLS backend, dependency versions и default toolchain не менялись;
security features не отключались. Это не готовность Android/Linux Agent и не реализация
Linux secret storage/Android Keystore.

## 9. Проверки и Release

Все итоговые результаты относятся к коду `03690b3` и выполнялись последовательно.

| Проверка | Результат |
|---|---|
| Baseline `cargo check` и Debug probe | PASS |
| `cargo metadata --no-deps --format-version 1` | PASS, 13 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| `cargo check --locked -p presentator-application --all-targets` | PASS |
| Отдельные all-target checks Application/Engine API/Engines/Fleet/Recovery/Storage/Vinteo/Platform Windows | PASS |
| Dependency trees Application/workspace/desktop/Fleet/Recovery/Vinteo | PASS, сохранены |
| Два последовательных Debug application probe | **PASS / PASS**, Vinteo 20/20, Scene 24/26 |
| `scripts/build_release.ps1 -SkipTests` | PASS |
| Release application probe | PASS |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |
| Linux checks из раздела 8 | 9 PASS; Application/Fleet/Vinteo PENDING |

Первый Release-запуск завершился сразу с кодом 127: PowerShell получил неверный путь
`.scriptsbuild_release.ps1` из-за backslash-пути в Git Bash. Повтор с forward-slash
`./scripts/build_release.ps1` выполнил тот же production script успешно. Это не probe
FAIL и не ослабление проверки.

Debug probe 1:

```text
APPLICATION_PROBE OK instance=117767908742529025 revision=422 commands=256 deadlines=1063 snapshots=422 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory media_device=not_required
```

Debug probe 2:

```text
APPLICATION_PROBE OK instance=117767910795378689 revision=424 commands=256 deadlines=1070 snapshots=424 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory media_device=not_required
```

Release probe:

```text
APPLICATION_PROBE OK instance=117767930856996865 revision=275 commands=194 deadlines=457 snapshots=275 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory media_device=not_required
```

Release EXE:

```text
path=C:\rust\presenter-v3\target\release\presentator.exe
size=85469696 bytes
sha256=6762B4648F43DD4181993B9BFB27B3EA23562859BCA2FB3AE671529B1DA65DF9
```

Один EXE, прежний path, embedded PDFium/libmpv, assets/resources, Release profile,
CLI, Controller/Agent, Classic alias и `--lab-agents` сохранены. Самостоятельная
физическая приёмка не выполнялась. `cargo test`, `cargo test --list`, частичные tests,
Clippy, cargo audit, Fleet Lab и Vinteo smoke не запускались.

## 10. Итоговый аудит пакета №8

Методика совпадает с №6–8.3: Git blob `.rs` в `src` + `crates`, строки по LF;
test-only — `tests`, `flow_tests`, `regression_tests`, `test_support`, `*_tests.rs`,
`tests.rs`, `regression_tests.rs`; inline tests остаются в production файлах. Сравнение:
`7cc11f5` (до №8), `241426c` (до №8.4), `03690b3` (итог кода). Полные машинные метрики:
review `verification/metrics.{json,txt}`.

| Метрика | До №8 | До №8.4 | Итог №8.4 |
|---|---:|---:|---:|
| Workspace members | 3 | 12 | **13** |
| Production libraries | 2 | 11 | **12** |
| Rust-файлов | 211 | 246 | 250 |
| Production/test-only файлов | 130 / 81 | 165 / 81 | 169 / 81 |
| Production Rust lines | 124 894 | 125 944 | **126 790** |
| Test-only Rust lines | 30 764 | 30 846 | **30 894** |
| Всего Rust lines | 155 658 | 156 790 | **157 684** |
| Desktop production/test lines | 122 637 / 30 764 | 96 487 / 28 670 | **66 366 / 22 765** |
| Independent libraries production/test lines | 2 257 / 0 | 29 457 / 2 176 | **60 424 / 8 129** |
| Совместимые re-export statements по единой regex | 5 | 38 | **36** |
| Third-party version changes | — | — | **0** |
| Собственные dependency cycles | 0 | 0 | **0** |

Размер итоговых crates по той же методике:

| Crate | Rust files prod/test | Production lines | Test-only lines | Rust bytes |
|---|---:|---:|---:|---:|
| application | 28 / 10 | 30 339 | 5 953 | 1 522 002 |
| core | 9 / 0 | 673 | 0 | 26 585 |
| diagnostics | 2 / 0 | 107 | 0 | 4 260 |
| engine-api | 6 / 0 | 1 041 | 0 | 32 442 |
| engines | 2 / 0 | 611 | 0 | 30 308 |
| fleet | 14 / 4 | 18 692 | 1 230 | 892 508 |
| materials | 4 / 0 | 1 296 | 0 | 51 561 |
| platform-windows | 9 / 0 | 1 070 | 0 | 43 353 |
| pptx | 1 / 0 | 1 690 | 0 | 67 142 |
| recovery | 1 / 0 | 1 219 | 0 | 49 816 |
| storage | 4 / 0 | 415 | 0 | 18 774 |
| vinteo | 8 / 1 | 3 271 | 946 | 186 408 |
| **Libraries итого** | **88 / 15** | **60 424** | **8 129** | **2 925 159** |
| **Desktop** | **81 / 66** | **66 366** | **22 765** | **4 073 985** |

За весь №8 устранены 32 нежелательных направления из отчётов №8.1–8.3 и ещё
**15** в №8.4: AudioService→concrete Player/event; Vinteo→Windows clock/DPAPI/desktop
config; Fleet config/trust/transfer→Windows lock/file safety; Recovery→Windows lock;
Vinteo config→Windows ConfigFileLock; diagnostic SecurityStore→concrete DPAPI;
Application→desktop legacy/queue/ledger/package; headless probe→egui/concrete Windows
adapters. GUI dependencies Application: **0 direct/transitive**. Concrete
`presentator-platform-windows` dependency Application: **0 direct/transitive**.
Тестовые сценарии не удалялись; прирост строк — manifests, ports, adapters, diagnostics
и сохранённые test hooks, а не перенос App-specific GUI в Application.

## 11. Handoff для пакета №9 — карта Application API

Это карта, не реализация API. Существующие Rust contracts можно использовать новым GUI
напрямую внутри Rust composition; стабильные DTO нужны только на IPC/frontend boundary.

| Область | Существующий контракт для прямого Rust использования | Что требуется для stable frontend |
|---|---|---|
| Startup/shutdown | `ApplicationDependencies`, `ApplicationHandle::start`, `request_shutdown`, `shutdown_blocking`, `done_flag`, `ShutdownReport` | Versioned startup config, terminal shutdown DTO с confirmed/unconfirmed, никакого Accepted=Completed |
| Commands | `submit`, `try_submit`, `try_submit_retain`, `try_submit_material_result` | Typed command DTO по use case, bounded busy error, idempotency/не повторять Pending |
| Command results | `CommandId`, `CommandReply`, `command_result`, `cancel_command` | Accepted/Pending/Cancelled/Rejected и terminal operation раздельно; stable codes |
| Operations | `OperationId`, `OperationView`, `OperationOutcome`, bounded registry | DTO Running/Completed/Failed/Dispatched/Partial; Agent confirmation отдельно от dispatch |
| Events | bounded `drain_events`, `ApplicationEvent`, `StateChanged` | Подписка с явным cursor/EventSeq и reconnect policy; текущий enum не содержит EventSeq |
| Snapshot subscriptions | `Arc<ApplicationSnapshot>`, revision, `drain_events` | Версионированные read-only DTO/полная snapshot после reconnect, без секретов/GPU handles |
| EventGap | `ApplicationEvent::EventGap` + authoritative snapshot | Обязательная повторная загрузка snapshot после gap; нельзя скрывать пропуск |
| Platform effects | `drain_platform_effects`, `take_effect_cancelled`, EffectId/generation/deadline | IPC adapter вызывает только local platform executor; identity и deadline обязательны |
| Effect results | `ShowCommand::EffectResult`, `EffectResult`, terminal observations | Typed result DTO с Dispatched/Completed/Failed/Cancelled/Unconfirmed; stale completion игнорируется |
| Material preparation | `drain_material_effects`, `try_submit_material_result`, generation-aware results | Resource/preparation request DTO; файлы/bytes передавать bounded chunks, не JSON Base64 по умолчанию |
| Playback observations | `ShowCommand::LocalEngine`, LocalNative/OperatorClick | Typed observation с group/material/generation/authority; фактическая позиция, не новая команда |
| Fleet status | `ApplicationSnapshot.fleet.registry`, `drain_fleet_events`, `sync_sender` | Read-only Agent/sync DTO; transport остаётся в Rust, secrets/private keys исключены |
| Vinteo | `AppCommand::Vinteo`, `ApplicationSnapshot.vinteo` | Form input отдельно от snapshot; пароль только secret input channel, никогда не DTO/log |
| Scene | `AppCommand::Scene`, `ApplicationSnapshot.scene` | Desired/confirmed/scope/pending DTO; timer/screen adapter projection без HWND |
| Diagnostics/redaction | RuntimeMetrics, ShutdownReport, журнал, redacted VinteoPassword | Support DTO без paths/secrets/HMAC/DPAPI/private keys; технические коды вместо секретных payload |
| Threading | Runtime thread + bounded channels + neutral wake | wake только уведомление; deadlines в Runtime; Audio factory в Runtime; effects на назначенном adapter thread |

`CommandReply::Pending` не является отказом. `Accepted` не является физическим
выполнением. `Dispatched` не является Agent confirmation. Отсутствие platform handle
не доказывает освобождение. Runtime instance identity, CommandId/OperationId, snapshot
revision, AuthorityEpoch, playback generation, session identity, durable recovery before
external effects и ShutdownBarrier должны сохраниться в новом API.

## 12. Оставшиеся ограничения и остановка

- Application/Fleet/Vinteo Linux checks PENDING по внешнему toolchain; новых platform
  adapters нет. Non-Windows lock/clock/disk-space fallbacks не являются Linux Agent.
- CSPRNG fail-closed panic сохранён до отдельного security result refactor.
- Физическая приёмка COM/WSS/GPU/media/мониторов/DPI/Agent/Vinteo не повторялась;
  результат №5 не выдаётся за новую аппаратную проверку №8.4.
- Scene `13_pending_close` и `14_rejected_close` остаются PENDING; Vinteo hardware
  PENDING. Известная анимационная фаза быстрых Next остаётся в №13.
- `cargo test`, Clippy, audit, Fleet Lab и Vinteo smoke не запускались; тестовые цели
  только скомпилированы.

Review ZIP: `review_packages/Presentator_application_20261211_161304.zip`.
Полный Git diff: `review_packages/Presentator_application_20261211_161304.diff`.
ZIP содержит изменённые исходники/документы, manifests/lock, полный diff, metadata,
dependency trees, checks/probe logs и metrics. EXE, target целиком, node_modules,
секреты, credentials, private keys, пользовательские материалы и unchanged vendored
OOXML не включаются. SHA-256 ZIP/diff находятся в одноимённых `.sha256` sidecar files
и итоговом отчёте. Пакет остановлен для внешнего ревью. Push, merge и tag не выполнялись.

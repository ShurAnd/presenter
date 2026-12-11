# 28. Пакет №8.2 — Fleet и Recovery boundaries

Статус: **технически завершён; ожидается внешнее ревью**. Это выделение
существующей сетевой подсистемы и durable recovery store, а не новый Fleet.
Application Runtime, `FleetService`, `ShowRuntime`, `ShowCoordinator`,
`SyncService`, `RecoveryService`, `SceneService` и остальные прикладные владельцы
остались в desktop package. Пакет №8.3, Application crate, Android/Linux Agent,
Tauri/React, production OOXML и исправление анимаций не начинались.

- Ветка: `v3.2`.
- Исходный HEAD: `c43c769695674e8f886bb73208b5550ee49a4f0f`.
- Исходный HEAD рабочего кода №8.1:
  `6c187b8aa78840b612c05c3302497d04c0e2dbbe`.
- Итоговый HEAD кода: `2c54aaaa9407521e19ba5a0c943706fb7c89094d`.
- Итоговая документация завершается отдельным commit
  `docs(architecture): complete fleet and recovery handoff`.
- Приложение 3.2.0, Fleet Protocol 4, `.fleet` 2 и `.presentatorpack` 1 сохранены.
- Известное отставание визуальной фазы анимации при быстрых Next остаётся в №13.

## 1. Контрольные коммиты

1. `3d65fc9` — neutral Recovery DTO/store и composition-owned state path;
2. `cdcd09a` — profile paths, SecretProtector injection и системный CSPRNG;
3. `a84a892` — Agent platform information adapter;
4. `b7b6c56` — Transfer filesystem boundaries и neutral `safe_name`;
5. `2c54aaa` — реально используемая `presentator-fleet` и production wiring.

После каждой точки выполнялся `cargo check --workspace --all-targets`. На точке E
первый such check завершился FAIL: dependency crate скрывал существующие
`pub(crate)` contracts и `cfg(test)` hooks от desktop integration tests. Сохранённые
контракты получили необходимую публичность, diagnostic hooks стали
`any(test, debug_assertions)` и по-прежнему исключены из Release. Повторный
all-targets check и все итоговые проверки PASS. Этот промежуточный FAIL не
заменён и не скрыт последующим успешным прогоном.

## 2. Workspace и production graph

Workspace содержит **9 members**: корневой binary package и **8 libraries**.
Пустых crates и второго Application Runtime нет.

```text
crates/
  presentator-core/               # Material/FileMeta/LOCAL_TARGET/safe_name, Clock, SecretProtector
  presentator-pptx/               # прежний PPTX analysis
  presentator-storage/            # Config/ProfilePaths/atomic writes
  presentator-diagnostics/        # журнал и jlog!
  presentator-platform-windows/   # DPAPI, locks, clock, file safety/disk space
  presentator-vinteo/             # прежний Vinteo transport/models/worker
  presentator-recovery/           # Saved DTO + единственный ActiveShowStore
  presentator-fleet/              # Protocol 4, WSS/TLS, trust, transfer/sync/offline
src/
  application/                    # прежние единственные прикладные владельцы
  fleet/mod.rs                    # desktop UI state + compatibility re-export
  fleet/lab.rs                    # Windows Job Objects/processes/desktop profiles
  fleet/recovery.rs               # compatibility re-export
  platform/windows/agent.rs       # PowerPoint/OS/monitor capabilities adapter
```

Собственные directed edges:

```text
presentator-pptx             → presentator-core
presentator-diagnostics      → presentator-core
presentator-platform-windows → presentator-core
presentator-recovery         → presentator-core + presentator-platform-windows
presentator-vinteo           → presentator-diagnostics + presentator-platform-windows
                             + presentator-storage
presentator-fleet            → presentator-core + presentator-diagnostics
                             + presentator-platform-windows + presentator-storage
presentator                  → все восемь libraries
```

Циклических Cargo dependencies и cyclic dev-dependencies нет. Desktop integration
tests, использующие App/UI/COM, остались в root package. Inline protocol/security/
cache/sync tests переехали вместе с реализациями; сценарии не удалены.

## 3. A — Recovery DTO и durable store

`presentator-recovery` содержит единственные `SavedPhase`, `SavedMaterial`,
`SavedParticipant`, `SavedRetired`, `SavedActiveShow`, `LoadOutcome`,
`ActiveShowStore`, validation, load, debounce, flush, cleanup и durable writer.
`RecoveryService` остаётся прикладным владельцем; второго store для мероприятия нет.

`FileMeta` и `LOCAL_TARGET = "controller-local"` имеют одну neutral реализацию в
`presentator-core`. Fleet и ShowCoordinator используют совместимые re-exports;
несовместимых копий network DTO нет. `SavedMaterial::file_meta()` возвращает тот же
тип, который использует Protocol 4.

Desktop composition вычисляет путь через `ProfilePaths`/profile data dir и передаёт
его в существующий `RecoveryService`. Имя остаётся `fleet_active_show.json`.
Recovery crate не обращается к desktop profile, ShowCoordinator, GUI или Fleet.

Сохранены recovery format v1, Active/Closing/Cleanup/Completed, GroupId/ShowId,
material identity/SHA-256, participants, Native/Raster, local participant, retired,
position, ClickIndex/ClickCount и desired video mute. Completed не восстанавливается
как активное мероприятие.

Durable semantics не заменена обычной async-записью:

- `MAX_STATE_BYTES = 64 КиБ`, version/validation checks;
- debounce 700 мс, максимальная задержка 2 с, retry 1 с;
- sequence-aware ordering и подавление поздних записей;
- `create_new` temporary file, `sync_all`, atomic rename и cleanup;
- прежний межпроцессный FileLock и владение writer lock на время worker;
- critical save до внешних Show effects, shutdown flush и Completed fallback.

Windows mutex guard и существующая worker ownership model не переписывались.

## 4. B — Profile, configuration, credentials и CSPRNG

`ProfilePaths` дополнен `fleet_settings`, `fleet_identity`, `fleet_trust`,
`recovery_state` и прежним `cache`. Fleet crate получает пути аргументами и не
выбирает desktop profile. `load_for_profile` получает controller/isolated-profile
flags; `default_export_address` получает lab flag. Первый запуск изолированного
профиля использует loopback, существующие настройки не перезаписываются, рабочий
профиль не меняется лабораторным стендом.

Read-modify-write под FileLock сохранён для Controller/Agent/Both. Controller save
не затирает Agent credentials; обычный Agent save сохраняет более свежие network-
owned secret/trusted. AgentId/ControllerId, enrollment token, Agent secret,
certificate identity, migration, atomic writes, locks и backup/restore не изменены.

Fleet получает `presentator_core::SecretProtector` явно:

- `AgentSettings` decrypts credentials через переданный port;
- Agent worker получает `Arc<dyn SecretProtector>`;
- Enrollment получает protector для token/secret;
- TLS load/save получает protector для private key;
- `SecurityStore` хранит injected protector для trust operations.

Production использует существующий `DpapiSecretProtector`; новой DPAPI реализации
нет. Старые blobs читаются без миграции. На неподдерживаемой ОС plaintext fallback
отсутствует. Secrets/private keys/tokens/passwords не добавлены в snapshots, Debug
или журналы. Android Keystore не реализован.

`auth.rs` использует уже зафиксированный `getrandom 0.3.4` на всех ОС. Прежний
Windows BCryptGenRandom заменён системным CSPRNG этой библиотеки; слабый fallback
на времени/адресах/PID/DefaultHasher удалён. Ошибка системного генератора приводит
к явному отказу, а не предсказуемым секретам. Challenge, HMAC-SHA256, Agent secret,
Enrollment token, UUID v4 и certificate identity не изменены.

## 5. C — Agent platform information

`AgentPlatformInfo` содержит существующий `AgentCapabilities`, OS version и primary
monitor description. Он передаётся в существующий Agent worker; второй capabilities
DTO не создан.

`src/platform/windows/agent.rs` выполняет прежние безопасные проверки PowerPoint,
реестра Windows и мониторов. Windows Agent сохраняет PDF/video/image, Native/Raster,
file transfer/resume, animations, embedded media, chairman, scene и FIX №5.4.2:
Image/Raster не зависят от наличия PowerPoint. Fleet crate не обращается к Registry,
HWND или мониторам. Не-Windows default не объявляет Native PowerPoint или
отсутствующие media engines; Android/Linux Agent этим не реализован.

## 6. D/E — Transfer, Cache, Sync, Offline и реальная библиотека

`presentator-fleet` содержит единственные production implementations:

```text
protocol agent controller registry auth config enrollment tls trust
transfer raster sync sync/ offline
```

Legacy `ControllerUi`, `AgentUi`, `FleetState`, `PendingPresentation`,
`ChairmanDelivery` и LabManager остались в desktop. `--lab-agents` и прежний запуск
локальных Agent сохранены. `src/fleet/mod.rs` — один compatibility re-export плюс
desktop composition; `#[path]` к старым desktop files не используется.

`safe_name` перенесён без изменения алгоритма в core. Transfer больше не зависит от
classic network. Windows plain-dir/reparse check и GetDiskFreeSpaceExW находятся в
`presentator-platform-windows::file_safety`; create_new, partial/checkpoint,
hard-link alias и atomic rename остались прежними. Не-Windows disk-space adapter
возвращает прежний `None`: это задокументированное ограничение, а не выдуманная
ёмкость или успешная проверка.

Сохранены один SharedCache и один sync worker для Controller instance. SyncService
остаётся прикладным владельцем lifecycle; transport не получил его политику.
SetMaterialsWithGenerations, HashJob/HashDone token, MaterialStatus.generation,
Selective Sync, per-Agent readiness, session identity, Raster targets,
material+audio desired set, parallel transfers/rate limit, retry/cancel, bounded
queues и shutdown confirmation сохранены. Старый hash не получает новое поколение.

Offline pack v1, ZIP validation/import/export, cache pinning/limits, SHA-256,
path traversal и symlink/reparse protection, create_new, atomic publication,
partial/resume и cancellation не изменены. Повторная передача готовых ресурсов не
добавлена.

## 7. Network и compatibility guarantees

Не менялись wire JSON, enum names, serde defaults, binary chunks и ограничения
сообщений. Fleet Protocol 4, TLS/WSS, authentication, certificate pinning, trust,
Enrollment, heartbeat, reconnect/backoff, rate limits, bounded queues, SessionId,
OperationId, NativeAction, VideoControl, Chairman, SceneStatus, Restore,
ForceFinish и Recovery сохранены.

Accepted/Dispatched/Completed не объединены; отправка команды не стала
подтверждением физического исполнения. Critical event channel сохраняет существующую
overload protection. Процесс-глобальный `CRITICAL_OVERFLOW` остаётся существующим
ограничением: его устранение требует отдельного application refactor и не входило
в пакет.

## 8. Проверки и Release

Все итоговые результаты относятся к коду `2c54aaa` и выполнялись последовательно.

| Проверка | Результат |
|---|---|
| Baseline `cargo check` | PASS |
| Baseline Debug application probe | PASS, Vinteo 20/20 |
| `cargo metadata --no-deps --format-version 1` | PASS, 9 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| `cargo check --locked -p presentator-fleet --all-targets` | PASS |
| `cargo check --locked -p presentator-recovery --all-targets` | PASS |
| Dependency trees Fleet/Recovery/Platform/Core | PASS, сохранены |
| Два последовательных Debug application probe | **PASS / PASS**, Vinteo 20/20 |
| `scripts/build_release.ps1 -SkipTests` | PASS, Release 1m 51s |
| Release application probe | PASS |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |
| Не-Windows target check | **PENDING**, установлен только `x86_64-pc-windows-msvc` |

Первый финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117764855719067649 revision=431 commands=255 deadlines=1073 snapshots=431 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Второй финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117764858331660289 revision=431 commands=255 deadlines=1074 snapshots=431 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Release probe:

```text
APPLICATION_PROBE OK instance=117764869769199617 revision=269 commands=194 deadlines=446 snapshots=269 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
```

Release EXE:

```text
path=D:\rust_projects\presenter\target\release\presentator.exe
size=84444672 bytes
sha256=6C7D69B0D806BAABE8D7F43E02FA1642B860C2780A7CD4C343ABE5620DFB31DD
```

Один EXE, прежний path, embedded PDFium/libmpv, assets/resources, Release profile,
CLI, Controller/Agent, Classic alias и `--lab-agents` сохранены. Физическая приёмка
WSS/COM/GPU/Agent самостоятельно не выполнялась. Headless probe не является такой
приёмкой.

Не запускались по ограничению задания: `cargo test`, `cargo test --list`, частичные
tests, Clippy, cargo audit, Fleet Lab и Vinteo smoke. `cargo update` не выполнялся.

## 9. Метрики относительно c43c769

Методика прежняя: Git blob `.rs` в `src` + `crates`, строки по LF; test-only —
`tests`, `flow_tests`, `regression_tests`, `test_support`, `*_tests.rs`, `tests.rs`,
`regression_tests.rs`; inline `#[cfg(test)]` остаётся в production файлах.
Сравнение выполнено строго `c43c769` → `2c54aaa`.

| Метрика | c43c769 | 2c54aaa | Изменение |
|---|---:|---:|---:|
| Workspace members | 7 | 9 | +2 |
| Реально выделенных library crates | 6 | 8 | +2 |
| Rust-файлов | 224 | 229 | +5 |
| Production Rust lines | 125 044 | 125 293 | **+249** |
| Test-only Rust lines | 30 768 | 30 845 | **+77** |
| Всего Rust lines | 155 812 | 156 138 | +326 |
| Временные re-export statements | 22 | 26 | +4 |
| Cargo.lock | baseline | +36 / −4 строк | собственные packages/edges |
| Изменённые сторонние versions/features | — | 0 | `cargo update` не выполнялся |
| Собственные dependency cycles | 0 | 0 | без изменений |

Новые crates по той же методике:

| Crate | Rust files | Rust lines | Rust bytes |
|---|---:|---:|---:|
| `presentator-fleet` | 18 | 19 825 | 883 712 |
| `presentator-recovery` | 1 | 1 204 | 49 030 |
| **Итого** | **19** | **21 029** | **932 742** |

GUI dependencies Fleet/Recovery: **0 direct/transitive**; egui, eframe, Tauri, App,
COM, HWND, Registry и media engines отсутствуют. Direct Windows crate dependency у
них отсутствует; явный `presentator-platform-windows` adapter и его существующие
transitive Windows packages сохранены. Полные деревья — review `verification/`.

Устранено **11 нежелательных production compile-time направлений**: Recovery →
Fleet FileMeta; Recovery → ShowCoordinator; Recovery → desktop profile; config →
desktop settings/profile; export address → global lab; identity/trust paths →
desktop profile; credentials → concrete DPAPI; auth → Win32/weak fallback; Agent →
Registry/display; Transfer → classic safe_name; Transfer → direct Win32 file safety.
Дополнительно GUI/Lab отделены от reusable library без переноса Application Runtime.

Прирост строк — manifests/library roots, contracts/adapters, compatibility
re-exports и локальные test helpers. Изменения Cargo.lock относятся к собственным
packages и dependency edges; новых сторонних versions нет. Root потерял только
неиспользуемые direct declarations rustls/rcgen/x509-parser/time/getrandom; те же
versions используются Fleet/transitive graph.

Функциональные Windows changes не потребовались. Намеренные security/platform
изменения: системный CSPRNG вместо слабого не-Windows fallback и truthful отсутствие
capabilities на не-Windows. Diagnostic hooks доступны только в tests/Debug и не
входят в Release. Существующие wire/serde/CLI/application/data contracts сохранены.

## 10. Оставшиеся ограничения

- Не-Windows compile check PENDING; Android/Linux adapters и Agent не реализованы.
- Disk-space adapter на не-Windows сохраняет прежний `None` fallback.
- Application Runtime и прикладные services остаются в desktop package намеренно.
- Preview/Materials/Engines и основная COM/HWND/PDF/video/image/audio platform
  масса ещё не выделена; это предмет №8.3, а не скрытая независимость Fleet.
- Процесс-глобальный `CRITICAL_OVERFLOW` сохранён как существующее ограничение.
- Физическая приёмка окон, мониторов/DPI, WSS и нескольких Agent не повторялась.
- Известное отставание анимационной фазы при быстрых Next не исправлялось.

## 11. Handoff для пакета №8.3

Следующий пакет не начат. Предлагаемые границы:

| Область | Следующее разделение |
|---|---|
| Materials | Neutral material records/prep DTO без `impl App`, desktop profile и GPU handles |
| Preview | Target/request/result contracts, cache identity и worker lifecycle через ports |
| Raster preparation | Сохранить RasterService ownership; PNG export/worker как adapter с generation/cancel |
| Engine contracts | Neutral requests/events/positions/capabilities; не смешивать фактическое Shown с Accepted |
| Platform Windows adapters | Мониторы, HWND/focus, process/health/file safety отдельными доказанными slices |
| COM/PowerPoint | Native/operator/export lifecycle и identity без переноса COM в neutral crates |
| PDF/Image | PDFium/Hayro/image decoder/render results и подтверждение нарисованной текстуры |
| Video/Audio | libmpv/MF/MFPlay/player ports, bounded workers, Seek/Mute и shutdown outcomes |

Сначала inventory оставшихся `impl App` и Materials ↔ Engines ↔ UI связей, затем
neutral DTO и adapters, только после зелёных boundaries — новые crates. Не создавать
вторых Preview/Raster/Playback owners и не переносить Application Runtime целиком
в №8.3 без отдельного согласования.

## 12. Артефакты и остановка

Review-комплект: `review_packages/Presentator_fleet_recovery_20261211_033935.zip`.
Полный Git diff: `review_packages/Presentator_fleet_recovery_20261211_033935.diff`.
ZIP содержит изменённые исходники/документы, manifests/lock, полный diff, metadata,
dependency trees, checks/probe logs и metrics. EXE, `target`, node_modules, секреты,
credentials, private keys, пользовательские материалы и unchanged vendored OOXML
не включаются. Фактические SHA-256 ZIP/diff находятся в одноимённых `.sha256`
sidecar files и итоговом отчёте.

Пакет остановлен для внешнего ревью. Push, merge и tag не выполнялись.

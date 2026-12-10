# 26. Пакет №7 — Cargo Workspace и первые независимые библиотеки

Статус: **технически завершён; внешнее ревью ожидается**. Итоговые проверки,
Release и метрики зафиксированы в разделах 9–11. Пакет не меняет прикладное поведение,
Fleet Protocol 4, `.fleet` v2, `.presentatorpack` v1, форматы recovery/cache,
CLI или состав одного `presentator.exe`.

- Ветка: `v3.2`.
- Исходный HEAD: `b29988cd2d8897647cb2ebc32fa84c5a889077a2`.
- Исходный HEAD рабочего кода: `971c66a4cc58376d186f3043dfdc16f225d44e09`.
- Основа: карта зависимостей пакета №6 в `25_MODULE_REORGANIZATION.md`.
- Известное отставание визуальной фазы анимации при быстрых Next остаётся в №13.

## 1. Структура Workspace

```text
Cargo.toml                       # root package presentator + workspace
Cargo.lock                       # единственный production lockfile
build.rs                         # прежние Windows resources
crates/
  presentator-core/
    Cargo.toml
    src/
      lib.rs
      material.rs
      mode.rs
      timer.rs
  presentator-pptx/
    Cargo.toml
    src/lib.rs
src/
  main.rs                        # прежний App и composition данных
  bootstrap.rs                   # прежний CLI/bootstrap
  application/
  fleet/
  materials/
  engines/
  platform/
  storage/
  diagnostics/
  network/
  ui/
  vinteo/
  test_support/
assets/                          # прежние icon/background
vendor/                          # прежние PDFium/libmpv payload
prototypes/ooxml-controller/     # отдельный prototype, не member Workspace
```

Workspace содержит три members: корневой binary package `presentator` и две
настоящие library crates. `default-members = ["."]` сохраняет прежнее поведение
корневых `cargo check`/`cargo build`: явно выбран root package, а его path
dependencies собираются автоматически. `resolver = "2"` соответствует Rust 2021;
edition и версия 3.2.0 вынесены в `[workspace.package]` без обновления.

Root package намеренно не перемещён в `apps/desktop`: `main.rs`, `build.rs`,
assets, vendor payload и путь `target/release/presentator.exe` остались прежними.
Новых EXE, собственных DLL и runtime dependencies для пользователя нет.

## 2. Реальные границы crates

### `presentator-core`

Содержит единственные реализации:

- `MaterialKind`, `DisplayMode`, `ShowPosition`, `NavStep`,
  `NavigationAvailability` и `navigation_availability`;
- `POWERPOINT_EXTS`, `IMAGE_EXTS`, `VIDEO_EXTS`, `AUDIO_EXTS`;
- `AppMode`, включая `classic` как alias Controller;
- `Timer`, `TimerInfo`, `Phase`, `timer_text` и `timer_tick`.

`Timer` сохраняет исходный `Instant`-based алгоритм, миллисекундную базу,
countdown/stopwatch, pause/resume/reset, округление оставшихся секунд, overtime,
предел 99:59:59 и период перерисовки. Serde-поля `TimerInfo` и их типы не изменены.
`LocalTime`, Win32 `GetLocalTime`, `Color32`, `Painter`, шрифты и отрисовка остались
в `src/ui/common/screen.rs`.

Прямые dependencies: `serde`; test-only `serde_json`. GUI, eframe/egui, Tauri,
Windows API, COM, Fleet, Vinteo, PDFium и libmpv отсутствуют.

### `presentator-pptx`

Содержит перенесённый без переписывания алгоритмов `pptx_analysis.rs`:
`PptxAnalysis`, `SlideAnimationInfo`, `AnimationConfidence`, `MediaObject`,
`ExternalDependency`, `SlideTarget`, связанные Media/External types,
`analyze_pptx` и `resolve_local_target`.

Сохранены анализ embedded media, гиперссылок, последовательных/automatic/trigger
animations и переходов, существующие сообщения и ограничения:
`MAX_XML_BYTES`, `MAX_TOTAL_XML_BYTES`, `MAX_ZIP_ENTRIES`, `MAX_XML_DEPTH`,
`MAX_XML_NODES`. DTD и внешние XML entities отклоняются; сетевого разрешения
entities нет. Лимиты ZIP/XML не изменены. PPTX editing, OOXML player и исправления
анимаций не добавлялись.

Прямые dependencies: `presentator-core`, `quick-xml`, `serde`, `zip`. GUI и
Windows API отсутствуют. Feature `test-fixtures` включается только как
dev-dependency desktop package; собственные unit tests crate видят fixtures через
`cfg(test)`. Локальный test-only `unique_prefix` заменяет прежнюю зависимость от
`network::net` и используется только для имён временных каталогов.

### Desktop package

Использует обе библиотеки в production. Controller, Agent, Application Runtime,
material preparation, Fleet, Preview, Offline analysis и PPTX metadata продолжают
исходные module paths и получают те же типы. Новых command/effect/result/snapshot
контрактов и второго Application Runtime нет.

Совместимые временные re-export statements:

1. `src/core/material.rs` → `presentator_core::material::*`;
2. `src/fleet/mod.rs` → `presentator_core::AppMode`;
3. `src/network/net.rs` → `presentator_core::TimerInfo`;
4. `src/ui/common/screen.rs` → `Timer`, `Phase`, `timer_text`, `timer_tick`;
5. `src/materials/pptx_analysis.rs` → `presentator_pptx::*`.

`SceneService` использует `presentator_core::Timer` напрямую, поэтому перенос
таймера не оставил ему обязательной UI-ссылки. Re-export — не копия реализации:
других `MaterialKind`, `ShowPosition`, `AppMode`, `TimerInfo` или PPTX analysis
в desktop package нет.

## 3. Dependency graph

Разрешённый текущий собственный граф:

```text
presentator-core
       ↑
presentator-pptx
       ↑
presentator (desktop binary, использует также presentator-core напрямую)
```

Точнее по зависимостям packages:

```text
presentator-core ──→ serde
presentator-pptx ──→ presentator-core + quick-xml + serde + zip
presentator ───────→ presentator-core + presentator-pptx + прежние dependencies
```

Циклических Cargo dependencies нет. OOXML prototype сохраняет собственные
`Cargo.toml` и lockfile и не входит в production dependency graph.

Предлагаемые границы следующих packages, а не созданные пустые crates:

| Будущий crate | Что переносить после разрыва обратных связей |
|---|---|
| `presentator-diagnostics` | journal model/sinks и health model; clock/OS sampler через ports |
| `presentator-storage` | config/profile/file locks/atomic writes/cache stores и SecretProtector port |
| `presentator-fleet` | Protocol 4, TLS/HMAC/trust/transfer/sync/controller/agent/pack после Storage/Vinteo ports |
| `presentator-vinteo` | wire/protocol/client/worker/models без egui/DPAPI internals |
| `presentator-materials` | preview/thumbnail/Raster plans и cache без `impl App`/GPU |
| `presentator-engines` | нейтральные engine contracts/state, не COM/HWND/GPU |
| `presentator-platform-windows` | Win32/DPAPI/process/monitor/file-safety adapters |
| `presentator-engines-windows` | COM/PDFium/Hayro/mpv/MF/image/audio implementations |
| `presentator-application` | существующие RuntimeState и единственные owners/services |
| `presentator-legacy-ui` | egui Controller/Agent/Classic/common и legacy adapters |
| desktop composition | CLI/lab/resources/один EXE, зависит от всех выбранных crates |

Fleet и Application целиком не выделяются в №7: это создало бы циклы или
потребовало дублирующих DTO. Transport/protocol/storage также не дробятся на
микроскопические packages без отдельной причины.

## 4. Порядок сборки и Cargo.lock

Обычные команды из корня:

```powershell
cargo check                              # прежний root/default member + path deps
cargo check --workspace                  # все три members
cargo check --workspace --all-targets    # включая tests обоих libraries
cargo build --release                    # один target/release/presentator.exe
```

Feature desktop указывается package-qualified, чтобы команда не зависела от
выбранных members:

```powershell
cargo check --workspace --all-targets --features presentator/stage761-test-driver
```

Единый `Cargo.lock` находится только в корне. Не запускать `cargo update` для
структурных переносов. Изменения lock допустимы для собственных packages и их
dependency edges; после формирования lock проверки выполняются с `--locked`.
Сторонние versions/features не обновлялись. Отдельный lock OOXML prototype не
объединяется с production.

Release profile остался в корневом Workspace: `opt-level = 3`, `lto = "thin"`,
`strip = true`. `build.rs`, `scripts/build_release.ps1`, PDFium 7881, embedded
libmpv ZIP, EXE icon, assets и vendor payload не изменены. Root build script
по-прежнему выполняется для desktop package и видит прежние relative paths.

## 5. Тесты и скрипты

Inline tests material/navigation переехали в `presentator-core/src/material.rs`,
таймерные — в `timer.rs`. PPTX fixtures, unit tests и ignored real-PPTX smoke
остались в `presentator-pptx/src/lib.rs`. Desktop tests продолжают использовать
fixtures через старый path благодаря re-export и dev-feature. Сценарии не удалены;
выполняется только их компиляция разрешёнными `cargo check --all-targets`.

`cargo test --workspace` будет охватывать все три packages, но в №7 не запускается
по ограничению владельца. Coverage scripts переведены на `--workspace`;
`verify_tests.ps1` также использует Workspace для будущих разрешённых запусков.
`scan_ui_symbols.py` рекурсивно проверяет `src` и `crates`.
`prepare_presentator_for_review.ps1` копирует `crates/**/*.rs` и manifests;
`collect_presentator_for_tests.ps1` добавляет `crates` в allowlist. Общие
`Export-Project.ps1`, `collect_rust_project.ps1` и `prepare_for_ai.py` рекурсивны и
уже включают новые crates без изменений.

## 6. Карта устранения взаимных зависимостей

Ниже стрелка показывает требуемое направление compile-time dependency. Переносы
выполнять по одному, сначала выделяя существующие DTO без изменения форматов.

### 6.1 Application ↔ Fleet recovery

- **Сейчас:** `fleet/recovery.rs` содержит `SavedActiveShow`, `SavedMaterial`,
  `SavedParticipant`, `ActiveShowStore` и использует
  `application::show_coordinator::LOCAL_TARGET`; `SavedMaterial::file_meta`
  создаёт Fleet `FileMeta`. Application recovery/runtime использует сохранённое
  состояние и Fleet handles.
- **Цель:** Application → neutral recovery store/DTO; Fleet преобразует
  `RecoveryMaterial` ↔ `FileMeta`, но не владеет прикладным LOCAL_TARGET.
- **Нейтральный контракт:** `RecoveryMaterial { sha256, size, name, source,
  item_id }`, `RecoveryState` и `RecoveryStore` без Fleet transport; идентификатор
  локального участника вынести в neutral domain или заменить явным participant kind.
- **Порядок:** 1) убрать Application constant/FileMeta из store, сохранив serde
  поля; 2) перенести durable store в Storage; 3) оставить mapping/recovery policy
  в Application; 4) только затем выделять Fleet.

### 6.2 Application ↔ Materials

- **Сейчас:** `application/runtime.rs` реализует
  `materials::raster::RasterSyncPort` для `ApplicationHandle`;
  `materials::{preview_app,pptx_analysis_app,material_prep}` используют
  `AppCommand`, `MaterialCommand`, `PreviewCommand`, snapshots и `impl App`.
  Application планирует Preview/Raster/Offline.
- **Цель:** Materials и Application зависят от нейтральных effect/result DTO;
  desktop adapter исполняет запросы и не становится вторым owner.
- **Нейтральный контракт:** `RasterSyncRequest`, `PreviewWorkRequest`,
  `MaterialPreparationResult` с generation/request identity. `RasterSyncPort`
  либо переносится в прикладной effect contract, либо реализуется desktop adapter,
  а не ApplicationHandle.
- **Порядок:** 1) вынести `impl App`; 2) отделить worker DTO от snapshots;
  3) перенести platform-neutral Materials; 4) подключить Application через ports.

### 6.3 Materials ↔ Engines

- **Сейчас:** `materials::preview::PreviewWorker` отправляет
  `engines::pdf::render::Out`; `engines::pdf::render::Out` включает Preview/PPTX/
  PowerPoint/Video/Image/Audio результаты. PDF preview использует `PreviewKey`;
  PowerPoint export использует `PreviewImageFormat`.
- **Цель:** Materials → engine contracts; Windows engines → contracts и Materials;
  Materials не зависит от Windows implementations.
- **Нейтральный контракт:** `EngineRequest`/`EngineEvent`, RGBA/disk image DTO,
  `PreviewImageFormat`; общий смешанный `render::Out` разделить по назначению без
  изменения подтверждений фактической отрисовки.
- **Порядок:** 1) вынести value types; 2) выделить dispatcher contract;
  3) Materials; 4) engine contracts; 5) Windows engines. COM/HWND/GPU не переносить
  в neutral crates.

### 6.4 Storage ↔ Fleet

- **Сейчас:** Fleet config/trust/tls/enrollment/offline используют
  `storage::config::write_atomic`, `FileLock`, profile paths; Fleet также вызывает
  `vinteo::credentials::{protect,unprotect}`. Обратные Fleet ссылки в
  `storage/profile.rs` остаются преимущественно в tests.
- **Цель:** Fleet → Storage/SecretProtector ports; Storage не знает Fleet.
- **Нейтральный контракт:** `ProfilePaths`, `AtomicFile`, `FileLock` и
  `SecretProtector`; DPAPI остаётся Windows implementation. Сохранить file formats,
  blob identity и lock/atomic semantics.
- **Порядок:** 1) AppMode уже в core; 2) вынести profile paths/file safety;
  3) SecretProtector port + Windows DPAPI adapter; 4) перенести profile integration
  tests в подходящий composition layer; 5) Fleet.

### 6.5 Storage ↔ Diagnostics

- **Сейчас:** `diagnostics/journal.rs` берёт `storage::profile::data_dir()` и
  UI `local_time()`; Storage profile tests проверяют `journal::path_for`.
- **Цель:** Diagnostics не зависит от UI и глобального profile state; Storage не
  зависит от Diagnostics.
- **Нейтральный контракт:** `JournalDestination` и `Clock`/`Timestamp` port,
  предоставляемые composition; `path_for` остаётся чистой функцией пути.
- **Порядок:** 1) убрать UI clock из journal; 2) ввести path/clock injection без
  изменения журнала/ротации; 3) diagnostics model; 4) OS sampler в platform-windows.

### 6.6 Vinteo ↔ UI

- **Сейчас:** `vinteo/models.rs` возвращает `egui::Color32` и использует UI theme
  constants в `Availability::color`, `AuthState::color`, `CallState::color`;
  `application/vinteo.rs` использует UI `local_time`; UI форма использует domain types.
- **Цель:** Application → Vinteo; legacy-ui → Vinteo; Vinteo не зависит от UI.
- **Нейтральный контракт:** существующие Availability/AuthState/CallState/PendingOp
  и read-only snapshots; цвета вычислять в `ui/common/vinteo.rs`, время поставляет
  platform clock port.
- **Порядок:** 1) перенести color mapping; 2) clock port; 3) credentials через
  SecretProtector; 4) выделить Vinteo protocol/worker/models без изменения retry
  или неоднозначного POST policy.

### 6.7 Application ↔ UI

- **Сейчас:** `application/legacy.rs` содержит `impl App` и использует
  `PendingShowStart`, `CloseEffectOutcome`, `LocalControlOutcome`; probe использует
  `EngineObservationQueue`, `EngineResourceLedger`; Application Audio владеет
  platform `Player`. Таймерная UI-связь Scene уже устранена в №7.
- **Цель:** legacy-ui/desktop → Application; Application не знает egui/App.
- **Нейтральный контракт:** существующие PlatformEffect/Result, нейтральные
  `CloseEffectOutcome`, engine observation/resource ledger и Audio port.
- **Порядок:** 1) вынести outcome/ledger DTO; 2) `impl App` в legacy-ui;
  3) platform Player/COM adapters; 4) Application crate; 5) probe без UI imports.

### 6.8 Composition ↔ Legacy adapters

- **Сейчас:** `application/legacy`, `materials/*_app`, `network/legacy` и UI
  используют `crate::App` и App-owned Item/Status/DTO из `main.rs`.
- **Цель:** desktop composition зависит от adapters, а не наоборот; App остаётся
  только legacy desktop composition, не доменным core.
- **Нейтральный контракт:** legacy view models и `LegacyAppAdapter` ports;
  Application commands/snapshots остаются единственным прикладным маршрутом.
- **Порядок:** после 6.1–6.7 перенести App-owned DTO в legacy-ui, затем adapters,
  и только последним уменьшать composition root. Не создавать параллельный App.

## 7. План пакета №8

1. Вынести neutral profile paths, atomic/file-lock safety и clock ports; сохранить
   reparse/atomic/DPAPI ограничения.
2. Ввести SecretProtector port и Windows DPAPI implementation; убрать Fleet →
   Vinteo credentials.
3. Разорвать Storage ↔ Diagnostics и Vinteo ↔ UI; после этого выделять
   diagnostics/storage/Vinteo по одному crate.
4. Отделить recovery DTO/store от Application/Fleet; затем Fleet crate без
   изменения Protocol 4.
5. Вынести engine value contracts и Materials worker DTO; отделить GPU/texture и
   `impl App`.
6. Выделить Materials и engine contracts; Windows COM/PDFium/Hayro/mpv/MF —
   отдельно в Windows adapters.
7. Перенести оставшиеся legacy DTO/outcomes, затем Application; legacy-ui и desktop
   composition завершают последовательность.

Это подготовка кроссплатформенной изоляции, а не разрешение начать Android/Linux,
Tauri/React или production OOXML. Каждый шаг требует собственных checks и, для
native/window/network lifecycle, соответствующей приёмки.

## 8. Сохранённые контракты и функциональные изменения

Функциональных изменений не планировалось и не внесено. В частности, сохранены:

- MaterialKind/DisplayMode variants, serde names/defaults и classification;
- TimerInfo wire format и Instant semantics;
- Controller/Agent и `--mode classic`, `--lab-agents`, CLI/lab;
- `stage761-test-driver`, Debug/Release application probe;
- Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1;
- recovery/cache/event/config/credentials/DPAPI formats;
- command/effect/result/snapshot contracts и единственный ShowCoordinator;
- Native/Raster, PDFium/Hayro, video/image/audio, Vinteo и один EXE.

Единственное test-only изменение — локальный генератор уникального prefix для
PPTX fixtures. Остальные отличия видимости относятся к публичной поверхности новых
library crates; внутренние desktop module paths сохранены re-export’ами.

## 9. Метрики

Методика совпадает с пакетом №6: Git blob `.rs` файлы, строки по LF; test-only —
`tests`, `flow_tests`, `regression_tests`, `test_support`, `*_tests.rs`,
`tests.rs`, `regression_tests.rs`; inline `#[cfg(test)]` остаётся в production
файлах. Для №7 в тот же набор добавлен `crates/**/*.rs`. Сравнение выполнено
строго между `b29988c` и кодовым HEAD `749f59b842d77ebe7863797c8736577106ec6135`.

| Метрика | `b29988c` | Итог кода | Изменение |
|---|---:|---:|---:|
| Workspace members | 0 (не Workspace) | 3 | +3 |
| Реально выделенных library crates | 0 | 2 | +2 |
| Rust-файлов в `src` + `crates` | 206 | 211 | +5 |
| Production/test-only файлов | 125 / 81 | 130 / 81 | +5 / 0 |
| Production Rust lines | 124 869 | 124 894 | **+25** |
| Test-only Rust lines | 30 764 | 30 764 | **0** |
| Всего Rust lines | 155 633 | 155 658 | +25 |
| Перемещено существующих Rust-файлов | — | 2 | material + PPTX analysis |
| Временные re-export statements | 0 | 5 | совместимые module paths |
| Cargo.lock | baseline | +20 / −0 строк | только собственные packages/edges |
| Изменённые сторонние versions/features | — | 0 | `cargo update` не выполнялся |
| Изменённые существующие публичные контракты | — | 0 | serde/wire/CLI/application сохранены |

Два перемещения выполнены через `git mv`: `src/core/material.rs` и
`src/materials/pptx_analysis.rs`. Совместимые shims на прежних paths означают, что
финальный diff не классифицирует их как rename автоматически; это не дополнительные
копии реализаций. Прирост production lines состоит из crate declarations, mode/timer
module wiring, re-exports и локального test helper; тестовые строки не потеряны.

Размер новых crates по той же Git blob методике:

| Crate | Rust files | Rust lines | Rust bytes | Состав |
|---|---:|---:|---:|---|
| `presentator-core` | 4 | 567 | 23 024 | lib/material/mode/timer |
| `presentator-pptx` | 1 | 1 690 | 67 142 | analysis + сохранённые tests/fixtures |

Dependencies новых crates:

| Метрика | core | pptx |
|---|---:|---:|
| GUI dependencies, direct/transitive | 0 | 0 |
| Windows-specific dependencies, direct | 0 | 0 |
| Windows-specific transitive packages | 0 | 2: `windows-sys`, `windows-link` через существующий `zip` |
| Собственные cycles | 0 | 0 |

PPTX crate не вызывает Windows API и не объявляет Windows dependency. Транзитивные
`windows-sys 0.61.2`/`windows-link 0.2.1` принадлежат существующему `zip 9.9.0`
dependency tree и не добавлены в lock этим пакетом. Полные фактические деревья
находятся в review `verification/tree-core.txt` и `verification/tree-pptx.txt`.

Сокращённый dependency tree:

```text
presentator-core v3.2.0
└── serde v1.0.229 (+ derive support)

presentator-pptx v3.2.0
├── presentator-core v3.2.0
├── quick-xml v0.41.0
├── serde v1.0.229
└── zip v9.9.0 (+ его прежние transitive dependencies)
```

Функциональные изменения: **отсутствуют**. Новые public types необходимы для
независимых libraries, но существующие enum variants, serialization names/defaults,
CLI, network/data formats и application contracts не изменены.

## 10. Оставшиеся риски и ограничения

- Компиляция tests не является их исполнением; `cargo test`, `cargo test --list`,
  частичные tests, Clippy и audit в №7 запрещены заданием.
- Probe не заменяет физическую приёмку COM/WSS/GPU, мониторов/DPI и двух Agent.
- Один промежуточный probe пакета №6 завершился FAIL Vinteo 20. Нарушение
  `dial_count() == dials + 1` само по себе не доказывает повторный POST: возможна
  отмена до исполнения. Проверка не ослабляется, таймауты и Vinteo worker не
  меняются. Любой повтор FAIL требует сохранения исходного вывода и диагностики.
- Крупные смешанные Application/Fleet/Materials/Engines/UI modules остаются в
  desktop package намеренно; их разделение относится к №8–9.
- Известное отставание визуальной фазы анимации при быстрых Next не исправлялось.

## 11. Итоговые проверки и handoff

Итоговый HEAD рабочего кода:
`749f59b842d77ebe7863797c8736577106ec6135`. После него менялась только
документация и отчётные артефакты. Кодовые коммиты:

1. `2a203b3b774d1c5320f0c18bdc2e8243941a8101` — Workspace configuration;
2. `cce0d7d5b8308797b6bddc7f1fc80fc659cc8914` — `presentator-core`;
3. `89e1319b48d3d70419f3bd1c039dc53fd1fe691f` — `presentator-pptx`;
4. `749f59b842d77ebe7863797c8736577106ec6135` — production wiring, scripts,
   dependency map и первичная документация.

Итоговая документация завершается отдельным commit
`docs(architecture): complete cargo workspace handoff`.

Все проверки относятся к итоговому коду и выполнялись последовательно, без
параллельной Release-сборки с Debug probes:

| Проверка | Результат |
|---|---|
| Baseline `cargo check` | PASS |
| Baseline Debug application probe | PASS, 20/20 Vinteo |
| `cargo metadata --no-deps --format-version 1` | PASS, 3 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| `cargo check --locked -p presentator-core --all-targets` | PASS |
| `cargo check --locked -p presentator-pptx --all-targets` | PASS |
| `cargo tree -p presentator-core` / `-p presentator-pptx` | PASS, деревья сохранены |
| Два последовательных Debug application probe | **PASS / PASS** |
| `scripts/build_release.ps1 -SkipTests` | PASS, Release 2m 22s |
| Release application probe | PASS |
| `python scripts/scan_ui_symbols.py` | PASS, подозрительных символов нет |
| PowerShell parser для 8 изменённых scripts | PASS |
| `git diff --check` | PASS |

Первый финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117763896957927425 revision=424 commands=255 deadlines=1086 snapshots=424 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Второй финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117763899024605185 revision=431 commands=255 deadlines=1084 snapshots=431 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Release probe:

```text
APPLICATION_PROBE OK instance=117763911931068417 revision=266 commands=194 deadlines=446 snapshots=266 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
```

Повтор Vinteo 20 FAIL из пакета №6 не возник ни в baseline, ни в двух финальных
Debug probes. Проверка, таймауты и worker не менялись; подтверждённого повторного
неоднозначного POST в этом пакете нет. Разный набор Debug/Release diagnostics —
существующее поведение probe.

Release EXE:

```text
path=D:\rust_projects\presenter\target\release\presentator.exe
size=84080640 bytes
sha256=6E8E0FF5E7D5B92BFF6CF1EBEC321A655DFD637540EDDC34A7A7799C95A25BB9
```

Review-комплект: `review_packages/Presentator_workspace_20261210_233251.zip`.
Он содержит полный Git diff от `b29988c`, изменённые исходники/документы,
Cargo manifests/lock, dependency trees, metadata, checks/probe logs, metrics и
итоговый report. EXE, `target`, node_modules, секреты, пользовательские материалы
и unchanged vendored OOXML не включаются. SHA-256 ZIP/diff приводятся во внешнем
итоговом отчёте и рядом в `.sha256` файлах.

Не запускались по ограничению задания: `cargo test`, `cargo test --list`, частичные
tests, Clippy, cargo audit, Fleet Lab и Vinteo smoke. Физическая приёмка в №7 не
выполнялась. Для №8 начинать с раздела 7, не с механического переноса Fleet или
Application целиком. Пакет останавливается для внешнего ревью; №8 не начат. Push,
merge и tag не выполнялись.

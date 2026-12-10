# 26. Пакет №7 — Cargo Workspace и первые независимые библиотеки

Статус: структурная реализация выполнена; итоговые проверки и внешнее ревью
фиксируются отдельно в разделе 11. Пакет не меняет прикладное поведение,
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
файлах. Для №7 в тот же набор добавлен `crates/**/*.rs`. Сравнение выполняется
строго с `b29988c`; итоговая таблица добавляется после финальных проверок.

Текущие структурные величины: 3 Workspace members, 2 library crates, 5 временных
re-export statements, 0 GUI dependencies и 0 Windows-specific dependencies у
каждой новой library. Lock меняется только собственными package entries/edges.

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

Финальные commands, Debug/Release probes, EXE hash, commits и метрики фиксируются
здесь после завершения Release. Пакет останавливается для внешнего ревью; №8 не
начат. Push, merge и tag не выполняются.

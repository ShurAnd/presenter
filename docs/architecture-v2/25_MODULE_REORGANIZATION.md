# 25. Пакет №6 — реорганизация модулей и папок

Статус: **технически завершён; внешнее ревью ожидается**. Это структурный
рефакторинг без запланированных функциональных изменений. Cargo Workspace, новые
crates, Tauri/React, production OOXML и исправление анимаций не начинались.

- Ветка: `v3.2`.
- Исходный HEAD: `d173bd6bcd19c4ac9dc405907c5ba1cf2042b612`.
- Исходный HEAD рабочего кода: `2840d03bca625718f4484d1c34f94acc9d8293dc`.
- Итоговый HEAD кода: `971c66a4cc58376d186f3043dfdc16f225d44e09`.
- Пакет №5 физически принят владельцем на Controller и двух Agent. Отставание
  визуальной фазы анимации на отдельном Agent при быстрых Next отложено до №13.

## 1. Контрольные точки и коммиты

| Точка | Коммит | Содержание | Проверка |
|---|---|---|---|
| A | `5eaeb236d482143904ef8a5874dfecfb89de2743` | Инвентаризация, смешанные модули, целевое дерево | исходный `cargo check` PASS |
| B | `b5eefdb449990f4a9642a8f24ff97e86f8058fce` | Core/storage/diagnostics/network, ShowCoordinator в Application | `cargo check`, all-targets PASS |
| C | `c4ded9fea6b35187ba2aac68308d95188c5f07a6` | Materials, пять групп engines, Windows platform | `cargo check`, all-targets PASS |
| D | `cc031f16086338300c570c59fb75f82abaf665a9` | Controller/Agent/Classic/common UI, bootstrap и shell | `cargo check`, all-targets PASS |
| E | `8f0b41f3b6e8c9b97fb8e1a3e3974a475d0246b3` | Test paths, feature driver, recursive UI scanner | `cargo check`, all-targets + feature PASS |
| Финал | `971c66a4cc58376d186f3043dfdc16f225d44e09` | Удалены две пустые строки EOF, найденные полным diff-check | все static checks PASS |

Перемещения выполнены через `git mv`; адаптация импортов находится в тех же
контрольных коммитах и видна в diff отдельно от 100%-rename файлов.

## 2. Дерево до и после

До: в корне `src/` находилось 57 Rust-файлов; каталоги `agent_show`, `commands`,
`net`, `operator_runtime`, `ppt`, `preview`, `show_coordinator`, `tests`,
`regression_tests` и `ui_operator` преимущественно были сопутствующими test trees.
Доменными верхнеуровневыми каталогами были только `application`, `fleet`, `vinteo`
и `test_support`.

```text
src/                              # d173bd6
  main.rs                         # 2514 строк: CLI, App, AppShell, ShutdownBarrier
  application/
  fleet/
  vinteo/
  test_support/
  material.rs, config.rs, profile.rs, lockfile.rs, journal.rs, health.rs
  ppt.rs + ppt/, preview.rs + preview/, preview_app.rs, material_prep.rs
  agent_*.rs, video.rs, audio.rs, player.rs, render.rs, pdf_preview.rs
  ui*.rs, commands.rs + commands/, network.rs, net.rs + net/
  display.rs, registry.rs, watchdog.rs, mpv.rs, pdfium_bundle.rs
  tests.rs + tests/, regression_tests.rs + regression_tests/
  stage761_test_driver.rs
```

После: в корне остаются только `main.rs` и `bootstrap.rs`; 12 доменных каталогов.
Пустые каталоги и искусственные модули не создавались.

```text
src/
  main.rs                         # App, общие DTO/composition данных, mod declarations
  bootstrap.rs                    # прежние CLI/init/window setup, порядок сохранён
  application/
    show_coordinator.rs + show_coordinator/tests/
    runtime.rs, scheduler.rs, show_runtime.rs, playback_runtime.rs
    materials.rs, material_runtime.rs, sync.rs, preview.rs, raster.rs
    offline.rs, audio.rs, vinteo.rs, scene.rs, recovery.rs, probe.rs
    commands.rs, events.rs, effects.rs, snapshot.rs, legacy.rs, ...
  core/
    material.rs
  fleet/                          # Protocol 4, WSS/TLS, trust, sync, cache, pack
  network/
    net.rs + net/loopback_tests/ # legacy compatibility DTO/transport
    legacy.rs                     # legacy impl App adapter
  materials/
    pptx_analysis.rs, pptx_analysis_app.rs
    preview.rs + preview/tests/, preview_app.rs
    material_prep.rs, thumbnails.rs, raster.rs, video_thumb.rs
  engines/
    powerpoint/mod.rs + flow_tests/ + stage12_native_tests/
    pdf/{mod,agent,preview,render}.rs
    video/{mod,agent,mpv,video_flow_tests,video_stage12_native_tests}.rs
    image/{mod,agent,raster,background}.rs
    audio/{mod,player,audio_flow_tests,player_flow_tests}.rs
  platform/windows/
    display.rs, registry.rs, pdfium_bundle.rs, watchdog.rs
  storage/
    config.rs, lockfile.rs, profile.rs, preview_temp.rs
  diagnostics/
    journal.rs, health.rs
  vinteo/                         # HTTP/protocol/worker/config/credentials/models
  ui/
    shell.rs                      # прежние AppShell/Runtime/ShutdownBarrier
    controller/{fleet,operator,runtime}.rs + thematic tests
    agent/{mod,show,stage}.rs + show/tests/
    classic/{mod,commands}.rs + commands/flow_tests/
    common/{dashboard,player,preview,screen,settings,theme,vinteo}.rs
  test_support/
    app.rs, temp.rs
    tests.rs + tests/
    regression_tests.rs + regression_tests/
    stage761_test_driver.rs
```

## 3. Обоснование группировки

- `core` содержит нейтральные MaterialKind/ShowPosition/DisplayMode и правила
  навигации, но не Protocol DTO и не egui.
- `application` сохраняет единственных владельцев команд, snapshots, desired/
  observed state, generation, recovery и shutdown. ShowCoordinator перемещён без
  разбиения; второго Runtime/Coordinator не появилось.
- `materials` объединяет PPTX analysis, SHA identity, preview/thumbnail workers,
  preparation и Raster export. Прикладные решения остаются в Application.
- `engines` группирует фактические PowerPoint/PDF/video/image/audio реализации.
  `pdf/render.rs` пока остаётся общим Renderer/Out dispatcher и поэтому содержит
  ссылки на другие движки; это не объявляется чистым PDF crate.
- `platform/windows` содержит самостоятельные Win32/registry/PDFium/watchdog
  компоненты. COM/HWND/MF остаются внутри смешанных engines и legacy UI до №8.
- `storage` отделяет config/profile/file locks/preview temp; Fleet cache и durable
  recovery не перемещены частями, чтобы не менять безопасность публикации/формат.
- `network` явно обозначает старый compatibility transport; Fleet остаётся единственным
  штатным удалённым транспортом.
- `ui` группирует legacy egui по режимам и общим компонентам. `OperatorRuntime`,
  `AgentShow` и `impl App` перенесены целиком, без изменения rendering или actions.
- `test_support` сохраняет helpers, root suites и feature diagnostic driver. Через
  `#[path]` логические root module names `tests`, `regression_tests` и
  `stage761_test_driver` не изменились.

## 4. Фактическая карта зависимостей

Новые пути не добавляют production-маршрутов; они делают видимыми существующие
связи. Стрелка означает compile-time использование, а не разрешённую границу
будущего crate.

| Источник | Основные текущие зависимости |
|---|---|
| composition (`main`, `bootstrap`) | Application, engines, Fleet, UI, storage |
| Application | core, Fleet, Vinteo; transitional `legacy`/probe → App/UI/engines/materials |
| Fleet | core/storage/network/Vinteo credentials; recovery → ShowCoordinator; agent/lab → Windows |
| Materials | core, Fleet cache, storage, Application snapshots/commands, engines, legacy App/UI |
| Engines | core, Fleet, materials, diagnostics, network DTO, Windows platform |
| Storage | Fleet AppMode/paths, diagnostics journal, legacy network DTO |
| Diagnostics | storage profile paths, UI screen time; health sampler → Windows |
| Vinteo | storage, diagnostics, network helpers; models → UI colors |
| UI | Application, Fleet, materials, engines, storage, Vinteo, Windows, composition App |
| Legacy network | diagnostics и composition `App` |
| Test support | все существующие production modules |

Cargo dependency graph не изменился: `Cargo.toml` и `Cargo.lock` byte-identical,
новых/обновлённых зависимостей нет. Изменились только Rust module paths и
минимально необходимая crate-internal visibility `ShutdownBarrier`.

## 5. Оставшиеся циклы и обязательные предварительные разделения

1. **Composition ↔ Application/UI/materials/network.** `application::legacy`,
   `materials::{preview_app,pptx_analysis_app,material_prep}`, legacy UI и
   `network::legacy` содержат `impl App`. До crates нужно вынести legacy adapter
   из Application и App-owned DTO из composition.
2. **Application ↔ Fleet.** `fleet::recovery` использует ShowCoordinator/DTO;
   Application использует Fleet handles/events. Нужен нейтральный recovery DTO/store
   и однонаправленный mapping в Application.
3. **Application ↔ materials.** Runtime использует Raster preparation types, а
   material adapters используют Application commands/snapshots. Исполнители должны
   зависеть только от effect/result contracts.
4. **Materials ↔ engines.** Preview/render/PowerPoint взаимно вызывают COM/PDF/
   Raster workers. Нужны engine ports и отделение RGBA/disk cache от GPU/`impl App`.
5. **Storage ↔ Fleet/diagnostics.** Profile знает Fleet AppMode/paths и journal;
   Fleet config/trust используют storage. Нужны нейтральные AppMode/paths и ports.
6. **Vinteo ↔ UI.** `vinteo::models` использует UI-цвета; UI форма использует доменные
   типы. Цвета/оформление переносятся в UI mapping.
7. **Application → UI scene time.** SceneService использует `ui::common::screen::Timer`;
   чистый Timer/LocalTime должен перейти в core/domain до изоляции Application.
8. **OperatorRuntime и AgentShow.** Это смешанные GUI/platform/runtime adapters;
   их нельзя назвать самостоятельными чистыми crates без поведенческой работы №8–9.

## 6. Связи с egui и Windows

egui/eframe остаются в UI, а также в смешанных `materials` (TextureHandle/viewport),
`engines` (scene textures/drawing), `application::legacy/probe/recovery` transition
коде, `fleet/mod.rs` UI-state, `vinteo/models.rs` colors и legacy network. Это
существующие зависимости, а не новые.

Windows-specific код сосредоточен в `platform/windows`, PowerPoint COM/HWND,
video/mpv/MFPlay, PDFium bundle/render, preview/thumbnail workers, Fleet lab/agent,
storage file locks/reparse safety, Vinteo DPAPI, health sampler и scene/window UI.
Фактическая кроссплатформенная изоляция не выполнялась и относится к №8.

Сохранены все `include_bytes!`: `bootstrap.rs` использует `../assets`, engines и
platform — `../../../assets`/`../../../vendor`. `build.rs`, Release resources,
PDFium payload, libmpv ZIP и EXE icon не менялись; Release script подтвердил пути.

## 7. Предлагаемые границы будущих crates

Это план №7–8, не созданные crates.

| Crate | Состав после предварительного разделения |
|---|---|
| `presentator-core` | material/position/mode, scene Timer, нейтральные ids/errors |
| `presentator-diagnostics` | journal model/sinks, health model; OS sampler отдельно |
| `presentator-storage` | config/profile/locks/cache/recovery stores, atomic/reparse safety, secret ports |
| `presentator-fleet` | Protocol 4, TLS/HMAC/trust, transfer/sync/controller/agent, pack |
| `presentator-vinteo` | protocol/wire/client/worker/models без UI/DPAPI internals |
| `presentator-materials` | PPTX analysis, SHA/preview/thumbnail/Raster plans и platform-neutral cache |
| `presentator-engines` | engine contracts/state machines без HWND/GPU |
| `presentator-engines-windows` | COM/PDFium/Hayro/mpv/MF/image/audio platform implementations |
| `presentator-application` | существующий RuntimeState и единственные owners/services |
| `presentator-legacy-ui` | egui Controller/Agent/Classic/common adapters |
| `presentator-desktop` | main/bootstrap/shell, CLI/lab/diagnostics, one-EXE resources |

Рекомендуемый порядок Workspace: **core → diagnostics/storage → Fleet/Vinteo →
materials → engine contracts + Windows implementations → Application/API → legacy
UI → desktop**. Переносить по одному crate с зелёной сборкой; не совмещать с Tauri/
OOXML. Fleet/Vinteo нельзя выделять механически до разрыва перечисленных обратных
связей.

## 8. Метрики относительно d173bd6

Методика: `git ls-tree -r` по `src`, `.rs`, строки — число LF в Git blob. Test-only:
каталоги `tests`, `flow_tests`, `regression_tests`, `test_support` и файлы
`*_tests.rs`/`tests.rs`/`regression_tests.rs`; inline `#[cfg(test)]` в production
файлах не вырезается. Методика одинакова для обеих ревизий.

| Метрика | До | После | Изменение |
|---|---:|---:|---:|
| Rust-файлов всего | 191 | 206 | +15 mod/shell/bootstrap declarations |
| Корневых `.rs` в `src` | 57 | 2 | −55 |
| Доменных top-level каталогов | 4 | 12 | +8 |
| Инвентаризированных логических подсистем | 18 | 18 | без потери областей |
| `main.rs`, строк | 2514 | 1806 | −708 |
| `bootstrap.rs` + `ui/shell.rs` | 0 | 203 + 489 | механически выделены |
| Production Rust lines | 125 132 | 124 869 | −263 |
| Test-only Rust lines | 30 448 | 30 764 | +316 |
| Всего Rust lines | 155 580 | 155 633 | **+53** |
| Production/test-only файлов | 111 / 80 | 125 / 81 | +14 mod declarations / driver reclassified |
| Перемещено файлов (rename detection) | — | **117** | включая test trees |
| Добавлено файлов | — | **16** | 15 source + этот документ |
| Удалено файлов | — | **0** | тесты/production не удалены |

Перемещение 310-строчного `stage761_test_driver.rs` в `test_support` объясняет
основную часть перераспределения production → test-only. Общий объём изменился
только на 53 строки; строки искусственно не сокращались.

Крупнейшие production modules сохранили размеры:

| Модуль после | Строк |
|---|---:|
| `application/show_coordinator.rs` | 7824 |
| `engines/powerpoint/mod.rs` | 7743 |
| `ui/controller/runtime.rs` | 6967 |
| `application/probe.rs` | 6044 |
| `ui/agent/show.rs` | 5943 |
| `ui/controller/fleet.rs` | 5874 |
| `ui/controller/operator.rs` | 5401 |
| `materials/preview.rs` | 3246 |
| `fleet/controller.rs` | 3008 |
| `fleet/agent.rs` | 2849 |

Временные internal re-exports: 17 `pub(crate) use` statements в composition root и
один `ui::classic::*` re-export. Они покрывают 35 module aliases, 6 bootstrap helpers
и 2 glob imports; это не публичный внешний API. Их удаление требует точечной замены
оставшихся unqualified legacy paths и относится к подготовке crates.

Функциональные изменения: **не потребовались**. Не изменены Fleet Protocol 4,
`.fleet` v2, `.presentatorpack` v1, recovery/cache/config/credentials/DPAPI,
Native/Raster metadata, CLI/`--lab-agents`, внешний вид и production command/effect/
result/snapshot contracts. В scanner разрешён уже существовавший текстовый `→`;
строки приложения не менялись.

## 9. Проверки и Release

Все результаты относятся к коду `971c66a4cc58376d186f3043dfdc16f225d44e09`.

| Проверка | Результат |
|---|---|
| `cargo check` | PASS; прежние dead_code warnings |
| `cargo check --all-targets` | PASS |
| `cargo check --all-targets --features stage761-test-driver` | PASS |
| `python scripts/scan_ui_symbols.py` | PASS, подозрительных символов нет |
| `git diff --check` | PASS |
| Debug application probe | PASS, exit 0; два последовательных финальных запуска |
| `scripts/build_release.ps1 -SkipTests` | PASS, Release finished in 4m 15s |
| Release application probe | PASS, exit 0 |

Финальный Debug probe (последний из двух последовательных PASS):

```text
APPLICATION_PROBE OK instance=117761759803408385 revision=423 commands=255 deadlines=1065 snapshots=423 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Release probe:

```text
APPLICATION_PROBE OK instance=117761758090821633 revision=270 commands=194 deadlines=438 snapshots=270 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
```

Probe не ослаблялся. Один промежуточный Debug-запуск параллельно с Release-сборкой
завершился `FAIL: Vinteo 20: Acknowledge повторил неоднозначный POST`; два
последовательных повтора без параллельной сборки прошли. Причина разовой гонки в этом
пакете не установлена и не выдаётся за доказанную нагрузочную проблему. Разные
Debug/Release наборы диагностических сценариев являются существующим поведением probe;
компиляция и probe не доказывают отсутствие всех функциональных регрессий.

Release EXE:

```text
path=C:\rust\presenter-v3\target\release\presentator.exe
size=84045824 bytes
sha256=E1F770120C4F71F4B13650ACD2DEA36B8491BAB7FF933348628446F81176F556
```

Не запускались по ограничению задания: `cargo test`, `cargo test --list`, частичные
тесты, Clippy, cargo audit, Fleet Lab и Vinteo smoke. OOXML prototype не изменялся.

## 10. Риски и оставшиеся ограничения

- После структурного перемещения не проводилась новая физическая приёмка окон,
  COM/WSS/GPU, мониторов/DPI и двух Agent; требуется внешнее ревью и при необходимости
  повторная приёмка владельца. Принятый результат №5 не выдаётся за новую проверку №6.
- Крупные смешанные modules остаются крупными намеренно; их глубокое разбиение не
  было целью №6 и не должно маскироваться под перемещение.
- Root re-exports и `impl App` продолжают связывать подсистемы; Workspace до их
  разрешения создаст циклы crates.
- Windows dependencies допустимы в текущем binary crate, но core/Application ещё не
  являются кроссплатформенными.
- Все test files/ignored/native/feature scenarios сохранены и скомпилированы, но не
  исполнены. Старые PASS/SKIP/PENDING не превращены в новые результаты.
- Известное отставание визуальной фазы анимации при быстрых Next не исправлялось и
  остаётся в №13.

Пакет остановлен перед №7 для внешнего ревью. Push, merge и tag не выполнялись.

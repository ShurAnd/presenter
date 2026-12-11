# 29. Пакет №8.3 — Materials, Engine contracts и Windows adapters

Статус: **технически завершён; ожидается внешнее ревью**. Это разделение
существующих исполнительных компонентов, а не новые движки и не перенос
Application Runtime. Пакет №8.4, Tauri/React, production OOXML, новые Agent и
исправление анимаций не начинались.

- Ветка: `v3.2`.
- Исходный HEAD: `2aedee35283e5e099a519aaee85dfe785208412b`.
- Исходный HEAD рабочего кода №8.2: `2c54aaaa9407521e19ba5a0c943706fb7c89094d`.
- Итоговый HEAD кода: `99209870504d90b02b33dc3ea175ff3cbe3b402e`.
- Итоговая документация завершается отдельным commit
  `docs(architecture): complete materials and engine handoff`.
- Приложение 3.2.0, Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1,
  recovery/cache/config/credentials/DPAPI formats сохранены.
- Известное отставание визуальной фазы анимации при быстрых Next остаётся в №13.

## 1. Контрольные коммиты

1. `4cf3f38` — neutral engine identity/capabilities/observations и ReleaseOutcome;
2. `f4777b7` — material caches, image decoding, snapshots и thumbnail manifests;
3. `e3d350e` — PDFium/Hayro renderer и neutral image events;
4. `e03edfa` — PowerPoint navigation models, Video operations и Audio contracts;
5. `1ddc4bf` — Display/Registry/PDFium Windows adapters;
6. `9920987` — удаление desktop Raster/Scene imports из production Application.

После контрольных точек выполнялся `cargo check --workspace --all-targets`.
Два промежуточных image probe FAIL относятся к новой проверке: сначала stride
последнего ряда был неверно посчитан без padding, затем assertion был приведён к
точному сравнению с существующей `ColorImage` projection, учитывающему quantization
alpha. Ошибки не скрыты; финальные проверки приведены ниже. Полноценные PDF/native
tests не запускались по ограничению задания.

## 2. Inventory и сохранённые владельцы

| Модуль | Нейтральные модели | Прикладная политика | Исполнение / platform | Визуальная часть и tests |
|---|---|---|---|---|
| Materials | PreviewKey/Size/Purpose/Format, PreparedSnapshot, PrepTask/Status, ThumbnailManifest | MaterialService, MaterialRuntime, PreviewService | PreviewWorker, PreviewEngine, RasterPreparation, COM/PDF/video workers | TextureHandle/Context остаются desktop; cache/worker/raster tests сохранены |
| PDF | PageKey, PdfEngine, PdfEvent, ImageBuffer | PlaybackRuntime/PreviewService выбирают target | `presentator-engines::pdf::Renderer`: PDFium/Hayro, queue/cache/cancel | `pdf/agent.rs`, `pdf/preview.rs`, OperatorPDF остаются App/GPU adapters; PDF tests сохранены |
| PowerPoint | PptAnimationMetadata, NavAction, StepPlan и guards | ShowCoordinator/PlaybackRuntime | Host, COM apartment, FIFO/priority, export, focus/window identity | Operator/Agent GUI и native tests остаются desktop; COM не переписан |
| Video | EngineOperation/ExecutionOutcome | ShowCoordinator и PlaybackRuntime | libmpv/MFPlay, Win32 window, Seek/Mute/telemetry/release | AgentVideo/OperatorVideo и native tests сохранены |
| Audio | AudioInfo/State/TrackInfo/AudioCommand | Единственный AudioService и существующий Player | libmpv decks, EOF/fade/worker | Classic UI; classic Cmd mapping и player tests сохранены |
| Image | ImageBuffer/PixelFormat/Alpha | PlaybackRuntime | существующие decoders и Raster runtime | ColorImage/TextureHandle только GUI adapter; image/raster tests сохранены |
| Windows | Monitor/rect, registry values, PDFium path | Composition выбирает capabilities/profile | display/registry/pdfium_bundle в platform crate | AgentCapabilities mapping, watchdog и COM focus остаются desktop |

Единственные `MaterialService`, `MaterialRuntime`, `PreviewService`, `RasterService`,
`PlaybackRuntime`, `AudioService`, `SyncService`, `OfflineExportService`,
`SceneService`, `ShowRuntime` и `ShowCoordinator` сохранены. Второго coordinator,
Preview/Raster/Playback owner или PNG export workflow не создано.

## 3. Engine API и lifecycle guarantees

`presentator-engine-api` содержит 26 public neutral contract types (включая
RequestId и вспомогательные format/error types):

- `EngineKind`, `EngineCapabilities`, `EngineGeneration`, `EngineIdentity`;
- `EngineObservation`, `EngineOperation`, `EngineRequest`, `ExecutionOutcome`,
  `ReleaseOutcome`, `PlaybackPhase`, `PlaybackPosition`, `RequestId`;
- `ImageBuffer`, `PixelFormat`, `AlphaRepresentation`, `ImageBufferError`;
- PowerPoint metadata/navigation/plan/guards;
- Audio DTO/command с прежней serde-совместимостью.

`EngineOperation` различает Open/Close/Cancel/Next/Previous/Seek/Pause/Resume/
Stop/Mute/Restore, но не навязывает универсальный trait всем движкам. Video
использует только поддерживаемые operations и возвращает `Dispatched` после
постановки команды либо `Failed`; это не считается `Executed`, `Ready` или `Shown`.
Close остаётся запросом до фактического `Closed` worker'а.

Сохранены GroupId/MaterialId/SHA-256/EngineGeneration/OperationId/RequestId/
AuthorityEpoch/intent sequence, accepted/dispatched/terminal distinctions,
`NeverCreated`/`AlreadyReleased`/`Unknown`, `EngineResourceLedger`,
`EngineObservationQueue`, bounded queues, stale completion protection и
release/handoff порядок. Ledger и очередь не дублировались в новом crate.

## 4. Neutral image buffers

`ImageBuffer` содержит width/height, RGB8/RGBA8, straight/premultiplied/no alpha,
row stride, owned bytes и optional request/generation identity. Constructors с
checked arithmetic отклоняют нулевые размеры, неверную alpha, короткий stride,
несовпадение `row_stride * height` и overflow. RGB не может объявлять alpha;
RGBA обязан различать straight и premultiplied.

`presentator-engines` возвращает эти buffers, не импортируя egui. Desktop
`ui/common/image.rs` выполняет одно consuming-преобразование в `ColorImage`;
дополнительная упаковка нужна только для padded rows или RGB. Для packed RGBA
нет промежуточной второй pixel buffer копии сверх преобразования в тип egui.
Существующие orientation, PDF crop/zoom и цветопередача сохранены.

Application probe проверяет identity, overflow/length rejection, padded straight
RGBA и premultiplied alpha точным сравнением с прежней GUI projection. Probe не
подтверждает GPU output на физическом оборудовании.

## 5. PDF

`presentator-engines::pdf` содержит реально используемые:

- PdfEngine/PageKey/FULL_VIEW/ZOOMS/viewport/view_key;
- PDFium и Hayro loading/rendering, rotation/transform через исходные backend calls,
  zoom/crop, thumbnails/JPEG, document cache и размеры;
- Hayro worker pool до четырёх потоков, выделенный PDFium worker и process-wide
  PDFium serialization;
- epoch/wanted/busy cancellation, stale result suppression, prepare priority и
  фактическое завершение workers через stop_async.

PDFium path provider передаётся composition. Windows использует существующий
embedded DLL extraction; non-Windows сохраняет system-library fallback. Версии
PDFium/Hayro не изменены, один backend не заменял другой.

`src/engines/pdf/render.rs` остаётся desktop adapter: смешанный `Out`, preparation
других форматов, linked PPTX media и GUI conversion. `pdf/agent.rs` и
`pdf/preview.rs` не объявлены независимыми: их texture management/orchestration
остался desktop. Старый `#[path]` не используется, старой второй реализации нет.

## 6. Preview, preparation, thumbnails и Raster

`presentator-materials` содержит единственные независимые реализации:

- PreviewKey/Size/Purpose/ImageFormat/RasterProfile/PreviewAction/State;
- PreviewCache с PREVIEW_CACHE_VERSION=2, cache stems, buckets, part cleanup,
  mtime eviction и bounds;
- PreparedSnapshot, safe create_new/hard-link publication, regular-file checks,
  cancellable SHA-256 и source fingerprints;
- image decode/downscale, RGB/RGBA limits, Raster PNG format/dimensions/SHA validation;
- ThumbnailManifest schema v1/ThumbnailStore, cleanup/prepared_count;
- PrepTask/PrepStatus.

Пути передаются явно. Desktop выбирает profile preview-cache и thumbnail manifest
path. `cfg(test)` dependency crate не требуется для существующих desktop tests.
`PreviewEngine`, `PreviewWorker`, `impl App`, COM/PDF/video workers и texture LRU
остаются desktop adapters. PreviewService по-прежнему выбирает актуальный target,
поэтому late A не может заменить B по одному лишь completion.

`RasterPreparation` остаётся исполнителем существующего PreviewEngine, а
`RasterService` — прикладным владельцем need/priority/cancel/recovery. Его
`RasterSyncPort` перенесён к Application и реализуется существующим
ApplicationHandle. Per-Agent readiness, Selective Sync, generation, staging,
RasterManifest, offline WaitingForRaster/export и pack v1 не изменены.

`video_thumb.rs` и его VideoThumbIdentity/generation/Media Foundation worker не
переписывались. `material_prep.rs` сохраняет PrepActive/ThumbnailPrep и impl App;
в reusable crate перенесены только neutral request/status, не App orchestration.

## 7. PowerPoint/COM, Video, Audio и Image playback

PowerPoint COM worker, Open/Close cancellation, apartment/thread affinity,
NativeAction FIFO/priority, generation/window identity, recovery/export/prefetch/
handoff/focus/Escape остаются в `src/engines/powerpoint/mod.rs`. В engine API
перенесены только metadata/navigation decisions и guards. HWND, COM pointers,
OperatorWindowIdentity и Win32 messages в neutral API отсутствуют. SetParent,
псевдодокинг/live capture и небезопасные Send/Sync не добавлялись.

Video сохраняет libmpv/MFPlay/Media Foundation, fullscreen, Seek/Mute, telemetry,
EOF и worker release. Embedded libmpv ZIP и `mpv.rs` не перемещались и не менялись.
`VideoEvent::Window(isize)` намеренно остаётся platform event и не переносится в
neutral observation.

Audio Player применяет neutral AudioCommand. Classic `Cmd` преобразуется только в
`network::net`; `Player::apply` generic сохраняет прежние вызовы/tests. AudioInfo/
AudioState/TrackInfo имеют одну реализацию в engine API и совместимый classic
re-export. Playlist/decks/fade/EOF/lifecycle не переписывались. Application Audio
больше не импортирует classic DTO, но пока владеет конкретным Player — это blocker
для №8.4, а не скрытая независимость.

Image/Raster playback с TextureHandle и presented confirmation остаётся desktop.
PDF/image по-прежнему подтверждаются нарисованной текстурой, без новой аппаратной
гарантии отсутствия перекрытий.

## 8. Windows adapters и production dependency graph

`presentator-platform-windows` дополнен единственными реализациями:

- HKCU string registry get/set/delete и non-Windows fallback;
- Monitor enumeration/target selection, window-on-monitor и fit_hwnd с neutral
  `(x,y,width,height)` physical-pixel geometry;
- embedded PDFium 7881 extraction с прежним SHA-256/versioned cache/create/rename
  algorithm. `include_bytes!` указывает на прежний `vendor/pdfium/pdfium.dll`.

AgentCapabilities composition mapping, watchdog/autostart policy, COM window
identity/focus и media implementations остаются desktop. Platform crate не зависит
от Fleet/Application. GUI dependencies у новых neutral crates отсутствуют.

```text
presentator-core ──→ presentator-pptx
       │  └─────────→ presentator-diagnostics
       ├────────────→ presentator-engine-api ──→ presentator-engines
       │                         │  └───────────→ presentator-materials
       ├────────────→ presentator-platform-windows ──→ presentator-recovery
       ├────────────→ presentator-storage
       └────────────→ presentator-fleet / presentator-vinteo (через существующие edges)

presentator (desktop, один EXE) → все 11 libraries
```

Точные собственные edges: Materials → Core/Diagnostics/Engine API; Engines →
Engine API; Platform Windows → Core/Diagnostics; Fleet → Core/Diagnostics/
Platform Windows/Storage; Vinteo → Diagnostics/Platform Windows/Storage;
Recovery → Core/Platform Windows. Циклических Cargo dependencies нет.

## 9. OperatorRuntime и AgentShow — оставшиеся GUI boundaries

Эти компоненты не переписывались и не объявлены neutral. В №8.4/при замене GUI
нужно отделить следующие конкретные части:

- `OperatorRuntime::{viewport_open, positioned}` и методы
  `operator_runtime_material_window`, `operator_runtime_open_current`,
  `operator_runtime_apply_visibility`, `operator_runtime_toggle_visibility`;
- `OperatorPdf::{preview, rendered, texture, requested, last_render_request}` и
  `OperatorImage::{decoded, texture, rx}` — raster/upload/viewport state;
- `operator_runtime_tick`/event pump может остаться platform adapter, но его
  texture/viewport вызовы должны быть вынесены из engine contract;
- `AgentShow::{host, pdf, image, raster, video}` остаются platform resources;
  `stage_window`, `hold_show_windows`, `tick`, `tick_raster`, `poll_pdf`,
  `poll_raster`, `poll_image`, `pdf_presented`, `raster_presented`,
  `image_presented` содержат egui Context/TextureHandle и остаются GUI adapter.

`EngineObservationQueue`/`EngineResourceLedger` остаются существующим lifecycle
adapter, а не визуальным состоянием. Dialogs, zoom, scroll и GPU state в engine
API не переносились.

## 10. Handoff №8.4 — что блокирует `presentator-application`

Production `src/application/` уже не импортирует classic Screen/Timer, desktop
RasterSyncPort, egui или Win32 напрямую. Оставшиеся связи:

| Область | Точные imports/types | Необходимое действие №8.4 |
|---|---|---|
| Audio adapter | `crate::engines::audio::{AudioEvent, player::Player}` | Ввести один AudioPort/factory для существующего Player и канала событий; не создавать второй Player/AudioService |
| Legacy adapter | `crate::{App, Item, Status}`; `ui::controller::fleet::PendingShowStart`; `ui::controller::runtime::LocalControlOutcome` | Перенести `application::legacy` и DTO в legacy-ui/desktop; CloseEffectOutcome/NavAction импортировать напрямую из engine API |
| Compatibility paths | `crate::fleet::*`, `crate::vinteo::*`, `crate::core::*`, `crate::jlog!` | Механически заменить на presentator-fleet/recovery/core/vinteo/diagnostics; реализации уже независимы |
| Vinteo clock | `presentator_platform_windows::local_time()` | Инжектировать `Arc<dyn Clock>` в VinteoService вместо concrete Windows UTC/local adapter |
| Probe GUI projection | `ui::common::image::into_color_image`, `eframe::egui::ColorImage` | Вынести GUI projection check в desktop diagnostic adapter; core probe оставить headless |
| Probe lifecycle | `ui::controller::runtime::{EngineObservationQueue, EngineResourceLedger, LocalControlOutcome/CloseEffectOutcome paths}` | Перенести neutral queue/ledger в Application или выделить production lifecycle adapter crate, сохранив единственную реализацию |
| Probe Vinteo paths | `crate::vinteo::mock` и model re-exports | Импортировать diagnostic API из presentator-vinteo только Debug/test gate |
| Fleet/Recovery ports | ControllerHandle/FleetEvent/ActiveShowStore и sync handles | Сохранить concrete library types; composition передаёт profile paths, SecretProtector, FileLock/file safety — новых desktop ports не требуется |
| Engine/material ports | PlatformEffect, RasterSyncPort, Preview/Raster/Offline results | Перенести существующие contracts в Application, оставив исполнение PreviewEngine/RasterPreparation/PNG/ZIP/COM в adapters |

`src/application/legacy.rs` не входит в neutral Application crate. `probe.rs`
нужно разделить на headless сценарии и desktop-only projection/legacy checks, не
ослабляя их. `src/application/audio.rs` — единственная production Application
связь с конкретным engine implementation после исключения legacy/probe.

Оставшиеся `impl App` routes: 18 production blocks (`application/legacy`,
`materials/{preview_app,material_prep,pptx_analysis_app}`, `network/legacy`,
`vinteo` два, `main`, controller runtime/operator/fleet, classic mod/commands,
agent stage, common player/preview/settings два/vinteo) и один test-support block.
Они не были искусственно перенесены в neutral crates.

## 11. Кроссплатформенная проверка

Установлен дополнительный standard target `x86_64-unknown-linux-gnu`; default
MSVC toolchain, Rust edition и dependency versions не менялись.

| Crates | Windows | Linux `cargo check --locked` |
|---|---|---|
| core, diagnostics, engine-api, materials, engines, pptx, storage | PASS | **PASS** |
| platform-windows, recovery | PASS | **PASS** (non-Windows fallbacks; не Agent implementation) |
| desktop и один EXE | PASS | не требовался и не собирался |
| fleet, vinteo | PASS | **PENDING**: нет Linux OpenSSL development/sysroot и `x86_64-linux-gnu-gcc` для `ring` |

Новые neutral crates не содержат App/egui/eframe/Tauri/HWND/COM/Registry/desktop
profile imports. `presentator-engines` имеет transitive `windows-link` через
существующий pdfium-render на Windows, но сам Windows API не вызывает и проходит
Linux check. Platform Windows намеренно содержит `windows 0.58` только cfg(windows).
Отсутствие прямых imports не использовалось как единственное доказательство:
выполнена отдельная компиляция target'а.

## 12. Проверки и Release

Все финальные результаты относятся к коду `9920987` и выполнялись последовательно.

| Проверка | Результат |
|---|---|
| Baseline `cargo check` и Debug application probe | PASS, Vinteo 20/20 |
| `cargo metadata --no-deps --format-version 1` | PASS, 12 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| Отдельные `cargo check --locked -p <new crate> --all-targets` | PASS для трёх |
| Dependency trees новых crates/platform/desktop | PASS, сохранены |
| Linux checks из раздела 11 | PASS/PENDING как указано |
| Два последовательных Debug application probe | **PASS / PASS**, Vinteo 20/20 |
| `scripts/build_release.ps1 -SkipTests` | PASS |
| Release application probe | PASS |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |

Первый финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117766135547166721 revision=436 commands=255 deadlines=1069 snapshots=436 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Второй:

```text
APPLICATION_PROBE OK instance=117766137612402689 revision=425 commands=255 deadlines=1085 snapshots=425 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Release probe:

```text
APPLICATION_PROBE OK instance=117766159662841857 revision=272 commands=194 deadlines=439 snapshots=272 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
```

Release EXE:

```text
path=C:\rust\presenter-v3\target\release\presentator.exe
size=85101568 bytes
sha256=D1F90439493C556C38D0812664464EAA9529AD25F87F1939F797086A48810A16
```

Один EXE, прежний path, embedded PDFium/libmpv, assets/resources, Release profile,
CLI, Controller/Agent, Classic alias и `--lab-agents` сохранены. Физическая приёмка
COM/WSS/GPU/media/мониторов/DPI/Agent самостоятельно не выполнялась.

Не запускались по ограничению задания: `cargo test`, `cargo test --list`, частичные
tests, Clippy, cargo audit, Fleet Lab и Vinteo smoke. `cargo update` не выполнялся.

## 13. Метрики относительно 2aedee3

Методика прежняя: Git blob `.rs` в `src` + `crates`, строки по LF; test-only —
`tests`, `flow_tests`, `regression_tests`, `test_support`, `*_tests.rs`, `tests.rs`,
`regression_tests.rs`; inline `#[cfg(test)]` остаётся в production файлах.

| Метрика | 2aedee3 | 9920987 | Изменение |
|---|---:|---:|---:|
| Workspace members | 9 | 12 | +3 |
| Реально используемые library crates | 8 | 11 | +3 |
| Rust-файлов | 229 | 246 | +17 |
| Production/test-only файлов | 148 / 81 | 165 / 81 | +17 / 0 |
| Production Rust lines | 125 293 | 125 944 | **+651** |
| Test-only Rust lines | 30 845 | 30 846 | **+1** |
| Всего Rust lines | 156 138 | 156 790 | +652 |
| Совместимые temporary re-export statements | 26 | 39 | +13 |
| Cargo.lock | baseline | +37 / −0 строк | собственные packages/edges |
| Изменённые сторонние versions | — | 0 | `cargo update` не выполнялся |
| Собственные dependency cycles | 0 | 0 | без изменений |

Размер новых/изменённых crates по той же production методике:

| Crate | Rust files | Rust lines | Rust bytes |
|---|---:|---:|---:|
| engine-api (новый) | 5 | 636 | 17 101 |
| materials (новый) | 4 | 1 296 | 52 814 |
| engines (новый) | 2 | 611 | 30 900 |
| core (было → стало) | 7 → 9 | 627 → 673 | 25 263 → 26 585 |
| fleet (было → стало) | 18 → 18 | 18 767 → 18 743 | 835 220 → 834 437 |
| platform-windows (было → стало) | 6 → 9 | 572 → 1 017 | 22 616 → 41 617 |

GUI dependencies новых engine-api/materials/engines: **0 direct/transitive**.
Direct Windows crate dependency у них 0; engines имеет существующий transitive
`windows-link` через pdfium-render. Platform Windows имеет намеренную direct
`windows` dependency и расширенные существующие Gdi/UI features. Сторонние versions
не добавлены и не обновлены; core/platform получили direct `sha2` уже существующей
версии, platform — Diagnostics и две существующие Windows features.

Устранено 14 нежелательных production compile-time направлений: PDF renderer→egui;
PDF renderer→смешанный desktop Out; neutral preview cache/decode→egui; preview
cache→desktop profile; thumbnail store→desktop profile; preparation DTO→crate::*;
Audio Player→classic DTO/Cmd; Application Audio→classic DTO; Application Scene→
classic Screen/Timer; Application Runtime→desktop RasterSyncPort; display→desktop
composition; registry→desktop composition; PDFium bundle→desktop composition;
materials/Fleet hashing→раздельные реализации (общий core hash).

Прирост строк — manifests, neutral contracts, adapters/re-exports и probe. Код не
сокращался искусственно; универсальных traits и пустых crates нет. Функциональные
изменения ограничены новой checked image contract и typed Video outcome; существующие
форматы, algorithms и command/effect/snapshot semantics сохранены.

## 14. Артефакты и остановка

Review-комплект: `review_packages/Presentator_materials_engines_20261211_090525.zip`.
Полный Git diff: `review_packages/Presentator_materials_engines_20261211_090525.diff`.
ZIP содержит изменённые исходники/документы, manifests/lock, полный diff, metadata,
dependency trees, checks/probe logs, metrics и этот report. EXE, `target`,
node_modules, секреты, credentials, private keys, пользовательские материалы и
unchanged vendored OOXML не включаются. Фактические SHA-256 ZIP/diff находятся в
одноимённых `.sha256` sidecar files и итоговом отчёте.

Пакет остановлен для внешнего ревью. Push, merge и tag не выполнялись.

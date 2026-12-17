# Документация Presentator

## FIX №14.4.7 · 18 декабря 2026

[Show Lifecycle Stability & Emergency Recovery](architecture-v2/55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md)
документирует идемпотентный Start, bounded Close, ForceReset группы/Agent, подтверждение фона,
PSE/Native/Raster/PDF/Image/Video smoke и command-load. Оригинальные материалы и физическая
приёмка остаются PENDING. Protocol 4 и Application API 1 сохранены.

## Пакет №14.4.6 · 17 декабря 2026

[Fleet Stability, PSE Optimization, Navigation & Media Fixes](architecture-v2/54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md)
документирует отказ от восстановления прежнего Operator show, надёжный Fleet Start/Stop,
dirty-only revision, цифры+Enter, PSE lease/background/metadata-only preparation, лимит 10 ГиБ,
циклические autosave/preview errors и честный BLOCKED MPEG fallback. Protocol 4 и API 1 сохранены.

## Пакет №14.4.5 · 17 декабря 2026

[PSE Agent & Engine Selection](architecture-v2/53_PSE_AGENT_ENGINE_SELECTION.md)
документирует общий Operator/Agent PSE, сохраняемый preference и forced/scoped режимы, typed
semantic lifecycle, offscreen Scene и смешанные Debug/Release сценарии. Физические устройства,
звук и PSE Chairman keyboard input — OWNER PENDING.

## HOTFIX №14.4.4 · 17 декабря 2026

[Native Animation Dispatch Regression](architecture-v2/52_NATIVE_ANIMATION_DISPATCH.md)
документирует причину отмены NativeAction при unknown mapping/ClickCount=0, guarded первоначальное
изучение mapping по ACK, сохранённые stale/boundary/Close guards и адресные regressions. Оригинальная
PPTX прошла реальный same-host Native PowerPoint сценарий на слайдах 5–7 с визуальными кадрами;
отдельная физическая приёмка владельца PENDING. Protocol 4 и Application API 1 сохранены.

## FIX №14.4.3 · 17 декабря 2026

[Playback Consistency & Runtime Recovery](architecture-v2/51_PLAYBACK_CONSISTENCY.md)
документирует абсолютную PPTX phase recovery, initial-phase Previous, PDF Opening/rapid navigation,
OOXML detach/Close, Video Stop→static preview, Audio Drag & Drop и Agent Clock/Timer. Содержит
реальные Native+Raster evidence, terminal release markers, ограничения UNKNOWN/LIMITED, same-host
HWND FAIL и физический чек-лист владельца. Protocol 4 и Application API 1 сохранены.

## FIX №14.4.2 · 16 декабря 2026

[Fleet Setup GUI & Playback Polish](architecture-v2/50_FLEET_SETUP_AND_PLAYBACK_POLISH.md)
документирует гонки быстрых Next/Previous, принудительную PPTX-синхронизацию с semantic mapping,
скрытие курсора Agent, причину вертикального flip static video thumbnail и новый Fleet Setup GUI.
Отчёт содержит backend trusted IPC, .fleet/native clipboard, trust/TLS lifecycle, screenshots обеих
тем, Debug/Release evidence и owner PENDING для импорта и физических Agent. Protocol 4 и API 1 сохранены.

## FIX №14.4.1 · 16 декабря 2026

[Runtime Stability](architecture-v2/49_RUNTIME_STABILITY.md) документирует отдельные первопричины
standalone video deadlock и animation divergence, guarded Native completion, Previous boundary,
один absolute recovery, оригинальные PPTX/MP4 evidence и ограничение UNKNOWN auto-phase. Отчёт
содержит Debug/Release проверки, время, HEAD/SHA/diff и handoff для повторной приёмки владельца.

## Пакет №14.4 · 16 декабря 2026

[Комплексная интерактивная приёмка](architecture-v2/48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md)
фиксирует единый PowerPoint/Presentator комплект, Debug R0–R5 Native+Raster, отдельные media
color phases и сокращённый Release R0–R5 smoke PASS. Отчёт содержит исправления animation/trigger/hyperlink/media/Chairman/participation/
Close lifecycle, group/scoped mute, раздельную матрицу и фактические evidence. Raster static only;
complex Native triggers и typed Chairman input ограничены. Физические устройства, звук, DPI,
pixel sync и soak — PENDING №14.5; исходные fixtures не изменяются.

## Пакет №14.3 · 15 декабря 2026

[Embedded PPTX Video & Audio](architecture-v2/47_PPTX_EMBEDDED_MEDIA.md) документирует
MediaIdentity, OOXML/Native executors, Fleet lifecycle, Auto/Click, cleanup и звук. Standalone,
color phases и Debug/Release Native+Raster Labs PASS; Clean Close Debug/Release PASS. Native
Chairman input Unsupported, Raster static only.
Физический звук PENDING, полная playhead synchronization не заявляется. Отчёт содержит адресный
Clean Close результат, постоянные media/Clean/trigger/hyperlink fixtures и handoff №14.4.

## FIX №14.2.1 · 15 декабря 2026

[Обновлённый отчёт о triggers](architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md)
содержит scoped Native Agent/Fleet PASS, обязательное включение `PointerType=4`, target visual
observation, Explicit Chairman readiness/Next/Previous/Close/revoke PASS и ограничение COM Chairman
trigger identification. Зафиксированы предоставленные trigger/hyperlink kits в
`review_packages/package1421_input/`; оригиналы не изменяются. Полный Trigger Chairman route с
main-sequence dummy и физические/multi-DPI сценарии остаются ограничениями. Зафиксирован отдельный
Release Explicit Close FAIL (`local_close` timeout); Debug Close PASS. Handoff №14.3 — в отчёте.

## Пакет №14.2 · 15 декабря 2026

[PPTX Triggers и интерактивные анимации](architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md)
документируют TriggerIdentity, реальные OOXML clicks, trusted/Fleet lifecycle, компактные fixtures,
visibility guards и адресные проверки. OOXML получил scoped PASS; production Native executor не
доказан (`native_trigger=false`), Native Chairman trigger Unsupported, Shared Lab FAIL/PENDING,
Raster static only. Отчёт содержит capability matrix, Native evidence, метрики и handoff №14.3.

## Пакет №14.1 · 15 декабря 2026

[PPTX Hyperlinks и Interactive Regions](architecture-v2/45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md)
добавляют Material/Slide/Shape/action identity, реальные OOXML clicks, trusted lifecycle,
absolute Native/Raster sync и Chairman observation. Отчёт содержит security/capability matrix,
Debug/Release Labs, метрики, PENDING и handoff №14.2. Старые Agent по решению владельца не
тестируются; mixed-version EXE PASS не заявляется.

## Пакет №14.0 · 14 декабря 2026

[Fleet Interactive Control Extension](architecture-v2/44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md)
добавляет capability-negotiated explicit user intents для Next/Previous/GoToSlide, реальный
Native Chairman keyboard route, Controller ordering/dedup/ACK и observation fallback.
Protocol 4 сохранён; реальные mixed-version, animation, burst/concurrent и recovery Labs,
ограничения и handoff №14.1 приведены в отчёте.

## FIX №13.4.1 · 14 декабря 2026

[Shared Chairman correctness](architecture-v2/43_SHARED_CHAIRMAN_CORRECTNESS.md) связывает OOXML
sync с typed accepted outcome, сохраняет anti-echo/FIFO и добавляет поддерживаемые animation steps.
Отчёт содержит реальные Tauri-only Labs, static preview regression, capability matrix, Protocol 4
limitations, PENDING и handoff №14. Production Drag & Drop принят владельцем; automated runner — P2.

## Пакет №13.4 · 14 декабря 2026

[Shared Chairman Control и пользовательские исправления](architecture-v2/42_SHARED_CHAIRMAN_CONTROL.md)
сохраняют постоянную навигацию Operator и добавляют один назначенный Native Chairman без
перехвата/отзыва при Operator actions. Документ фиксирует observation/correction anti-echo,
полноценный static PPTX preview без Fleet/Agent, геометрию окна и Drag & Drop только через
панель материалов, фактические проверки и оставшиеся физические PENDING.

## Пакет №13.3 · 13 декабря 2026

[Reconnect, Restore и рабочие процессы оператора](architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md)
используют индивидуальный recovery lifecycle и актуальный absolute slide без replay relative actions.
OOXML→Native восстанавливает слайд и честно публикует неизвестную animation phase. Исправлены
NativeAction baseline/timeout/projection, генерация профилей, progressive preview и native Drag & Drop.
Реальный Native restart/RestoreDevice PASS; same-host перекрытый Raster paint, физический Drag & Drop,
два Native Agent и pixel visual sync PENDING.

## С чего начать

- [`../README.md`](../README.md) — запуск и сборка.
- [`../PROJECT.md`](../PROJECT.md) — актуальные возможности, архитектура и
  существенные ограничения.
- [`../AGENTS.md`](../AGENTS.md) — обязательные правила разработки.
- [`../CHANGELOG.md`](../CHANGELOG.md) — компактная история и ссылки на первичные
  отчёты.
- [`backlog.md`](backlog.md) — открытый технический долг; архитектурные риски не
  считаются автоматически подтверждёнными дефектами.

## Architecture v2

Входная точка — [`architecture-v2/README.md`](architecture-v2/README.md).
Действующий порядок работ — [`architecture-v2/11_ROADMAP.md`](architecture-v2/11_ROADMAP.md).

Аудит текущего приложения:

1. [`01_CURRENT_ARCHITECTURE.md`](architecture-v2/01_CURRENT_ARCHITECTURE.md) —
   подсистемы, GUI-связанность и границы операторского PowerPoint.
2. [`02_PROJECT_INVENTORY.md`](architecture-v2/02_PROJECT_INVENTORY.md) —
   исходная инвентаризация и методика метрик до пакетов №2–3.
3. [`03_CLEANUP_PLAN.md`](architecture-v2/03_CLEANUP_PLAN.md) — доказательства,
   кандидаты и реестр `dead_code`.
4. [`04_TESTS_AUDIT.md`](architecture-v2/04_TESTS_AUDIT.md) — аудит тестов и
   подготовка пакета №4.
5. [`05_DEPENDENCIES_AUDIT.md`](architecture-v2/05_DEPENDENCIES_AUDIT.md) —
   прямые зависимости, features и ограничения сборки.
6. [`12_RISKS_AND_ACCEPTANCE.md`](architecture-v2/12_RISKS_AND_ACCEPTANCE.md) —
   риски и критерии приёмки.

Целевая архитектура:

- [`06_TARGET_ARCHITECTURE.md`](architecture-v2/06_TARGET_ARCHITECTURE.md) —
  будущий Cargo Workspace.
- [`07_MODULE_MIGRATION_MAP.md`](architecture-v2/07_MODULE_MIGRATION_MAP.md) —
  карта переноса модулей.
- [`08_APPLICATION_API.md`](architecture-v2/08_APPLICATION_API.md) —
  независимый Application API.
- [`09_ENGINE_ARCHITECTURE.md`](architecture-v2/09_ENGINE_ARCHITECTURE.md) —
  движки и OOXML-адаптер.
- [`10_PLATFORM_ISOLATION.md`](architecture-v2/10_PLATFORM_ISOLATION.md) —
  изоляция Windows и платформенных ресурсов.

Проверка OOXML и очистка:

- [`13_OOXML_FEASIBILITY.md`](architecture-v2/13_OOXML_FEASIBILITY.md) — пакет №2,
  матрица возможностей и решение C.
- [`14_OOXML_PLAYER_CONTROL.md`](architecture-v2/14_OOXML_PLAYER_CONTROL.md) —
  пакеты №2.1/FIX №2.1.1, step state, Next/Previous и lifecycle.
- [`15_CLEANUP_RESULTS.md`](architecture-v2/15_CLEANUP_RESULTS.md) — фактические
  результаты пакета №3, метрики и отложенные кандидаты.
- [`16_TEST_REORGANIZATION.md`](architecture-v2/16_TEST_REORGANIZATION.md) —
  структура тестов, реестр покрытия и результаты пакета №4.
- [`17_APPLICATION_SEPARATION.md`](architecture-v2/17_APPLICATION_SEPARATION.md) —
  фактическая граница GUI/application, runtime, scheduler и оставшиеся
  зависимости пакета №5.
- [`18_FLEET_SHOW_SEPARATION.md`](architecture-v2/18_FLEET_SHOW_SEPARATION.md) —
  Fleet ingress/registry, P0 command/shutdown и фактическая граница
  ShowCoordinator в 5.3/5.4.
- [`19_MATERIAL_EVENT_SEPARATION.md`](architecture-v2/19_MATERIAL_EVENT_SEPARATION.md) —
  MaterialService/EventService, preparation lifecycle, cache/sync readiness,
  MaterialSnapshot/EventSnapshot и метрики пакета №5.4.
- [`20_ENGINE_OPERATOR_SEPARATION.md`](architecture-v2/20_ENGINE_OPERATOR_SEPARATION.md) —
  PlaybackRuntime и платформенная граница движков.
- [`21_REMAINING_SERVICES_SEPARATION.md`](architecture-v2/21_REMAINING_SERVICES_SEPARATION.md) —
  итоговые владельцы Audio/Sync/Vinteo/Scene и их ограничения.
- [`22_PREVIEW_RASTER_OFFLINE_SEPARATION.md`](architecture-v2/22_PREVIEW_RASTER_OFFLINE_SEPARATION.md) —
  Preview/Raster/Offline application ownership.
- [`23_PACKAGE5_ACCEPTANCE.md`](architecture-v2/23_PACKAGE5_ACCEPTANCE.md) — состав и
  результат физической приёмки №5 владельцем.
- [`24_PACKAGE5_AUDIT_AND_HANDOFF.md`](architecture-v2/24_PACKAGE5_AUDIT_AND_HANDOFF.md) —
  итоговая карта application owners и production routes.
- [`25_MODULE_REORGANIZATION.md`](architecture-v2/25_MODULE_REORGANIZATION.md) — пакет №6,
  новая структура, метрики, зависимости и подготовка Cargo Workspace.
- [`26_CARGO_WORKSPACE.md`](architecture-v2/26_CARGO_WORKSPACE.md) — пакет №7,
  Workspace, независимые core/PPTX crates, проверки и карта разделения для №8.
- [`27_PLATFORM_FOUNDATIONS.md`](architecture-v2/27_PLATFORM_FOUNDATIONS.md) — пакет
  №8.1, Storage/Diagnostics/Vinteo/Windows adapter, метрики и handoff №8.2.
- [`28_FLEET_AND_RECOVERY_BOUNDARIES.md`](architecture-v2/28_FLEET_AND_RECOVERY_BOUNDARIES.md) —
  пакет №8.2, Fleet/Recovery crates, security/filesystem boundaries, метрики и handoff №8.3.
- [`29_MATERIALS_AND_ENGINE_BOUNDARIES.md`](architecture-v2/29_MATERIALS_AND_ENGINE_BOUNDARIES.md) —
  пакет №8.3, neutral engine/image contracts, Materials/PDF и Windows adapters,
  метрики, кроссплатформенные проверки и handoff №8.4.
- [`30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md`](architecture-v2/30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md) —
  пакет №8.4, Application crate, platform boundaries, итоговый аудит №8 и handoff №9.
- [`31_APPLICATION_API.md`](architecture-v2/31_APPLICATION_API.md) — пакет №9,
  стабильный Application API v1, DTO/commands/events/resources, legacy boundaries и
  handoff №10; машинный контракт — `31_APPLICATION_API_CONTRACT.json`.
- [`32_TAURI_PRODUCTION_SHELL.md`](architecture-v2/32_TAURI_PRODUCTION_SHELL.md) — пакеты
  №10/№10.1, Tauri 2 Controller shell, IPC/events/resources, автоматическое участие
  Agent, Windows execution host, физический checklist и handoff №11.
- [`32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`](architecture-v2/32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md) —
  StageHost/PreviewHost/EffectHost, thread ownership, preview/thumbnail/Raster,
  карта workflows, TypeScript foundation и handoff для React GUI №11.
- [`32B_TAURI_EXECUTION_HOST_STABILIZATION.md`](architecture-v2/32B_TAURI_EXECUTION_HOST_STABILIZATION.md) —
  пакет №10.1.1, фактическое закрытие PDF/Image, target/observed PPTX/PDF,
  PowerPoint visibility, видео identity/telemetry, terminal results/Ledger и
  SnapshotStore lifecycle.
- [`32C_TAURI_PRODUCTION_READINESS.md`](architecture-v2/32C_TAURI_PRODUCTION_READINESS.md) —
  пакет №10.1.2, production custom protocol без Vite, React readiness probe,
  поздний видео Closed, preview resource lifecycle, PowerPoint HWND Close probe и
  SnapshotStore recovery.
- [`34_TAURI_AGENT_GUI.md`](architecture-v2/34_TAURI_AGENT_GUI.md) — пакет №11.2,
  Agent Runtime/API, нативный показ, React GUI, lifecycle, производительность,
  проверки и handoff №11.3.
- [`35_TAURI_ROLE_SWITCH.md`](architecture-v2/35_TAURI_ROLE_SWITCH.md) — пакет №11.3,
  единый ShellState, подтверждённая смена роли, Agent shutdown/correlation, Role Switch
  API 1, Release GUI diagnostics, screenshots и handoff №11.4.
- [`36_EMBEDDED_OPERATOR_PLAYER.md`](architecture-v2/36_EMBEDDED_OPERATOR_PLAYER.md) —
  пакет №11.4, единый встроенный PDF/Image/Video player, native libmpv surface,
  playback/resource identity, standalone→group handoff, проверки и handoff №12.
- [`37_PRODUCTION_OOXML_PLAYER.md`](architecture-v2/37_PRODUCTION_OOXML_PLAYER.md) —
  пакет №12, production OOXML resource/player lifecycle, navigation/animations,
  standalone/group handoff, corpus, Release diagnostics и handoff №13.
- [`38_OOXML_CLOSE_PRIORITY.md`](architecture-v2/38_OOXML_CLOSE_PRIORITY.md) — пакет
  №12.1, приоритет Close, bounded outbound, подтверждённое Closed и регрессии.
- [`39_PPTX_NAVIGATION_SEMANTICS.md`](architecture-v2/39_PPTX_NAVIGATION_SEMANTICS.md) —
  пакет №13.1, semantic outcome, local-first Native/Raster synchronization, реальные
  PowerPoint traces, Close/cancel регрессии и handoff №13.2.
- [`40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md`](architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md) —
  пакет №13.2, bounded FIFO, per-Agent tracking/backpressure, correction, реальный mixed Lab,
  метрики и handoff №13.3.
- [`41_PPTX_RECOVERY_AND_RESTORE.md`](architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md) —
  пакет №13.3, reconnect/RestoreDevice/RestoreAll, Native animation policy, профили,
  progressive preview, Drag & Drop, реальные traces и handoff №13.4.
- [`42_SHARED_CHAIRMAN_CONTROL.md`](architecture-v2/42_SHARED_CHAIRMAN_CONTROL.md) —
  Shared Chairman, static PPTX LARGE preview, геометрия и принятый production Drag & Drop.
- [`43_SHARED_CHAIRMAN_CORRECTNESS.md`](architecture-v2/43_SHARED_CHAIRMAN_CORRECTNESS.md) —
  accepted/rejected/deferred lifecycle, supported animations, реальные Labs и handoff №14.
- [`44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md`](architecture-v2/44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md) —
  explicit interactive intents, capabilities, Windows input, compatibility/recovery и handoff №14.1.
- [`45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md`](architecture-v2/45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md) —
  hyperlink identity/input, absolute Native/Raster synchronization и external security.
- [`46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md`](architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md) —
  trigger identity/executors, visibility guards и Native Chairman limitations.
- [`48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md`](architecture-v2/48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md) —
  интегрированные R0–R5, исправления lifecycle, mute, evidence и handoff №14.5.
- [`47_PPTX_EMBEDDED_MEDIA.md`](architecture-v2/47_PPTX_EMBEDDED_MEDIA.md) —
  embedded media identity/executors, Fleet lifecycle, fixtures, Close и handoff №14.4.
- [`../prototypes/ooxml-controller/README.md`](../prototypes/ooxml-controller/README.md) —
  воспроизводимая сборка изолированного прототипа.

## Действующие подсистемы

### Fleet, кэш и мероприятия

- [`design/FLEET_INTEGRATION.md`](design/FLEET_INTEGRATION.md) — архитектура Fleet,
  синхронизация материалов, кэш и команды.
- [`design/FLEET_SECURITY.md`](design/FLEET_SECURITY.md) — TLS, доверие,
  авторизация и передача файлов.
- [`design/FLEET_MIGRATION_MAP.md`](design/FLEET_MIGRATION_MAP.md) — историческая
  карта переиспользования старого кода.
- [`design/STAGE6_9_OFFLINE_PACK.md`](design/STAGE6_9_OFFLINE_PACK.md) —
  `.presentatorpack` v1, экспорт и безопасный импорт.
- [`testing/FLEET_LAB.md`](testing/FLEET_LAB.md) — локальный стенд и ручные сценарии.
- [`testing/FLEET_STAGE4.md`](testing/FLEET_STAGE4.md) — удалённый PowerPoint.
- [`testing/FLEET_STAGE5.md`](testing/FLEET_STAGE5.md) — группа и синхронизация.

### Показ, оператор и движки

- [`design/STAGE6_HANDOFF.md`](design/STAGE6_HANDOFF.md) — контракты форматов,
  PreviewEngine и ShutdownBarrier.
- [`design/STAGE6_PROGRESS.md`](design/STAGE6_PROGRESS.md) — PDF/image/video,
  Native-анимации, медиа и председатель.
- [`design/STAGE7_PROGRESS.md`](design/STAGE7_PROGRESS.md) — desired state,
  recovery, встроенный оператор, возврат и аварийная устойчивость.
- [`design/STAGE7_6_PROGRESS.md`](design/STAGE7_6_PROGRESS.md) — комплексные
  аварийные испытания и ресурсные серии.
- [`design/STAGE7_IMG_PROGRESS.md`](design/STAGE7_IMG_PROGRESS.md) — Raster export,
  передача, runtime, per-Agent режимы и восстановление.
- [`design/STAGE7_CHAIR_PROGRESS.md`](design/STAGE7_CHAIR_PROGRESS.md) — Chairman
  Lock, authority epoch и подтверждения.
- [`design/STAGE8_PROGRESS.md`](design/STAGE8_PROGRESS.md) — окна показа, фокус,
  синхронизация и Restore.
- [`design/STAGE8_11_FIX6_PROGRESS.md`](design/STAGE8_11_FIX6_PROGRESS.md) —
  накопительный журнал поздних исправлений оператора и Fleet.
- [`testing/STAGE8_11_FIX6_ACCEPTANCE.md`](testing/STAGE8_11_FIX6_ACCEPTANCE.md) —
  физическая приёмка FIX №6; статусы читать непосредственно в документе.

### Preview

- [`design/STAGE5_2_HANDOFF.md`](design/STAGE5_2_HANDOFF.md) — экспорт слайдов,
  миниатюры, кэш и текстуры.
- [`design/STAGE5_2_1_HANDOFF.md`](design/STAGE5_2_1_HANDOFF.md) — PreviewEngine
  и отдельный COM-документ.
- [`design/STAGE5_2_2_HANDOFF.md`](design/STAGE5_2_2_HANDOFF.md) — окно оператора
  и связь с `ShowCoordinator`.
- [`testing/STAGE5_2_2.md`](testing/STAGE5_2_2.md) и
  [`testing/STAGE5_2_3.md`](testing/STAGE5_2_3.md) — исходные испытания и SKIP.

### Vinteo и сборка

- [`design/VINTEO_INTEGRATION.md`](design/VINTEO_INTEGRATION.md) — архитектура и
  настройки ВКС.
- [`testing/VINTEO_TESTING.md`](testing/VINTEO_TESTING.md) — протокол, проверки и
  ограничения физического кодека.
- [`design/SINGLE_EXE_BUILD.md`](design/SINGLE_EXE_BUILD.md) — одно-EXE сборка с
  PDFium и libmpv.
- [`testing/PDFIUM_TESTS.md`](testing/PDFIUM_TESTS.md) — проверки PDFium.
- [`testing/PPT_FOCUS_TESTS.md`](testing/PPT_FOCUS_TESTS.md) — ручной фокус PowerPoint.
- [`../scripts/build_release.ps1`](../scripts/build_release.ps1) — Release runner.
- [`../scripts/start_fleet_lab.ps1`](../scripts/start_fleet_lab.ps1) — Fleet Lab.

## Проверочные материалы

- [`../tests/fixtures/3.0/README.md`](../tests/fixtures/3.0/README.md) — fixtures и
  ручной чек-лист.
- `testing/` содержит Markdown, LOG/TXT и вложенные артефакты исторических
  испытаний. Они не являются мусором только по расширению или размеру.
- `screenshots/` содержит исторические снимки интерфейса, включая старую сеть;
  они не доказывают текущее поведение.
- Нативные runners `verify_stage*.ps1`, coverage и stage scripts разбираются в
  пакете №4; до доказательства неиспользуемости сохраняются.

## История и релизы

- `releases/` — примечания к релизам 2.x–3.x.
- `history/` — отчёты этапов 11–17, точечные исправления и исторические патчи.
- Ранние FIX и прогресс этапов сохранены в отдельных файлах `design/`; индекс
  не перечисляет каждый исторический отчёт, чтобы не дублировать CHANGELOG.

В исторических документах команды, номера версий, пути, счётчики тестов и статусы
относятся ко времени написания. При противоречии использовать текущий код,
`PROJECT.md`, `AGENTS.md` и Architecture v2 Roadmap. Старые PASS не выдаются за
проверку текущего HEAD, а PENDING/SKIP не превращаются в PASS без новой приёмки.

## Структура

```text
AGENTS.md                 # правила coding agents
PROJECT.md                # актуальное описание продукта
CHANGELOG.md              # краткая история
README.md                 # пользовательский вход
docs/
├── README.md             # этот индекс
├── architecture-v2/      # аудит, целевой дизайн, Roadmap, OOXML, cleanup
├── design/               # подсистемы и первичные отчёты разработки
├── testing/              # чек-листы, результаты и артефакты испытаний
├── history/              # исторические этапы и патчи
├── releases/             # примечания к релизам
├── screenshots/          # исторические снимки
└── backlog.md            # открытый технический долг
```

Новые `ARCHITECTURE.md`, `ROADMAP.md`, `BUILD.md` и `archive/` не создаются:
соответствующие уникальные документы уже существуют, а дополнительные входные
файлы дублировали бы их.

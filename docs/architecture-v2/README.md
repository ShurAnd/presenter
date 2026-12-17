# Presentator Architecture v2

Архитектурный аудит и поэтапная миграция ветки `v3.2` без потери Classic,
Controller, Agent, Fleet Protocol 4 и существующих форматов данных.

Актуальное описание продукта — [`../../PROJECT.md`](../../PROJECT.md).
Обязательные правила разработки — [`../../AGENTS.md`](../../AGENTS.md).
Компактная история — [`../../CHANGELOG.md`](../../CHANGELOG.md).

## FIX №14.4.7 · 18 декабря 2026

[Show Lifecycle Stability & Emergency Recovery](55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md)
исправляет повторный Start, изоляцию PSE lifecycle и bounded Close, добавляет typed
ForceResetShow/ForceResetAgentShow с фактическим ACK фона и suppress auto-return. Материальные
переходы, Native/PSE/Raster, Chairman, offline Agent, Release probes и command-load измерены
в проверенном объёме. Оригинальные файлы, физические Agent/DPI/звук и fault-injection Image —
OWNER PENDING/NOT TESTED. Protocol 4 и Application API 1 сохранены; следующие пакеты не начинать.

## Пакет №14.4.5 · 17 декабря 2026

[PSE Agent & Engine Selection](53_PSE_AGENT_ENGINE_SELECTION.md) подключает общий PSE к Agent,
добавляет Agent preference и Operator forced Native/PSE/Raster, semantic Fleet synchronization и
фактический режим участников. Отчёт содержит lifecycle/mixed/interactive evidence, ресурсы,
исправление мерцания часов `HH:mm` и честные физические PENDING. Protocol 4 и API 1 сохранены;
№14.5 не начинать до внешнего ревью и приёмки.

## HOTFIX №14.4.4 · 17 декабря 2026

[Native Animation Dispatch Regression](52_NATIVE_ANIMATION_DISPATCH.md) устраняет циклическую
зависимость первого NativeAction от ещё не изученного mapping и сохраняет intent при временном
ClickCount=0. Unknown mapping изучается одним guarded Next/Previous и ACK; доказанный target
использует GotoClickAbsolute, stale/last-click/Previous guards сохранены. 66 coordinator
regressions и реальный same-host Native PowerPoint слайдов 5–7 PASS; физическая приёмка владельца
PENDING. Protocol 4 и Application API 1 сохранены.

## FIX №14.4.3 · 17 декабря 2026

[Playback Consistency & Runtime Recovery](51_PLAYBACK_CONSISTENCY.md) фиксирует целевую
PPTX semantic→Native recovery с доказанным mapping, initial-phase Previous на обоих движках,
PDF Opening/rapid target recovery, terminal Close/detach, Video Stop со static preview,
Audio Drag & Drop и Agent Clock/Timer. Оригинальные PPTX/MP4/PDF прошли адресные Debug-сценарии;
арbitrary automatic phase LIMITED/UNKNOWN. Same-host ambiguous HWND и физическая приёмка —
отдельные PENDING. Protocol 4 и Application API 1 сохранены.

## Пакет №14.4 · 16 декабря 2026

[Комплексная интерактивная приёмка](48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md) содержит Debug
R0–R5 с текущими Native+Raster, standalone media color phases и сокращённый Release smoke PASS;
исправления identity/lifecycle и scoped mute. Отчёт разделяет OOXML/Native/Chairman/Raster, фиксирует причины и подтверждения,
LIMITATIONS/PENDING и handoff №14.5. Физические устройства и звук не заменяются telemetry PASS.

## Пакет №14.3 · 15 декабря 2026

[Embedded PPTX Video & Audio](47_PPTX_EMBEDDED_MEDIA.md) добавляет identity-bound Auto/Click
video/audio в OOXML Operator и Native Agent Fleet controls с фактическими observations.
Debug/Release standalone/color phases, Native+Raster и managed-click fallback PASS; Clean Close
Debug/Release PASS. Native Chairman media input Unsupported, Raster static only. Физический звук
и универсальная playhead synchronization не заявляются. Отчёт содержит fixtures, capability
matrix и handoff №14.4.

## Пакет №14.2 · 15 декабря 2026

[PPTX Triggers и интерактивные анимации](46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md)
добавляют TriggerIdentity, `interactiveSeq` analysis, реальный OOXML input и trusted/Fleet lifecycle.
OOXML scoped PASS; production Native executor и Chairman input не поддерживаются, Shared Lab не
завершён, Raster static only. Отчёт содержит доказательства ограничения, метрики и handoff №14.3.

## Пакет №14.1 · 15 декабря 2026

[PPTX Hyperlinks и Interactive Regions](45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md)
документируют production hyperlink identity/input/lifecycle, Native/Raster и Shared Chairman
синхронизацию, external security, Windows hotkey fix, Debug/Release evidence, PENDING и
handoff №14.2. Физические тесты старых Agent исключены решением владельца.

## Пакет №14.0 · 14 декабря 2026

[Fleet Interactive Control Extension](44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md) вводит
explicit Next/Previous/GoToSlide с IntentId/source/Controller ordering, capability negotiation,
bounded dedup/ACK и реальным scoped Native Chairman input. Protocol 4 и observation fallback
сохранены; mixed-version, animation, burst/concurrent и recovery evidence, PENDING и handoff
№14.1 находятся в отчёте.

## FIX №13.4.1 · 14 декабря 2026

[Shared Chairman correctness](43_SHARED_CHAIRMAN_CORRECTNESS.md) устраняет OOXML actions из
rejected/stale/duplicate observations, вводит bounded deferred revalidation и supported animation
mapping без второго intent. Содержит реальные Tauri-only Labs, preview fix, capability matrix,
известные Protocol 4 ограничения, PENDING и handoff №14.

## Пакет №13.4 · 14 декабря 2026

[Shared Chairman Control](42_SHARED_CHAIRMAN_CONTROL.md) добавляет назначенного Native Chairman
без блокировки Operator и сохраняет единый Runtime/Coordinator, Protocol 4 и authority lifecycle.
Также исправлены static PPTX LARGE preview, стартовая геометрия Controller и ограничение native
Drag & Drop левой панелью. Проверки, screenshots, метрики, ограничения и handoff №14 — в отчёте.

## Пакет №13.3 · 13 декабря 2026

[Reconnect, Restore и рабочие процессы оператора](41_PPTX_RECOVERY_AND_RESTORE.md)
сохраняют актуальный absolute target и индивидуальный lifecycle каждого Agent. Native restart/
RestoreDevice подтверждён реальным Lab без пересоздания OOXML Player; animation mapping остаётся
честно Unknown. Исправлены NativeAction baseline/timeout/projection, профили, progressive preview
и native Drag & Drop. Same-host перекрытый Raster paint, физический Drag & Drop, два Native Agent
и pixel visual sync PENDING. Handoff №13.4 — в отчёте.

## Состояние пакетов

- **Пакет №1 — завершён и принят.** Созданы аудит текущей архитектуры,
  инвентарь, аудит тестов/зависимостей, целевой дизайн и Roadmap.
- **Пакет №2 — завершён с ограничениями.** Изолированный OOXML + Tauri 2 +
  React + WebView2 прототип собран и проверен на доступном окружении.
- **Пакет №2.1 и FIX №2.1.1 — завершены.** Добавлены step state, базовый
  Previous, ограниченная очередь/поколения, lifecycle, ленивые миниатюры,
  исправления последней и автоматически запущенной анимации. Последний FIX
  прошёл физическую проверку владельца в проверенных сценариях.
- **Пакет №3 — завершён технически.** Удалены доказанно неиспользуемые старые
  сетевые GUI-компоненты, ручной Base64 консолидирован, основная документация
  сокращена. `cargo check --all-targets` PASS; автоматические тесты и полная
  функциональная приёмка не запускались. Метрики и доказательства:
  [15_CLEANUP_RESULTS.md](15_CLEANUP_RESULTS.md).
- **Пакет №4 — завершён технически.** Тесты разнесены по функциональным
  модулям, повторы параметризованы, уникальные/native-регрессии сохранены.
  `cargo check --all-targets` PASS; автоматические тесты не запускались.
  Реестр и метрики: [16_TEST_REORGANIZATION.md](16_TEST_REORGANIZATION.md).
- **Пакет №5 — завершён и принят владельцем.** Application Runtime владеет
  Fleet/Show/materials/playback/audio/sync/preview/raster/offline/Vinteo/scene;
  физическая проверка Controller и двух Agent принята. Отставание визуальной фазы
  анимации при быстрых Next отложено до №13. Границы и владельцы —
  [24_PACKAGE5_AUDIT_AND_HANDOFF.md](24_PACKAGE5_AUDIT_AND_HANDOFF.md).
- **Пакет №6 — технически завершён.** Модули сгруппированы по подсистемам, тесты,
  ресурсы и application owners сохранены; Debug/Release checks и probes PASS.
  Cargo Workspace не создавался. Структура, метрики и карта crates —
  [25_MODULE_REORGANIZATION.md](25_MODULE_REORGANIZATION.md).
- **Пакет №7 — технически завершён.** Создан Workspace с корневым
  desktop package и независимыми `presentator-core`/`presentator-pptx`; один EXE,
  Protocol 4 и форматы сохранены. Workspace checks, два Debug probe, Release
  build/probe и UI scan PASS; тесты не запускались. Границы, проверки и handoff №8 —
  [26_CARGO_WORKSPACE.md](26_CARGO_WORKSPACE.md).
- **Пакет №8.1 — технически завершён.** Workspace содержит 7 members и 6 libraries;
  выделены Storage, Diagnostics, Vinteo и компактный Windows adapter. Diagnostics и
  Vinteo отделены от UI, Fleet не зависит от Vinteo credentials, DPAPI един.
  Checks, два Debug probe, Release build/probe PASS; тесты не запускались,
  не-Windows check PENDING. Границы и handoff №8.2 —
  [27_PLATFORM_FOUNDATIONS.md](27_PLATFORM_FOUNDATIONS.md).
- **Пакет №8.2 — технически завершён.** Workspace содержит 9 members и 8 libraries;
  Fleet Protocol/transport/cache/sync/offline и durable Recovery выделены в реально
  используемые crates без GUI/App/desktop profile dependencies. Прикладные владельцы
  и форматы сохранены. Checks, два Debug probe, Release build/probe PASS; тесты не
  запускались, не-Windows check PENDING. Границы и handoff №8.3 —
  [28_FLEET_AND_RECOVERY_BOUNDARIES.md](28_FLEET_AND_RECOVERY_BOUNDARIES.md).
- **Пакет №8.3 — технически завершён.** Workspace содержит 12 members и 11 libraries;
  neutral engine/image/media contracts, Materials и PDF renderer отделены от GUI,
  Windows adapters расширены. Прикладные владельцы и форматы сохранены. Checks,
  два Debug probe, Release build/probe PASS; neutral Linux checks PASS, Fleet/Vinteo
  non-Windows PENDING. Границы и handoff №8.4 —
  [29_MATERIALS_AND_ENGINE_BOUNDARIES.md](29_MATERIALS_AND_ENGINE_BOUNDARIES.md).
- **Пакет №8.4 — технически завершён.** Workspace содержит 13 members и 12 libraries;
  существующий Application Runtime выделен в `presentator-application`. AudioPort,
  Clock/secrets и нейтральные platform contracts передаются composition; legacy/probe
  desktop части отделены. Checks, два Debug probe, Release build/probe PASS; девять
  neutral Linux checks PASS, Application/Fleet/Vinteo non-Windows PENDING. Итог №8
  и handoff №9 — [30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md](30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md).
- **Пакет №9 — технически завершён.** Workspace содержит 14 members и 13 libraries;
  `presentator-api` предоставляет Application API v1 поверх единственного Runtime.
  Команды/identities/subscriptions/snapshots/resources и trusted boundaries реально
  используются; Debug API probe 29/29, Release 28/28, остальные checks/probes PASS.
  Полный handoff №10 — [31_APPLICATION_API.md](31_APPLICATION_API.md).
- **Пакет №10 — технически завершён в проверенном объёме.** Production Tauri 2
  Controller использует единственный Application Runtime/API; Agent остаётся egui,
  legacy fallback и один EXE сохранены. Введена авторитетная политика show_enabled,
  автоматический Start plan и точечное disable/enable.
- **Пакет №10.1 — технически завершён в проверенном объёме.** Windows execution host
  подключён: StageHost исполняет локальные PPTX/PDF/image/video effects, PreviewHost
  использует существующие preview/thumbnail/Raster components и готовит новый PPTX
  без кэша. StartShow без Agent использует standalone playback; participation snapshot
  разделяет pending/confirmed/unconfirmed. OfflineHost исполняет offline export и
  WaitingForRaster через существующий ZIP worker. Debug API probe — 39, Release — 37;
  физическая приёмка PENDING. Документы:
  [32_TAURI_PRODUCTION_SHELL.md](32_TAURI_PRODUCTION_SHELL.md),
  [32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md](32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md).
- **Пакет №10.1.1 — технически завершён в проверенном объёме.** Стабилизированы
  фактическое закрытие PDF/Image, PPTX/PDF target/observed, visibility PowerPoint,
  generation-identity видео и подтверждение видеокоманд, terminal results/Ledger,
  видеотелеметрия Application API и SnapshotStore/frontend lifecycle. Debug API
  probe — 39, Release — 37; физическая приёмка PENDING. Отчёт:
  [32B_TAURI_EXECUTION_HOST_STABILIZATION.md](32B_TAURI_EXECUTION_HOST_STABILIZATION.md).
- **Пакет №10.1.2 — технически завершён в проверенном объёме.** Production Tauri
  использует `custom-protocol` и встроенный frontend, Release работает без
  Vite/Node; `--tauri-production-probe` подтверждает React mount/Snapshot/IPC.
  Стабилизированы поздний видео Closed, preview resource lifecycle, PowerPoint
  HWND Close probe и SnapshotStore re-subscribe. Физическая приёмка PENDING.
  Отчёт:
  [32C_TAURI_PRODUCTION_READINESS.md](32C_TAURI_PRODUCTION_READINESS.md).

- **Пакет №11.4 — единый встроенный Controller player.** Удалён пользовательский local
  mode; PDF/Image/Video работают без Agent, native video surface не передаёт кадры через
  WebView IPC. Lifecycle и handoff: [36_EMBEDDED_OPERATOR_PLAYER.md](36_EMBEDDED_OPERATOR_PLAYER.md).
- **Пакет №12 — production OOXML Player.** Центральная Tauri область воспроизводит PPTX
  без operator PowerPoint; trusted raw resources, bounded observations, animation fixes,
  reload/role switch и LocalRebind проверены реальным WebView2. Handoff №13:
  [37_PRODUCTION_OOXML_PLAYER.md](37_PRODUCTION_OOXML_PLAYER.md).
- **Пакет №12.1 — Close priority и подтверждённое освобождение.** Close отменяет
  навигацию независимо от обычного backlog, outbound строго ограничен 256 с критическим
  резервом, Closed без подтверждённой операции Close не освобождает ресурсы. Отчёт:
  [38_OOXML_CLOSE_PRIORITY.md](38_OOXML_CLOSE_PRIORITY.md).
- **Пакет №13.1 — semantic OOXML/Native navigation.** Local-first outcome с одним
  OperationId/EffectId различает start/complete/slide/previous/held/end. AnimationCompleted
  не отправляет blind Native Next, Raster получает только slide, unknown visual phase не
  подменяется confirmed. Close при полном outbound и frontend cancellation стабилизированы.
  Реальные Native COM diagnostics PASS; физическая смешанная группа PENDING. Отчёт и
  handoff №13.2: [39_PPTX_NAVIGATION_SEMANTICS.md](39_PPTX_NAVIGATION_SEMANTICS.md).
- **Пакет №13.2 — rapid multi-Agent synchronization.** Bounded local FIFO 32 и per-Agent
  queues 4 с одним in-flight исключают неограниченный backlog и подтверждение одним Agent за
  другого. Ordered outcomes, stale identity guards, SlideChanged boundary и одна same-click
  correction реализованы; OOXML step отделён от Native ClickIndex. 184 Coordinator regressions,
  реальный Native+Raster WSS Lab и Debug/Release probes PASS; два физических Native Agent и
  pixel visual sync PENDING. Отчёт и handoff №13.3:
  [40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md](40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md).
- **Пакет №13.3 — recovery и operator workflows.** Per-Agent reconnect/Restore, актуальный
  absolute target и Native animation Unknown реализованы без replay. Добавлены исправления
  NativeAction, бездиалоговые test profiles, LARGE readiness и native Drag & Drop. 189 Coordinator
  regressions и реальный Native restart PASS; перекрытый same-host Raster paint и физический
  Drag & Drop PENDING. Отчёт и handoff №13.4:
  [41_PPTX_RECOVERY_AND_RESTORE.md](41_PPTX_RECOVERY_AND_RESTORE.md).
- **Пакет №13.4 и FIX №13.4.1 — Shared Chairman.** Один Native Chairman добавляет навигацию
  без блокировки Operator. FIX связывает OOXML sync с accepted outcome, сохраняет anti-echo,
  bounded deferred/FIFO и поддерживает доказанные animation steps. Отчёты:
  [42_SHARED_CHAIRMAN_CONTROL.md](42_SHARED_CHAIRMAN_CONTROL.md) и
  [43_SHARED_CHAIRMAN_CORRECTNESS.md](43_SHARED_CHAIRMAN_CORRECTNESS.md).

- **Пакет №14.0 — explicit interactive control.** Capability-gated InteractiveIntent,
  Controller ordering/dedup/ACK, реальный Native Chairman input и observation fallback.
  Protocol 4 сохранён; mixed-version и физические one-host Labs, recovery, ограничения
  и handoff №14.1: [44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md](44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md).
- **Пакет №14.2 — PPTX triggers.** Neutral TriggerIdentity, реальный OOXML click и typed Fleet
  lifecycle проверены на компактных fixtures. Native executor/Chairman input не доказаны и не
  рекламируются; групповая trigger sync PENDING. Отчёт и handoff №14.3:
  [46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md](46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md).

Инварианты: приложение **3.2.0**, Application API **1**, Fleet Protocol **4**, `.fleet` **2**,
`.presentatorpack` **1**. Полный `cargo test` остаётся отключён решением
владельца до отдельного разрешения.

## Стратегические решения

- Целевой Controller: Cargo Workspace, независимый Rust Application API,
  Tauri 2, React + TypeScript, WebView2.
- Решение по ChristopherVR/ooxml — **C: контролируемый пилот**. Замена
  операторского PowerPoint сейчас — **NO-GO**.
- OOXML реализован как TypeScript-адаптер, а не обязательная зависимость Rust core.
  Production Controller использует проверенный vendored player через trusted bridge.
- Microsoft PowerPoint остаётся Native-движком Agent, старых `.ppt/.pps` и diagnostic
  fallback. Общий COM, Native Agent, Classic и preview сохраняются.
- Raster fallback сохраняется для материалов, где OOXML расходится с PowerPoint.
- egui/eframe сохраняется для Agent и Classic на переходный период.
- Прикладной runtime должен работать без GUI tick/repaint. GUI получает
  snapshots/events и отправляет commands, но не владеет подсистемами.
- Fleet, доверие, SHA-256 cache, докачка, офлайн-пакеты, CLI/lab и существующие
  конфигурации сохраняются.

Один EXE содержит Tauri и Legacy egui. Production Controller и Agent используют Tauri;
одновременно существует только один Runtime активной роли. Переключение подтверждено внутри
одного процесса пакетом №11.3. Legacy запускается только явным `--ui legacy`; отсутствие
WebView2 показывает диагностику без автоматического fallback.

## Документы аудита

1. [Текущая архитектура и связанность GUI](01_CURRENT_ARCHITECTURE.md).
2. [Исходная инвентаризация и метрики](02_PROJECT_INVENTORY.md).
3. [Мёртвый код, дубли, план и реестр очистки](03_CLEANUP_PLAN.md).
4. [Аудит и целевая организация тестов](04_TESTS_AUDIT.md).
5. [Зависимости и ограничения Tauri/WebView2](05_DEPENDENCIES_AUDIT.md).
6. [Целевая архитектура Cargo Workspace](06_TARGET_ARCHITECTURE.md).
7. [Карта переноса существующих файлов](07_MODULE_MIGRATION_MAP.md).
8. [Независимый Application API](08_APPLICATION_API.md).
9. [Архитектура движков и OOXML-адаптер](09_ENGINE_ARCHITECTURE.md).
10. [Изоляция Windows и платформенного кода](10_PLATFORM_ISOLATION.md).
11. [Roadmap из 22 пакетов](11_ROADMAP.md).
12. [Риски и критерии приёмки](12_RISKS_AND_ACCEPTANCE.md).
13. [Проверка OOXML, Tauri 2 и WebView2](13_OOXML_FEASIBILITY.md).
14. [Управление OOXML Player и FIX анимаций](14_OOXML_PLAYER_CONTROL.md).
15. [Фактические результаты очистки пакета №3](15_CLEANUP_RESULTS.md).
16. [Реорганизация тестов и реестр покрытия](16_TEST_REORGANIZATION.md).
17. [Отделение прикладной логики от GUI](17_APPLICATION_SEPARATION.md).
18. [Fleet/ShowCoordinator: фактическая граница 5.3](18_FLEET_SHOW_SEPARATION.md).

Документы 02–05 содержат исходный снимок аудита; актуализированные метрики после
OOXML и очистки находятся в документе 15. Старые строковые диапазоны в аудите —
навигация на момент анализа, а не стабильные ссылки.

## Правила миграции

1. Не менять сетевой протокол и сериализацию форматов ради структуры папок.
2. Сначала отделить решения от egui, затем переносить файлы, затем вводить Workspace.
3. Прикладной runtime имеет собственный цикл обработки и таймеры; `repaint` не
   является источником работы приложения.
4. Телеметрия движка обновляет фактическое состояние, но сама не создаёт новую
   пользовательскую команду.
5. Тесты переносятся по функциональному контракту до удаления старой реализации.
6. Исторические документы и уникальные регрессии не удаляются ради метрик.
7. Физическая приёмка Native Agent, окон, мониторов и мультимедиа обязательна и
   не заменяется статическим анализом или `cargo check`.
8. Работы ведутся в `v3.2`; push/merge/tag и следующий пакет требуют явной команды.

## OOXML-источник

[ChristopherVR/ooxml](https://github.com/ChristopherVR/ooxml), Apache-2.0.
Проверенный commit — `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`;
`pptx-vanilla-viewer` 4.10.1. Проверка не принимала маркетинговое описание за
доказательство: матрица PASS/PARTIAL/FAIL находится в документах 13–14.

Сторонние исходники, локальные патчи, dist, locale bundle, lock-файлы и лицензии
находятся в `../../prototypes/ooxml-controller/`. Инструкция воспроизводимой
сборки — в его `README.md`.

## Итоги пакетов №5–8.4

- [23_PACKAGE5_ACCEPTANCE.md](23_PACKAGE5_ACCEPTANCE.md) — физический checklist
  Controller/Agent/Classic; результат владельца — принято на Controller и двух Agent.
- [24_PACKAGE5_AUDIT_AND_HANDOFF.md](24_PACKAGE5_AUDIT_AND_HANDOFF.md) — карта
  авторитетных владельцев, production routes и остаточные GUI зависимости.
- [25_MODULE_REORGANIZATION.md](25_MODULE_REORGANIZATION.md) — новая структура,
  метрики, проверки, остаточные циклы и предлагаемые границы Cargo Workspace.
- [26_CARGO_WORKSPACE.md](26_CARGO_WORKSPACE.md) — Workspace structure, реальные
  crate boundaries, dependency graph, метрики и конкретный план устранения циклов.
- [27_PLATFORM_FOUNDATIONS.md](27_PLATFORM_FOUNDATIONS.md) — Storage, Diagnostics,
  Vinteo, Windows adapter, dependency trees, метрики и handoff №8.2.
- [28_FLEET_AND_RECOVERY_BOUNDARIES.md](28_FLEET_AND_RECOVERY_BOUNDARIES.md) —
  Fleet/Recovery boundaries и handoff №8.3.
- [29_MATERIALS_AND_ENGINE_BOUNDARIES.md](29_MATERIALS_AND_ENGINE_BOUNDARIES.md) —
  Materials, engine contracts, PDF/Windows adapters и handoff №8.4.
- [30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md](30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md) —
  Application crate, platform boundaries, итоговый аудит №8 и handoff №9.
- [31_APPLICATION_API.md](31_APPLICATION_API.md) — стабильный Application API v1,
  frontend/trusted/internal boundaries, diagnostics и handoff №10; машинный контракт —
  [31_APPLICATION_API_CONTRACT.json](31_APPLICATION_API_CONTRACT.json).
- [32_TAURI_PRODUCTION_SHELL.md](32_TAURI_PRODUCTION_SHELL.md) — пакеты №10/№10.1,
  Tauri 2 Controller shell, IPC/events/resources, Windows execution host,
  автоматическое участие Agent, физический checklist и handoff №11.
- [32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md](32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md) —
  детальная архитектура StageHost/PreviewHost/EffectHost, thread ownership,
  preview/thumbnail/Raster pipeline, карта workflows, TypeScript foundation и
  handoff для React GUI №11.
- [32B_TAURI_EXECUTION_HOST_STABILIZATION.md](32B_TAURI_EXECUTION_HOST_STABILIZATION.md) —
  стабилизация №10.1.1: фактическое закрытие PDF/Image, target/observed PPTX/PDF,
  visibility PowerPoint, video identity/telemetry, terminal results/Ledger и
  SnapshotStore lifecycle.
- [32C_TAURI_PRODUCTION_READINESS.md](32C_TAURI_PRODUCTION_READINESS.md) —
  production readiness №10.1.2: custom protocol без Vite, React readiness probe,
  поздний видео Closed, preview lifecycle, PowerPoint HWND Close probe и
  SnapshotStore recovery.
- [33_REACT_OPERATOR_GUI.md](33_REACT_OPERATOR_GUI.md) — операторский React GUI №11/11.1.
- [34_TAURI_AGENT_GUI.md](34_TAURI_AGENT_GUI.md) — Agent Runtime/API, React GUI,
  Win32/GDI показ, lifecycle, производительность и handoff №11.3.
- Пакеты №11.3/11.4 и production OOXML не начаты; требуется отдельное задание.
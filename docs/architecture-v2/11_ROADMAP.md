# 11. Уточнённый Roadmap Architecture v2

## 1. Общие правила и последовательность

Согласованные 22 пакета сохранены. Существенной смены стратегических целей нет.
Уточнение: в №3 выполняется только доказанная очистка; глубокое удаление wrappers и
legacy ждёт переноса регрессий в №4 и извлечения Application API. Для каждого
компонента сначала переносится тестовый контракт, затем удаляется старая реализация.

Все работы ведутся в `v3.2`. Версия 3.2.0, Protocol 4, `.fleet` 2 и pack v1 не
меняются без отдельного согласования. Полный прогон тестов временно отключён
решением владельца; этот Roadmap не включает его самовольно. В рабочих пакетах
запускаются только согласованные целевые проверки; финальный полный прогон требует
отдельного решения владельца.

### Актуальный пакет №14.4.7 — Show Lifecycle Stability & Emergency Recovery

- Повторный Start текущего материала идемпотентен на frontend/Runtime/Agent, старый
  PSE lifecycle изолирован от нового материала, Close получил bounded Unconfirmed.
- `force_reset_show` и `force_reset_agent_show` используют API 1/Protocol 4 с
  capability-gated ForceReset, отдельной приоритетной очередью и фактическим ACK фона.
- Индивидуальный Reset подавляет auto-return только текущего ShowId; явный Restore
  создаёт новый ShowId, следующий материал восстанавливает обычное участие.
- Same-host PSE/PDF/Image/Native/Raster, Chairman revocation, offline Agent и Release
  smoke подтверждены в проверенном объёме. Material readiness отправляется по изменениям.
- Оригинальные материалы, физические Agent/DPI/звук, fault-injection Image и длительный
  soak остаются OWNER PENDING/NOT TESTED. Следующие пакеты №14.5/15 не начинать.
- Причины, проверки и handoff: [55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md](55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md).

## 2. Пакеты

### 1. Полный архитектурный аудит

- **Объём:** фактическая карта 30 подсистем, inventory, GUI/PowerPoint/тесты/
  зависимости, Workspace/API/engines/platform design, риски и документация.
- **Зависимости:** нет. **Компоненты:** весь репозиторий без изменения рабочего кода.
- **Риски:** принять отсутствие текстовых ссылок за доказательство мёртвости;
  смешать operator PowerPoint и Native Agent.
- **Готово:** созданы документы 01–12, исходный/итоговый HEAD зафиксирован,
  `git diff --check` и status проверены, код/тесты не изменены и не запускались.
- **Внутренний порядок:** baseline → metrics → call/state map → audits → design →
  docs consistency → один документационный commit → компактный review archive.

### 2. Проверка OOXML и WebView2

- **Объём:** закрепить OOXML commit/packages/license; offline PPTX corpus; React
  viewer prototype; Tauri 2 + WebView2 check; совместная линковка с egui;
  Controller→Agent→Controller и shutdown; работа Agent без WebView2.
- **Зависимости:** №1. **Компоненты:** только spike/prototype, `apps/*` design,
  fixtures; не удалять текущий operator.
- **Риски:** PowerPoint fidelity, две event loops, размер/один EXE, offline assets,
  WebView2 у Agent, неподдерживаемые анимации/медиа.
- **Готово:** письменная матрица возможностей PASS/FAIL и go/no-go; доказано или
  опровергнуто одно-EXE сочетание; нет обязательных Node/Bun/server на пользователе.
- **Порядок:** сначала отдельный OOXML render/control spike, затем Tauri shell,
  затем совместный lifecycle. Не начинать миграцию при FAIL базового PPTX.
- **Статус (пакет №2):** **ЗАВЕРШЁН С ОГРАНИЧЕНИЯМИ.** Прототип
  `prototypes/ooxml-controller/` собран и проверен. Решение **C**: OOXML
  пригоден для контролируемого пилота, но замена операторского PowerPoint
  сейчас — NO-GO. Подтверждены рендеринг, forward-анимации, триггеры, медиа,
  Tauri/WebView2, offline и один EXE по варианту B. Матрица и ограничения —
  [13_OOXML_FEASIBILITY.md](13_OOXML_FEASIBILITY.md).
- **Статус (пакет №2.1 и FIX №2.1.1):** **ЗАВЕРШЕНО.** Локальная source-сборка
  vanilla viewer исправила Next на последней анимации, добавила базовый
  step-level Previous, ограниченную очередь/поколения, lifecycle, ленивые
  миниатюры и Tauri-замер Wheel. FIX №2.1.1 добавил учёт автоматически
  запущенных групп и прошёл физическую проверку владельца в проверенных
  сценариях. Внутренние гиперссылки, сложный CSS-backtrack, полный корпус и DPI
  остаются ограничениями.
  Отчёт — [14_OOXML_PLAYER_CONTROL.md](14_OOXML_PLAYER_CONTROL.md).

### 3. Очистка лишних файлов и кода

- **Статус:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Результаты, метрики и проверки:
  [15_CLEANUP_RESULTS.md](15_CLEANUP_RESULTS.md).
- **Выполнено:** удалены `ui_net`, невызываемые сетевые окна/баннера и их
  узкие тесты; 32 локальных preview-дубля удалены после SHA-256 сверки; ручной
  Base64 Vinteo заменён существующим crate; основная документация сокращена.
- **Сохранено:** старый transport/DTO/config, Native/Raster, операторский
  PowerPoint, все уникальные fixtures, тестовые контракты, лицензии, vendored
  OOXML и локальные артефакты владельца.
- **Зависимости:** удалений нет — все 23 прямые Cargo-зависимости используются;
  версии и lock-файл не менялись.
- **Проверки:** `cargo check --all-targets` PASS; полный/целевые тесты, Clippy,
  audit, Fleet Lab, Vinteo smoke и Release не запускались по ограничениям пакета.
- **Следующий пакет:** №4 получает реестр оставшихся `dead_code`, legacy
  reserve/resume, test-only wrappers, stage runners и дубли test builders.
  Не начинать его без отдельного задания.

### 4. Реорганизация тестов

- **Статус:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Тесты разнесены по функциональным
  модулям, общие builders ограничены, доказанные повторы параметризованы,
  уникальные и native сценарии сохранены. Реестр и метрики:
  [16_TEST_REORGANIZATION.md](16_TEST_REORGANIZATION.md).
- **Проверки:** `cargo check --all-targets` PASS; тесты, Clippy, audit,
  Fleet Lab, Vinteo smoke, native и Release не запускались по ограничениям пакета.
- **Следующий пакет:** №5 не начинался и требует отдельного задания.
- **Объём:** test_support, thematic suites, table-driven reconnect/navigation/
  transfer/preview, native-windows runner, явные stress/bench/hardware suites.
- **Зависимости:** №1, безопасная часть №3. **Компоненты:** все test-only и inline tests.
- **Риски:** удалить уникальный boundary assertion, выдать no-panic за visual PASS,
  потерять Protocol compatibility.
- **Готово:** каждый исходный тест сопоставлен KEEP/MERGE/PARAMETERIZE/REWRITE/
  DEFER/MANUAL; уникальные assertions учтены; нет цели по количеству.
- **Порядок:** protocol/core safety net → Fleet/cache → ShowCoordinator → engines →
  App/GUI → native runners. Текущие тесты не удаляются до появления эквивалента.

### 5. Отделение основной логики от GUI

- **Объём:** убрать `egui::Context`/Ui из Fleet dispatch, recovery, preview,
  offline, Vinteo, Agent application; ввести независимый scheduler и state owners.
- **Зависимости:** №4. **Компоненты:** `ui_fleet`, `ui_operator`, `commands`,
  `preview_app`, `ui_fleet_agent`, `operator_runtime`, `vinteo/mod`.
- **Риски:** изменение latest-intent semantics, dropped control results, остановка
  recovery без repaint, двойное владение ShowCoordinator.
- **Готово:** перечисленные application workflows работают headless с fake UI;
  `ShowCoordinator` остаётся единственным; GUI лишь вызывает use cases.
- **Порядок:** ShowCoordinator boundaries → Fleet dispatcher → application ticks →
  preview/offline/Vinteo → Agent → Classic/local runtime.
- **Статус на 2026-12-09: частично реализован, 5.3/5.4 завершены в своих
  границах.** Сделаны `src/application/` (commands/events/snapshot/operations/
  scheduler/runtime), независимый поток восстановления, перенос
  `ActiveShowStore`/prompt/сроков, ShutdownBarrier и headless
  `--application-probe`. Recovery больше не зависит от GUI repaint.
  `FleetService` владеет authoritative ingress/registry, `ShowRuntime` —
  ShowCoordinator, `MaterialService`/`EventService` — списком материалов и
  мероприятием. GUI читает snapshots и отправляет команды; preview/thumbnail
  workers, Raster export, COM, offline, Vinteo и Agent application остаются
  платформенными адаптерами. Следующие срезы — №5.5/5.6 по Roadmap.
  Отчёт: [17_APPLICATION_SEPARATION.md](17_APPLICATION_SEPARATION.md),
  [18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md),
  [19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

### 6. Реорганизация модулей и папок

- **Статус:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Модули сгруппированы в `core`, `materials`,
  `engines`, `platform/windows`, `storage`, `diagnostics`, `network` и `ui`;
  Application/Fleet/Vinteo owners, Protocol 4, форматы, CLI и один EXE сохранены.
  Смешанные `impl App`/COM/GPU-файлы перенесены целиком без глубокой переработки.
  Debug/Release checks и probes PASS; тестовый набор не запускался. Карта структуры,
  зависимостей и будущего Workspace: [25_MODULE_REORGANIZATION.md](25_MODULE_REORGANIZATION.md).
- **Следующий пакет:** №7 требует отдельного задания; Workspace после №6 не создан.
- **Объём:** логические папки, механическое выделение bootstrap/shell, test paths,
  include paths и сканер UI; без запланированных функциональных изменений.
- **Зависимости:** принятый владельцем №5. **Компоненты:** src modules, tests, include paths.
- **Риски:** скрытые crate-root зависимости, serde rename, include_bytes path,
  изменение приватности как скрытый рефакторинг.
- **Готово:** production/test targets и feature driver компилируются; нет изменений
  wire/data; все тестовые файлы и ignored/native сценарии сохранены.
- **Порядок выполнен:** core/storage/diagnostics → materials/engines/platform →
  application/UI/bootstrap/shell → test paths/scripts/resources.

### 7. Cargo Workspace

- **Статус:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Workspace содержит корневой
  desktop package, `presentator-core` и `presentator-pptx`; production использует
  обе libraries через единые реализации и совместимые re-exports. Material/navigation,
  AppMode, Timer/TimerInfo и PPTX analysis перенесены без изменения контрактов.
  Общий Cargo.lock, один EXE, CLI/lab и feature driver сохранены. Границы, метрики,
  проверки и конкретный план устранения оставшихся циклов:
  [26_CARGO_WORKSPACE.md](26_CARGO_WORKSPACE.md). Workspace checks, два Debug probe,
  Release build/probe и UI scan PASS; тесты не запускались. На момент завершения
  пакета №7 пакет №8 не был начат.
- **Объём:** ввести Workspace, переносить crates по одному, общие dependency versions,
  apps/desktop composition, сохранить существующий EXE/packaging.
- **Зависимости:** №6. **Компоненты:** Cargo.toml/lock, crates, apps, build scripts.
- **Риски:** циклы crates, дублирование версий Tokio/rustls/windows, размер binary,
  потеря build.rs resources.
- **Готово:** разрешённый dependency graph соблюдён; все выбранные targets собираются;
  CLI Classic/Controller/Agent работают; lock изменяется только осознанно.
- **Порядок:** core → diagnostics/storage → fleet/vinteo → materials/engines →
  application/api → UI/apps. Не делать Workspace одновременно с OOXML.

### 8. Кроссплатформенное ядро и платформенные адаптеры

- **Статус №8.1:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Созданы реально используемые
  `presentator-storage`, `presentator-diagnostics`, `presentator-vinteo` и
  `presentator-platform-windows`; Workspace содержит 7 members и 6 libraries.
  LocalTime/Clock, Storage paths/atomic writes, journal injection, единый DPAPI и
  Vinteo transport/models/worker отделены без переноса Application Runtime.
  Diagnostics/Vinteo не зависят от UI, Fleet не зависит от Vinteo credentials.
  Checks, два Debug probe, Release build/probe PASS; не-Windows check PENDING.
  Границы, метрики и карта Fleet/Recovery для №8.2:
  [27_PLATFORM_FOUNDATIONS.md](27_PLATFORM_FOUNDATIONS.md).
- **Статус №8.2:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Созданы реально используемые
  `presentator-fleet` и `presentator-recovery`; Workspace содержит 9 members и
  8 libraries. Protocol/config/trust/transfer/sync/offline и durable recovery store
  отделены от GUI/App/desktop profile и конкретных Windows API через явные ports.
  Application Runtime и прикладные владельцы сохранены; Protocol 4 и форматы не
  изменены. Checks, два Debug probe, Release build/probe PASS; не-Windows check
  PENDING. Границы, метрики и handoff №8.3:
  [28_FLEET_AND_RECOVERY_BOUNDARIES.md](28_FLEET_AND_RECOVERY_BOUNDARIES.md).
- **Статус №8.3:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Созданы реально используемые
  `presentator-engine-api`, `presentator-materials` и `presentator-engines`;
  Workspace содержит 12 members и 11 libraries. Neutral engine/image/media
  contracts, PDFium/Hayro renderer и material caches отделены от GUI; Windows
  adapters расширены. Прикладные владельцы, COM/media workers и форматы сохранены.
  Checks, два Debug probe, Release build/probe PASS; neutral Linux checks PASS,
  Fleet/Vinteo non-Windows PENDING. Границы, метрики и handoff №8.4:
  [29_MATERIALS_AND_ENGINE_BOUNDARIES.md](29_MATERIALS_AND_ENGINE_BOUNDARIES.md).
- **Статус №8.4:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Workspace содержит 13 members и
  12 libraries; существующий Application Runtime выделен в реально используемую
  `presentator-application`. AudioPort/factory, Clock/secrets и нейтральные platform
  contracts передаются composition; legacy/probe desktop части отделены, queue/ledger
  едины. Checks, два Debug probe, Release build/probe PASS; девять neutral Linux
  checks PASS, Application/Fleet/Vinteo non-Windows PENDING. Итоговый статус №8,
  метрики и handoff №9: [30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md](30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md).
  Пакет №9 не начат.
- **Объём:** SecretProtector, Window/Monitor/Process/Health/FileSafety ports;
  изолировать COM/HWND/DPAPI/MF/Jobs/registry; core без windows crate.
- **Зависимости:** №7. **Компоненты:** platform-windows, engines, storage, fleet.
- **Риски:** сломать владение процессами, reparse safety, DPAPI trust, TopMost/focus.
- **Готово:** core/protocol/analysis не зависят от Windows; unit tests используют
  in-memory ports; Windows native acceptance сохранена. Android не реализуется.
- **Порядок:** secrets/config → files/locks → monitors/windows → COM/media →
  process/health. Не проектировать Android UI/keystore заранее.

### 9. Application API

- **Статус:** **ТЕХНИЧЕСКИ ЗАВЕРШЁН.** Workspace содержит 14 members и
  13 libraries; `presentator-api` реально используется production CLI поверх
  единственного Application Runtime. Application API v1 разделяет пользовательские,
  trusted и internal commands; Start формируется в Runtime, u64 identities являются
  decimal strings, submission/cancellation bounded, EventSeq/subscriptions/EventGap,
  stable snapshots/readiness, preview resources и trusted effect/lifecycle contracts
  реализованы. Два Debug Application probe и API probe 29/29 PASS; Release build,
  Application probe и API probe 28/28 PASS. Non-Windows API check PENDING по OpenSSL
  sysroot. Полные границы, остаточные legacy dependencies и задачи №10:
  [31_APPLICATION_API.md](31_APPLICATION_API.md), машинный контракт:
  [31_APPLICATION_API_CONTRACT.json](31_APPLICATION_API_CONTRACT.json).
  На момент завершения №9 пакет №10 не начинался (выполнен в №10, см. §10).
- **Объём:** AppCommand/Event/Snapshot, CommandResult, operation ids, progress,
  cancellation, revisions, reconnect/gap, headless ApplicationHandle.
- **Зависимости:** №5–8. **Компоненты:** api/application, legacy UI adapter.
- **Риски:** Accepted принят за Completed, telemetry порождает команды, потеря
  terminal events, snapshot содержит секреты/GPU handles.
- **Готово:** headless navigation/open/close/transfer/recovery; repaint не нужен;
  legacy UI работает как API client; late/stale events изолированы.
- **Порядок:** read-only snapshot → commands → operation tracking → events/resources →
  cancellation/recovery → legacy adapter.

### 10. Оболочка Tauri 2

- **Объём:** offline Tauri shell, WebView2 detection, invoke/event bridge, React asset
  packaging, composition с Agent/Classic по результатам №2.
- **Зависимости:** №2 и №9. **Компоненты:** apps/desktop/controller-ui, build.
- **Риски:** event loops, shutdown/mode switch, WebView2 dependency у Agent,
  случайный HTTP/Node runtime, большие binary payloads.
- **Готово:** read-only shell и базовые команды работают offline; Agent не требует
  WebView2; CLI/lab/shutdown сохранены; выбран доказанный one-EXE или согласован fallback.
- **Статус (пакет №10.1):** технически завершён в проверенном объёме. Tauri Controller
  использует единственный Runtime/API, Agent остаётся на egui, legacy fallback сохранён,
  Release frontend встроен офлайн, Release EXE один. Автоматическое участие Agent и
  индивидуальное отключение реализованы в Application Runtime. Windows execution host
  подключён: локальные PPTX/PDF/image/video effects, preview/thumbnails нового PPTX и
  RasterPreparation исполняются существующими components; StartShow без Agent использует
  standalone playback. OfflineHost исполняет offline export и WaitingForRaster через
  существующий ZIP worker и Raster pipeline. Пакет №10.1.1 стабилизировал Close
  PDF/Image, target/observed PPTX/PDF, видимость PowerPoint, generation-identity
  видео, terminal results/Ledger и SnapshotStore; добавлена фактическая
  видеотелеметрия `PlaybackDto.video`. Пакет №10.1.2 сделал production Tauri
  автономным: `custom-protocol` встраивает `frontend/dist`, Release не требует
  Vite/Node, `--tauri-production-probe` подтверждает React mount/Snapshot/IPC;
  поздний видео Closed, preview retry/Blob lifecycle, PowerPoint HWND Close probe
  и SnapshotStore re-subscribe стабилизированы. Физическая приёмка PENDING.
  Ограничения: windowed operator stage без отдельной fullscreen/monitor policy,
  видео rejoin без playhead, PDF thumbnails по source fallback. Документы/handoff №11:
  [32_TAURI_PRODUCTION_SHELL.md](32_TAURI_PRODUCTION_SHELL.md),
  [32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md](32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md),
  [32C_TAURI_PRODUCTION_READINESS.md](32C_TAURI_PRODUCTION_READINESS.md).
- **Порядок:** launcher → snapshots/events → resources → commands → packaging.

### 11. Новый операторский GUI

- **Объём:** React layout, light/dark, compact lists/icons, большой current slide,
  нижние thumbnails/navigation, materials/devices, общий local/group controls.
  Основные вкладки Плеер и ВКС перенесены в №11. Реализация и границы
  проверки описаны в [33_REACT_OPERATOR_GUI.md](33_REACT_OPERATOR_GUI.md).
- **Зависимости:** №10. **Компоненты:** controller-ui, Application API resources.
- **Риски:** выбор B меняет preview A, длинные технические статусы, optimistic Shown,
  потеря горячих клавиш/DPI.
- **Готово:** визуальная матрица размеров/DPI, active preview pin, keyboard/focus,
  ошибки/progress; нет прямого Fleet/COM из React.
- **Порядок:** read-only layout → preview resources → navigation → targets/devices →
  operations/errors → accessibility/theme.
- **Статус №11.2:** технически реализован перевод Agent на React/Tauri. Обе роли по
  умолчанию используют Tauri; Legacy требует `--ui legacy`, автоматический egui
  fallback удалён. Agent Runtime/API 1 отделён от egui Context, React получает роль
  из Rust, Controller Runtime/DTO не создаются. PDF/Raster/Image используют RGBA
  frames и Win32/GDI `WM_PAINT`; PowerPoint COM и libmpv сохранены. Добавлены compact
  light/dark GUI, offline import/cache, Chairman/Restore controls и production/
  lifecycle/stage probes. Release build/probes, 2 Agent, подключение 5/10 Agent,
  адресные API/PDF/Image/Raster/Fleet проверки PASS. Физическая приёмка форматов,
  Chairman/Restore, minimized/reload и performance во время показа PENDING; baseline
  transfer timeouts и ресурсы WebView2 зафиксированы. Отчёт и handoff:
  [34_TAURI_AGENT_GUI.md](34_TAURI_AGENT_GUI.md). Смена роли — №11.3; локальный показ
  Controller — №11.4; массовое удаление Legacy и интеграция OOXML не начинались.

### 11.3. Смена роли внутри Tauri

- **Статус:** технически завершено в проверенном объёме. Настройки обеих ролей используют
  Role Switch API 1 и единый `ShellState`; последовательная замена выполняется в том же
  процессе/EXE после подтверждённого shutdown и сохранения активного профиля. Running
  публикуется после frontend readiness. Agent shutdown надёжен при полной bounded queue,
  request_id идемпотентны на границе исполнения и после eviction. Release probes, пять
  последовательных переходов, GUI обе стороны, close/reload и Lab profile PASS.
  Физические форматы/Chairman/Restore и управляемая индукция startup/Unconfirmed faults
  PENDING. Механизм, матрица, screenshots и handoff:
  [35_TAURI_ROLE_SWITCH.md](35_TAURI_ROLE_SWITCH.md).

### 11.4. Отказ от локального показа Controller

- **Статус:** реализован единый встроенный проигрыватель PDF/Image/Video. Production React
  не содержит local playback/local scene переключателей; StartShow не требует Agent/Fleet.
  PDF/Image используют identity-checked resources, видео — существующий libmpv/MFPlay на
  дочерней native surface. Standalone→group использует LocalRebind без смены generation.
  Application/API/executor и реальные PDF/Image/MP4/WebM GUI probes PASS; физическая
  приёмка нескольких Agent/DPI и владельческая приёмка PENDING. Архитектура, метрики,
  сохранённые Legacy routes и точный handoff №12:
  [36_EMBEDDED_OPERATOR_PLAYER.md](36_EMBEDDED_OPERATOR_PLAYER.md).
- **Объём:** отдельное решение и миграция local stage Controller; выполнено по отдельному
  заданию. Пакет №12 не начинать в рамках №11.4.

### 12. Интеграция OOXML

- **Объём:** TypeScript adapter, resource loading, Open/Close/state/basic navigation,
  actual capabilities, cancellation и late event identity.
- **Зависимости:** №2, №9–11. **Компоненты:** controller-ui OOXML adapter, desktop IPC,
  application local engine registry.
- **Риски:** неточный render, viewer callback loops, неподтверждённый Shown,
  большой документ в IPC, незавершённый load.
- **Готово:** базовый corpus и lifecycle PASS, A→B→A/source replacement/shutdown;
  старый operator PowerPoint ещё сохранён как fallback до завершения №16.
- **Порядок:** Open/render → state → Next/Previous/GoTo → close/cancel → Fleet source
  intent. Не включать unsupported operations фиктивно.
- **Статус:** технически реализован в проверенном объёме. Production `.pptx/.ppsx`
  использует pinned vendored OOXML в центральной Tauri области; trusted raw resource,
  bounded operations/observations, Open/Close/Cancel, Next/Previous/GoTo, generation/player
  identity и LocalRebind работают через единый Runtime. Реальные 22-fixture corpus,
  animation/reload/role-switch/group probes и сборочные проверки выполнены; физические
  Agent и визуальная приёмка PowerPoint остаются PENDING. Полная синхронизация — №13,
  расширенные hyperlinks/triggers/media — №14. Документ и handoff:
  [37_PRODUCTION_OOXML_PLAYER.md](37_PRODUCTION_OOXML_PLAYER.md).

### 13. Навигация, анимации и Fleet

- **Объём:** OOXML steps/animations при фактической поддержке, Native/Raster group,
  latest intent, chairman, sync/restore/reconnect, mixed capabilities.
- **Зависимости:** №12. **Компоненты:** ShowCoordinator, Fleet adapter, OOXML/Native/
  Raster engines.
- **Риски:** skipped/double steps, Raster получает click, stale session/show, reverse
  commands источнику, два Native Agent с общим PowerPoint на одной машине.
- **Готово:** contract tests + физические два Agent, quick series/boundaries/chairman/
  recovery PASS; Protocol 4 сохранён.
- **Порядок:** slides → animations → mixed group → chairman → reconnect/Restore.
- **Статус №13.1:** технически реализована semantic основа в проверенном объёме.
  Local-first NavigationOutcome различает AnimationStarted/AnimationCompleted/SlideChanged/
  PreviousStep/Held/EndOfShow, один intent связывает OperationId/EffectId и before/after.
  AnimationCompleted не вызывает blind Native Next; Raster получает только slide. Close при
  полном outbound, повторный Close, frontend cancellation и stale Playing исправлены.
  Реальные OOXML и Microsoft PowerPoint diagnostics PASS; физическая смешанная группа и
  попиксельная приёмка PENDING. Документ и handoff №13.2:
  [39_PPTX_NAVIGATION_SEMANTICS.md](39_PPTX_NAVIGATION_SEMANTICS.md). Быстрые серии,
  per-Agent progress/backpressure — №13.2; reconnect/restore — №13.3; Chairman — №13.4.
- **Статус №13.2:** технически реализованы bounded FIFO и per-Agent synchronization в
  проверенном объёме. Local outcomes применяются по порядку, каждый Native Agent имеет queue 4
  и один in-flight, stale ACK не откатывает target, SlideChanged отменяет unsent relative
  actions. OOXML step отделён от Native ClickIndex; Native/Raster получают absolute GoToSlide.
  Same-click correction ограничена одной операцией; API публикует per-Agent progress/Unknown.
  184 Coordinator regressions, реальный Native+Raster WSS Lab и Debug/Release probes PASS; два
  физических Native Agent и pixel visual sync PENDING. Документ и handoff №13.3:
  [40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md](40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md).
- **Статус №13.3:** технически реализованы reconnect/Restore и пользовательские исправления в
  проверенном объёме. Recovery использует актуальный material/absolute slide и individual lifecycle;
  старые relative actions не replay, OOXML semantic step не становится Native ClickIndex. Dispatch
  baseline, timeout, skipped participants и stale projection №13.2 исправлены. Добавлены безопасные
  test profiles, автоматическое LARGE preview replacement и native Tauri Drag & Drop. 189 Coordinator
  regressions, 16 OOXML Host, Debug probes и реальный Native restart/RestoreDevice PASS; same-host
  перекрытый Raster paint, физический Drag & Drop и два Native Agent PENDING. Документ и handoff
  №13.4: [41_PPTX_RECOVERY_AND_RESTORE.md](41_PPTX_RECOVERY_AND_RESTORE.md).
- **Статус №13.4:** Shared Chairman Control заменяет эксклюзивную передачу управления: Operator
  всегда сохраняет навигацию, один назначенный Native Chairman получает дополнительное право.
  Единый Runtime/Coordinator, bounded queues, AuthorityEpoch, anti-echo, recovery и Close priority
  сохранены. Static PPTX preview получает выбранный LARGE resource без показа/Fleet; окно Controller
  и Drop target панели материалов исправлены. Проверки и физические PENDING:
  [42_SHARED_CHAIRMAN_CONTROL.md](42_SHARED_CHAIRMAN_CONTROL.md). Hyperlinks/triggers/media — №14.
- **Статус FIX №13.4.1:** OOXML sync принимает typed accepted outcome текущего события; stale/
  duplicate/deferred не создают operations. Correction использует существующий FIFO без feedback,
  поддерживает доказанные same-slide Next/Previous и публикует Unknown для остальных. Реальные
  Tauri-only alternating/animation/Native recovery Labs и адресные Debug/Release проверки PASS. Полный
  одновременный input остаётся Protocol 4 ограничением; несколько физических Agent, Chairman
  reconnect stress и pixel sync — PENDING. Drag & Drop production OWNER PASS, automated runner P2.
  Отчёт и handoff №14: [43_SHARED_CHAIRMAN_CORRECTNESS.md](43_SHARED_CHAIRMAN_CORRECTNESS.md).

### 14.0. Fleet Interactive Control Extension и Explicit Intent

- **Объём:** capability-gated универсальный InteractiveIntent; Next/Previous/GoToSlide;
  реальный Native Chairman keyboard/presenter route; dedup, Controller ordering,
  bounded ACK/rate lifecycle, observation fallback и recovery.
- **Зависимости:** №12–13. **Компоненты:** Fleet protocol/Controller/Agent,
  Application Runtime/ShowCoordinator, Native input adapter, Agent/API projection.
- **Статус:** **технически завершён в проверенном объёме; ожидается внешнее ревью.**
  Protocol 4 сохранён благодаря двусторонним capabilities; реальные Debug/Release
  alternating/animation/burst/concurrent и mixed baseline/new EXE Labs PASS. Native
  restart/RestoreDevice и новый Explicit Chairman после reconnect PASS; смешанный
  same-host Raster RestoreAll и текущий COM static preview остаются PENDING.
  Release-матрица, метрики, ограничения и handoff:
  [44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md](44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md).
- **Следующий пакет:** №14.1 использует этот contract для hyperlinks и Shape identity;
  triggers, embedded media и новые платформенные Agent не начинаются.

### 14.1. PPTX Hyperlinks, Interactive Regions и Shape Identity

- **Объём:** hyperlink/action parsing, Material/Slide/Shape/text identity, реальные OOXML clicks,
  trusted lifecycle, absolute Native/Raster sync, Native Chairman observation и external security.
- **Зависимости:** №12–14.0. **Компоненты:** Core/PPTX analysis, OOXML adapter/Host,
  Application/Coordinator/Fleet, Native observation и diagnostic runners.
- **Статус:** **технически завершён в проверенном объёме; ожидается внешнее ревью.**
  Адресные Debug/Release проверки и реальные current-version Labs PASS:
  [45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md](45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md).
  Поддержаны specific/First/Last/Next/Previous/LastViewed и реальный corpus. Explicit Native
  hyperlink mouse не рекламируется; accepted observation сохраняет группу без anti-echo.
  Старые Agent физически не тестируются по решению владельца.
- **Следующий пакет:** №14.2 добавляет triggers поверх neutral identity и существующего
  InteractiveIntent; embedded media относится к №14.3 и не начинается в №14.2.

### 14.2. PPTX Triggers и интерактивные анимации

- **Объём:** `interactiveSeq` analysis, TriggerIdentity, реальный OOXML click, trusted lifecycle,
  typed ActivateTrigger, Native executor/observation research, Shared Chairman и visibility guards.
- **Статус:** **OOXML технически завершён в проверенном объёме; групповая Native/Chairman trigger
  synchronization не завершена, ожидается внешнее ревью.** Independent A/B, reveal/hide,
  multi-effect/restart, Next/Previous/return, dedup/security и hidden/covered Debug scenarios PASS.
  Production `native_trigger=false`: проверенные программные PowerPoint mouse routes давали Next.
  Native Chairman trigger Unsupported, Shared trigger Lab FAIL/PENDING, Raster static only.
  Проверки, Release, метрики, capability matrix и ограничения:
  [46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md](46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md).
- **Следующий пакет:** №14.3 — embedded audio/video. Открытые Native trigger executor и Chairman
  observation остаются отдельным PENDING и не разрешают заявлять полную групповую trigger sync.

### 14.3. Embedded PPTX Video & Audio

- **Объём:** MediaIdentity и PPTX media timing analysis, Auto/Click, Play/Pause/Resume/Stop/
  Restart, OOXML/Native executors, существующий Fleet lifecycle и Clean Close investigation.
- **Статус:** **технически завершён в проверенном объёме; ожидается внешнее ревью.**
  Debug/Release standalone OOXML, color phases и Native+Raster Fleet Labs PASS, включая scoped
  managed-click fallback. Debug/Release Clean Close PASS. Native Chairman media input Unsupported,
  Raster static only.
  Физический звук, per-device embedded mute и playhead synchronization не заявляются.
  Capability matrix, fixtures, PENDING и handoff:
  [47_PPTX_EMBEDDED_MEDIA.md](47_PPTX_EMBEDDED_MEDIA.md).
- **Следующий пакет:** №14.4 требует отдельного задания после внешнего ревью. Не начинать
  OOXML Agent, Android/Linux, Merger, удаление Legacy или комплексную оптимизацию.

### 14.4. Комплексная интерактивная приёмка

- **Объём:** один предоставленный 15-слайдовый PPTX, PowerPoint reference, Debug R0–R5,
  адресные исправления, group/scoped embedded mute и сокращённый Release smoke.
- **Статус:** Debug R0–R5, standalone media color phases, штатный Release и сокращённый
  Release R0–R5 smoke PASS. Исправлены animation Unknown
  без корректирующего Next, interaction/attach/close lifecycle, Chairman revocation и
  сохранение per-Agent режимов. Раздельная матрица и evidence:
  [48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md](48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md).
- **Ограничения:** физические устройства/звук, multi-monitor/DPI, pixel sync и soak — PENDING
  №14.5. Complex Native triggers LIMITED, typed Chairman trigger/media Unsupported, Raster static.
- **Следующий пакет:** №14.5 начинается после внешнего ревью. Не начинать OOXML Agent,
  Android/Linux, Merger, удаление Legacy, streaming/drift correction или общий рефакторинг.

### 14.4.1. Runtime Stability: Animation Sync & Standalone Video

- **Статус:** технически завершён в проверенном объёме. Standalone MP4 lifecycle и OOXML detach/Close
  исправлены; guarded automatic completion и Previous boundary получили один absolute recovery.
  Оригинальные PPTX/MP4 прошли адресные Debug/Release сценарии и 53 regressions. Произвольная
  auto-phase остаётся UNKNOWN, повторная физическая приёмка владельца PENDING. Отчёт:
  [49_RUNTIME_STABILITY.md](49_RUNTIME_STABILITY.md).

### 14.4.2. Fleet Setup GUI & Playback Polish

- **Объём:** быстрые Next/Previous и animation recovery, явная PPTX-синхронизация, Agent cursor,
  static video orientation и минималистичный Fleet Setup в Tauri Operator.
- **Статус:** технически завершён в проверенном объёме. Relative NativeAction с устаревшим baseline
  удерживается во время absolute recovery; initial completion использует только Native ClickIndex=0
  и OOXML step=1, остальные фазы требуют доказанный mapping. Кнопка «Синхронизировать» использует
  существующий Restore/ACK lifecycle и per-Agent dedup. Agent stage скрывает курсор по `WM_SETCURSOR`.
  Static thumbnail исправлен по `MF_MT_DEFAULT_STRIDE`. Fleet Setup поддерживает server/enrollment/
  trust/TLS без секретов в snapshot. Protocol 4 и API 1 сохранены.
- **Проверки:** 56 coordinator regressions, video orientation regression, workspace/frontend/probes,
  real Native+Raster runtime/resync PASS. Физический импорт/подключение Agent, arbitrary auto-phase,
  multi-monitor/DPI и повторная приёмка владельца — PENDING. Отчёт:
  [50_FLEET_SETUP_AND_PLAYBACK_POLISH.md](50_FLEET_SETUP_AND_PLAYBACK_POLISH.md).
- **Следующий пакет:** №14.5 начинается после внешнего ревью и ручной приёмки. Не начинать OOXML Agent,
  Android/Linux, Merger, удаление Legacy, streaming/drift correction или общий рефакторинг.

### 14.4.3. Playback Consistency & Runtime Recovery

- **Объём:** согласованная PPTX navigation/Previous/Sync, PDF Operator preview, локальный Close,
  Video Stop/static preview, Audio Drag & Drop и Agent Clock/Timer.
- **Статус:** реализация, адресная Debug-приёмка и штатный Release smoke завершены;
  физическая приёмка владельца PENDING.
  Приоритетный final Previous отклонён реальным COM readback (`GotoClick(-2)` дал ClickIndex=0/4);
  оба движка используют разрешённую initial-phase семантику. Unknown mapping остаётся LIMITED/UNKNOWN.
- **Результат:** PDF Opening→Active получает bounded absolute target; быстрые переходы coalesced
  без stale кадров. OOXML detach/Close, pending operations, явный Close retry и audio worker release
  связаны с фактическими terminal observations. Stop сохраняет prepared video и static preview.
  Audio Drop использует существующий плеер, SceneService — существующий Fleet/Agent route.
- **Проверки и ограничения:** выбранные Rust/frontend regressions, исходные PPTX/MP4/PDF и
  Native+Raster локальный стенд; same-host двойной `screenClass` HWND остаётся FAIL/PENDING.
  Физические Agent, звук и Explorer Drag & Drop требуют ручной приёмки. Полный отчёт:
  [51_PLAYBACK_CONSISTENCY.md](51_PLAYBACK_CONSISTENCY.md).
- **Следующий пакет:** №14.5 начинается после внешнего ревью и ручной приёмки. Не начинать OOXML Agent,
  Android/Linux, Merger, удаление Legacy, streaming/drift correction или общий рефакторинг.

### 14.4.4. Native Animation Dispatch Regression

- **Объём:** только восстановление последовательных Native OnClick после №14.4.3,
  временный ClickCount=0, ACK mapping и адресная диагностика.
- **Статус:** unknown mapping больше не отменяет guarded Next/Previous; известное
  противоречие baseline, границы и bounded correction сохранены. 66 coordinator regressions
  и реальный same-host Native PowerPoint на исходных слайдах 5–7 Debug/Release PASS;
  физическая приёмка владельца PENDING. Отчёт: [52_NATIVE_ANIMATION_DISPATCH.md](52_NATIVE_ANIMATION_DISPATCH.md).
- **Следующий пакет:** не начинать до внешнего ревью и ручной приёмки HOTFIX.

### 14.4.5. PSE Agent & Engine Selection

- **Статус:** Agent получил общий с Operator PSE как третий PPTX-движок рядом с Native/Raster,
  сохраняемый preference и Operator forced/scoped mode. SHA-checked cache, typed semantic lifecycle,
  navigation/interactions/media, offscreen Scene и Native recovery используют один Coordinator.
  Адресные Debug/Release и смешанные same-host сценарии PASS; физические Agent/звук и PSE Chairman
  keyboard input — OWNER PENDING. Отчёт: [53_PSE_AGENT_ENGINE_SELECTION.md](53_PSE_AGENT_ENGINE_SELECTION.md).

### 14.4.6. Fleet Stability, PSE Optimization, Navigation & Media Fixes

- **Объём:** удаление восстановления показа предыдущего Operator, надёжный Fleet Start/Stop,
  dirty-only revision, API diagnostics, цифры+Enter, PSE lease/recovery/background, metadata cache
  и ограниченная preparation, cyclic autosave/thumbnail errors, лимит файла 10 ГиБ и MPEG research.
- **Статус:** реализация завершена в проверенном объёме, кроме безопасного MPEG preview fallback —
  он **BLOCKED** и не включён. Старый `fleet_active_show` игнорируется, recovery текущего Runtime
  сохранён. PSE Open ждёт Closed прежнего lease; фон остаётся до первого готового кадра. Metadata-only
  prewarm не создаёт player. Физические Agent, оригинальный MPEG, большие передачи и полный lazy-load
  vendored viewer — PENDING/NOT TESTED. Отчёт:
  [54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md](54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md).
- **Следующий пакет:** №14.5 не начинать до внешнего ревью и физической приёмки.

### 15. Интеграция PDF, видео и изображений

- **Объём:** PDFium/Hayro, video libmpv/MFPlay, image/Raster resources в новый GUI;
  preview thumbnails, local/group controls, Seek/Mute/Restore.
- **Зависимости:** №11; engine boundaries №8–9. **Компоненты:** engines/materials/
  application/controller-ui.
- **Риски:** большие binary frames, GPU/CPU memory, hung MF ReadSample, audio route,
  неверный actual page/frame.
- **Готово:** существующие форматы и fixture matrix работают локально и на Agent;
  A→B→format→A, close/recovery/shutdown PASS.
- **Порядок:** PDF → image → Raster → video thumbnails/playback → group Seek/recovery.

### 16. Перенос остальных функций оператора

- **Объём:** финальная сверка Legacy, Classic, дополнительные настройки Vinteo, offline packs, Fleet, lab, scene
  background/timer/clock, Force Finish, selective sync, multi-monitor controls.
- **Зависимости:** №11–15. **Компоненты:** остальные application use cases и React UI.
- **Риски:** потеря редких CLI/security/recovery сценариев, изменение pack/config,
  отсутствие старого функционала без предупреждения.
- **Готово:** checklist сохранения функциональности полностью покрыт; реальные Vinteo
  и физические Agent приняты; форматы/CLI/lab совместимы.
- **Порядок:** inventory gap analysis → settings/security → offline/scene → Vinteo →
  Classic/lab → recovery/Force Finish.

### 17. Удаление старого GUI и операторского PowerPoint

- **Объём:** удалить legacy Controller/Agent и React-заменённые панели после №11.2 и
  физической приёмки; удалить A-код operator PPT, сохранив Native B и COM C.
- **Зависимости:** №12–16 полностью приняты. **Компоненты:** legacy-ui, operator A,
  старые тесты/dependencies/features.
- **Риски:** удалить Native Agent/Classic, preview export, универсальную навигацию;
  скрытый regress после удаления fallback.
- **Готово:** B/C/D работают отдельно, целевые regression и физическая приёмка PASS;
  нет старого operator PowerPoint; удалённые зависимости доказаны неиспользуемыми.
- **Порядок:** freeze feature parity → сохранить B/C/D tests → удалить A → удалить
  legacy Controller → dependency/script cleanup.

### 18. Интеграция PPTX Merger

- **Объём:** отдельный use case Merger поверх core/materials/API, без изменения
  показа/Protocol; требования и входной/выходной формат согласовать отдельно.
- **Зависимости:** №6–9 и стабильный новый material pipeline; не блокирует OOXML.
- **Компоненты:** materials/application/controller-ui.
- **Риски:** внешние связи/SHA/анимации/медиа, повреждение исходников, новый формат
  без миграционной политики.
- **Готово:** исходники не меняются, результат получает новую SHA identity, анализ/
  preview/Fleet работают, cancellation/atomic publish подтверждены.
- **Порядок:** контракт Merger → pure core → preview/analysis → UI → Fleet.

### 19. Стабильность окон демонстрации

- **Объём:** Agent/Classic Native/video/PDF/image scene, TopMost/z-order/focus/
  multi-monitor/DPI, restore после black/white screen, ShutdownBarrier.
- **Зависимости:** №15–17. **Компоненты:** platform-windows, engines, agent-ui.
- **Риски:** чужие процессы/окна, foreground denial, mixed DPI, зависшие workers.
- **Готово:** физическая матрица мониторов/DPI/форматов/переходов PASS; timeout не
  считается Closed; фокус и локальный Escape проверены.
- **Порядок:** pure policy tests → isolated native desktop → один Agent → несколько
  Agent → мониторы/DPI/soak.

### 20. Диагностика

- **Объём:** structured codes/context, public diagnostics без секретов, logs, health,
  operation timeline, support bundle без материалов/keys, честные SKIP/FAIL.
- **Зависимости:** стабильный Application API; усиливается раньше при необходимости.
- **Компоненты:** diagnostics/application/UI/support scripts.
- **Риски:** секреты/HMAC/DPAPI/user paths в support bundle, технические сообщения
  перегружают рабочий GUI.
- **Готово:** по operation id прослеживается маршрут Controller→Agent→engine;
  короткий GUI status и подробный журнал разделены; secrets scan PASS.
- **Порядок:** event ids → structured errors → journal → health → support export.

### 21. Оптимизация производительности

- **Объём:** измерение startup, preview cache, thumbnails, PPTX analysis, Fleet
  parallel/rate, UI resources, memory/GPU, large decks и 24 simulated/physical Agent.
- **Зависимости:** №11–20. **Компоненты:** только подтверждённые hotspots.
- **Риски:** оптимизация меняет identity/cancellation/ordering, cache показывает
  чужой материал, бесконечные workers.
- **Готово:** baseline/after задокументированы; нет regression correctness;
  bounded memory/queues; холодный/тёплый cache и shutdown PASS.
- **Порядок:** профилирование → один hotspot → regression → следующий; без
  преждевременной оптимизации core.

### 22. Финальная стабилизация и Release

- **Объём:** полный функциональный/физический чек-лист, исправления только по
  подтверждённым дефектам, packaging, licenses, hashes, документация и известные limits.
- **Зависимости:** №1–21. **Компоненты:** весь продукт.
- **Риски:** выдать старые результаты за текущие, скрыть flaky/native failure,
  непроверенный one-EXE/WebView2/Agent.
- **Готово:** согласованный владельцем полный test suite, Clippy/audit по политике,
  Release и физическая приёмка выполнены; все SKIP явны; release SHA зафиксирован.
- **Порядок:** freeze → checks → hardware acceptance → Release → clean-machine offline
  Controller/Agent/Classic → документы/итог. Полный прогон включается отдельным
  решением владельца, а не этим документом автоматически.

## 3. Ключевые зависимости между этапами

```text
1 → 2 ────────────────────────────────────────────┐
1 → 3 → 4 → 5 → 6 → 7 → 8 → 9 → 10 → 11 → 12 → 13 → 14.0 → 14.1
                                      │       └→ 15 → 16 → 17
                                      └──────────→ 15
17 → 19 → 20 → 21 → 22
9 + materials pipeline → 18 → 22
```

OOXML proof выполнен в пакете №2: решение C — контролируемый пилот, но
production-удаление начинается только после функционального паритета и
публичного in-container/step API. Application API предшествует Tauri, чтобы
React не стал вторым владельцем бизнес-логики.


## Пакет №5.5 — выполнен в границах текущего этапа

Реализованы application-owned operator authority, desired/observed position,
bounded NativeAction sequencing, PlaybackSnapshot/EngineKind contract,
LocalEngine observations, preparation deadline/identity checks и coalescing
material results. Физическая приёмка быстрых кликов и анимаций — PENDING.
Platform lifecycle OperatorRuntime и полная preview orchestration остаются
следующим срезом (№5.6); пакет №6 не начат. HEAD кода: `e321afd`.


## Пакет №5.6.1 — выполнен в проверенном объёме

Перенесён прикладной playback lifecycle локального движка: `PlaybackRuntime`
владеет открытием, закрытием, заменой материала, generation, pending open,
handoff Close A → Open B, failed/unconfirmed и retired. GUI использует
`AppCommand::Playback`, `PlatformEffect::LocalOpen/LocalClose` и
`PlaybackLifecycleSnapshot`; production-вызовы прямого open/close из GUI
отсутствуют.

Исправлены замечания FIX №5.5.1: индивидуальные deadline OperatorPpt/AgentShow
NativeAction, terminal correlation `status.operation_id`, stale Offline,
application-assigned generation, generation-aware material coalescing и
резерв terminal results. Sync generation публикуется вместе с набором
`SyncMaterials`.

Код HEAD: `8889562`. Документация: `20_ENGINE_OPERATOR_SEPARATION.md`.
Физическая приёмка COM/WSS/GPU/PPTX остаётся PENDING до №5.7. Полная Preview-
оркестрация, standalone NativeAction/video transport, Raster/sync readiness
из GUI и окончательное объединение Fleet material publication/audio/sync
handle относятся к №5.6.2. Пакет №6 не начат.


## Пакет №5.6.2 — выполнен частично

Стабилизирован PlaybackRuntime: terminal Close/Open observations, suppression
после CloseCurrent, ReopenCurrent standalone, backpressure, отмена устаревшего
LocalOpen, standalone Step/VideoControl. Audio playlist/policy перенесён в
Application Runtime. Fleet desired set объединён в один material+audio
`SyncMaterials` с generation и RepublishSync.

Не перенесены: PreviewEngine queue/priority, Vinteo lifecycle, Offline
import/export lifecycle. Это зафиксировано в
[21_REMAINING_SERVICES_SEPARATION.md](21_REMAINING_SERVICES_SEPARATION.md).
Физическая приёмка остаётся PENDING; №5.7, №6, Workspace/Tauri/React и
production OOXML не начаты. HEAD кода: `bb5d578`.


## Пакет №5.6.3 — выполнен

Закрыты оставшиеся маршруты PlaybackRuntime: Close для не созданного/уже
освобождённого поколения получает адресный terminal, terminal observations
защищены от вытеснения промежуточными, LocalStep/PDF/Image/VideoControl имеют
terminal outcome (или явный Unconfirmed), deadline недоставленных Open/Close
имеет собственный предел, ShutdownReport разделяет confirmed/unconfirmed.

Политика коррекции локального движка перенесена в Application Runtime
(`PlaybackSnapshot.correction`); adapter исполняет решение, сохраняя Chairman,
Restore и явные операторские действия.

Fleet Sync получил независимого прикладного владельца
(`application::sync::SyncService`): lifecycle worker'а, desired set,
generation-aware hash/sync identity, transfer policy/retry, per-Agent
readiness, shutdown confirmation. GUI создаёт только Controller server и
получает sender существующего worker'а. Fleet Protocol 4 не изменён.

Остаются №5.6.4 (Preview/Offline), №5.6.5 (Vinteo и службы) и №5.7
(архитектурная проверка и Release). Физическая приёмка — PENDING.


## Пакет №5.6.4 — выполнен

Application Runtime получил PreviewService, RasterService,
OfflineExportService и независимый OfflineImportService:

- активный показ имеет приоритет над выбранной строкой;
- thumbnail plan и generation принадлежат Runtime;
- Raster request/priority/recovery/Selective Sync targets принадлежат Runtime;
- Controller offline export plan/warnings/progress/terminal принадлежат
  Runtime, ZIP выполняет существующий worker;
- Agent import использует существующий SharedCache без второго Controller
  Runtime;
- A/B/C/D замечания №5.6.3 закрыты (Sync restart, terminal overflow,
  stop confirmation).

Платформенные PreviewEngine/COM/PDFium/image decoder, PNG/JPEG export,
TextureHandle/viewport и ZIP worker сохранены как adapter'ы. Физическая
приёмка — №5.7. Следующий пакет — №5.6.5; №6 и Workspace/Tauri/React не
начинать.


## Пакет №5.6.5A — выполнен

Исправлены замечания №5.6.4 по Offline Export Pending/Cancel, поздним
Started/Progress/Finished, второму Export, Preview EngineGeneration и Raster
Selective Sync targets/Cancel, а также Sync Start после неподтверждённой
остановки.

Vinteo перенесён в `application::vinteo::VinteoService` внутри существующего
Application Runtime: lifecycle worker'а, generation, requested/diagnostic,
pending/unresolved по origin, reconnect, favorites, credentials и shutdown
принадлежат сервису. GUI `VinteoState` — форма, визуальные drafts и read-only
snapshot; production GUI отправляет `AppCommand::Vinteo`. Пароли не попадают в
snapshot, Debug, журнал и события. `poll_vinteo`/`vinteo_sync` больше не
вызываются из production egui update; события и сроки обслуживает
`ScheduledTask::VinteoTick`.

Background, Timer, Clock и BlackScreen были перенесены следующим пакетом.
Точные маршруты — в
[21_REMAINING_SERVICES_SEPARATION.md](21_REMAINING_SERVICES_SEPARATION.md).

## Пакет №5.6.5B — выполнен

`application::scene::SceneService` владеет desired/confirmed состоянием сцены,
зафиксированным scope Agent, pending/unresolved, revision/operation/session,
reconnect reconciliation, локальным экраном и таймером. `App.remote_scene`
удалён; GUI читает `ApplicationSnapshot.scene` и отправляет
`AppCommand::Scene`.

Close → Scene, обработка `FleetEvent::SceneStatus`, `SceneMaterialStarted` и
reconnect выполняются в Runtime; GUI не вызывает `send_scene`, не владеет
`apply_scene_status`/`scene_reconcile_*`. `ScheduledTask::SceneTick` работает
без egui repaint. `StageState.screen/timer` — adapter-проекция. Shutdown
сохраняет pending-намерение и не отправляет дополнительных сцен.

Probe: 24 сценария проверены, `13_pending_close` и `14_rejected_close` —
PENDING. Физическая приёмка окон/сети — №5.7; №6 и Workspace/Tauri/React не
начинать.

## Пакет №5.7 — технически завершён

Итоговый аудит production routes, SceneService closing/per-target/deadline
fixes, Vinteo command validation/mode guard/stale generation, Offline
generation-aware cancel/destination/Raster orchestration/terminal retry.
Fleet Protocol 4 и форматы не менялись. Debug probe PASS; Release EXE собран
скриптом `scripts/build_release.ps1 -SkipTests`, Release probe выполнен.
Физическая приёмка — PENDING по
[23_PACKAGE5_ACCEPTANCE.md](23_PACKAGE5_ACCEPTANCE.md); handoff №6 —
[24_PACKAGE5_AUDIT_AND_HANDOFF.md](24_PACKAGE5_AUDIT_AND_HANDOFF.md).

Запрещено начинать №6/Workspace/Tauri/React до принятия №5 владельцем.

## Пакет №6 — технически завершён

Проведена структурная реорганизация без Cargo Workspace и запланированных
функциональных изменений. Пакет №5 принят владельцем физически; отставание фазы
анимации при быстрых Next остаётся отложенным до №13. Итоговая структура, метрики,
Debug/Release probes, остаточные циклы и рекомендуемый порядок crates зафиксированы в
[25_MODULE_REORGANIZATION.md](25_MODULE_REORGANIZATION.md). Пакет №7 выполнен в
границах первых независимых crates; пакет №8, Tauri/React и production OOXML не
начаты и требуют отдельного задания.


## Пакет №14.4.5 — выполнен в адресно проверенном объёме

PSE подключён к Agent через общий с Operator OOXML Player, pinned viewer и отдельные trusted
transports. Добавлены Native/PSE/Raster preference на Agent и forced selection на Operator с
фиксацией фактического режима при новом показе. Protocol 4 и Application API 1 сохранены;
identity/session/generation/authority, accepted-only FIFO, anti-echo, recovery и Close priority
остаются в существующих Runtime/Coordinator.

Адресные regressions, frontend selftests, Application API 40 scenarios, Agent probes и реальные
Debug PSE/mixed/lifecycle/interactive/scene сценарии PASS. Часы Agent используют `HH:mm`, timer
сохраняет секунды, offscreen WM_PAINT и drawn-frame ACK устраняют мерцание и преждевременный ACK.

Физические устройства/звук/soak/multi-monitor/DPI и PSE Chairman keyboard input остаются OWNER
PENDING. Следующий пакет №14.5 не начинать до внешнего ревью и приёмки. Отчёт, ресурсы и evidence:
[53_PSE_AGENT_ENGINE_SELECTION.md](53_PSE_AGENT_ENGINE_SELECTION.md).

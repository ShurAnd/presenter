# Architecture v3 — дорожная карта миграции

Документ реализует проект из `ARCHITECTURE_V3.md`. База — HEAD
`1c38a369c05c2f346e4a862594095c3406e6579d`. Ни один последующий пакет не считается выполненным этим
документом. После каждого пакета должны существовать рабочая Debug сборка, запуск Controller/Agent и
возможность откатить только этот пакет.

## 1. Приоритеты и изменение исходной последовательности

P0 сначала устраняет воспроизведённые нарушения lifecycle/ACK и обеспечивает fault-injection входы.
Player API не вводится до этих исправлений: иначе новый контракт закрепит существующие гонки.
Persistent StageHost и Player Supervisor перенесены **до** process isolation: без них процессный reset
не имеет безопасного владельца фона и ресурсов.

AgentSession и формальная Desired/Observed модель идут до механической декомпозиции ShowCoordinator:
сначала определяется владелец каждого состояния, затем перемещается код. Desired/Observed уже частично
существует в ActiveShow/Participant и не создаётся с нуля.

Независимый Emergency Controller проектируется после появления Supervisor, но до Native/PSE process
isolation, чтобы и in-process, и process-backed reset использовали один маршрут. Watchdog появляется после
heartbeat и ownership-safe teardown; Operator Recovery не восстанавливает одноразовые события автоматически.

```mermaid
flowchart LR
  A[15.1 Correctness] --> B[15.2 Runtime / queues / diagnostics]
  B --> C[15.3 Player lifecycle]
  C --> D[15.4 Player API adapters]
  D --> E[15.5 Supervisor + persistent StageHost]
  E --> F1[15.5.1 Visual Test Lab]
  F1 --> F2[15.5.2 Visual Lab Automation]
  F2 --> F3[15.5.3 Lifecycle corrections]
  F3 --> F4[15.5.4 PSE + Native only]
  F4 --> F5[15.5.5 Memory + PSE release]
  F5 --> F[15.6 AgentSession]
  F --> G[15.7 Desired / Observed / recovery]
  G --> H[15.8 ShowController decomposition]
  H --> I[15.9 Independent emergency route]
  I --> J[15.10 Player process host]
  J --> K[15.11 Native isolation]
  K --> L[15.12 PSE isolation]
  L --> M{15.13 Other engines needed?}
  I --> N[15.14 Watchdog]
  J --> N
  N --> O[15.15 Operator Recovery]
  G --> P[15.16 Legacy removal]
  M --> Q[15.17 Performance + fault/load]
  O --> Q
  P --> Q
  Q --> R[15.18 Integrated acceptance]
```

## 2. Целевые показатели и способ измерения

Все значения ниже — **цели, а не измерения №15.0**. Для каждого теста фиксируются HEAD, Debug/Release,
аппаратура, Windows/Office/WebView, размер/SHA материала, сеть, число Agent и процессная модель.

| Показатель | Начало и завершение | Условия и метод | Допустимые исключения и реалистичная цель |
|---|---|---|---|
| Отзыв интерфейса | DOM action/`performance.now` → typed receipt `Queued/Accepted` или соответствующий visible pending snapshot | Timestamp в frontend, Tauri и Runtime; p50/p95/p99 на не менее 1000 действий, параллельный sync/preview | **p95 ≤100 мс** на согласованном слабом Windows 10 tablet; медленный material не входит в определение «отклик», но его progress должен появиться в том же бюджете. Любая >500 мс запись расследуется |
| Независимость здоровых Agent | Agent A перестаёт отвечать; пользовательский Next/Close → WSS dispatch/observed result здорового B | Same-host fault-injection 1/2/10/24/50, затем физическая проверка 2 Agent; queue и network timestamps | Нет группового wait; dispatch B не ждёт deadline A. Цель обработки Runtime — p95 ≤100 мс после принятия; сеть измеряется отдельно |
| Обнаружение зависшего player | Истёк heartbeat/progress deadline Supervisor → публикация Player `Unconfirmed` и диагностического component ID | Искусственно заблокированный worker/IPC, активная операция; одновременно статичный слайд и Pause | **≤3 с** после подтверждённого пропуска heartbeat. Большой Open с продолжающимся heartbeat не считается зависшим |
| Аварийный возврат к фону | Supervisor принял Reset → ResourceReleased + BackgroundPainted + BackgroundVisible | In-process и child fault; Win32 visibility/Z-order и physical capture; время каждой фазы отдельно | **≤3 с локально** при живом Supervisor и поддерживаемом kill. Неизвестный release/видимость даёт Unconfirmed. Удалённый Wi-Fi не включается в локальную 3-секундную гарантию |
| Новый Start после Reset | BackgroundVisible + свободный PlayerSlot → новый Start принят и новый generation в Preparing/Opening | Cached маленький fixture, Reset завершён, нет старого pending; проверить FirstFrame отдельно | **≤3 с до начала нового Start**. FirstFrame для маленького cached fixture имеет отдельную цель ≤3 с; большой файл/сеть не обещают этот срок и не могут блокировать остальных |
| Отсутствие ложных ACK | Каждый Accepted/Opened/Closed/Released/BackgroundVisible сопоставляется с доказательством | Model/property tests: Accepted, disconnect, timeout, queue Full, stale callback, duplicate, crash до/после вызова | Ноль успешных terminal outcomes без заданного evidence. Timeout/cancel всегда Unknown/Unconfirmed при отсутствии доказательства |
| Отсутствие неограниченного роста | High-water/длина/байты каждой очереди во время stopped consumer и reconnect | Реестр queue capacities + инструментированный soak; terminal results проходят адресный overflow path | Нет unbounded production show queues. Full вызывает Busy/coalescing/Unconfirmed/resume policy, но не молчаливый успех; метрики остаются доступными после отказа |
| Отсутствие desktop flash | Прежний подтверждённый кадр → новый FirstFrame/Close/Reset/Failed | Win32 window state + capture на физическом мониторе; PSE↔Image, PDF→PPTX→Image, Native/PSE failures, DPI 125/150 % | Ноль кадров рабочего стола в согласованном capture. Один GDI painted flag не принимается как визуальное доказательство |
| 8 часов работы | Start timestamp → 8 часов непрерывного смешанного мероприятия | PPT/PDF/Image/Video, navigation, Close, reconnect, Reset, audio, memory/handles/queue high-water | Ноль потерь управления/native leaks; нет монотонного роста после warm-up. Выполняется только в 15.17/15.18, не в №15.0 |
| 1000 переключений | Первый Start → 1000 завершённых переходов с чередованием форматов | Автоматический fixture matrix, отказы в каждой сотне, stale callback/fault injection, memory/handles/CPU | 1000 однозначных terminal results, ноль stale lifecycle mutations и process leaks; время/память сравниваются с warm baseline, не выдаются за текущие измерения |
| Слабые планшеты | Процесс/память/CPU до запуска → warm baseline → серия переключений | Только один ленивый risky child на Agent; heartbeat не создаёт render loop. Замеры idle 60 с и после 100/1000 переключений | Нет нового постоянного CPU render цикла; после 100 переключений working set/handles не должны монотонно расти; целевой возврат в пределы **warm baseline +10 %** после стабилизации/GC. Абсолютные МБ будут измерены, а не предполагаются |

Сетевой отключённый Agent получает `Unavailable/Unconfirmed`; это корректный результат, а не нарушение
локальной временной цели. Same-host probes проверяют контракты, но не заменяют физическую сеть, PowerPoint,
DPI, мониторы, звук и визуальную приёмку.

## 3. Пакет №15.1 — Lifecycle, PSE and ForceReset Correctness

**Состояние:** исправления реализованы, включая action-aware PSE handoff, коалесцирование Reset,
session-scoped boundary, bounded emergency ingress и разделение active/next display mode. Добавлены
постоянные regressions и diagnostic Image failure/Open-Close сценарии. Regression baseline coordinator
и Fleet presentation стабилизирован; повторный Chairman outcome и относительная reconciliation
заблокированы, неизвестная animation phase после Restore остаётся `Unconfirmed`. Same-host проверки
выполнены; физическая приёмка — **OWNER PENDING**. Hung Runtime/finishing, Player Supervisor,
process isolation и независимый Emergency Controller остаются в следующих пакетах.

**Цель:** устранить только доказанные нарушения корректности и подготовить воспроизводимые проверки для
последующей миграции. Это не Player API, StageHost, процессная изоляция или Desired/Observed rewrite.

### Технический объём

| Область | Необходимые изменения | Новые/обновлённые проверки |
|---|---|---|
| Старый PSE Close | `src/ui/agent/show.rs` (`close_finishing`): ошибка enqueue записывается в `finishing.failure`, не в общий status активного current; повторная постановка сохраняет identity и старый deadline | Временный probe №15.0 становится постоянным тестом: PSE finishing enqueue failure + Image Shown не меняет фазу/show/ошибку нового. Существующий timeout test сохраняется |
| PSE StrictMode handoff | `src/ui/agent/pse.rs`: validate+mutation под одним lock; attach/pending/detach не драинируют lease blindly. Open передаётся новому player до Ready; Close — до Closed. Навигация/trigger/media не повторяются после неопределённого claim; detach старого player не снимает новый | Два attach подряд; первый detach до/после второго; pending одновременно с attach; Open→Ready ровно один раз; Next без duplicate; reload до первого кадра; error paths всегда дают адресный Failed/Unconfirmed |
| Reset overflow | `AgentShow.force_resets`: коалесцирование повторов по session/show; все связанные operation IDs получают одинаково доказанный terminal result; overflow/вытеснение не создаёт Idle. Повтор не продлевает первый deadline | 17 повторов при busy Native; несколько разных ShowId; full Agent queue; reset до Open и после Shown; поздний ACK первого/второго Reset |
| Reset navigation boundary | Исправить `GotoSequence` removal по целевому ShowId; новый reset epoch/scope должен включать session/generation, если вводится в этом пакете без изменения wire | Probe №15.0 становится тестом; Reset A не оставляет A и не удаляет B; reconnect и повторно используемый ShowId не replay sequential intent |
| Reset floor | `force_reset_floor` ограничивается текущей авторизованной session/Controller boundary; старые session commands отфильтрованы до сброса. Не снижать stale protection внутри одной сессии | Старый ID до Reset в той же сессии отклонён; меньший ID в новой сессии принят; смена Controller, reconnect, Agent restart, Controller restart и clock rollback |
| Доказательства Reset | PSE invalidation отделена от фактического Closed/release. `complete_force_resets` не сообщает Confirmed по одному painted flag. Пустой targets не означает локальный release. `Running/Partial/Unconfirmed/Unavailable/Failed` остаются честными | PSE Reset до frontend Closed не подтверждён; native background paint без visibility evidence не подтверждён; absent old show при новом Shown остаётся безопасным; group Reset с нулём targets имеет явный no_resources result |
| Приоритет Reset | Сохранить Application API 1 и Protocol 4. Отделить emergency/lifecycle ingress от обычного Runtime input и ControllerReq; существующие per-session ack_tx и Agent queue сохранить. Это не независимый watchdog | Saturation обычного input/ControllerReq/Agent ordinary queue; Reset обгоняет Open/navigation, каждая заменённая команда получает Cancelled/stale, а не выполняется позже |
| Coordinator FAIL | Убрать зависимость тестов от устаревшего русского текста: проверять Failed/OutOfSync, фактические Native/Raster labels и запрет reopen. Для mixed rejoin явно зафиксировать, что next-mode persistence устанавливается через `set_next_display_mode`, а active StartSelected override не становится silently новой пользовательской настройкой; если выбран другой контракт — сначала согласовать с владельцем | Все три ранее падающих теста исполняются и проходят; mixed test доходит до exclude/include обоих Agent. Дополнительный contract test различает active mode и next preference |
| Diagnostics probe | `--application-probe` не ждёт recovery prompt; отдельный API probe сохраняется. Production recovery не включается | `--application-probe` и `--application-api-probe` завершаются фактическим PASS/FAIL без старого предположения |
| Документация | `docs/backlog.md` получает только остающиеся задачи; ARCHITECTURE/ROADMAP обновляются по факту, PROJECT не описывает несделанное | `git diff --check`, ссылки, актуальные paths |

Дополнительно в этом пакете допустимы небольшой debug fault hook в существующих test modules и метрики
очередей; debug-only injection не добавляется в `UserCommand`, JavaScript API или production security boundary.
Все новые тесты помещаются в существующие test modules; новых исторических отчётов нет.

### Границы, риски, готовность и откат №15.1

- **Зависимости:** только №15.0; production API/Protocol/настройки/UI не меняются.
- **Инварианты:** один Runtime/ShowCoordinator; Accepted≠Completed; нет второго Runtime после
  Unconfirmed; trust/cache/Chairman/последовательная PPT навигация/embedded media сохраняются.
- **Основной риск:** попытка исправить double attach без action-aware replay приведёт к duplicate Next.
  Другой риск — объявить PSE released по отзыву lease. Эти случаи блокируют готовность.
- **Проверки:** точечные root/application tests, все coordinator library tests, frontend
  `typecheck`/`selftest:ooxml`, оба headless probes, `cargo check --locked --workspace --all-targets`,
  `git diff --check`. Существующий same-host embedded ForceReset probe — по доступности; физическая
  приёмка остаётся отдельным требованием, а не предполагаемым PASS.
- **Откат:** отдельный Git revert пакета. При локализации ошибки допускается revert только PSE handoff
  или queue ingress без удаления остальных исправлений; старые resources должны быть остановлены до запуска
  прежней реализации.
- **Оценка:** сложность **7/10**, приоритет **P0**. Увеличение объёма до process isolation/PlayerAPI
  запрещено; такие задачи переносятся в следующие пакеты.

## 4. Последующие пакеты

Общий gate каждого пакета: `cargo check --locked --workspace --all-targets`, `git diff --check`,
проверка `git status` и точечные тесты изменённой логики. При изменении Tauri/frontend дополнительно
выполняются соответствующие typecheck/selftests/build. Полный workspace test, Release и длительные
лаборатории требуют отдельного разрешения по правилам проекта. Каждый пакет получает отдельный коммит;
push/merge/rebase/tag не входят в дорожную карту.

### 15.2 — Runtime responsiveness, queue semantics и диагностика

**Состояние:** реализовано. Журнал и PSE preparation вынесены в ограниченные workers;
Agent/Sync/PowerPoint очереди ограничены, добавлены fault tests F1–F12 и monotonic metrics.
Физическая приёмка остаётся **OWNER PENDING**; глобальный Fleet Controller overflow,
зависший finishing и отдельные engine result channels остаются в backlog.

- **Цель/границы:** убрать блокирующие вызовы до player и ввести измеримость. Не менять Player API и UI.
- **Зависимости:** №15.1.
- **Модули:** `runtime.rs`, `show_runtime.rs`, Tauri EffectHost/OoxmlHost, Agent PseBridge, `journal.rs`,
  Fleet Agent/Sync. PSE interactive analysis переносится в generation-aware preparation worker; журнал —
  в bounded async writer; Sync/Agent unbounded channels получают семантики §4.3 архитектурного документа.
- **Риски/инварианты:** нельзя выбрасывать FileCancel или terminal release; preview error не становится
  remote Show error. Сохранить trust/security и порядок последовательных действий.
- **Готовность:** blocked journal не задерживает Reset; slow PPT analysis не блокирует Runtime; stopped
  consumers не дают роста; high-water и последний progress видны в diagnostics; preview failure при готовом
  исходнике/Agent не запрещает remote Start. Добавить fault hooks только в существующие tests/probes.
- **Откат:** revert пакета; журнал и snapshots остаются совместимы, форматов настроек нет.
- **Приоритет/сложность:** P0/P1, **6/10**.

### 15.2.1 — Critical Event Delivery и Reset Boundaries

**Состояние:** реализовано. Terminal lifecycle, operation completions и Sync terminal results
имеют bounded delivery с явным Failed/Unconfirmed при собственном переполнении. Reset boundary
сохраняет подтверждения старого retirement по identity, а PSE preparation получил deadline,
panic isolation и ограниченные tombstones. Подтверждены focused suites и same-host Native/PSE
сценарии на двух Agent; физическая приёмка и PSE keyboard остаются OWNER PENDING. Старые
Vinteo/legacy-runtime FAIL классифицированы в backlog отдельно от пакета.

### 15.3 — Unified Player Lifecycle

**Состояние:** реализовано. `PlayerSlot` подключён к `PlaybackRuntime` и `AgentShow`; все
существующие движки используют единые identity/evidence transitions. Добавлены L01–L28,
bounded Sync worker retirement и Reset boundary regressions. Пять Legacy baseline fixtures
переведены на фактический Material/Show Runtime и проходят. Application API 1 и Fleet Protocol 4
сохранены. Player API, Supervisor/StageHost и физическая приёмка не входят в выполненный объём;
Owner pending остаётся обязательным.

- **Цель/границы:** единый PlayerSlot state machine для current/opening/shown/closing/failed/unconfirmed
  и адресные evidence events; пока без новых процессов и без изменения движков.
- **Зависимости:** №15.2.
- **Модули:** `presentator-engine-api`, `PlaybackRuntime`, AgentShow, Controller StageHost/OoxmlHost.
  Существующие EngineResourceLedger/EngineObservationQueue расширяются, а не дублируются.
- **Риски/инварианты:** Opened≠FirstFrame, Closed≠Released, timeout≠release; no duplicate Close/Start;
  finishing A не меняет B. Unknown ресурс остаётся retained.
- **Готовность:** transition table tests для каждого движка, stale callbacks, lost close, panic до/после
  Open/Close, одинаковый material с новым ShowId, repeated Start/Close. Существующие engine tests PASS.
- **Откат:** revert lifecycle adapter; старые engines и Application API остаются прежними.
- **Приоритет/сложность:** P0, **6/10**.

### 15.3.1 — Player Identity, Resource Ownership и Queued Start Consistency

**Состояние:** реализовано. AgentShow сохраняет исходную physical PlayerIdentity до фактического
release, не изменяя её при reconnect/session epoch. `PlayerSlot` единолично выбирает актуальный
queued Start; AgentShow хранит только согласованный platform-контекст и pin. Ранние отказы Open
освобождают собственный pin через guard, отменённая очередь сохраняет точную identity и terminal
результат. Operation-scoped acceptance/failure/timeout отделены от physical release evidence.
Формат dispatch, Player API, Supervisor и StageHost не входят в пакет.

### 15.4 — Unified Player API и adapters

**Состояние:** реализовано. `presentator-engine-api` содержит typed PlayerRequest/Command,
capabilities, receipts и явно собираемую registry. Шесть production adapters подключены: Image,
PDF, Video, Native PowerPoint, PSE Agent и PSE Controller. AgentShow разделён на
тематические player modules, Controller effects проходят через Tauri adapters. Строгая
MaterialKind × DisplayMode × EngineKind resolution заменяет прежний classifier. MockHtmlPlayer
и A01–A25 проверяют extension/fault boundaries без изменения Coordinator/Chairman/Fleet.
Supervisor, persistent StageHost и process isolation не входят в пакет.

- **Цель/границы:** PlayerRequest/Event/Capabilities и PlayerSlot adapter registry; Chairman/Fleet/Recovery
  не импортируют concrete drivers. HtmlPlayer показывается только mock-контрактным примером, не функцией UI.
- **Зависимости:** №15.3.
- **Модули:** `presentator-engine-api`, `src/engines/`, `src/ui/agent/players/`, Tauri Stage/Ooxml adapters.
  Устранить неоднозначный `EngineKind::from_material`: Native/Pse различаются по DisplayMode.
- **Риски/инварианты:** нельзя заменить PPT Next/Previous абсолютными GoTo; нельзя присвоить PSE semantic
  step Native ClickIndex; нет постоянного второго API после завершения перехода.
- **Готовность:** одинаковый lifecycle через все adapters, capabilities reject unsupported operations,
  mock HtmlPlayer не требует изменений ShowCoordinator/Chairman/Fleet state machines. Все media/PPT corpus
  checks по затронутым движкам PASS.
- **Откат:** adapters можно переключить на прежний dispatch только после confirmed stop; не запускать обе
  реализации одновременно. Иначе — revert пакета.
- **Приоритет/сложность:** P1, **7/10**.

### 15.5 — Player Supervisor и persistent StageHost

**Состояние:** реализовано. Supervisor владеет PlayerSlot/deadlines/retirement и получает
авторизованный ForceReset независимо от AgentShow poll. Persistent StageHost сохраняет Win32 фон,
монитор/DPI/Z-order/cursor между players; PSE раскрывается после FirstFrame. Production overlap
ограничен одним active и одним retiring backend, Unknown resources сохраняются. ShutdownBarrier
включает Supervisor/background worker. S01–S30 и controlled visual runner добавлены; физические
мониторы/DPI/планшеты, hard-hung in-process backend и process isolation остаются OWNER PENDING
или последующими пакетами.

- **Цель/границы:** один Agent Supervisor владеет PlayerSlot и StageHost независимо от AgentShow poll;
  StageHost переживает player error/change и получает отдельный emergency input. Процессов пока нет.
- **Зависимости:** №15.4.
- **Модули:** Agent Runtime/Show/NativeStage, `src/ui/agent/supervisor/`, player adapters.
  AgentShow перестаёт владеть окном фона и единственным blocking finishing route.
- **Риски/инвариант:** in-process hung native call не считается освобождённым. Supervisor может вернуть
  фон, но новый конфликтующий Start остаётся Unconfirmed до release. Нет второго Runtime/Coordinator.
- **Готовность:** failed PSE/PDF/Image/Video/Native оставляет подтверждённый фон; next Start работает при
  доказанном release; hung worker не закрывает Fleet; Reset до Agent Runtime не требует обычного poll;
  monitor/DPI/focus guards сохранены.
- **Откат:** revert Supervisor package после confirmed shutdown; StageHost не уничтожается посреди показа.
- **Приоритет/сложность:** P0, **8/10**.

### 15.5.1 — Visual Test Lab

**Состояние:** реализовано. Отдельный `presentator-test-lab.exe` запускает настоящий Tauri
Operator и 1–3 настоящих Agent в раскладке 2×2. Controller использует существующий LabManager,
WSS/HMAC, cache и Job Object; второй Runtime/launcher не создаётся. `DisplayTarget::LabViewport`
ограничивает persistent StageHost, PSE borderless WebView, Native windowed slideshow и Video.
Добавлены детерминированная geometry G01–G10, фактическая 9-точечная visibility диагностика,
JSON manifest, one-command scripts и screenshots. Native+Native различается через COM-viewport
identity. Исправлены циклы minimize/restore и WebView2 ZoomFactor в interactive probe.
Повторный Native Close может оставаться `Unconfirmed`; физические DPI/мониторы/приёмка —
OWNER PENDING. Документация: `docs/testing/VISUAL_TEST_LAB.md`.

### 15.5.2 — Visual Lab Automation and Diagnostics

**Состояние:** реализовано. Machine-readable quick/render/lifecycle/full сценарии используют
существующий Application API без новых production routes. Lab-only Win32 capture связывает PNG,
render evidence и identity; assertions проверяют содержимое, render size, детали и generation/page.
Добавлены G11–G24, Q01–Q18, recovery/report statuses и `scripts/run_visual_tests.ps1`.
Исправлены XYWH/LTRB PDF geometry, качество Image/Background через bounded asynchronous
Lanczos3 preparation, primary-surface Restore и конкуренция Native/StageHost Z-order.
Физические DPI/мониторы/планшеты, независимые Windows sessions и полная аппаратная приёмка —
OWNER PENDING. Далее последовательно выполняются 15.5.3, 15.5.4 и 15.5.5 только по отдельным заданиям.

### 15.5.3 — Lifecycle и mixed-engine corrections

**Состояние:** реализовано до удаления Raster. Сохранены identity/generation guards, подтверждения resource release и раздельные состояния участников.

### 15.5.4 — Два движка PPTX: PSE и Native

**Состояние:** реализовано. Raster player, preparation/staging, PNG transfers/readiness и отдельные настройки удалены. PSE используется по умолчанию, сохранённые Raster-предпочтения читаются как PSE, Native сохраняет отдельный COM lifecycle. Protocol 4 ограничен legacy decoder для диагностируемого отклонения старых Raster-команд; новые Agent не рекламируют эту capability. В Visual Lab стандартная группа — PSE, Native, PSE, добавлен сценарий `dual-pse`. Автоматический fallback между PSE и Native отсутствует.

### 15.5.5 — Память, ресурсы и подтверждение PSE release

- **Цель/границы:** исследовать RES-001 по per-PID памяти/handles и проверить достоверность подтверждения фактического освобождения PSE. Отдельно проверить `engine.close().finally()`/`ooxmlDetach`, поскольку `viewer.destroy()` может подавлять ошибку.
- **Зависимости:** №15.5.4.
- **Готовность:** воспроизводимые memory attribution и release evidence без приравнивания detach к фактическому освобождению ресурсов. Проблемы PSE-001, NATIVE-004, NATIVE-005, VIS-001 и FAULT-001 сохраняются в backlog.

### 15.6 — Independent AgentSession

**Состояние:** реализовано. `Participant` преобразован в `AgentSession` без второй state machine;
observed/session/navigation/recovery и bounded Open/Close pending принадлежат объекту конкретного
участника. ShowRuntime только резервирует/завершает операции через ShowService и исполняет планы Fleet.
Reconnect инвалидирует stale network pending своего Agent, сохраняя desired ShowId/mode и retired evidence.
Start использует один planning snapshot и адресные HashMap lookup. A01–A25 и 1/2/10/24/50 simulations
проверяют независимые ACK, timeout, reconnect, Reset/Restore, overflow и отсутствие накопления.
Visual Lab дополнена сценарием `agent-session`; физическая приёмка остаётся отдельной.

- **Цель/границы:** отдельный observed/pending/session/reconnect owner на Agent; чистые state objects на
  существующем Application Runtime, без actor thread на устройство.
- **Зависимости:** №15.5.5.
- **Модули:** ShowRuntime/ShowService, Fleet Controller session adapters, `agent_session.rs`, snapshots.
- **Риски/инварианты:** один Runtime остаётся единственным мутатором; медленный Agent не вызывает ожидание
  других; нельзя потерять отказ/terminal при queue overflow; participant modes и show_id сохраняются.
- **Готовность:** slow A + healthy B; reconnect с новой SessionId; индивидуальный Reset/Restore;
  1/2/10/24/50 simulated sessions, bounded queues и один snapshot на Start; нет O(N²) clone в Start.
- **Откат:** revert к ShowRuntime Participant map; перенос только после остановки Runtime, без live dual write.
- **Приоритет/сложность:** P1, **7/10**.

### 15.7 — Desired/Observed reconciliation и Unified Recovery

**Состояние:** реализовано. `reconciliation.rs` содержит read-only Desired/Observed projections и чистый
`reconcile()`; владельцами остаются ActiveShow/ShowCoordinator и AgentSession. Recovery Open и VideoRecovery
используют общий план с runtime/session/group/show/material/intent/reset identity; DisplayTransition и
retired Close сохранены как специализированные исполнители. Один retry budget ограничен тремя попытками,
ожидание и heartbeat его не расходуют. Добавлены material-scoped completion, защита retired evidence,
D01–D36, scale dispatch 1/3/10/24/50 и Visual Lab `reconciliation`. Последний использует network disconnect
с сохранением participation и последующий **restart процесса Agent**, а не сохранение его живого player.
Физическая приёмка, hung in-process Runtime/COM/WebView и process isolation остаются ограничениями;
декомпозиция ShowCoordinator относится к №15.8.

- **Цель/границы:** формализовать DesiredShowState/ObservedAgentState/ReconciliationPlan, объединить
  reconnect/Restore/display recovery/video recovery без replay одноразовых действий.
- **Зависимости:** №15.6.
- **Модули:** application AgentSession/ShowController, RecoveryService, SceneService, existing recovery crate.
- **Риски/инварианты:** сохранить PPT animations/Next/Previous/LastViewed/triggers/embedded media/Chairman;
  Unknown не превращается в Synced; нет auto-seek и повторного Auto media; нет бесконечного reconcile.
- **Готовность:** state model tests на одинаковый observed revision, changed target, offline/reconnect,
  unknown animation, Reset epoch, explicit Restore; каждая попытка ограничена/backoff; snapshots API 1
  получают прежние поля и честные Unknown/Limited.
- **Откат:** revert policy; durable store не меняет формат в этом пакете.
- **Приоритет/сложность:** P1, **7/10**.

### 15.8 — ShowController decomposition

**Состояние:** реализованы №15.8.1 и №15.8.2. `RetiredShows` владеет retired records,
release evidence и автоматическими Close operations. `Recovery` и `DisplayTransition` выделены в
одноимённые модули: первый централизует observations/transitions/deadlines/retry, второй — полный
Native↔PSE lifecycle. Explicit Restore сохраняет известные блокирующие ShowId; непосредственный late Idle
последнего ресурса разрешает один Open без промежуточного Shown. Application suite: 425/425;
P01–P27 используют production Harness и существующие D/R/T regressions.

Последовательность №15.8 зафиксирована как отдельные пакеты:

1. **15.8.1 — Retired Shows и resource lifecycle isolation:** реализовано.
2. **15.8.2 — Recovery и DisplayTransition:** реализовано.
3. **15.8.3 — Navigation и interactive navigation:** не начат.
4. **15.8.4 — Chairman, Video и Media:** не начат.
5. **15.8.5 — ShowController, read-only projections и оставшееся дублирование:** не начат.

- **Цель/границы:** завершить разделение desired ShowController, per-Agent observed, navigation, Chairman,
  display/video/restore policy и read-only projections. Не механическое разбиение файлов.
- **Зависимости:** №15.7.
- **Модули:** `show_coordinator.rs`, `show.rs`, `show_runtime.rs`, `show_dispatch.rs`, frontend DTO mapping.
- **Риски/инварианты:** один владелец группы, нет второго material list/Coordinator; убрать только доказанные
  дубли, identity guards сохранить. Debug transitional Coordinator удаляется только после последнего caller.
- **Готовность:** coordinator tests без изменения смысла, snapshot equivalence до/после на recorded traces,
  Start/Close/Reset/Restore/Chairman/PPT interactive matrix. Public API 1 не меняется.
- **Откат:** revert модульного перемещения; нет миграции persisted state.
- **Приоритет/сложность:** P1/P2, **7/10**.

### 15.9 — Independent Emergency Controller

- **Цель/границы:** ForceReset доступен при зависшем Agent Runtime и при временно заблокированном основном
  Runtime; emergency lease не создаёт второго владельца desired state.
- **Зависимости:** №15.8 и Supervisor из №15.5.
- **Модули:** existing Application API ForceReset route, Fleet Controller/Agent, Agent Supervisor,
  read-only reset-plan cache, StageHost.
- **Риски/инварианты:** WSS/HMAC/pinning/trust не меняются; emergency reset получает новый epoch; старые
  queued operations не выполняются; повторный Reset не продлевает deadline; нет ложного BackgroundVisible.
- **Готовность:** paused Agent Runtime, paused Controller Runtime, full ordinary queues, offline Agent,
  group/individual reset, stale ACK после нового Start. В каждом случае результат однозначен и ограничен
  по времени; Reset здорового B не зависит от A.
- **Откат:** revert к обычному Reset route после confirmed stop. Cached plan остаётся read-only.
- **Приоритет/сложность:** P0, **8/10**.

### 15.10 — Player process host и IPC

- **Цель/границы:** общий внутренний режим одного EXE для player child, Named Pipes, Job Object, heartbeat,
  ownership ledger и protocol с малыми bounded messages. Реальных движков в этом пакете нет.
- **Зависимости:** №15.9; Player API №15.4.
- **Модули:** Windows platform process adapter, Agent Supervisor, bootstrap только для защищённого внутреннего
  dispatch. Использовать существующий Tokio Windows Named Pipes support; Job Object по образцу Fleet Lab.
- **Риски/инварианты:** никакого global POWERPNT/WebView kill; нет секретов в args/env/log; child получает
  только проверенные cache paths; IPC timeout не считается release; shared memory/video streaming не нужны.
- **Готовность:** mock child crash/hang/IPC full/reconnect/spawn fail; owned Job teardown; foreign processes
  не затрагиваются; ResourceReleased только после exit; один child на active risky player.
- **Откат:** revert host package; без активных child и после confirmed parent shutdown.
- **Приоритет/сложность:** P1, **8/10**.

### 15.11 — Native PowerPoint process isolation

- **Цель/границы:** Native Agent player выполняется в owned child; StageHost остаётся у Supervisor;
  существующие COM worker и external HWND сохраняются за process adapter.
- **Зависимости:** №15.10.
- **Модули:** PowerPoint Host/COM worker, Agent Native player adapter, StageHost, process ownership ledger.
- **Риски/инварианты:** не менять MTA без доказательств; сохранить PowerPoint animation semantics,
  observations, focus, TopMost, document ownership, embedded media. Чужой PowerPoint не завершается.
- **Готовность:** hung Invoke→deadline→owned teardown→ResourceReleased→BackgroundVisible→new Start;
  crash/native fault не убивает Agent/Fleet; physical PowerPoint navigation/Previous/automatic/trigger/media
  matrix и отсутствие desktop flash подтверждены.
- **Откат:** прежний in-process Native adapter доступен только после остановки всех owned PowerPoint/child
  ресурсов; затем revert пакета. Скрытого fallback после crash нет.
- **Приоритет/сложность:** P0/P1, **9/10**.

### 15.12 — PSE process isolation

- **Цель/границы:** PSE Agent WebView2 выполняется в owned child/top-level window; StageHost не зависит от
  WebView crash. Controller embedded preview сохраняет существующий маршрут до отдельного решения.
- **Зависимости:** №15.11; PSE correctness №15.1 обязателен.
- **Модули:** PSE player process adapter, Agent React/OOXML IPC client, PseBridge, StageHost, resource cache,
  owned process для ZIP/XML analyzer с ограниченными IPC и terminal result identity.
- **Риски/инварианты:** in-process preparation после №15.2.1 имеет deadline и panic isolation, но
  навсегда зависший Rust thread нельзя безопасно завершить; полное recovery требует owned process
  и не должно создавать бесконечную серию заменяющих потоков. Сохранить CSP, SHA resource, hyperlink confirmation, triggers, LastViewed,
  embedded media, StrictMode handoff и Chairman; SetParent не использовать. Слабый tablet не получает
  постоянный второй WebView до выбора PSE.
- **Готовность:** WebView hang/crash→Reset→фон→новый Start; second attach не теряет Open; resource bytes не
  дублируются без необходимости; physical focus/DPI/media/interactive tests и memory/CPU measurements PASS.
- **Откат:** после подтверждённого WebView/child teardown вернуть прежний Agent PSE adapter и revert.
- **Приоритет/сложность:** P1, **9/10**.

### 15.13 — Other Player Isolation, только по доказанной необходимости

- **Цель/границы:** рассмотреть PDF, Video, Image и Media Foundation thumbnail по отдельным fault
  results. Не создавать процессы ради схемы.
- **Зависимости:** №15.10 и измерения №15.2; PSE не является обязательной зависимостью для thumbnail fix.
- **Модули:** только доказанно опасный worker; синхронный MF `ReadSample` (`src/materials/video_thumb.rs`)
  является кандидатом на узкий helper process, а не причиной изолировать весь видеоплеер автоматически.
- **Риски/инварианты:** память/CPU/скорость переключения, одинаковые cache paths, нет video frames по IPC.
- **Готовность:** для пропуска пакета достаточно задокументировать отсутствие нового отказа и закрыть пакет
  без production diff. Для переноса нужен воспроизводимый hung/crash и passing fault test после изоляции.
- **Откат:** каждый новый helper откатывается отдельно после owned teardown.
- **Приоритет/сложность:** P2, **4–8/10 по фактическому объёму; допускается SKIP**.

### 15.14 — Watchdog

- **Цель/границы:** heartbeat процесса/UI/Runtime/player/network и ограниченный watchdog restart/recovery;
  использовать существующий watchdog только как исходный process/backoff код.
- **Зависимости:** №15.9, №15.10; согласование hotkey/restart policy владельцем.
- **Модули:** diagnostics, Application/Agent Runtime metrics, Supervisor, Windows watchdog/process host.
- **Риски/инварианты:** process alive не равен healthy; статичный слайд/Pause не равен hang; большой Open
  имеет progress; нет бесконечного restart loop или конкуренции двух контроллеров за authority.
- **Готовность:** процессный crash, UI hang, Runtime no-progress, player hang, network worker hang;
  Suspect→Recovering→Cooldown, ограничение частоты и отказ самого watchdog имеют однозначный outcome.
- **Откат:** watchdog можно отключить/удалить без изменения основного Runtime; завершение остаётся существующим
  ShutdownBarrier. Никакой очистки чужих процессов.
- **Приоритет/сложность:** P1, **7/10**.

### 15.15 — Operator Recovery

- **Цель/границы:** восстановить управление Operator после сбоя UI/Runtime/process, сохранив Fleet trust,
  материал/группу и возможность Reset/Start. Не возвращать удалённый recovery prompt автоматически.
- **Зависимости:** №15.14, Desired/Observed №15.7 и отдельное решение владельца о restart/reopen policy.
- **Модули:** RecoveryService/ActiveShowStore, ShellState, Application Runtime, Emergency Controller,
  readonly recovery plan cache. Долговременно сохраняется только desired state, observed собирается заново.
- **Риски/инварианты:** не повторять relative navigation, hyperlink, trigger, Auto media или Restart;
  RuntimeInstanceId меняется; старые frontend sessions отклоняются; trust/identity не пересоздаются.
- **Готовность:** UI reload, Runtime restart, process crash/restart, reconnect Agents, Reset после restart,
  новый Start с новым RuntimeInstanceId. Если автоматический reopen не согласован, приёмка завершается на
  безопасном управлении/Reset, а не на восстановлении показа.
- **Откат:** durable format не менять без отдельного пакета; revert recovery policy после остановки Runtime.
- **Приоритет/сложность:** P0/P1, **8/10**.

### 15.16 — Legacy Logic Removal и окончательное упрощение

- **Цель/границы:** удалить заменённые Player dispatch, дубли pending/status, debug second Coordinator и
  недостижимые adapters только после анализа вызовов и integrated parity.
- **Зависимости:** №15.8; process/recovery пакеты только если их прежние adapters действительно заменены.
- **Модули:** по фактическим references; Legacy UI удаляется лишь по явному согласованию владельца.
- **Риски/инварианты:** не возвращать старый server/client, SetParent/PptHost, общий пароль/резервный сервер;
  не удалять identity/Shutdown guards; `--ui legacy` сохраняется до отдельного решения.
- **Готовность:** workspace build/tests и symbol/reference search не находят старого маршрута; CHANGELOG и
  PROJECT описывают только фактически удалённое; нет allow(dead_code), скрывающего очистку.
- **Откат:** revert удалённых модулей; persisted files не меняются.
- **Приоритет/сложность:** P2, **5/10**.

### 15.17 — Performance Optimization, Fault Injection и Load Testing

- **Цель/границы:** измерить §2, устранить подтверждённые hotspots и провести автоматические fault/load
  серии. Это не первый пакет для оптимизации до измерений.
- **Зависимости:** все выбранные архитектурные пакеты; физические прогоны по наличию оборудования.
- **Модули:** по профилю; queue/heartbeat metrics, snapshot allocation, player process startup, frontend render.
- **Риски/инварианты:** не уменьшать timeout/limits ради скорости; не ослаблять тесты; не принимать Same-host
  за физическую приёмку; никакого auto-seek/нового streaming.
- **Готовность:** 1000 переключений, 8-часовой soak, 1/2/10/24/50 simulated Agents, stopped consumers,
  player crash/hang на каждом выбранном движке, p95/p99 UI, память/handles/CPU и отсутствие process leaks
  задокументированы фактическими измерениями.
- **Откат:** каждую оптимизацию откатывать отдельно по benchmark diff; исходный fault test остаётся.
- **Приоритет/сложность:** P1, **7/10**.

### 15.18 — Integrated Acceptance

- **Цель/границы:** доказать совместную работу выбранной архитектуры на реальных сценариях владельца,
  Release и физических устройствах. Не добавлять новые функции.
- **Зависимости:** №15.17, все P0/P1 исправлены; явное разрешение на Release/длительные лаборатории.
- **Модули:** вся система; фактический `PROJECT.md`, `CHANGELOG.md`, testing docs и backlog.
- **Риски/инварианты:** сохранение версий/API/Protocol/форматов, безопасности, UI, PPT/video policy;
  известные P2/P3 остаются явно открытыми. Старые/mixed-version Agents не входят без отдельного задания.
- **Готовность:** физические Windows 10/11 Agent, Wi-Fi, 2+ Agent, мониторы/DPI/focus/звук, Native/PSE/PDF/
  Image/Video, Close/Reset/Restore/Chairman/reconnect/process crash, offline pack и Vinteo по
  отдельному разрешению. Ноль P0/P1 FAIL; финальный git status чист после коммита.
- **Откат:** Release остаётся прежним до успешной приёмки; замена текущего Release EXE выполняется только
  владельцем. Не удалять прежний рабочий EXE.
- **Приоритет/сложность:** P0, **8/10**.

## 5. План удаления устаревшей логики

| Когда | Что удалять или объединять | Условие безопасности |
|---|---|---|
| 15.1 | Текстовую зависимость coordinator assertions; несовместимое ожидание prompt в application-probe | Сохранить semantic checks и точечные recovery tests |
| 15.2–15.4 | Дублирующиеся format-specific result queues и ambiguous Engine mapping | Одинаковые observations проходят через Player API; terminal history не теряется |
| 15.5–15.9 | AgentShow как владелец NativeStage и единственный finishing owner; force_reset_floor после reset epoch | StageHost/Supervisor подтверждает ресурсы; reconnect/clock/restart tests PASS |
| 15.8 | Повторные ShowRuntime pending maps и snapshot cloning на каждого seed | AgentSession предоставляет тот же pending/ACK view; snapshot traces эквивалентны |
| 15.10–15.13 | Прежние in-process adapters только после их реальной замены | Новый маршрут прошёл fault/physical matrix; одновременно не запускаются оба |
| 15.15 | Неиспользуемый prompt/recovery route, если новая политика его не использует | Отдельное решение владельца, формат store и trust сохранены |
| 15.16 | Legacy/stale adapters и debug transitional state | Нет callers, integrated parity, явное согласование на удаление Legacy UI |

## 6. Матрица рисков

| Риск | Вероятность/влияние | Ранний сигнал | Снижение и владелец решения |
|---|---|---|---|
| Duplicate Next/trigger после PSE reattach/reconnect | Средняя/критическое | Изменение позиции без нового intent | Action-aware claims, intent ledger, fault tests; 15.1/15.7 |
| Ложный Reset ACK | Средняя/критическое | Idle/Confirmed без Closed/Released/visible | Evidence split и terminal journal; 15.1/15.5/15.9 |
| Desktop flash/неверный Z-order | Средняя/критическое | Stage painted при перекрытии/скрытии | Persistent StageHost + physical capture; 15.5/15.11/15.12 |
| Завершение чужого PowerPoint/WebView | Низкая при соблюдении/катастрофическое | Неизвестный PID/документ | Owned Job/PID/document ledger; запрет global kill; 15.10–15.12 |
| Регрессия PPT animations/Previous/LastViewed | Средняя/высокое | Native/PSE semantic mismatch | Не заменять sequential навигацию; corpus + physical tests; 15.4/15.7/15.11 |
| Рост памяти/CPU на планшетах | Средняя/высокое | Дополнительный resident WebView/CPU idle | Ленивый один child; measurements; владелец утверждает trade-off; 15.12/15.13/15.17 |
| Новый deadlock IPC/Runtime | Средняя/критическое | Heartbeat прекращается при pending call | Без std guard через await; bounded calls, supervisor deadline, owned teardown; 15.2/15.10 |
| Reconciliation replay loop | Средняя/высокое | Неизменный observed создаёт команды | Revision equality, одна попытка на изменение, backoff/max3; 15.7 |
| Два владельца во время миграции | Средняя/критическое | Разные snapshots/current для одной identity | Нет live dual write; rollback после stop; acceptance traces; все миграции |
| Продление проекта без удаления старого кода | Средняя/среднее | Два Player API/два pending owners | Удаление запланировано 15.16, публичный API минимален |
| Отсутствие физической приёмки | Высокая/критическое | Same-host PASS принят за аппаратный PASS | Явные OWNER PENDING/BLOCKED, 15.18 не закрывается без оборудования |

## 7. Готовность миграции в целом

Architecture v3 считается готовой только когда:

- ни один Player/Agent/Runtime fault не требует перезапускать Operator для продолжения мероприятия в
  согласованной fault matrix;
- здоровые Agent продолжают управляться при отказе одного устройства;
- ни один terminal success не появляется без соответствующего evidence;
- новый Start после Reset не выполняется до подтверждённого свободного Slot и видимого фона;
- очереди ограничены семантически корректно, diagnostics указывает отказавший компонент;
- PPT sequential/interactive, video local-file/manual sync, security/trust/cache, Application API 1 и
  Fleet Protocol 4 сохранены;
- цели §2 подтверждены измерениями на согласованном оборудовании, физическая приёмка 15.18 завершена,
  прежняя рабочая Release сохранена до переключения владельцем.

# Пакет №13.2 — Быстрые команды и multi-Agent synchronization

Дата: 13 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `d659505c6129a8ae2fa49a61c896873d3c9a1c3e`.

Статус: **технически реализовано в проверенном объёме; ожидается внешнее ревью**.
Debug и Release checks/probes, реальный смешанный Lab и 13-fixture Release execution corpus
PASS. Итоговый HEAD и review hashes фиксируются во внешнем review manifest.
Физическая приёмка двух Native Agent на разных машинах, pixel-level visual sync,
reconnect/restore animation state и Chairman handoff остаются PENDING/№13.3–13.4.

## 1. Результат

- Локальные Next/Previous/GoTo имеют bounded FIFO 32 и terminal outcome для каждого
  принятого intent. Callback более позднего intent сохраняется в той же очереди, но
  применяется только после всех предшественников.
- `current_navigation` отделён от `last_navigation`: первое — последнее пользовательское
  намерение, второе — последний применённый в FIFO outcome оператора. Terminal history
  ограничена 64 записями.
- Каждый фактический Native получатель имеет собственную operation identity, session/show/
  group/material/epoch, baseline/observed position, send state, deadline и terminal result.
  Один Agent не подтверждает действие другого.
- Для каждого Agent действует независимая FIFO 4 и не более одного in-flight NativeAction.
  Общий лимит остаётся 32. Медленный/offline Agent не блокирует OOXML или быстрых Agent.
- SlideChanged отменяет ещё не отправленные relative actions. Уже отправленная операция
  получает `superseded`; абсолютный GoToSlide отправляется после её terminal outcome.
  Поздний ACK не откатывает target и не запускает старую correction.
- OOXML semantic step больше не записывается в Native `target_click`. Native SlideChanged
  использует абсолютный GoToSlide без предполагаемого ClickIndex. Raster получает только slide.
- `AnimationCompleted` не порождает NativeAction. Дополнительный Next допустим только как
  одна коррекция актуального AnimationStarted после подтверждённого same-click outcome.
- API публикует per-Agent queue/progress/observed/ACK/correction/reconciliation/visual unknown.
  GUI показывает эти состояния без redesign.
- Fleet Protocol 4, persist/recovery formats, vendored OOXML revision, единый Runtime и
  единственный ShowCoordinator сохранены.

## 2. Архитектура intents и очередей

```text
User Next/Previous/GoTo
  → Application Runtime: один EffectId + OperationId
  → bounded local FIFO (32)
  → PlaybackRuntime LocalStep → OOXML Host (32) → frontend serial executor
  → trusted semantic outcome
  → сохранить outcome в intent; применять только с головы FIFO
       ├─ AnimationStarted/PreviousStep → per-Agent Native FIFO (4)
       │    └─ не более одного Planned/Sent operation на Agent
       ├─ AnimationCompleted/Held/EndOfShow → без Fleet action
       └─ SlideChanged/GoTo
            ├─ отменить unsent relative actions
            ├─ Native: absolute GoToSlide после старого in-flight
            └─ Raster: актуальный absolute slide
  → NativeActionCompleted + PresentationStatus по AgentId/operation_id
  → bounded terminal history / SnapshotStore / per-Agent DTO
```

| Уровень | Ёмкость / timeout | Переполнение и terminal |
|---|---|---|
| Local semantic intents | 32; queue deadline 30 с | Новый intent отклоняется до принятия; принятые не удаляются из середины FIFO |
| OOXML Host operations | 32 | Явный Busy/Failed; Close сохраняет отдельный приоритет |
| OOXML Host outbound | 256 = 222 normal + 34 critical | Строгий предел; Close/cancellation сохранены |
| Native actions global | 32 | Явное отклонение нового direct action |
| Native actions per Agent | 4, один in-flight | Agent получает RequiresReconciliation; backlog не растёт |
| Native ACK | 5 с после Planned/Sent | Unconfirmed; relative queue отменяется, blind retry отсутствует |
| Terminal navigation history | 64 local и 64 Native | Старые диагностические записи вытесняются bounded FIFO |
| Controller request queue | 128 | Существующий transport backpressure |
| Fleet per-session outbound | 32 | PresentationRejected завершает конкретную Native operation |
| Agent NativeAction queue | 32 | Существующий явный rejection; production Controller отправляет одну за раз |
| Frontend OOXML polling | 75 мс, serial execution | Не используется как доказательство порядка Runtime |

## 3. Порядок semantic outcomes и timeout

`LocalNavigationIntent.terminal` хранит результат внутри bounded записи. Complete, Cancel,
Failed и timeout не удаляют элемент из середины. `drain_local_navigation` снимает один
элемент terminal prefix за раз; Runtime выполняет отдельный dispatch turn для каждого intent
и затем продолжает prefix. Планы разных intents не объединяются, поэтому transport type
grouping не может поставить Next следующего intent перед GoTo предыдущего.

Следствия:

- out-of-order callback не меняет `last_navigation` или target раньше предшественника;
- Failed/Cancelled/Unconfirmed у головы не блокирует последующие buffered outcomes;
- duplicate callback видит существующий terminal и ничего не исполняет;
- cancel головы сразу получает terminal snapshot, deferred prefix снимается Runtime tick;
- deadline измеряется monotonic `Instant`; поздний callback после timeout не исполняется;
- group/material/generation/AuthorityEpoch проверяются до постановки outcome в FIFO.

## 4. Per-Agent acknowledgement semantics

`NativeActionTracking` теперь создаётся для каждого получателя и содержит:

- AgentId, SessionId, ShowId, GroupId, SHA-256, AuthorityEpoch;
- исходный navigation intent и собственный Native operation id;
- `Queued → Planned → Sent`, baseline и observed slide/click;
- queued/sent timestamps и deadline;
- `correction`, `superseded`, terminal result.

Terminal results: `action_completed`, `slide_observed`,
`animation_step_observed`, `visual_phase_unknown`, `failed`, `cancelled`,
`unconfirmed`. Transport accepted и COM completion не выдаются за визуальную фазу.
PresentationStatus с другим operation id не подтверждает конкретную NativeAction.
PresentationRejected завершает Sent/Planned операцию как Failed и отменяет её relative
backlog. Offline/session change/Agent OFF проходят тот же terminal cancellation.

При out-of-order Native ACK старый `state_seq` может подтвердить execution по operation
identity, но его позиция отбрасывается. Duplicate ACK не создаёт команды. Общий
`animation_step_observed` вычисляется по последнему terminal result каждого получателя,
а не по первому ответившему Agent.

## 5. OOXML step и PowerPoint ClickIndex

Это отдельные координаты:

- OOXML `observed_step` — число запущенных tracked animation groups;
- PowerPoint ClickIndex — состояние Native main sequence, включая собственные automatic/
  With Previous/After Previous правила.

`observe_ooxml_position` сохраняет semantic position оператора, но не обновляет Native
`target_click/target_click_count`. SlideChanged и GoTo используют Native/Raster GoToSlide.
Поэтому automatic groups не возвращаются принудительно к предполагаемому ClickIndex 0,
а manual Synchronize не получает raw OOXML step как абсолютную Native цель.

Для OOXML+Native `semantic_native_mapping_known=false`. Совпадение номера слайда не
публикуется как полная визуальная синхронизация. Для Raster отсутствие step не является
рассинхронизацией. Persist/recovery formats не изменены; восстановление подтверждённой
animation state — handoff №13.3.

## 6. Correction policy

Разрешён один bounded correction Next только при одновременном выполнении:

1. исходный outcome — актуальный AnimationStarted;
2. Agent остаётся на baseline slide;
3. baseline ClickIndex известен и после correlated NativeAction не изменился;
4. Agent поддерживает animation observation;
5. нет более нового queued action того же Agent и нет нового slide boundary;
6. для этого Agent в текущем intent ещё не использована одна correction.

Новый semantic intent отменяет Queued correction предшественника и помечает уже Sent correction
`superseded`; она не может перебить новое пользовательское действие.

Correction получает новый operation id и связь с тем же intent. Рост ClickIndex после неё
подтверждает step. Повторный same-click переводит Agent в RequiresReconciliation без третьего
Next. Timeout, stale intent, unexpected slide и duplicate ACK correction не запускают.

Если Native завершил эффект естественно раньше OOXML, AnimationCompleted на операторе не
отправляет команду. Следующий реальный AnimationStarted отправляет одно действие. Если
Native ещё играл предыдущий эффект, same-click outcome разрешает описанную одну коррекцию.
COM API не сообщает точную active visual phase; поэтому Unknown остаётся допустимым честным
состоянием, а не маскируется задержкой или безусловным Next.

## 7. Slide boundary, cancellation и stale observations

SlideChanged помечает sent operations `superseded` и отменяет Queued relative operations.
Pending absolute Native GoToSlide не отправляется, пока `native_inflight` не завершён.
ACK старого действия обновляет только его terminal history; затем выполняется актуальный
absolute slide. Timeout даёт Unconfirmed и не повторяет старый Next.

Проверяются stale session/show/group/material/generation/epoch/state_seq и поздние результат
отменённого intent/correction. Agent OFF отменяет его navigation tracking до scoped Close.
Offline Agent не накапливает новые действия. Close OOXML не зависит от Fleet ACK и сохраняет
критический outbound reserve, idempotent Close, LocalRebind и frontend cancellation.

## 8. API и статусы оператора

Application API 1 получил optional-compatible поля PlaybackDto:

- `current_navigation`, `last_navigation`, `navigation_history`;
- `pending_local_navigation`;
- `agent_navigation`: identity, phase, queue depth, target/observed position,
  `semantic_native_mapping_known`, reconciliation, visual unknown, correction attempts,
  last outcome и ACK ms.

Фазы: pending/queued/action_sent/action_completed/slide_observed/
animation_step_observed/visual_phase_unknown/requires_reconciliation/unconfirmed/
failed/cancelled/offline/not_required. Frontend показывает очередь, ACK, corrections,
неизвестную фазу и необходимость синхронизации в существующем списке устройств.

## 9. Regression matrix

Адресный `show_coordinator::tests`: **184/184 PASS**. OOXML Host: **16/16 PASS**.
Agent NativeAction command/dedup: **1/1 PASS**. Полный `cargo test` не запускался.

| Сценарии | Проверка |
|---|---|
| Два Native, independent/duplicate/out-of-order ACK | AgentId+operation correlation; один не подтверждает другой |
| Slow/offline/Agent OFF | Быстрый Agent продолжает; backlog отменяется только у проблемного |
| Local FIFO, Failed/Cancelled/timeout | Buffered prefix, 32 accepted + явный Busy следующего |
| Per-Agent overflow/Runtime/transport rejection | Максимум 4; terminal Failed/Cancelled, без replay |
| Out-of-order OOXML outcomes | Нет rollback, target и last result применяются по FIFO |
| Previous/AnimationCompleted/last slide | Нет blind Next и произвольного Close |
| Same-click active animation | Одна correction; повтор запрещён |
| Новый intent во время correction | Старая correction подавляется |
| GoTo/SlideChanged во время pending | Unsent relative cancel, absolute после sent terminal |
| Stale session/show/group/generation/epoch/state_seq | Target не меняется; terminal history сохраняется |
| Native+Raster | Raster получает только актуальный slide |
| Focus warning | Focus Unconfirmed не превращает подтверждённый ClickIndex в Failed |
| Серии 3/5/10/30 | Каждый local input имеет terminal; Native backlog ограничен |

Close при полном operations/outbound, repeated Close, stale Closed identity, Runtime Busy,
LocalRebind и Role Switch проверяются отдельными Host/production probes.

## 10. Реальные traces и Lab

Успешный Debug mixed Lab: Tauri Controller, production OOXML, два независимых WSS Agent
с раздельными профилями, один Native PowerPoint и один Raster. Runner:
`scripts/test_multi_agent_navigation.ps1`; production API назначает режимы явно.

Профиль: `nav132-213412-8264` (локальная диагностическая копия traces входит в review
artifacts без credentials). Основной trace:

```text
AnimationStarted: input→outcome 70 мс, OOXML execution 2 мс
Native: NATIVE_ACTION_SENT → animation_step_observed 217 мс
AnimationCompleted: 73 мс, без NativeAction
SlideChanged: 118 мс, OOXML execution 13 мс
Native AGENT_PROGRESS: observed slide 2/click 0, queue 0, correction 0,
                       reconciliation=false, visual_unknown=false
Raster AGENT_PROGRESS: observed slide 2/no step, queue 0, operation=None
Previous и GoTo(2): semantic Held, без лишнего Native Next
Close: 172 мс, confirmed
```

Release mixed Lab (`nav132-220547-15740`) повторил тот же сценарий на финальном EXE:
AnimationStarted outcome 93 мс/execution 9 мс, Native ACK 212 мс,
AnimationCompleted без действия, SlideChanged 70 мс/execution 5 мс. Native и Raster
подтвердили slide 2, queues=0, correction=0, reconciliation=false, Raster operation=None;
Close подтверждён за 120 мс. `MULTI_AGENT_NAVIGATION OK ... agents=2 mixed=native_raster`.

Release execution corpus: 13/13 сценариев PASS — effects-corpus, wheel-transparent-table,
auto-chain, animation-after-effect, animation-builds-color, transitions-animations,
fidelity-showcase, smartart-chart-table-mix, many-slides, morph-shape-swap,
master-layout-inheritance-fills, slide-size-centering и long-animation-last. Отдельно PASS:
long/automatic semantics, group+reload, role switch и Close во время Open many-slides-105.
Execution PASS не является pixel-fidelity PASS.

Первый long-animation-last запуск использовал двухслайдовый long assertion для однослайдового
fixture и был признан некорректным сценарием runner; повторный proper last-slide probe PASS.
Один master-layout запуск не вывел маркеры и не засчитан; отдельный прямой повтор PASS.

Отдельные реальные Microsoft PowerPoint diagnostics PASS: последняя длительная группа,
automatic group, Next после natural completion. Debug standalone OOXML long/auto,
group+reload и Controller→Agent PASS. Настоящий mixed Lab подтверждает execution и
observations, но не pixel-level визуальную эквивалентность.

Два Native Agent на одном Windows host не засчитаны как physical multi-device PASS:
PowerPoint создал общий process с двумя slideshow HWND; один Agent отклонил ambiguous
identity и завершил Open Failed. На отдельных физических машинах сценарий остаётся PENDING.

## 11. Метрики

Все интервалы monotonic внутри соответствующего процесса. Instant разных машин не
сравнивается. ACK latency не является полной визуальной задержкой.

По 11 реальным Debug OOXML navigation outcomes (standalone long/auto/role и mixed Lab):

| Метрика | n | p50 | p95 | max |
|---|---:|---:|---:|---:|
| OOXML execution | 11 | 4 мс | 13 мс | 13 мс |
| Input → semantic outcome | 11 | 71 мс | 122 мс | 122 мс |
| Real first NativeAction dispatch → ACK, comparable long scenarios | 3 | 173 мс | 217 мс | 217 мс |

Отдельная Release серия из 11 standalone/mixed outcomes дала OOXML execution p50/p95/max
**3/11/11 мс**, input→semantic outcome **71/122/122 мс**. Финальный Release mixed Native
dispatch→ACK — **212 мс** (одно измерение, percentile не вычисляется).

В успешном mixed Lab semantic→Native dispatch находится в том же Runtime outcome turn;
точный сетевой dispatch→ACK — 217 мс. Максимальная глубина после terminal — 0; в момент
одного in-flight — 1. Synthetic maxima: local 32, per-Agent 4, global Native 32,
Host operations 32, Host outbound 256. Correction attempts ограничены 1.

Это сопоставимый с №13.1 diagnostic baseline, а не заявление оптимизации: условия local COM
и WSS Lab различаются, визуальная задержка отдельно не измерена.

## 12. Промежуточные FAIL и ограничения diagnostics

- Старые Application probe ожидания глобальной Native queue 32 и pending даже при отсутствии
  transport обновлены: теперь failure terminal immediate, очередь per-Agent.
- Debug без `custom-protocol` дважды дал React readiness timeout из-за отсутствующего Vite;
  embedded Debug build устранил инфраструктурный FAIL. Эти запуски не засчитаны как PASS.
- UIAutomation runner несколько раз не передал path в file picker и не применил Raster mode;
  он заменён typed production API в существующем embedded-player-probe. Эти FAIL не выдаются
  за navigation regressions и не скрыты.
- Первый двух-Native Lab показал ambiguous PowerPoint HWND; повторные Native+Raster запуски
  используются для реальной смешанной проверки.
- Focus Unconfirmed однажды ошибочно классифицировал подтверждённый Native step как Failed;
  исправлено и закреплено regression + реальным mixed Lab.
- Полный diff review обнаружил возможность перестановки GoTo и Next при объединении готовых
  local plans по transport categories. Исправлено отдельными dispatch turns; добавлена
  регрессия `buffered_slide_change_and_next_animation_use_separate_ordered_dispatch_turns`,
  полный адресный набор повторён 184/184 PASS.

## 13. Known limitations и PENDING

- Два и более физических Native Agent, мониторы/DPI, soak и pixel visual sync — PENDING.
- Полный animation corpus не доказывает универсальную визуальную совместимость. Long/auto и
  заявленные адресные semantic сценарии проверены; сложный Previous, transforms/media/triggers
  остаются Partial.
- COM не предоставляет использованного здесь надёжного active visual phase API. Same-click
  correction ограничена одной попыткой; остальное честно Unknown/RequiresReconciliation.
- Ранний ACK для ещё Queued operation не исполняется преждевременно; при искусственной
  перестановке последующая операция может завершиться Unconfirmed, но не применить stale state.
- Reconnect/RestoreAll/late join и восстановление confirmed animation state — №13.3.
  Chairman handoff — №13.4. Hyperlinks/triggers/media — №14.
- Release runner `scripts/test_ooxml_player.ps1` исторически имеет marker timeout; прямые
  embedded-player-probe и multi-Agent runner являются подтверждённым маршрутом.

## 14. Handoff №13.3

Следующий пакет должен использовать текущие per-Agent terminal snapshots и не воскрешать
relative queues:

1. Reconnect/session change: сохранить текущий absolute slide и actual material identity;
   cancelled/unconfirmed Native operations не повторять.
2. RestoreAll/RestoreDevice/late join: сначала Open актуального материала и Native observation,
   затем absolute slide; OOXML semantic step не считать Native ClickIndex.
3. Повторное включение Agent: существующий recovery route, новая session/show identity и
   чистая per-Agent navigation queue.
4. Восстанавливать animation state только из подтверждённого Native observation. При
   `semantic_native_mapping_known=false` или visual unknown показывать Unknown и не выдумывать
   ClickIndex из OOXML step.
5. Устаревшие queued relative actions уже имеют Cancelled/superseded markers; reconnect не
   должен replay их. Sent Unconfirmed требует fresh observation перед correction.
6. Для Raster восстанавливать только slide и readiness соответствующего PNG.
7. Сохранить bounded history для диагностики, но не использовать её как durable recovery format.

## 15. Сборка и финальные артефакты

PASS:

- `cargo check --locked`, workspace, workspace all-targets;
- feature checks `custom-protocol` и `stage761-test-driver`;
- frontend typecheck, store/preview/OOXML selftests и production build;
- Debug Application probe, API 40/40, shell/executor, Agent production/lifecycle/stage,
  Role Switch, WebView2;
- Release Application probe, API 38/38, те же shell/executor/Agent/RoleSwitch/WebView2 probes;
- Debug/Release real OOXML long/auto/group/reload/role-switch и Close во время Open;
- Debug/Release real Native+Raster WSS Lab;
- Release 13-fixture execution corpus;
- 184/184 Coordinator, 16/16 OOXML Host и адресный Agent NativeAction regression;
- `python scripts/scan_ui_symbols.py`, `git diff --check`.

Штатная команда `powershell -NoProfile -ExecutionPolicy Bypass -File
scripts/build_release.ps1 -SkipTests` завершилась успешно. Release EXE:
`target/release/presentator.exe`, **108 122 624 байт**, SHA-256:
`d33a1c6adda5b83d8fffd73ca56c79cdef102fdfe6c9c718059e675c29a3bee7`.

Полный `cargo test`, Clippy, audit, полный Fleet Lab и Vinteo smoke не запускались.
Итоговый HEAD, diff/ZIP hashes и commit message приводятся во внешнем review manifest.

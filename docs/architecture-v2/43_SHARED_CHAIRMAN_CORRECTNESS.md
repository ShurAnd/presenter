# FIX №13.4.1 — Shared Chairman correctness и завершение пакета №13

Дата: 14 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `5a00dca42f906919d2e22c2b16d5aeddc60e04e5`.

Статус: **технически завершено в проверенном объёме; ожидается внешнее ревью**.
Физические сценарии, перечисленные в PENDING, не заменяются unit tests. Protocol 4,
форматы, pinned OOXML version и принятый владельцем production Drag & Drop не изменены.

## 1. Shared Chairman model

Сохранены один Application Runtime, PlaybackRuntime, ShowRuntime и единственный
ShowCoordinator. Operator всегда имеет навигацию и административные права. Один
назначенный Native Agent дополнительно управляет текущей презентацией. Действие
Operator не отзывает назначение и не меняет AuthorityEpoch. Chairman не получает
Close, смену материала, состав группы или другие административные права.

Подтверждённые теперь маршруты:

- Operator → OOXML → Chairman и остальные Native/Raster;
- Chairman → accepted observation → OOXML и остальные Agent;
- поочерёдные Next/Previous/GoTo без перехвата управления;
- поддерживаемые same-slide animation steps двух источников;
- снятие Chairman с сохранением обычного участия и текущего OOXML Player.

## 2. Исправленная причинность FleetEvent

Baseline вызывал `ShowRuntime::handle_fleet_event()` и затем независимо передавал
raw `FleetEvent` в `sync_chairman_ooxml()`. Snapshot guards не доказывали принятие
именно текущего события: duplicate/stale/deferred/same-position могли пройти
снимок и создать лишний GoTo.

Теперь `ShowService` возвращает внутренний `ChairmanNavigationOutcome` с исходными
AgentId, SessionId, ShowId, material SHA-256, AuthorityEpoch, sequence, slide/click
и disposition. `ShowRuntime` сначала исполняет подтверждённые network plans, затем
возвращает outcome текущего вызова. Runtime синхронизирует OOXML только из этого
результата. Raw FleetEvent второй раз не интерпретируется.

| Disposition | Mutation/dispatch | OOXML action |
|---|---|---|
| `Accepted` | Принятое изменение проходит существующий target/Fleet lifecycle | Только доказанное `Next`, `Previous` или `GoTo` |
| `Duplicate` | Нет | Нет |
| `Stale` | Нет | Нет |
| `Deferred` | Один bounded slot без продвижения accepted sequence | Нет до повторной проверки |
| `SamePosition` | Обновляется только accepted sequence/baseline | Нет |
| `RequiresReconciliation` | Наблюдаемая Native цель принята, неизвестная фаза публикуется | Нет |
| `Rejected` | Нет | Нет |

`Accepted` с уже совпавшим OOXML observed step не получает второй action. Это
anti-echo случай Operator → Native → Chairman observation.

## 3. Stale, duplicate и deferred lifecycle

Sequence монотонна внутри одного Agent/session/show/material/epoch. Проверены
`1→2→1`, `5→5`, `7→9→8`, duplicate с изменённым содержимым и stale с другим
ClickIndex. Старые события не меняют target и не запускают operation.

Новый AuthorityEpoch создаёт новый sequence baseline: sequence нового права может
быть меньше sequence прежнего. Session/show/material/epoch mismatch отклоняется до
mutation. Offline/restart не восстанавливает старое право по факту reconnect.

При активном local OOXML intent, NativeAction Chairman или несовпадающем pending
GoTo observation откладывается в один слот текущего ChairmanAuthority. Более новое
заменяет прежнее; неограниченного backlog нет. Слот хранит operation/intent context.

Перед повторным применением заново проверяются authority, session, show, material,
sequence, closing, local/Native pending и позиция. Если завершился Controller GoTo,
созданный после observation, или изменился блокировавший Operator intent, результат
`Stale`. Такое событие не откатывает более новую цель. Deferred duplicate не удаляет
слот и не становится accepted.

## 4. Единый navigation lifecycle и anti-echo

Chairman correction использует существующий local FIFO 32, EffectId, generation,
group/material/authority identity и terminal observation. Она не обходит OOXML Host
operations 32/outbound 256 и не создаёт второй FIFO.

`LocalNavigationSource::Chairman` отличает correction от Operator intent. Correction
не увеличивает navigation history и не становится новым пользовательским Next. Её
outcome обновляет только фактический OOXML observed state; новый Fleet dispatch не
создаётся, поскольку координатор уже распространил accepted Native цель на остальных
участников и исключил источник.

Close/revoke/material generation сохраняют приоритет и отбрасывают старые outcomes.
Пределы Native global 32, per-Agent 4/one in-flight, OOXML operations 32, outbound
256, history 64 и существующая одна same-click correction сохранены.

## 5. Native/OOXML animation mapping

Raw Native ClickIndex не присваивается OOXML step и не превращается в арифметическую
серию Next. Поддерживаемый same-slide mapping требует одновременно:

1. активный OOXML engine подтверждён `EngineObservation.kind` уже на Open;
2. Chairman и OOXML находятся на одном слайде;
3. известен Native before ClickIndex из authority ACK, accepted observation или
   correlated NativeAction ACK;
4. OOXML before step соответствует этому before-state;
5. доступные ClickCount/step_count не конфликтуют;
6. Native изменился ровно на один шаг;
7. нет неразрешённого local/Native/GoTo pending.

Тогда выполняется один semantic OOXML `Next` или `Previous`. Если OOXML уже имеет
наблюдаемый целевой step, correction не нужна. Скачок через несколько шагов,
неизвестный before-state, переход на другой слайд с ClickIndex > 0 и несовпадающие
counts получают `RequiresReconciliation` и `visual_phase_unknown` в существующем
per-Agent snapshot. Absolute GoTo не используется для отката неизвестной фазы.

`AnimationCompleted` не порождает Native Next. Raster получает только slide. Сложные
transforms, triggers, media и произвольная активная visual phase не восстанавливаются.

## 6. Одновременный ввод и ограничение Protocol 4

`ChairmanNavigationEvent` остаётся observation уже исполненной Native позиции. Agent
сохраняет только последнюю неподтверждённую позицию. В окне Controller GoTo/
NativeAction COM observation не сообщает, было ли изменение результатом команды,
независимым вводом или автоматической анимацией.

Agent сохраняет anti-echo suppression в этом окне и журналирует
`cause=controller_operation_ambiguous`. Такой guard не объявляется доказательством
причины: одновременный независимый ввод может быть подавлен. Удаление guard без
explicit causality создало бы обратное echo.

Следствия:

- последовательные действия двух источников поддерживаются в доказанном объёме;
- каждое физическое нажатие при coalescing не гарантируется;
- два одновременных Next нельзя надёжно восстановить как два отдельных intents;
- одновременные Next/Previous и ввод во время Controller operation остаются
  ограничением, а не заявленным полным PASS.

Для полноценного решения нужен отдельно согласованный compatible Fleet contract:
explicit Chairman intent с intent id, action, before identity/position, authority
epoch/session/show и отдельным observed/ACK lifecycle. Нужны capability negotiation,
старое Agent fallback, отсутствие replay и сохранение презентационного пульта через
реальный Native input route. Protocol 4 в этом FIX не изменён.

## 7. Authority, reconnect и Restore

Сохранены проверки authorized SessionId, participation, Native capability, material
readiness, actual show, AuthorityEpoch и ACK. Назначение активируется после ACK, а
не после отправки. A→B, pending cancel, быстрые кандидаты, старые ACK, revoke во
время навигации и Close покрыты существующими и новыми regressions.

Offline/reconnect/restart очищает действующее право; старые ACK/events не принимаются.
Relative actions не replay. Recovery использует актуальный material/absolute slide.
Ручное exclusion и `show_enabled` политика не изменены.

Отдельный реальный Lab подтвердил остановку Native Agent, Operator GoTo во время
offline, новый SessionId того же AgentId, RestoreDevice и RestoreAll с актуальным
слайдом 3 без смены OOXML EngineGeneration. Полный reconnect/restart именно с
назначенным Chairman и повторным совместным управлением после recovery — PENDING.

## 8. Capability matrix

| Сценарий | Статус |
|---|---|
| Operator → Chairman, slides | Supported; Debug Lab и regressions |
| Chairman → Operator/Native/Raster, slides | Supported; реальный Native+Raster Lab |
| Поочерёдный Operator/Chairman Next/Previous | Supported в одном Windows host Lab |
| Operator GoTo во время назначенного Chairman | Supported; generation сохранена |
| Chairman → OOXML, один supported Appear step | Supported; `AnimationStarted` подтверждён |
| Operator → Chairman, следующий supported step | Supported; correlated Native ACK |
| Чередование трёх Appear и переход на slide 2 | Supported на `shared-chairman-animations.pptx` (SHA-256 `a11a4bab21aa299a1d27edfc895eaefa10836df242ece6b390663e78dd462182`) |
| Same-slide supported Previous | Semantic regression PASS; отдельный physical animation Previous PENDING |
| Длительная/автоматическая группа | Существующая start/complete semantics; shared visual phase PARTIAL |
| Coalesced несколько шагов | `RequiresReconciliation`, без серии предполагаемых Next |
| Cross-slide observation с ClickIndex > 0 | Unknown/reconciliation, без reset через GoTo |
| Одновременные Next/Next или Next/Previous | Ограничено observation contract; не полный PASS |
| Chairman recovery animation phase | Unknown; точная фаза не восстанавливается |
| Два Native Agent на отдельных компьютерах | PENDING |
| Pixel-level visual sync | PENDING; ACK не является pixel timing |

## 9. Static PPTX preview regression

Новый реальный WebView probe воспроизвёл дополнительный дефект: внешний SelectSlide
менял Runtime, но React `browse` оставался старым и effect возвращал прежний слайд.
Для выбранного material теперь используется подтверждённый `preview.page`; локальный
`browse` применяется до ответа Runtime или для другого material.

На новом PPTX без Fleet/Agent подтверждены LARGE 1920×1080 для слайдов 1,2,3,4,
фактический `presented` и читаемые resource bytes. Lifecycle: Open, active Next до
слайда 3, Close, static Next 4, Reopen, Close и повторный Open с cache. Существующее
standalone Reopen начинает показ со слайда 1; FIX его не меняет.

Старое размытое thumbnail fallback не считается LARGE readiness. Старый resource
отклоняется по identity существующим контрактом.

## 10. Tauri-only diagnostics и Drag & Drop

Ранее `test_shared_chairman.ps1` запускал подготовительный Controller с
`--ui legacy`. Теперь `--lab-prepare-only` использует существующие TLS/trust/DPAPI
`prepare_profile` без GUI и без запуска процессов. Основной Controller и оба Agent
запускаются через Tauri с актуально собранным production frontend. Те же изменения
применены к mixed navigation/recovery runners.

Native Next выполняется реальным mouse input в PowerPoint `screenClass`. Previous
вызывается через реальный контекстный пункт Native PowerPoint после right-click и
UI Automation. Probe требует новое observed state относительно before, а не совпадение
с предыдущей позицией. Маркеры содержат `id:action`, чтобы повторный Next не мог
подтвердиться прежним результатом.

Production Drag & Drop: **OWNER PASS**. Native Tauri listener, левая панель,
координатная фильтрация, overlay и AddMaterials не изменялись. Automated Explorer
runner в №13.4 ранее завершился FAIL; причина не установлена. В этом FIX выполнен
только coordinate selftest PASS. Этот неблокирующий P2 runner debt сохранён и не
подменяет пользовательскую приёмку.

## 11. Проверки

Baseline: `cargo check --locked`, 214/214 ShowCoordinator, 16/16 OOXML Host,
Application probe и Application API 29/29 PASS. Первый Shared baseline до пересборки
frontend не засчитан. Повтор после `npm run build` и Debug `custom-protocol` build
PASS в deferred-режиме с `physical_inputs=0`.

Финальные адресные проверки Debug:

- `cargo check --locked`, workspace, all-targets, `custom-protocol`,
  `stage761-test-driver` PASS;
- 221/221 ShowCoordinator, 16/16 OOXML Host, 24/24 Agent navigation, accepted-only
  OOXML outcome и два Protocol 4 Chairman compatibility regressions PASS;
- frontend typecheck, store/preview/OOXML/Drag&Drop coordinate selftests и production
  build PASS;
- Application probe, Application API 40/40, Tauri shell/executor/production,
  Agent production/lifecycle/stage, Role Switch и WebView2 PASS;
- реальный Shared Chairman alternating Lab: 3/3 физических действия, 3 accepted
  corrections, сохранение authority/generation, revoke и Operator Next PASS;
- animation Lab: Chairman step 1 → Operator step 2 → Chairman step 3 → Operator slide 2
  PASS; 2/2 Chairman corrections без feedback/user-intent history;
- реальный Native restart + RestoreDevice/RestoreAll PASS;
- static PPTX LARGE lifecycle PASS;
- UI symbol scan и `git diff --check` PASS.

Штатный `scripts/build_release.ps1 -SkipTests` после повтора PASS. Первый процесс
остановлен внешним timeout 600 с во время `rustc` и не засчитан; повтор завершил
Release за 6 мин 13 с. Финальный EXE: `target/release/presentator.exe`,
**106619392 bytes**, SHA-256
`9f380f0f9868c31b7388da3da59fd60e2735e76288d2556bf03fc41d27d503a1`.

Release:

- Application probe, Application API 38/38, Tauri shell/executor/production,
  Agent production/lifecycle/stage, Role Switch и WebView2 PASS;
- Shared Chairman alternating: 3/3 Native inputs и 3 corrections PASS;
  animation steps 1→2→3→slide 2: 2/2 Chairman corrections PASS;
- Native restart + RestoreDevice/RestoreAll PASS; RestoreDevice после reconnect —
  829 мс, OOXML generation сохранена;
- static LARGE lifecycle и process-tree measurement PASS;
- PDF и Image probes PASS. Video на коротком 2,42-с fixture дважды дошёл до EOF/Resume
  timeout; повтор на 10-с fixture прошёл Play/Seek/Pause/Resume/EOF/Restart/Stop/Close.
  Короткие FAIL сохранены и не засчитаны как production PASS.

Промежуточные FAIL сохранены в evidence: старый frontend, Node sessionStorage,
отсутствие prototype dependencies, неверные короткие `--exact` test filters (0 tests),
неверные ожидания runner при активной анимации, однослайдовый/двухслайдовый fixtures,
keyboard input без изменения Native позиции и React stale `browse`. Они не выдаются
за исходные PASS.

Полный `cargo test`, Clippy, audit, полный Fleet Lab и Vinteo smoke не запускались.

## 12. Метрики Debug

Все интервалы — application observed conditions на одном Windows host, не pixel
visual latency.

| Метрика | Значение |
|---|---:|
| Chairman assignment | 70–71 мс |
| Alternating Chairman Next → OOXML/group | 353–658 мс |
| Chairman Previous → OOXML/group | 356 мс |
| Animation Chairman Next → OOXML observed | 203 / 405 мс |
| Animation Operator Next → OOXML/group | 172 / 375 мс |
| Alternating revoke | 1204 мс |
| Native restart → RestoreDevice slide 3 | 1489 мс |
| Static LARGE resource | 1920×1080 |
| Alternating accepted/deferred/duplicate/stale | 3 / 0 / 0 / 0 |
| Animation accepted/deferred/duplicate/stale | 2 / 0 / 0 / 0 |
| Failed corrections/Unconfirmed navigation outcomes в финальных Lab | 0 / 0 |
| Очереди | limits подтверждены tests; реальные maxima не инструментированы |

Release measurements на финальном EXE:

| Метрика | Значение |
|---|---:|
| Chairman assignment, alternating / animation | 71 / 20 мс |
| Chairman Next → OOXML/group, alternating | 50 / 152 / 354 мс |
| Chairman animation Next → OOXML/group | 504 / 101 мс |
| Operator animation Next → OOXML/group | 171 / 172 мс |
| Alternating / animation revoke | 198 / 20 мс |
| Static LARGE lifecycle, process tree | 593,5 MiB last; 633,7 MiB max |
| Static LARGE lifecycle, CPU | max 174,56% одного core при начальной подготовке |
| Static LARGE lifecycle, samples / elapsed | 16 / 5,700 с |
| Native reconnect → RestoreDevice | 829 мс |
| Release EXE | 106619392 bytes; SHA-256 выше |

Основные Debug traces: `shared-chairman-tauri-alternating-debug-1.log`,
`shared-chairman-tauri-animation-debug.log`, `recovery-debug-fixed.log`,
`static-preview-debug-fixed-3.log` и `final-debug-probes.log` в review evidence.
Release traces: `final-release-probes.log`, `shared-chairman-tauri-alternating-release.log`,
`shared-chairman-tauri-animation-release.log`, `recovery-release.log`,
`static-release-metrics.log` и `embedded-formats-release.log`/`embedded-video-release-10s.log`.
Полные промежуточные runner logs сохранены рядом с финальными результатами.

## 13. Known limitations и PENDING

- Два отдельных физических Native Agent и pixel visual sync — PENDING.
- Полный одновременный/conflicting input stress и каждый физический click при
  coalescing ограничены Protocol 4; explicit contract требует решения владельца.
- Reconnect/restart именно Chairman с новым authority lifecycle и продолжением
  совместного управления — PENDING; общий Native restart/Restore PASS.
- Сложные animations, automatic groups и точная visual phase — Partial/Unknown.
- Несколько мониторов, DPI 125/150%, soak, same-host occluded Raster WM_PAINT и
  RestoreAll на независимых экранах — PENDING.
- Automated Explorer Drag & Drop runner — неблокирующий P2 debt; production OWNER PASS.
- Hyperlinks, triggers и embedded media не реализуются в этом пакете.

## 14. Handoff №14

1. Hyperlinks/interactive regions использовать с подтверждённой Shape.Id и текущей
   material/slide/generation/authority identity.
2. Triggers и Native/OOXML interaction mapping обязаны сохранять источник
   Operator/Chairman, accepted outcome и anti-echo. Observation результата не должно
   становиться новым пользовательским действием.
3. Embedded audio/video controls использовать существующие bounded lifecycle и не
   расширять административные права Chairman.
4. Для интерактивного ввода сначала оценить описанный explicit Chairman input
   contract: одного observed ClickIndex недостаточно для одновременных clicks,
   triggers или повторной активации той же shape.
5. Неподдерживаемые capabilities публиковать честно, без фиктивного Completed.
6. Сохранить Close priority, authority revocation, recovery без relative replay,
   bounded queues и один Runtime/Coordinator.
7. Физические PENDING перенести в №14.5/финальную стабилизацию; реализацию №14 здесь
   не начинать.

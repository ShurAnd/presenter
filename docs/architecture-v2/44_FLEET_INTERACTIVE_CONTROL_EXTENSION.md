# Пакет №14.0 — Fleet Interactive Control Extension и Explicit Intent

> Продолжение №14.1 завершено в проверенном объёме: hyperlinks/Shape identity, hotkey race fix
> и повторный static preview lifecycle:
> [45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md](45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md).
> Ниже сохранены результаты и ограничения именно №14.0.

Дата: 14 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol **4**, `.fleet` 2, `.presentatorpack` 1.
Baseline HEAD: `477ff9c73974490089ee384eeb13f2714afd4bf2`.

Статус: **технически завершён в проверенном объёме; ожидается внешнее ревью**.
Debug/Release checks и реальные Labs перечислены ниже. Физическая приёмка
отдельных устройств, реального аппаратного пульта, pixel-level visual sync и
текущего COM static preview остаётся PENDING.

## 1. Причина и результат

Protocol 4 observation сообщает уже исполненную Native позицию и не доказывает,
сколько отдельных пользовательских действий произошло. Coalescing, одновременный
ввод, повторная активация объекта и будущие triggers/media нельзя надёжно
восстановить по разнице ClickIndex.

Добавлен платформенно-независимый `InteractiveIntent` с реальными Next, Previous
и GoToSlide. Operator и назначенный Chairman используют существующие Application
Runtime, ShowRuntime, PlaybackRuntime и единственный ShowCoordinator. Второй
Runtime, Coordinator, navigation FIFO или источник состояния презентации не создан.

```text
Native Right/Left/PageDown/PageUp
  → scoped Win32 hotkey текущего Chairman slideshow
  → AgentShow bounded pending (32), IntentId + source sequence
  → авторизованная WSS session → Controller
  → session/show/SHA/epoch/participation/capability/dedup guards
  → существующий local semantic FIFO (32) → OOXML operation
  → semantic outcome → существующий per-Agent Native/Raster dispatch
  → NativeActionCompleted / PresentationStatus / observed position
```

## 2. Выбор версии Fleet

Сохранён **Fleet Protocol 4 с capability-gated extension**.

Фактический codec — JSON serde enums с `t`/`c`. Старые приложения игнорируют
неизвестные optional fields в Hello/HelloAck/Registered и AgentCapabilities, но
отклоняют неизвестный message enum variant. Поэтому новые variants нельзя
отправлять без согласования. Существующий двусторонний handshake уже предоставляет
необходимые gates:

- новый Agent получает `interactive_intent=false` от старого Controller и не
  отправляет `InteractiveIntent`;
- новый Controller не отправляет `InteractiveIntentAck` старому Agent, который
  не мог отправить согласованный intent;
- старый Agent игнорирует новые handshake fields и продолжает observation mode;
- старый Controller игнорирует новые AgentCapabilities и `input_mode` в ACK;
- HMAC остаётся привязан к версии 4; существующие wire semantics и `.fleet` не
  изменены. Искусственного `4.1` и несовместимого скрытого изменения нет.

Protocol 5 не потребовался: несовместимые variants полностью закрыты negotiation.
При будущем изменении существующих полей/семантики потребуется отдельная версия.

## 3. Wire contract

### InteractiveIntent

```json
{
  "t": "InteractiveIntent",
  "session_id": 4,
  "intent": {
    "intent_id": 91,
    "source_sequence": 3,
    "session_id": 4,
    "show_id": 21,
    "presentation_sha256": "64 lowercase hex chars",
    "authority_epoch": 8,
    "action": {"c": "next"}
  }
}
```

`action`: `{"c":"next"}`, `{"c":"previous"}` или
`{"c":"go_to_slide","slide_number":7}`. HWND, COM pointers, process handles,
локальные пути и координаты монитора в контракте отсутствуют.

AgentId и заявленная роль не входят в payload. Controller использует AgentId из
авторизованной session; inner/outer SessionId обязаны совпасть. GroupId и фактический
материал определяются активным ShowCoordinator, а не доверием произвольному payload.

### InteractiveIntentAck

```json
{
  "t": "InteractiveIntentAck",
  "session_id": 4,
  "ack": {
    "intent_id": 91,
    "source_sequence": 3,
    "show_id": 21,
    "authority_epoch": 8,
    "controller_sequence": 12,
    "target_revision": 44,
    "operation_id": 101,
    "outcome": "accepted"
  }
}
```

Outcomes: `accepted`, `rejected`, `duplicate`, `stale`, `busy`, `unsupported`,
`cancelled`, `unconfirmed`, `requires_reconciliation`. Не все внутренние стадии
стали новыми wire messages: dispatch/Applied/Observed используют существующие
PresentationCommand/PresentationStatus и semantic observations.

### Identity и ordering

| Поле | Назначение |
|---|---|
| IntentId | Identity конкретного пользовательского действия; duplicate не исполняется повторно |
| Source sequence | Монотонная последовательность explicit input конкретного Agent/authority |
| Controller sequence | Общий порядок принятых Operator/Chairman intentions в активной группе |
| Target revision | Существующая `intent_seq` версия желаемого состояния |
| OperationId | Identity исполнения semantic navigation |
| EffectId | Существующий platform/OOXML effect |
| SessionId/ShowId/SHA/AuthorityEpoch | Авторизация и актуальность показа |

Системные часы двух компьютеров и порядок физических нажатий не используются для
авторитетного ordering. Два независимо принятых Next получают два Controller
sequence, два OperationId/EffectId и два semantic outcome. Per-Agent one-in-flight
может отложить второй Native dispatch, но не объединяет действия.

## 4. Capabilities

| Capability | Значение |
|---|---|
| `interactive_intent` | Поддержка wire contract |
| `chairman_explicit_input` | Реализованный scoped input route |
| `interactive_next` / `interactive_previous` | Подтверждённый NativeAction executor |
| `interactive_go_to_slide` | Подтверждённый absolute GoTo executor |
| `chairman_control`, `chairman_ack`, `native_action`, `slide_sync` | Прежние независимые guards |

`supports_chairman_explicit_input()` требует authority ACK и реальные Next/Previous
executors. Одного enum variant недостаточно. Hyperlink/trigger/embedded-media
capabilities не добавлены и не рекламируются.

`ChairmanAuthorityAck` дополнен optional `input_mode=observation|explicit`.
Controller активирует Explicit только после фактической регистрации всех четырёх
hotkeys Agent. При ошибке/таймауте Agent подтверждает observation fallback.

## 5. Compatibility matrix

| Сценарий | Контракт и ожидаемый режим | Фактическая проверка |
|---|---|---|
| Старый Controller + старый Agent | Прежний Protocol 4 | Baseline №13.4.1 |
| Новый Controller + новый Agent | Explicit после negotiation; observation для других действий | Debug Labs PASS |
| Новый Controller + старый Agent | Observation fallback; новые variants не отправляются | Реальный mixed EXE Lab PASS, 3/3 corrections |
| Старый Controller + новый Agent | `interactive_*` от Controller=false; observation fallback | Реальный mixed EXE Lab PASS; negotiated flags=false, 3/3 corrections |
| Mixed Native/Raster | Native получает semantic action, Raster только slide | Debug Native+Raster Labs PASS |
| Частичные action capabilities | Только подтверждённые actions; остальные Unsupported | Protocol/Coordinator regressions PASS |
| Неизвестная версия | Типизированное безопасное отклонение, без reconnect loop | Существующие handshake regressions |
| Неизвестная capability | Игнорируется как optional extension | Legacy-default serde regressions |
| Malformed/oversized/unknown message | Отклонение codec, без panic | 30 protocol tests PASS |
| Несогласованный новый variant | Не отправляется production route | Двусторонние gates и mixed EXE Labs |

## 6. Lifecycle и ACK semantics

1. Received — запись авторизованной WSS session, ещё не пользовательское действие.
2. Accepted — Coordinator создал конкретную semantic operation в bounded FIFO.
3. Dispatched — существующий transport поставил команду участнику.
4. Applied — конкретный Native/COM/OOXML executor сообщил результат операции.
5. Observed — фактическая позиция конкретного участника.
6. Confirmed/Unknown/RequiresReconciliation — отдельные synchronization outcomes.

ACK не означает физическое отображение кадра. Медленный Agent не блокирует OOXML,
Operator или других Agent. Глобального barrier всех участников перед следующим
пользовательским действием нет.

Admission ACK доставляется отдельной bounded очередью 32 и не занимает
presentation/Close outbound. Потеря ACK оставляет Agent `Unconfirmed`; relative
action автоматически не повторяется.

## 7. Дедупликация и bounded state

Controller хранит не более 128 записей текущего Chairman authority. Проверяются
IntentId+fingerprint, source sequence, session/show/SHA/epoch. Duplicate Accepted
возвращает исходные Controller sequence/OperationId без второго действия. Старый
sequence — Stale; повторный sequence — Duplicate; конфликт IntentId — Rejected.

Agent хранит не более 32 pending intents, ACK history transport — 64, Controller
rate limit — 32 intents/с на session с typed Busy. Старые SessionId и поздние ACK
отклоняются. Disconnect/revoke очищает pending; replay после reconnect отсутствует.
Exactly-once при потере ACK, обрыве и перезапуске процесса не обещается.

Сохранённые лимиты: local FIFO 32, Native global 32, per-Agent 4 и один in-flight,
OOXML operations 32, OOXML outbound 256=222+34, navigation history 64, одна
same-click correction и один deferred observation slot.

## 8. Реальный Windows Chairman input

Использован существующий поток PowerPoint Esc hook и Win32 `RegisterHotKey`, а не
`WH_KEYBOARD_LL`. Документация Microsoft:
[RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey),
[UnregisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-unregisterhotkey).

- Только Right, Left, PageDown, PageUp и `MOD_NOREPEAT`.
- Регистрация активна только при foreground HWND/ROOT и PID текущего управляемого
  Native slideshow. Чужой PowerPoint, редактор, прежний HWND и другие приложения
  не перехватываются.
- WM_HOTKEY формирует intent; самостоятельный PowerPoint Next/Previous для того же
  нажатия не выполняется. Второй COM action до Controller отсутствует.
- Close/revoke/shutdown снимают регистрации через `UnregisterHotKey`; Lab проверяет
  финальный `mask=0`.
- Если hotkeys недоступны, authority получает Observation mode. Неперехваченные
  действия также сохраняют observation fallback.
- При offline уже перехваченная клавиша не превращается в локальный Native action;
  GUI показывает недоступность управления. Capture освобождается при Close или
  явном revoke.

Программный `keybd_event` в фактическое PowerPoint `screenClass` используется Lab.
Физический аппаратный презентационный пульт остаётся отдельной приёмкой PENDING.

## 9. Navigation, animations и anti-echo

Explicit Chairman входит в тот же local FIFO как `ChairmanExplicit`. Его outcome
использует обычный Native/Raster dispatch, включая операцию исходному Chairman:
исходного локального действия не было. Observation correction остаётся отдельным
`Chairman` source без второго пользовательского intent/history.

Сохранены AnimationStarted/AnimationCompleted/PreviousStep/SlideChanged/Held/
EndOfShow/Unconfirmed. AnimationCompleted не вызывает blind Native Next; Raster не
получает animation steps; raw ClickIndex не присваивается OOXML step.

Cross-slide observation с ClickIndex>0 теперь даёт подтверждённый absolute GoTo
оператору, одновременно публикуя VisualPhaseUnknown/RequiresReconciliation. Точный
step не выдумывается, серия предполагаемых Next не выполняется, исходный Chairman
не получает обратный reset; другим участникам передаётся только absolute slide.

## 10. Authority, reconnect, recovery и Close

Explicit intents принимаются только для авторизованного участника текущего показа,
назначенного Chairman с актуальными SessionId, ShowId, SHA-256, AuthorityEpoch,
Explicit input mode и action capability. Обычный Agent не получает право навигации.
Chairman не получает Close, смену материала, настройки, запуск процессов или
административные права.

Offline отзывает authority и отменяет pending. Operator продолжает управление.
Reconnect повторно согласует capabilities и восстанавливает текущий material/slide
через существующий Recovery/Restore, но не восстанавливает старое право. Для
продолжения explicit управления требуется новый authority lifecycle и ACK.

Close/material change/Agent OFF/Role Switch/shutdown сохраняют приоритет. Старый
intent не открывает показ повторно. ACK queue не занимает критический OOXML reserve
или presentation Close queue.

## 11. Будущие интерактивные действия

`InteractiveAction` — типизированный extension point. Для нового действия №14.1+
нужны одновременно: отдельная capability, neutral identity, Controller authorization,
существующий Coordinator lifecycle, реальный executor и observations. Общий флаг
`InteractiveSupported` не используется.

- Slide/Shape identity: Material SHA + устойчивый slide identity + подтверждённый
  Shape.Id; экранные координаты не являются сетевой identity.
- InternalSlideLink/RelativeSlideAction/ActivateHyperlink/ActivateShape добавляются
  как typed actions после Shape parser и hit-testing в №14.1.
- Trigger identity привязывается к material/slide/shape/trigger. Повторная осознанная
  активация получает новый IntentId; duplicate delivery — нет.
- Embedded media actions адресуют конкретный media object и различают Play/Pause/
  Resume/Seek/Stop, state/position/duration. Standalone video engine не изменён.
- Будущие OOXML/Android/Linux Agent переиспользуют wire contract через свои input и
  executor adapters; платформенные handles в protocol не добавляются.

## 12. GUI и диагностика

Controller layout сохранён. Agent получил только компактный статус Chairman:
observation/preparing/explicit/unavailable, число pending intents и публичный
последний результат. Operator navigation не отключается.

Application API 1 optional fields: `source`, `source_agent_id`, `intent_id`,
`source_sequence`, `controller_sequence`, `target_revision`. Журналы различают
received/accepted/admission, operation/effect, Native ACK/observed, duplicate/stale,
rate Busy, timeout и recovery. Произвольные клавиши, credentials и секреты не
журналируются.

## 13. Выполненные проверки

Baseline HEAD совпал. Существующие backups/review artifacts сохранены. Полный
`cargo test`, Clippy, audit, полный Fleet Lab и Vinteo smoke не запускались.

| Проверка | Результат |
|---|---|
| Baseline workspace all-targets | PASS |
| Baseline protocol / Coordinator / Agent navigation / OOXML | 28 / 221 / 24 / 16 PASS |
| Baseline Application / API / Role Switch | PASS; API 40/40 |
| Финальные cargo check/workspace/all-targets/features | PASS |
| Protocol serde/legacy/malformed/oversized/capabilities | 30/30 PASS |
| ShowCoordinator | 224/224 PASS |
| Agent navigation + explicit lifecycle | 26/26 PASS |
| Input window identity policy | 7/7 PASS |
| OOXML Host | 16/16 PASS |
| Реальный WSS intent + ACK + rate Busy | PASS |
| Frontend typecheck/store/preview/OOXML/build | PASS |
| Debug Application / API | PASS; API 40/40 |
| Debug Tauri/Agent/Role Switch/WebView2 | Shell/executor/production/Agent production/lifecycle/stage/Role Switch/WebView2 PASS |
| Mixed baseline/new EXE Compatibility Labs | Обе комбинации PASS; observation fallback 3/3 corrections |
| Debug Explicit alternating Native+Raster | 3/3 inputs PASS, corrections=0 |
| Debug Explicit animation | Appear 1→2→3→slide 2 PASS |
| Debug Explicit burst | 2 Next, 2 outcomes, slide 3, coalesced=false |
| Debug Operator+Chairman concurrent | 2 independent outcomes, slide 3 |
| Debug recovery | Native restart + RestoreDevice slide 3 + новый Explicit Chairman/Next PASS; mixed Raster RestoreAll PENDING |
| UI symbol scan / `git diff --check` | PASS |
| Debug PDF / Image / 10s Video | PASS |
| Release build `-SkipTests` | PASS, 543,7 с |
| Release Application / API / Tauri / Agent / Role Switch / WebView2 | PASS; API 38/38 |
| Release observation + Explicit alternating/animation/burst/concurrent | Все 5 Labs PASS |
| Release Native recovery + новый Explicit Chairman | PASS; RestoreDevice 828 мс; stale replay=false |
| Release PDF / Image / 10s Video / OOXML Role Switch | PASS |
| Static PPTX COM preview | PENDING: текущий и baseline EXE воспроизводят одинаковый Open timeout; regression №14.0 не подтверждён |

Промежуточные FAIL сохранены: неверный трёхслайдовый fixture для пятислайдового
сценария, отсутствие новых capabilities в Start participant, ранний Native stop во
время assignment, а также известный same-host Raster RestoreAll paint. Все повторы
и неснятые ограничения перечислены в review evidence.

## 14. Метрики

Все времена — application observed conditions на одном Windows host, не pixel
visual latency. Сетевой ACK не приравнивается к физической задержке.

| Метрика | Фактическое значение Debug |
|---|---:|
| Chairman assignment в Explicit Labs | 122–172 мс |
| Alternating physical input → OOXML/group condition | 1019–1216 мс, включая runner focus/poll |
| Animation Chairman input → condition | 661 / 712 мс |
| Burst OOXML outcomes | 51 / 99 мс |
| Concurrent Operator / Chairman OOXML outcomes | 26 / 61 мс |
| Пример Controller receipt → Accepted | 190–215 мкс |
| Chairman queued → Controller receipt | 3 / 4 / 5 мс (один host, 3 alternating samples) |
| Accepted → OOXML outcome | 86 / 42 / 71 мс для тех же samples |
| Accepted → Native observed | 148 мс (первый sample); ACK не является pixel latency |
| WSS handshake / capability projection / full connect | 15 / 13 / 38 мс (один Agent sample) |
| Native restart → RestoreDevice slide 3 | 1388 мс; повторный mixed attempt 1691 мс |
| Новый Chairman после recovery | Explicit Next slide 4; stale replay=false |
| Accepted/rejected в финальных alternating/animation/burst/concurrent | 8 accepted; rejected=0 |
| Duplicate/stale/Unconfirmed в финальных Explicit Labs | 0 / 0 / 0 |
| Максимальный наблюденный Agent pending | 1; synthetic overflow/limits проверены отдельно |
| Observation corrections в Explicit Labs | 0 |
| Пределы Agent pending/dedup/rate | 32 / 128 / 32 за с |
| InteractiveIntent JSON bytes, Next/Previous/GoTo | 245 / 249 / 269 bytes (фактический `encode`) |
| Baseline Release EXE | 106619392 bytes; SHA-256 `9f380f0f9868c31b7388da3da59fd60e2735e76288d2556bf03fc41d27d503a1` |
| Финальный Release EXE | 106907136 bytes; SHA-256 `7035be057dc9517f06e5bb0aaa681cd94d51d324451dbdf0a6ca988b08aa2568` |
| Release Chairman assignment | 121–221 мс |
| Release alternating input → OOXML/group | 608–861 мс |
| Release animation Chairman input | 610 / 711 мс |
| Release burst outcomes | 32 / 87 мс |
| Release concurrent Operator/Chairman outcomes | 80 / 84 мс |
| Release Native RestoreDevice | 828 мс |
| Release PDF Open / Next / GoTo / Close | 322 / 273 / 221 / 70 мс |
| Release PDF process tree | RAM last/max 432,9/442,6 MiB; CPU max 219,45% одного core; 8 samples |

Handshake и latency values являются одиночными/малыми one-host samples, не percentile
SLA. CPU/RAM фиксируются отдельным Release process-tree sample. Сравнение visual
latency observation/explicit не заявлено.

## 15. Known limitations и PENDING

- Два отдельных физических Native Agent, реальный аппаратный пульт, несколько
  мониторов/DPI, длительный soak и pixel-level visual sync — PENDING.
- Сложные animations/automatic groups/Previous остаются Partial/Unknown. Одинаковые
  slide/click не доказывают одинаковую визуальную фазу.
- Same-host occluded Raster RestoreAll paint — PENDING; отдельный Native
  RestoreDevice и Explicit recovery проверены независимо.
- Static PPTX COM preview на данном Office state — PENDING: текущий и baseline EXE
  имеют одинаковый Open timeout. PDF/Image/Video и OOXML lifecycle при этом PASS.
- Hyperlinks, Shape parser, triggers и embedded media production не реализованы.
- Полный Fleet Lab, Vinteo smoke, Clippy/audit и полный cargo test не запускались.
- Два FAIL короткого standalone video из №13.4.1 сохранены для №14.3/№15; крупное
  исправление не начиналось. Production Drag & Drop не изменён.

## 16. Handoff №14.1 — hyperlinks и Shape identity

1. Начать с Material SHA + slide identity + реального Shape.Id parser; не создавать
   фиктивный глобальный ShapeId и не использовать координаты как identity.
2. Добавить typed `ActivateHyperlink`/slide-target action и отдельные capabilities
   для wire, Operator/Chairman input route и конкретного OOXML/Native executor.
3. Включить действие в существующий `InteractiveIntent` admission/dedup/order,
   AuthorityEpoch и anti-echo. Не создавать отдельный hyperlink FIFO или Runtime.
4. OOXML hit-testing должен формировать trusted interaction observation с полной
   identity; Controller не должен принимать произвольный ShapeId без подтверждения.
5. InternalSlideLink/RelativeSlideAction должны использовать absolute/semantic
   lifecycle без серии предполагаемых Next и без пересоздания OOXML Player.
6. Native observation остаётся fallback и проверкой результата; explicit input и
   observation не исполняют одно нажатие независимо дважды.
7. Unsupported external links сохраняют security policy; capabilities публикуются
   только после executor/corpus/physical checks.
8. Ранее подготовленное задание №14.1 нужно дополнить этим Fleet contract,
   IntentId/source sequence/Controller ordering, dedup/reconnect rules и mixed-version
   observation fallback. Triggers/media/OOXML Agent/Android/Linux не начинать.

Итоговый HEAD, commit, Release SHA-256, diff/ZIP hashes и MANIFEST фиксируются в
финальном review package.

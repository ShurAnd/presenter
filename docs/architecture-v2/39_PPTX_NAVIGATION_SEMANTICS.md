# Пакет №13.1 — Семантическая навигация OOXML и Native PowerPoint

Дата: 13 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `aae7bfd2c00f919d8d4fa6af1e1d152c000a2320`.

Статус: **технически реализовано в проверенном объёме; ожидается внешнее ревью**.
Быстрые серии, reconnect/restore animation state и Chairman handoff относятся к
№13.2–13.4 и здесь не реализуются. Физическая смешанная Native+Raster группа,
попиксельное сравнение и длительная нагрузка остаются PENDING.

## 1. Результат

- Добавлен нейтральный `NavigationOutcome`: `AnimationStarted`,
  `AnimationCompleted`, `SlideChanged`, `PreviousStep`, `Held`, `EndOfShow`,
  `Unsupported`, `Failed`, `Cancelled`, `Unconfirmed`.
- Trusted OOXML observation передаёт before/after slide, step, step count,
  animation running и монотонное `execution_ms`. Неизвестные значения отсутствуют,
  а не заменяются нулём.
- Каждый локальный Next/Previous/GoTo получает один intent OperationId и один
  EffectId. Они связаны в единственном `ShowCoordinator` с group/material/
  EngineGeneration/AuthorityEpoch. Duplicate terminal callback не повторяет
  NativeAction.
- OOXML group navigation использует **local-first**: сначала фактический
  semantic outcome оператора, затем сопоставленное действие Native/Raster.
  Неготовый или offline Agent не отклоняет действие оператора.
- `AnimationCompleted` не порождает Native Next. Это закрывает преждевременный
  переход на следующий слайд и случаи, когда Native завершил эффект раньше или
  позже OOXML.
- Raster получает только фактический `SlideChanged`/absolute GoTo, не animation
  start/completion.
- API snapshot содержит read-only `last_navigation` с identity, before/after,
  outcome, числом Native actions и честным synchronization status.
- Close при полном normal+critical backlog принимается через отдельный bounded
  Close intent. Повторные Close используют одну физическую операцию и завершают
  каждый принятый EffectId. Уже выданные frontend navigation operations
  отбрасываются при Close. Stale Playing не восстанавливает Closed generation.

Protocol 4, форматы, единый Application/Playback/Show Runtime, React authority и
vendored OOXML revision не изменены. Второй ShowCoordinator или JS Fleet queue
не создавался.

## 2. Production route до и после

До №13.1:

```text
React/API Next
  → Application Runtime ShowCommand::Next
  → ShowRuntime / ShowCoordinator
  → заранее вычисленный GoToClick/GoToSlide по Native telemetry
  → Fleet Agent
  → PlaybackRuntime LocalStep → OoxmlHost → JS adapter → viewer
```

Такой порядок предполагал результат до фактического OOXML действия. Во время
завершения последней анимации абсолютный следующий click мог оказаться неверным,
а blind Native Next после естественного завершения эффекта менял слайд.

После №13.1 для активного `ooxml-powerpoint`:

```text
React/API Next/Previous/GoTo
  → Application Runtime
  → ShowCoordinator.begin_local_navigation(OperationId, EffectId, identity)
  → PlaybackRuntime LocalStep(EffectId)
  → OoxmlHost bounded operation → JS adapter → vendored viewer
  → OoxmlPlayerObservation(semantic before/after/outcome)
  → OoxmlHost operation/identity guard
  → Application Runtime / ShowCoordinator.complete_local_navigation
       ├─ AnimationStarted  → один NativeAction Next готовым Native Agent
       ├─ AnimationCompleted→ без нового Native действия
       ├─ PreviousStep      → один NativeAction Previous (Partial)
       ├─ SlideChanged      → absolute Native slide и Raster slide
       └─ Held/EndOfShow    → без Fleet navigation
  → existing NativeActionCompleted / PresentationStatus / observations
  → PlaybackSnapshot.last_navigation
```

Standalone OOXML выполняет тот же LocalStep и observation lifecycle, но не имеет
Fleet участников. Для PDF/Image/Video и diagnostic Native PowerPoint сохранён
прежний маршрут.

## 3. Фактическая OOXML animation state

`observed_step` — число **запущенных групп tracked animation controller** на
текущем слайде. Это не число завершённых групп и не PowerPoint ClickIndex.
`step_count` — точное число групп этой модели, если vendored viewer смог его
вычислить; иначе поле отсутствует.

- On Click группа увеличивает step при запуске, а не при завершении.
- Slide-entry automatic, With Previous и After Previous проходят тот же proxy,
  но не превращаются в дополнительный пользовательский click. Автоматическая
  цепочка может входить в одну tracked group.
- `animationRunning=true` означает активную фазу по `getPresentationState()`:
  CSS `getAnimations()` для анимируемых элементов, а для групп без CSS —
  существующее временное окно движка. Это не доказательство визуальной фазы на
  другом компьютере.
- Досрочный Next использует upstream seek: active group завершается,
  `animationRunning` становится false, slide не меняется, step обычно остаётся
  тем же. Поэтому одинаковый click/step не означает `Held`.
- Сохранён patch `advanceMainSequence`: последняя активная группа завершается до
  slide transition. Сохранён proxy автоматических групп. Версия vendored OOXML
  не менялась.
- Previous использует tracked retreat и возвращает `PreviousStep`; сложные
  накопленные transforms/masks/media/triggers имеют Partial support.

Проверенные реальные WebView2 traces:

```text
long-animation: 1/0 running=false
  → AnimationStarted  1/1 running=true
  → AnimationCompleted 1/1 running=false
  → SlideChanged      2/0 running=false

auto-text: автоматическая группа уже запущена
  → AnimationCompleted 1/1 running=false
  → SlideChanged      2/0 running=false
```

## 4. Фактическая Native PowerPoint navigation

Native Agent по-прежнему исполняет `SlideShowView.Next/Previous/GotoSlide/
GotoClick`. `NativeActionCompleted.executed` означает только результат COM route,
а не доказанную визуальную фазу. `GetClickIndex/GetClickCount` и Pos/Click
остаются доступными observations; отрицательные служебные MsoClickState не
выдаются за обычный step.

Выполнены настоящие Microsoft PowerPoint COM diagnostics, не recording adapter:

| Сценарий | Фактический результат | Статус |
|---|---|---|
| Базовый `stage12_three_slides` | Ready, GoTo 2, Previous 1, GoTo 3, Close | PASS |
| Slide 1, одна длительная группа; Next | ClickIndex 1 на slide 1, NativeActionCompleted | PASS execution/observation |
| Next сразу во время последней активной группы | NativeActionCompleted без Pos(2), без нового ClickIndex | PASS: остаётся slide 1 |
| Следующий отдельный Next | Pos(2) | PASS |
| Next после 4,5 с естественного завершения | Pos(2) | PASS: подтверждает опасность blind Next |
| Automatic text: Next во время automatic | Click/Pos остаются slide 1 | PASS |
| Следующий Next после automatic | Pos(2) | PASS |
| Previous со slide 2 | Pos(1) | PASS для этого сценария |

Первая попытка long-animation остановилась на Ready timeout из-за требования
ненулевого slideshow HWND; это зафиксированный промежуточный FAIL. Повтор с
принятием COM Ready и последующими фактическими Pos/Click прошёл. Базовый native
lifecycle прошёл с валидным HWND. Визуальная попиксельная эквивалентность этими
проверками не доказана.

Полное поведение Previous во всех типах эффектов, With/After Previous на всём
corpus, автоматические цепочки, сложный Previous и несколько физических Agent
остаются PENDING. Расширение Fleet contract не потребовалось для принятой
стратегии: Protocol 4 сохраняет существующие NativeAction и PresentationStatus.

## 5. Semantic outcome и сопоставление действий

| OOXML outcome | Native PowerPoint | Raster | Статус подтверждения |
|---|---|---|---|
| AnimationStarted | Один NativeAction Next готовым capable Agent | Ничего | Slide/click observation в доступном объёме |
| AnimationCompleted | Нет нового действия | Ничего | Не выдавать за полную синхронизацию фазы |
| SlideChanged | Absolute target slide; GoToClick(0) при animation capability, иначе GoToSlide | Target slide | SlideObserved после фактического статуса |
| PreviousStep | Один NativeAction Previous | Ничего | Partial; visual phase может быть Unknown |
| Held | Нет действия | Нет действия | Состояние не изменилось |
| EndOfShow | Нет действия и нет автоматического Close | Нет действия | Показ остаётся открытым |
| Unsupported/Failed/Cancelled/Unconfirmed | Нет нового действия | Нет нового действия | Явный failed/unconfirmed |
| Absolute GoTo | Отдельный absolute intent после фактического local outcome | Тот же target slide | Pending старых intents не переиспользуется |

`AnimationCompleted` намеренно не превращается в Native Next: если Native ещё
играет эффект, он завершится естественно; если уже завершил, Next запустил бы
следующую группу или сменил слайд. Точное ускорение Native до завершения текущего
эффекта Protocol 4/COM observation не подтверждает и не требуется для базовой
корректности.

## 6. Identity, authority и synchronization status

Перед LocalStep Runtime создаёт запись с OperationId, EffectId, action,
EngineGeneration, deadline и before state. Host дополнительно проверяет player,
MaterialId/SHA, GroupId, AuthorityEpoch и claimed operation. Coordinator принимает
outcome один раз и только для активной generation/group/material/epoch.

NativeAction получает собственный operation id и ссылку на исходный navigation
intent. Обычный пользовательский NativeAction не наследует эту ссылку. Telemetry
не создаёт новый intent и не вызывает повторную навигацию. NativeActionCompleted
старого show/session/operation отклоняется существующими guards.

`last_navigation.synchronization` различает:

- `pending`, `action_sent`;
- `slide_observed`, `animation_step_observed` — только доступное Pos/Click;
- `visual_phase_unknown` — например, ClickIndex не изменился после NativeAction;
- `not_required`, `unconfirmed`, `failed`.

Одинаковый slide или click не публикуется как полная визуальная синхронизация.
Close удаляет устаревшие normal state/semantic observations generation, сохраняя
обязательные terminal EffectResult. Runtime generation/phase guard дополнительно
не принимает Active после Closing/Idle/Failed/Unconfirmed той же generation.

## 7. Close и frontend cancellation

Outbound остаётся строго ограничен 256, normal — 222, critical reserve — 34.
Отдельный bounded Close intent хранит не более 32 cancellation ids и 32 waiters,
одну физическую Close operation и terminal observation/results. Его записи
продвигаются в critical FIFO только при свободной ёмкости, без busy loop и без
потери уже принятых terminal results.

Повторный Close активной generation добавляет только waiter EffectId. Close
Completed завершает каждого waiter ровно один раз после подтверждённого Closed.
До доставки результатов прежнего Close конфликтующий Close другой generation не
создаёт второй ресурсный lifecycle.

Frontend batch сначала находит Close и закрывает adapter, не исполняя ранее
claimed Next/Previous/GoTo этого generation. Отменённые операции получают terminal
только из Rust Close intent. Promise загрузки всегда имеет rejection handler;
Close during Open не оставляет позднюю навигацию.

## 8. Базовые задержки

Все значения — monotonic intervals внутри одного процесса/машины. Instant разных
компьютеров не сравнивается. Network ACK не смешивается с визуальной задержкой.

| Сценарий | OOXML execution | Input → terminal outcome | Native/COM observation |
|---|---:|---:|---:|
| Debug standalone long: start / complete / slide | 9 / 1 / 6 мс | 121 / 71 / 121 мс | — |
| Debug group+reload long: start / complete / slide | 6 / 0 / 6 мс | 71 / 70 / 122 мс | — |
| Debug auto: complete / slide | 4 / 10 мс | 71 / 121 мс | — |
| Real Native long: first Next | — | — | NativeActionCompleted 544 мс |
| Real Native long: active completion | — | — | NativeActionCompleted 349 мс |
| Real Native long: Previous | — | — | NativeActionCompleted 114 мс |
| Повтор natural completion | — | — | первый NativeActionCompleted 148 мс |

Это baseline для №13.2, а не оптимизация. Время Fleet NativeActionCompleted и
доступного Agent observation на отдельном Lab Agent остаётся PENDING: физическая
WSS-цепочка с независимым профилем в этом пакете не запускалась.

## 9. Navigation corpus

Execution PASS означает реальный Open/navigation/observation/Close. Визуальная
эквивалентность не засчитывается по индексам.

| № | Сценарий / fixture | OOXML outcome | Native action / observed result | Ограничения / visual |
|---|---|---|---|---|
| 1 | Без анимаций, many-slides | SlideChanged | Absolute slide | Execution PASS; visual PENDING |
| 2 | Одна Appear, effects-corpus | AnimationStarted | Native Next; observed PENDING | Execution PASS; visual PENDING |
| 3 | Три Appear, wheel-transparent-table | Started по группам | По одному Next на started | Execution PASS; visual PENDING |
| 4 | Длительная Fade, long-animation | Started | Native Next; Click 1 | Real Native execution PASS |
| 5 | Последняя длительная группа | Completed без slide, затем SlideChanged | Без action на completed; отдельный Next → slide 2 | Real OOXML+Native PASS |
| 6 | Automatic text | Completed без slide | Без blind Next; slide 1 | Real OOXML+Native PASS |
| 7 | Automatic chain | Tracked automatic groups | Нет дополнительного click на auto | Execution PASS; visual PENDING |
| 8 | With Previous, auto-chain | В составе tracked group | Нет отдельного click | Execution/PARTIAL |
| 9 | After Previous, auto-chain | В составе tracked group | Нет отдельного click | Execution/PARTIAL |
| 10 | Fly, effects-corpus | Started/PreviousStep по шагам | Next/Previous по outcome | Execution PASS; fidelity PENDING |
| 11 | Wipe, effects-corpus | Started/PreviousStep | Next/Previous | Execution PASS; fidelity PENDING |
| 12 | Spin, effects-corpus | Started/PreviousStep | Next/Previous | Execution PASS; fidelity PENDING |
| 13 | Wheel, wheel-transparent-table | Started/PreviousStep | Next/Previous | Execution PASS; fidelity PENDING |
| 14 | Motion Path, effects-corpus | Started/PreviousStep | Next/Previous | Execution/PARTIAL |
| 15 | Previous | PreviousStep или Held | Previous только на PreviousStep | Unit+execution PASS; complex PENDING |
| 16 | GoToSlide | SlideChanged/Held с absolute identity | Absolute target | Unit+execution PASS |
| 17 | Последний слайд, long-animation-last | EndOfShow/Held | Нет Close и нет лишнего Next | Execution PASS |
| 18 | Native+Raster одной группы | Started/Completed не двигают Raster; SlideChanged двигает оба | Coordinator regression PASS | Физическая группа PENDING |

Дополнительно execution PASS: transitions-animations, animation-after-effect,
animation-builds-color, fidelity-showcase, smartart-chart-table-mix. Group+reload,
close during Open 105-slide deck и OOXML Controller→Agent role switch PASS.

## 10. Обязательные регрессии

- 16/16 `ooxml::tests`: full navigation queue, full normal+critical Close,
  каждый cancellation/terminal, repeated Close, stale Closed identity, Runtime
  Busy, сохранение terminal results и удаление stale Playing.
- 6/6 semantic `presentator-application`: last animation, mixed Native/Raster,
  Held/EndOfShow/Previous/unavailable Agent, stale Playing, Native same-click
  visual unknown, stale generation/epoch/cancel, absolute GoTo и duplicate.
- Реальные OOXML long/auto probes проверяют semantic variants, быстрые команды
  базово, Previous, GoTo и отсутствие произвольного Close на последнем слайде.
- Три реальных Native diagnostics и штатный native lifecycle PASS.
- Полный `cargo test`, Clippy и audit не запускались. Подробных логов 95 failures
  из №12.1 в сохранённых evidence нет; по одной сводке нельзя честно отнести их к
  navigation. Несвязанные модули не исправлялись.

## 11. Known unsupported behavior и PENDING

- Быстрые серии Next/Previous имеют только базовые FIFO/identity проверки; нет
  полноценной корреляции нескольких pending intents, backpressure и per-Agent
  progress из №13.2.
- Точная animation phase после reconnect/reload/Restore и Chairman handoff не
  восстанавливается; это №13.3–13.4.
- Previous complex transforms/masks/media/triggers — Partial. Внутренние links,
  triggers и embedded media не расширялись и относятся к №14.
- Физический Controller + отдельный Lab Agent, несколько Agent, сетевые delays,
  DPI 125/150%, несколько мониторов, длительный soak и попиксельная визуальная
  эквивалентность остаются PENDING.
- Нет доказательства одинаковой визуальной фазы при одинаковых slide/click.
  `visual_phase_unknown` используется вместо ложного confirmed status.
- Release runner `scripts/test_ooxml_player.ps1` имеет известный из №12.1 timeout;
  прямые `--embedded-player-probe` используются как подтверждённый маршрут и не
  выдают неисправный runner за PASS.

## 12. Handoff №13.2

Следующий подпакет должен работать поверх одного intent OperationId/EffectId и
не возвращаться к blind Native Next:

1. Сохранять bounded FIFO быстрых Next/Previous и correlation одновременно
   pending intents, не коалесцируя semantic completion в absolute click.
2. Вести per-Agent accepted/sent/NativeActionCompleted/Pos/Click progress и
   отдельный visual unknown; не ждать всех Agent перед действием оператора.
3. Добавить backpressure и политику медленного Agent без блокировки Controller;
   offline Agent не должен накапливать неограниченные intents.
4. Обрабатывать out-of-order observations по intent/session/show/generation/
   epoch; запрещать позднее переключение назад и повторные действия.
5. Измерять и корректировать подтверждённое отставание на один step, различая
   active completion, natural completion и automatic groups.
6. Дедуплицировать повторные callbacks и исключить telemetry→command feedback.
7. Коррекцию выполнять только по подтверждённому расхождению, не по совпадающему
   click index; Raster исправлять исключительно по slide.
8. Повторить baseline timing на реальном Lab Agent и сравнить локальные monotonic
   intervals каждого процесса отдельно.

Reconnect/restore animation state и Chairman handoff остаются №13.3–13.4.


## 13. Сборка и Release evidence

Выполнено для финального кода:

- `cargo check --locked`, `cargo check --locked --workspace`,
  `cargo check --locked --workspace --all-targets`;
- feature checks `custom-protocol` и `stage761-test-driver`;
- frontend `npm ci`, typecheck, selftest store/preview/ooxml, production build;
- `python scripts/scan_ui_symbols.py`, `git diff --check`;
- 16/16 OOXML Host tests и 6/6 semantic Application tests;
- Debug Application probe, API 40/40, Debug/Release Agent production/lifecycle/stage,
  Tauri shell/executor, Role Switch и WebView2;
- Debug/Release real OOXML long/automatic semantic lifecycle, close during Open,
  group+reload и Controller→Agent;
- Release Application probe и Application API 38/38;
- `scripts/build_release.ps1 -SkipTests` — финальный штатный Release build PASS.

Release EXE: `target/release/presentator.exe`, **107 982 336 байт**, SHA-256:
`79fd2566020b39b3166b28c10a20069f01f6becd30b708ce1ddde49aade1c81c`.

Первый Release process был остановлен внешним 300-секундным timeout на линковке и
не засчитан; повторная сборка и последующая финальная пересборка после trusted
semantic validation завершились успешно. Прямой `--tauri-production-probe` с явным
Controller profile подтвердил React/API/runtime readiness.

# №14.4.5 — PSE Agent & Engine Selection

Дата: 17 декабря 2026. Ветка `v3.2`; baseline `d15ff7a828881887af1233a6012267eec61c3efd`.
Fleet Protocol **4**, Application API **1**, форматы профилей и пакетов сохранены.

## 1. Архитектура общего PSE

Agent получил третий PPTX-режим `DisplayMode::Pse`, не заменяя Native и Raster.
`frontend/src/players/ooxml/OoxmlPlayer.tsx` используется и Operator, и Agent: общие
`OoxmlAdapter`, navigation/interactions/media lifecycle и pinned `pptx-vanilla-viewer`
не копируются. Параметр transport отделяет Application API Operator от Agent API;
`controls=false` убирает панели Operator. Agent WebView2 использует fullscreen stage,
`cursor:none`, выбранный `Config.monitor`, существующий Agent Runtime и нативный stage lifecycle.

`src/ui/agent/pse.rs` — lifecycle/identity bridge, а не второй renderer. Он содержит:

- bounded operation/event/activation queues;
- attach/pending/detach/observe с RuntimeInstanceId, material/show/session/generation guards;
- чтение PPTX только из локального cache path с повторной SHA-256 проверкой и ZIP guard;
- typed Next/Previous/GoTo/trigger/media operations;
- semantic position и media readback;
- запрет нового Open до фактического `Closed` прежнего lease.

PSE Open публикуется frontend только после resolve/pin локального материала и создания lease.
Во время PSE нативный фон скрывается, а старый window guard не минимизирует WebView. После
Close stage восстанавливает фон; повторный Open и смена материала не требуют перезапуска.

## 2. Выбор движка

Agent Settings получил «Движок PPTX»: Microsoft PowerPoint (Native), Presentator (PSE),
Статический показ (Raster). `AgentSettings.pptx_display_mode` сохраняется через существующий
atomic profile writer. Старые профили по умолчанию Native. Изменение применяется к следующему
PPTX и не перезапускает активный player.

Operator получил режимы «По настройкам агентов», принудительно Native/PSE/Raster. Resolver:

1. explicit scoped choice существующего Start plan;
2. глобальный forced mode Operator;
3. `AgentHello.preferred_display_mode`;
4. Native default для старых профилей.

Forced mode фиксируется в `ParticipantSeed` при создании показа и не перезаписывает профиль
Agent. Изменение во время активного показа действует на следующий Start. Compact list и
`AgentNavigationDto` публикуют выбранный/фактический Native/PSE/Raster. Capability/readiness
проверяются до Start. Для forced mode неподдерживаемый движок или отсутствие готового PPTX —
явная ошибка; скрытого fallback нет. Native/PSE синхронизируют исходный PPTX, Raster — прежние PNG.

## 3. Fleet и semantic synchronization

Protocol 4 расширен только совместимыми полями/variant с defaults: `AgentCapabilities.pse`,
Agent preference, PSE semantic telemetry, optional `Open.display_mode` и `PseGoTo`.
`PseGoTo` переносит semantic step, не выдавая его за PowerPoint ClickIndex.

Существующие `ShowCoordinator`, `ShowRuntime`, Fleet dispatcher, accepted-only FIFO, anti-echo,
authority/session/generation guards и Close priority используются без второго Runtime или
транспорта. NativeAction для PSE вызывает typed viewer operation; PowerPoint ClickIndex и
PSE→COM mapping к PSE не применяются. PSE ACK принимается по совпадающему semantic after-state;
success снимает прежние recovery flags только у актуального intent.

Capability helpers различают режим участника. PSE navigation, animations, embedded media и
Chairman не требуют `PowerPoint=Detected`. PSE participant сохраняет движок при назначении
Chairman и проходит authority issue/ACK/validation без Native transition. Operator сохраняет
собственные права. `VisualPhaseUnknown` не разрешает blind Next; Previous=0 и last-step guards
сохранены. Trigger с неизменным step не отбрасывается как уже достигнутая навигационная цель.

## 4. Часы Agent

Первопричина мерцания по исходникам и воспроизведению: каждое изменение текста вызывало
инвалидацию и прямую последовательность FillRect → StretchDIBits → DrawText на видимом HDC.
Кроме того, overlay-only update пересоздавал RGBA→BGRA копию исходного кадра.

`native_stage.rs` теперь рисует тот же кадр в compatible offscreen bitmap и выполняет один
`BitBlt`; `WM_ERASEBKGND` остаётся подавленным. Overlay-only update сохраняет исходный кадр.
Окно и фоновая текстура не пересоздаются при смене текста. Scene ACK перенесён после stage poll
и ждёт фактически нарисованный `frame_id`, поэтому подтверждение не опережает WM_PAINT.

Обычные часы используют 24-часовой `HH:mm`; текст вычисляется заново, но unchanged overlay не
вызывает redraw. Таймер сохраняет `HH:mm:ss`. Курсор на демонстрационных поверхностях скрыт.

## 5. Адресные проверки

### Автоматические

| Проверка | Результат |
|---|---|
| `cargo check --locked --workspace --all-targets` | PASS после рабочих изменений; существующие warnings сохранены |
| Coordinator multi-Agent | **46 PASS**, включая PSE ACK, Previous boundary/recovery, forced priority, trigger и полный Chairman ACK lifecycle |
| Coordinator animations | **25 PASS** |
| Coordinator Chairman/recovery | **45 PASS**; устаревшее media assertion заменено на действующий `operator_rights_preserved` |
| Fleet protocol tests | **22 PASS**, включая PSE без PowerPoint и отсутствие расширения Native Chairman capability |
| Agent bridge Close/reopen + stale player | **2 PASS** |
| Agent lifecycle | **38 PASS** |
| Frontend typecheck | PASS |
| OOXML selftest | PASS, semantic/resource/attach retry guards |
| SnapshotStore selftest | PASS |
| Preview resource selftest | PASS |
| `--application-api-probe` | **40 scenarios PASS** |
| Agent production/lifecycle probes | PASS |
| `--agent-stage-probe` | PASS: `wm_paint=confirmed`, `cursor_hidden=true`, HWND released |
| `git diff --check` | PASS |

Полный `cargo test`, Clippy, audit, полный Fleet Lab и R0–R5 не запускались по ограничениям пакета.

### Реальный Debug runtime, исходная PPTX `b9462878…c585`

| Сценарий | Результат/evidence |
|---|---|
| PSE + Raster, слайды 5–7 | PASS: OnClick, automatic groups/completion, Previous, semantic ACK, `queue=0`, `reconciliation=false`; Close 175 мс. `target/fix1445-evidence/pse-final-debug/` |
| PSE-only, слайды 5–7 | Semantic PASS; промежуточный скрытый фон был обнаружен кадрами и исправлен. Финальные видимые кадры: `target/fix1445-evidence/pse-visible-debug/` |
| Forced PSE для трёх Agent → Auto → reopen | PASS: сначала все фактически PSE; после Auto восстановлены Native/PSE/Raster. `forced-pse-return-auto-final/` |
| Смешанная Native + PSE + Raster | PASS: фактические режимы и per-Agent ACK, Native absolute Previous дождался readback. `mixed-native-pse-raster-final/` |
| Same material reopen | PASS: новый Active и второй Close без остаточного bridge lease. `pse-lifecycle-resources-final/` |
| Close во время Preparing | PASS, `close_during_open=true`; `pse-close-preparing-final/` |
| PPTX → PDF → Video → PPTX | PASS: PDF Active, Video Active/Stop/Close, возврат PSE и финальный Close. `pse-pdf-video-lifecycle/` |
| PSE + Raster reconnect/Restore | PASS: offline target 3, RestoreDevice, RestoreAll, тот же OOXML generation, Close. Recovery profile `recovery133-141112-18204` |
| Hyperlink PSE | PASS: физический click Operator GO TO SLIDE 3, Operator и PSE observed=3, ordinary Next не использован. `pse-hyperlink-final/` |
| Trigger PSE | PASS: TriggerIdentity shape=3/sequence=7, `trigger_observed`, slide/step не изменены. `pse-trigger-final/` |
| Embedded media typed commands | PASS: Auto/Click metadata, Pause/Resume/Play и Agent readback; Close 277 мс. `pse-media/` |
| Background → Clock → Timer → Background | PASS: minute boundary, несколько timer updates, material priority/CloseScene. `scene-clock-final/` |

Кадры `scene-clock-final/native-step-13.png` → `native-step-16.png` показывают `13:35` →
`13:36` без пустого/чёрного промежуточного кадра. Timer кадры сохраняют секунды; Background
возвращает исходную заставку. Это визуальный same-host результат, не физическая приёмка.

### Ресурсы

Runner суммирует Controller/Agent и дочерние WebView2 процессы; CSV лежат рядом с кадрами.

| Прогон | Пик RAM | После Close | Средний CPU за прогон |
|---|---:|---:|---:|
| PSE slide 5 + reopen | 2754.6 MiB | 81.2 MiB, 2 Agent processes вместо 11 | 59.7% одного логического CPU-equivalent |
| Close во время Preparing | 1457.2 MiB | 78.5 MiB | 14.7% |
| PPTX → PDF → Video → PPTX | 3231.4 MiB | 119.4 MiB | 70.1% |
| Release PSE slide 5 + reopen | 2413.9 MiB | 50.7 MiB, 1 Agent process вместо 9 | 2.9% |

Это same-host измерения во время подготовки, COM export/Raster и навигации (преимущественно Debug),
а не изолированный benchmark слабого планшета. Узкие места по ним не оптимизировались. Open исходной
PPTX в проверенных прогонах занимал примерно 20–36 с, включая подготовку материала/Fleet;
semantic Native/PSE ACK после готовности обычно десятки миллисекунд, Native temporary
ClickCount wait в смешанном прогоне увеличил один ACK до 1789 мс.

## 6. Оставшиеся ограничения и ручная приёмка

- Физические Windows 10 планшеты, отдельные мониторы/DPI, длительный soak и презентации с
  большим количеством изображений — **OWNER PENDING**. Same-host CPU/RAM не заменяют их проверку.
- Слышимый embedded/standalone звук и отсутствие остаточного звука на физическом устройстве —
  **OWNER PENDING**; подтверждены typed state/readback и Close.
- PSE Chairman authority delivery и explicit ACK доказаны unit и runtime. Физический ввод через
  WebView остаётся **PENDING**: same-host Windows foreground guards не дали завершить серию
  клавиш; один отправленный input не получил typed observation. Это не выдаётся за PASS.
- PSE Chairman hyperlink/trigger input не рекламируется: существующий explicit Chairman contract
  для этих действий остаётся Native-only/Unsupported. Operator PSE hyperlink/trigger → PSE Agent
  проверен отдельно.
- Покадровая синхронизация произвольных анимаций не добавлялась. Сложные auto-phase сохраняют
  прежние LIMITED/UNKNOWN правила. SmartArt/Morph и новые виды эффектов не входят в пакет.
- Комплексная презентация №14.4 отсутствовала на диске под именем из задания; адресные
  интерактивные проверки выполнены на сохранённых оригинальных fixtures №14.2.1/14.3.

Реализация и диагностика велись в одной рабочей сессии без отдельного человеко-учёта времени.
В отчёте сохранены фактические wall-clock durations команд; точную разбивку проектирования,
кодирования и неудачной диагностики восстановить по журналам нельзя.

## 7. Release и handoff

Команда:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build_release.ps1 -SkipTests
```

Штатная Release-сборка **PASS**, общий wall time **529.496 с**; собственно optimized Rust build
завершился за **7 мин 23 с**. `target/release/presentator.exe`: **107 551 744 байт**, SHA-256
`154164ac288484d5c5a3bbbcc0a70e1e2ce31615c4f5a62cd23519c90cf7acc0`.

Release probes PASS: Application API **38 scenarios**, production Controller React/IPC, Agent
production/lifecycle/stage, `wm_paint=confirmed`, `cursor_hidden=true`, WebView2 `159.0.4402.55`.
Release PSE smoke без Vite PASS: исходная PPTX, slide 5, оба OnClick, automatic completion,
Previous, `queue=0`, `reconciliation=false`, Close 173 мс, повторный Open и второй Close.
Open после передачи занял 4865 мс. Кадры и `resources.csv`: `target/fix1445-evidence/release-pse-smoke/`.

Далее — внешнее ревью и физическая приёмка владельца; №14.5 не начинать.

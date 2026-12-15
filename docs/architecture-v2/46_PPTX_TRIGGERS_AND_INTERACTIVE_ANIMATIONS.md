# Пакет №14.2 — PPTX Triggers и интерактивные анимации

Дата: 15 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API **1**,
Fleet Protocol **4**, `.fleet` 2, `.presentatorpack` 1.
Baseline HEAD: `60201a6eefc0955c87624347936bd400c78ee7a9`
(`feat(player): support PPTX hyperlinks and interactive slide regions`).

Статус: **OOXML trigger activation технически завершена в проверенном объёме;
групповая Native/Chairman trigger synchronization не завершена и ожидает внешнего ревью**.
Production `native_trigger=false`. Ниже раздельно указаны реальные PASS, FAIL и PENDING.

## 1. Результат

Добавлены neutral trigger metadata/identity, анализ `interactiveSeq`, реальный OOXML click,
trusted Host activation и typed `ActivateTrigger` в существующих Runtime/Fleet contracts.
Trigger не смешивается с hyperlink semantics и не использует обычный Next как замену.

Подтверждены на реальном WebView2 input:

- два независимых trigger на одном слайде;
- reveal и hide, несколько эффектов в одной группе;
- последовательная активация групп одной фигуры и возврат к restartable группе;
- отсутствие дополнительного Next при trigger click;
- обычный Next после trigger, смена слайда, Previous и повторный trigger после возврата;
- отклонение скрытого и полностью перекрытого источника;
- duplicate/conflict/stale guards и Close после активации.

Production Native executor конкретного trigger не получен. Исследованные программные mouse routes
к PowerPoint slideshow не доказали trigger semantics, поэтому capability не рекламируется.
Raster остаётся статическим. Native Chairman explicit trigger input не поддерживается.

## 2. Исследование OOXML и PowerPoint

### OOXML timing tree

Shape-click trigger находится в `p:seq`, у которого непосредственный `p:cTn` имеет
`nodeType="interactiveSeq"`. Источник определяется через `stCondLst/cond[@evt="onClick"]/
tgtEl/spTgt[@spid]`; это native `Shape.Id` в пределах слайда. Дочерние `par` группируются в
порядке документа, а эффекты связываются с target Shape.Id через собственные `spTgt`.

Pinned `pptx-vanilla-viewer` уже содержал внутреннее представление интерактивных sequences.
Добавлен узкий guarded API `activateInteractiveTrigger(elementId, groupIndex, groupCount)`:
он выбирает конкретную группу текущей sequence и запускает существующий playback machinery.
Версия pinned viewer не менялась; изменены его source и воспроизводимо собранные local dist.

### PowerPoint

В проверенном Microsoft PowerPoint COM slideshow не найден публичный метод, который принимает
Material/Slide/Shape/sequence/group identity и выполняет конкретный trigger. `SlideShowView.Next`
остаётся обычной навигацией и не является таким executor.

Standalone diagnostic `scripts/test_native_trigger_behavior.ps1` подтвердил реальный PowerPoint
trigger после физического mouse click: target появился, slideshow остался на slide 1,
`ClickIndex=0`. При этом `Shape.Visible` до и после остался `-1` и не отражает runtime visual
phase. Следовательно, ни неизменный ClickIndex, ни статический Shape.Visible не являются
доказательством конкретной активации.

Экспериментальные production-style `SendInput` и `PostMessage` routes проверяли foreground,
managed slideshow HWND, актуальную geometry и курсор `(573,533)`. Они приводили к
`actual=2 expected=1`, то есть к ordinary Next. Дочерний HWND для адресной доставки не найден.
Этот код удалён из production; сохранён standalone diagnostic и evidence ограничения.

Это доказывает непригодность проверенных маршрутов, а не универсальную невозможность любого
будущего PowerPoint executor.

## 3. Trigger metadata и identity

`presentator-core::interactive` содержит:

```text
TriggerIdentity
  = presentation SHA-256
  + persistent slide_id
  + current presentation-order slide_number
  + native source Shape.Id
  + interactive sequence_id
  + group_index
```

`InteractiveTrigger` дополнительно содержит conservative `source_shape_index` только для DOM
mapping, `restartable`, `source_initially_hidden` и список `TriggerEffect`. Каждый effect хранит
effect id, target Shape.Id, preset class/id и `Reveal/Hide/Unknown` visibility.

Sequence/group отличают несколько действий одной фигуры. Название фигуры, raw ClickIndex и
экранные координаты в identity не входят. Material SHA-256 привязывается после ограниченного
PPTX ZIP/XML analysis; `PptxAnalysis.interactive_triggers` публикует результат существующему Host.

## 4. OOXML executor и hit-test

`OoxmlInteractionMap` регистрирует trigger отдельно от hyperlink region. Capture-phase click
останавливает обычный viewer action, затем typed activation проходит trusted Rust Host. Viewer
исполняет только зарегистрированную sequence/group и возвращает semantic `trigger_started` с
фактическими before/after positions. Один trigger click не запускает Next.

Hit-test использует текущий DOM и фактическую видимость:

- `display`, `visibility`, client rects и clipping по видимым ancestors;
- visible clipped DOM rect вместо неограниченного прямоугольника;
- обратный DOM/Z-order при conservative fallback;
- отклонение initially hidden source до main-sequence reveal;
- отклонение источника, закрытого верхним непрозрачным объектом.

Во время visibility Lab был найден и исправлен direct-route defect: наличие matched DOM source
не должно обходить visibility/Z-order guard. Player остаётся встроенным OOXML renderer;
статические изображения слайдов вместо него не используются.

## 5. Trusted Runtime и Fleet lifecycle

`OoxmlPlayerTriggerRequest` имеет отдельную bounded dedup history. До dispatch Host проверяет:

- Application API version и RuntimeInstanceId;
- PlayerInstance, material SHA-256, GroupId и ShowId;
- EngineGeneration, AuthorityEpoch и Active phase;
- текущий source slide/persistent slide identity;
- уникальную зарегистрированную TriggerIdentity;
- ограниченный activation id и отсутствие конфликта с прежней identity.

Повтор того же activation id с той же identity возвращает Duplicate без исполнения; тот же id с
другой trigger identity отклоняется. Осознанная повторная активация получает новый id.

Маршрут Operator:

```text
real WebView click
  → trusted OoxmlPlayerTriggerRequest
  → Application Runtime / ShowCommand::ActivateTrigger
  → PlaybackRuntime
  → единственный ShowCoordinator / local FIFO
  → OOXML ActivateTrigger
  → фактический NavigationOutcome::TriggerStarted
  → NativeAction::ActivateTrigger только участникам с native_trigger
```

Duplicate semantic outcome не создаёт второй Native action. Сохранены OperationId/EffectId,
session/show/material/generation/epoch guards, ordering, ACK, rate limits и bounded queues.
`InteractiveAction::ActivateTrigger` и `NativeAction::ActivateTrigger` добавлены в Protocol 4
с отдельными `interactive_trigger` и `native_trigger` capabilities; прежние serde names и
Next/Previous/GoToSlide contracts сохранены.

ACK означает принятие/жизненный цикл команды, а не pixel latency. Фактический Native outcome
требует typed `TriggerObservation` с совпадающей identity и `visual_change=true`; равенство
ClickIndex само по себе не подтверждает trigger.

## 6. Native, Raster, Chairman и Recovery

### Native Agent

`src/platform/windows/agent.rs` объявляет `native_trigger=false`. Agent явно отклоняет
`ActivateTrigger`, а Coordinator не рассылает его участникам без capability. Обычный Next не
используется как fallback. В Fleet Lab OOXML accepted и `NATIVE_ACTION_SENT` встречались в
экспериментальных конфигурациях, но конечный результат был `visual_phase_unknown`; это FAIL
executor/observation route, а не групповая синхронизация PASS.

Следующий executor должен доказать конкретную Shape/trigger identity, актуальное managed
slideshow window, видимость/hit-test и визуальный outcome. Произвольные координаты Operator в
сеть не передаются.

### Raster Agent

Raster получает только существующую статическую absolute slide model. Trigger actions ему не
отправляются; интерактивная animation capability не заявляется.

### Shared Chairman

Operator trigger проходит тот же authority lifecycle и не отзывает назначение Chairman.
Explicit Native Chairman trigger возвращает Unsupported: `interactive_trigger=false`. Сохранены
Explicit Next/Previous, hyperlink observation и anti-echo.

Реальный Chairman trigger Lab не завершён: назначенный Agent достиг Shown, но записал
`CHAIRMAN_INPUT_FALLBACK reason=hotkey_registration_timeout`; Controller принял
`CHAIRMAN_ACTIVE input_mode=Observation`. Explicit physical precheck завершился timeout до
`OOXML_TRIGGER_INPUT_READY`, поэтому физический trigger не был выполнен и Shared Chairman
trigger PASS не заявляется. При продолжении сначала диагностировать регистрацию scoped hotkeys
и negotiated Explicit mode по сохранённым pre/post diagnostics, не повторяя слепые clicks.

Position observation сам по себе не восстанавливает same-slide trigger: slide и ClickIndex могут
не измениться. ShapeId по позиции презентации не угадывается, глобальный mouse hook не внедрён.

### Recovery и границы

Host/Coordinator tests покрывают stale source, duplicate/conflict, missing capability, повторный
outcome и необходимость реального observation. Debug standalone Labs завершаются Close. Старые
trigger operations не replay для восстановления visual phase; существующий recovery публикует
Unknown/RequiresReconciliation, когда точное состояние неизвестно.

Отдельные реальные reconnect/revoke/material-change trigger Labs не завершены. Эти сценарии и
Shared Chairman trigger остаются PENDING; прежние общие recovery/close priority contracts не
переписывались.

## 7. Компактные fixtures

Генератор `prototypes/ooxml-controller/scripts/make-trigger-fixtures.ps1` сохранён в репозитории.
Файлы синтетические, содержат крупные контрастные объекты и однозначные подписи.

| Fixture | Назначение | SHA-256 |
|---|---|---|
| `triggers-basic.pptx` | 2 слайда, независимые Trigger A/B и два скрытых target | `3fe26009ff32252663e7b82dfea43887a66e9878b6e46ef90da4d20197ab2885` |
| `triggers-repeat.pptx` | Два effect в группе, hide и последующий restart | `4704e3ff3f21b899699ae512c371a2b142bbc87a479a3c39d285a2310090092f` |
| `triggers-navigation.pptx` | 3 слайда, trigger + main animation + Next/Previous/return | `90e39799da7b9b85c81244954be8ecde399b59fab00261623ba2e99ffbe2c571` |
| `triggers-visibility.pptx` | Initially hidden source и opaque topmost blocker | `85e37dc1754442c4fb537138b9c776684ddbe6655c2cab9af045c20f4eda64d1` |

Bytes и те же hashes записаны в `triggers-manifest.json`. Runner получает DOM rect только после
маркера текущего этапа, затем проверяет foreground, window bounds и DPI перед реальным click.
Исторический stdout не используется как источник первого подходящего rect.

## 8. Capability matrix

| Компонент | Trigger input/executor | Синхронизация | Статус |
|---|---|---|---|
| OOXML Operator | Реальный click по поддерживаемым `interactiveSeq` groups | Фактический `TriggerStarted` в единый Runtime/FIFO | Scoped PASS |
| Native Agent production | Конкретный executor не доказан; `native_trigger=false` | Explicit rejection; Next не подставляется | BLOCKED/PENDING |
| Native PowerPoint diagnostic | Физический click выполняет trigger | Slide/ClickIndex/Shape.Visible не доказывают identity | Semantic reference PASS |
| Native Chairman Explicit | `interactive_trigger=false` | Typed Unsupported; keyboard navigation сохранена | Unsupported |
| Native Chairman Observation | Same-slide Shape/trigger observation отсутствует | Нет надёжного trigger correction | Unsupported |
| Shared Chairman trigger Lab | До physical trigger не дошёл | Observation mode, готовность OOXML не достигнута | FAIL/PENDING |
| Raster Agent | Нет | Только static slide | Static only |

Полная групповая синхронизация конкретного trigger не завершена.

## 9. Адресные технические проверки

Полный `cargo test`, Clippy, audit, полный Fleet Lab, Vinteo smoke, baseline EXE и
mixed-version Labs не запускались. Незатронутые подсистемы повторно не проверялись.

| Проверка | Результат |
|---|---|
| `cargo check --locked --workspace --all-targets` | PASS; существующие warnings |
| `presentator-pptx` | 36 PASS, 1 ignored |
| Fleet `protocol::tests` | 21 PASS; serde/capability gates |
| `show_coordinator::tests` | 228 PASS |
| OOXML Host tests | 20 PASS |
| Agent navigation tests | 26 PASS |
| Frontend typecheck/store/preview/OOXML selftests | PASS |
| Frontend production build | PASS |
| Pinned viewer source build | PASS; local dist обновлены |
| Debug Application API | PASS, 40/40 |
| Debug Tauri shell/executor | PASS |
| WebView2 | PASS, 159.0.4402.55 |
| `git diff --check` | PASS |

Два известных FAIL короткого standalone video оставлены для №14.3/№15. Unrelated Legacy GUI
FAIL из №14.1 не исследовались.

## 10. Реальные Debug Labs и метрики

| Сценарий | Результат |
|---|---|
| Basic: Trigger A → Trigger B | Оба `trigger_started`, targets revealed, slide 1 сохранён |
| Basic guards | Duplicate not executed, conflict rejected, ordinary navigation и Close PASS |
| Repeat/group | 3 activations PASS; current group `0→1→0`, reveal/hide/restart evidence |
| Navigation | Trigger → main AnimationStarted → slide 2 → Previous → trigger после return PASS |
| Visibility | Hidden rejected → main reveal → visible accepted → covered rejected PASS |
| Native PowerPoint reference | `NATIVE_TRIGGER_BEHAVIOR OK`, slide 1, click 0, zoom 200, target visually appeared |
| Fleet Native executor | FAIL/`visual_phase_unknown`; production capability отключена |
| Shared Chairman trigger | FAIL/PENDING: hotkey registration timeout → Observation; physical precheck не прошёл |

Времена ниже — малые one-host samples с runner/poll overhead, не percentile SLA и не pixel
visual latency.

| Метрика | Значение |
|---|---:|
| Basic open | 2242 мс |
| Basic real click → observed Trigger A / B | 758 / 556 мс |
| Basic Next / Close | 121 / 122 мс |
| Repeat open | 2290 мс |
| Repeat real click → observed, три активации | 657 / 607 / 556 мс |
| Repeat Next / Close | 71 / 121 мс |
| Navigation open / trigger / Close | 1889 / 654 / 121 мс |
| Visibility open / Close | 2243 / 71 мс |
| Release basic open | 1583 мс |
| Release real click → observed Trigger A / B | 909 / 606 мс |
| Release basic Close | 70 мс |
| Native Fleet synchronization | Не подтверждена; latency PASS не публикуется |

## 11. Release

Сборка: `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build_release.ps1 -SkipTests`.
Результат: **PASS**. `target\release\presentator.exe`: **108701696 bytes**, SHA-256
`4745263ffa4fd4b9da7fabe977dbf8ca4955474cf6fb8494a3d9c9e694a915ac`.

Ключевой Release standalone basic scenario: **PASS**. Два реальных click по Trigger A/B дали
`TRIGGER_GUI_OK stages=2`; подтверждены dedup/conflict, отсутствие лишнего Next и Close.
Обычная Next/Previous matrix осталась в Debug. Полная Debug matrix, Native/Chairman Labs и
проверки незатронутых подсистем в Release не дублировались.

## 12. Known limitations и PENDING

- Production Native executor и точное Native visual observation конкретного trigger — PENDING.
- Native Chairman explicit/same-slide observation и завершение Shared trigger Lab — PENDING.
- Реальные trigger reconnect/revoke/material-change matrix — PENDING; Unknown вместо replay.
- Сложные animation phases, произвольные effect types, rotated/transparent contours и частичное
  перекрытие вне проверенных fixtures не заявляются как общая PowerPoint-compatible поддержка.
- Два отдельных физических Native Agent, несколько мониторов/DPI, длительный soak и pixel sync —
  PENDING.
- Embedded audio/video относится к №14.3 и здесь не реализовывалось.
- Старые Agent и mixed-version EXE не тестируются по постоянному правилу владельца; capability
  guards сохранены.

## 13. Handoff №14.3 — embedded audio/video

1. Начать с существующего production OOXML Player и trusted resource/effect lifecycle; добавить
   отдельную media identity/capability, не смешивая её с hyperlink/trigger actions.
2. Сначала подтвердить минимальные реальные embedded audio/video executor routes, bounded
   resource ownership, Close и обычную навигацию на отдельных компактных 2–5-slide fixtures.
3. Сохранить Application API 1/Protocol 4, единый Runtime/Coordinator/FIFO и Native/Raster
   capability honesty. Не объявлять групповую media sync по одному ACK.
4. Два известных FAIL короткого standalone video разобрать в их media пакете, не смешивая с
   trigger implementation.
5. Открытые Native trigger executor и Chairman observation остаются отдельным ограничением:
   первый шаг продолжения — диагностика Shared Observation→Explicit negotiation и поиск
   executor с доказанным Shape/trigger outcome. Для сохранённого Shared FAIL первым проверить
   `hotkey_registration_timeout`. Это не блокирует исследование media routes, но запрещает
   заявлять полную групповую trigger sync.

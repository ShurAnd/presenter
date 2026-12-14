# Пакет №14.1 — PPTX Hyperlinks, Interactive Regions и Shape Identity

Дата: 15 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API **1**,
Fleet Protocol **4**, `.fleet` 2, `.presentatorpack` 1.
Baseline HEAD: `8f5e1c134c41dc92df0dba21df2ef28c156202fd`
(`feat(fleet): add explicit interactive intents and capability negotiation`).

Статус: **технически завершено в проверенном объёме; ожидается внешнее ревью**.
Debug/Release результаты приведены ниже. Внешняя физическая приёмка и сценарии из PENDING
не заменяются автоматическими тестами.

## 1. Результат

Production OOXML Operator активирует поддерживаемые внутренние гиперссылки реальным
кликом в центральной области активного Tauri/WebView2 Player. Действие проходит trusted
Rust Host, существующие Application Runtime → ShowRuntime → единственный ShowCoordinator
→ local navigation FIFO → PlaybackRuntime. OOXML Player и его generation сохраняются.

После фактического semantic outcome Coordinator передаёт Native и Raster текущую
absolute позицию через уже существующие маршруты. Серия Next для достижения цели не
используется. Static preview не монтирует активный Player и не выполняет actions.

Поддержаны и проверены на воспроизводимом corpus:

- shape, image, text-run, transparent и group-child links;
- конкретный слайд, First, Last, NextSlide, PreviousSlide и LastViewedSlide;
- action buttons, `a:hlinkClick`, `a:hlinkHover` metadata и relationships;
- ссылка на текущий слайд, скрытые слайды и повторные активации;
- клик во время анимации, перекрытия и выбранные rotated hit-test cases;
- две разные text-run ссылки внутри одной фигуры;
- внешние HTTP/HTTPS, local file, network path, external presentation и unsupported URI
  classification без автоматического открытия во время анализа.

NextSlide — absolute action по presentation order и не является semantic Next с запуском
анимации. LastViewedSlide использует фактическую distinct observation history Player,
а не Previous. Native PowerPoint comparison подтвердил: NextAction пропускает hidden
slide 2 (1→3), PreviousAction из 3 открывает hidden slide 2, current-link сохраняет слайд,
LastViewed после 1→3→5→1 возвращает 5.

## 2. Neutral Shape/action identity

`presentator-core::interactive` содержит переиспользуемые contracts:

```text
InteractiveRegionId
  = presentation SHA-256
  + persistent slide_id
  + current presentation-order slide_number
  + native Shape.Id
  + HyperlinkActionIdentity

HyperlinkActionIdentity
  = optional relationship_id
  + normalized action
  + Click/Hover
  + optional paragraph_index/run_index
  + occurrence
```

`Shape.Id` не считается глобально уникальным. Одинаковые ids на разных слайдах входят в
corpus и различаются slide identity. Название фигуры и экранные координаты в identity не
входят. `source_shape_index` существует только для conservative DOM mapping при отсутствии
доступного native id; он не передаётся как runtime authorization identity.

`InteractiveRegion` и `HyperlinkTarget` остаются нейтральными к DOM/Windows. Это основа для
№14.2 triggers и №14.3 media: следующий пакет должен добавить собственный trigger/media
identity и executor, не присваивая им hyperlink semantics.

## 3. PPTX analysis и corpus

`presentator-pptx::analyze_pptx` заполняет persistent `slides` и `interactive_regions` в
том же ограниченном ZIP/XML analysis. Внутренние ссылки разрешаются через presentation
relationships и `p:sldId`, а не через имя файла/фигуры. Пустой `r:id=""` не считается
missing reference. Отсутствующий referenced relationship отклоняется. Сохраняются XML/ZIP
limits и существующие media/dependency diagnostics.

Добавлены:

- `prototypes/ooxml-controller/scripts/make-hyperlink-fixtures.ps1`;
- `hyperlinks-regions.pptx` — 5 slides, 21 region, hidden slide 2;
- `hyperlinks-animation.pptx`;
- `hyperlinks-external.pptx`;
- `hyperlinks-invalid-relationship.pptx`;
- `hyperlinks-manifest.json` с bytes/SHA-256.

Генератор использует реальные PowerPoint action ids: Next=1, Previous=2, First=3,
Last=4, LastViewed=5. Fixtures не открывают внешние ресурсы при анализе.

## 4. OOXML interaction и hit-test

`OoxmlInteractionMap` сопоставляет фактические viewer `nativeId`/`shapeId` с Rust regions.
Conservative positional fallback используется только при отсутствии native id. Ambiguous
candidates не активируются. Text anchors динамически перестраиваются при
`anchor_not_indexed`; группы и decorative descendants получают pointer handling без
изменения содержимого презентации.

Matched click перехватывается в capture phase до обычного viewer action, поэтому один
клик не запускает дополнительный Next. Hover получает pointer cursor, но hover action не
исполняется. Координаты используются для hit-test, не для identity. Видимость проверяется
по DOM/CSS; fallback обходит shape elements в обратном DOM/Z-order. Реальные Labs
используют Win32 mouse input, а synthetic `dispatchEvent` не считается PASS.

Проверены DOM rect → Tauri physical screen coordinates, центральные rotated/group/overlap
клики и animation-time activation. Точные rotated polygon contours, прозрачные holes,
все сложные animation visibility phases, multi-monitor и DPI 125/150% остаются PENDING.

## 5. Trusted lifecycle и guards

`OoxmlPlayerInteractionRequest` добавляет typed activation в существующий trusted IPC.
Обычный `UserCommand` не получает права произвольной hyperlink activation. Перед исполнением
Host проверяет:

- Application API version и RuntimeInstanceId;
- PlayerInstance, material SHA-256, GroupId, ShowId;
- EngineGeneration, AuthorityEpoch и Active phase;
- исходный текущий слайд и persistent slide identity;
- уникальную зарегистрированную region/action identity и Click trigger.

`activation_id` ограничен по длине/алфавиту. Bounded history — 128. Повтор того же
Intent/activation identity возвращает Duplicate без действия; тот же id с другой region
отклоняется. Две осознанные активации получают разные ids и остаются разными operations.
Close сохраняет критический reserve и отменяет обычные pending operations по прежним правилам.

Standalone использует lifecycle position только после Host validation. Group route требует
фактический Coordinator observation/outcome. Recovery, Late Join, RestoreDevice и RestoreAll
получают текущую absolute позицию, без replay исходной hyperlink activation.

## 6. Fleet и Shared Chairman

В Protocol 4 добавлен typed `InteractiveAction::ActivateHyperlink { region }` и отдельная
двусторонняя `interactive_hyperlink` capability. Сохранены IntentId/source sequence/
Controller sequence/target revision, admission ACK, dedup, rate limits и bounded queues.

Текущий Native Chairman не рекламирует explicit hyperlink input: безопасного Native API,
которое доказанно возвращает конкретную Shape/action identity физического click, не найдено.
Глобальный mouse hook не внедрён. Реальный Native PowerPoint hyperlink использует существующий
accepted observation lifecycle:

```text
Native Chairman click
  → PowerPoint исполняет ссылку один раз
  → accepted position observation с session/show/SHA/epoch
  → OOXML absolute correction
  → остальные Agent получают текущую позицию
  → исходный Chairman не получает повторную активацию
```

Изменение номера слайда не выдаётся за доказанную Shape identity. Same-slide hyperlink без
position change и конкретная ссылка внутри одного перехода через observation не идентифицируются.

Новый action variant без negotiated capability не испускается production route. Для текущей
синхронизации Native/Raster достаточно существующего absolute GoTo. По решению владельца
15 декабря физические тесты старых Agent не требуются: старых Agent в эксплуатации нет.
Соответственно, mixed-version EXE PASS в этом пакете не заявляется; сохранены Protocol 4
serde/capability регрессии и совместимый absolute route.

## 7. External link security

- HTTP/HTTPS требуют явного пользовательского подтверждения в активном Controller;
  повторный trusted request содержит `confirmed=true`.
- Только после этого Windows `ShellExecuteW` открывает проверенный HTTP/HTTPS URL.
- Local files, UNC/network paths и external presentations классифицируются и показывают
  предупреждение; они не открываются.
- `javascript:`, произвольные URI, процессы, scripts и macros не исполняются.
- Внешние ссылки не рассылаются Agent и не изменяют group navigation.
- Parsing не выполняет network/file/process side effects.
- Debug security Lab подтвердил ConfirmationRequired, `shell_open=false`,
  `broadcast=false`, неизменный текущий слайд.

## 8. Остаточные замечания №14.0

### Windows hotkeys

Подтверждён race между queued `WM_HOTKEY` и сменой foreground/revoke. Callback теперь
повторно проверяет foreground текущего managed slideshow, полный mask четырёх регистраций
и активное право непосредственно при извлечении сообщения. Partial registration освобождает
зарегистрированные keys и не перехватывает input; observation fallback сохраняется.
Добавлены identity/revoke/partial regressions. Глобальная Windows input переработка не
выполнялась.

### Static PPTX preview

На текущем Debug lifecycle LARGE resources 1920×1080 для slides 1–4, active Next, Close,
static Next 4, два Reopen и Close прошли за 8,44 с. Timeout `cache_ready=false, ready=true,
presented=false` из №14.0 не воспроизвёлся. PreviewService не переписывался, пользовательский
cache не очищался. После hyperlink Close подтверждён `presented=true, actions=disabled`.

### Сохранённые границы

Cross-slide Native observation с неизвестной animation phase публикует актуальный slide и
Unknown, без выдуманного step. Простой Appear mapping не распространяется на сложные
triggers. Production Drag & Drop не изменён. Automated Explorer runner остаётся P2.
Два FAIL короткого standalone video сохранены для №14.3/№15.

## 9. Capability matrix

| Компонент | Hyperlink input/executor | Group synchronization | Ограничение |
|---|---|---|---|
| OOXML Operator | Поддержанные click regions, real WebView input | Semantic outcome → absolute Native/Raster | Hover не исполняется; сложные contours/phases PENDING |
| Native Agent | Отдельного ActivateHyperlink input нет | Absolute current slide через существующий lifecycle | Agent не получает внешнюю ссылку |
| Raster Agent | Нет | Только absolute current slide | Нет animation/trigger/media interaction |
| Native Chairman Explicit | `interactive_hyperlink=false`; keyboard Next/Previous сохранены | Typed existing InteractiveIntent | Explicit mouse/shape route не доказан |
| Native Chairman Observation | Реальный PowerPoint click | Accepted position → OOXML/группа, anti-echo | Shape/action и same-slide link не идентифицируются |

## 10. Debug проверки

Полный `cargo test`, Clippy, audit, полный Fleet Lab и Vinteo smoke не запускались.
Старые Agent не запускались по решению владельца.

| Проверка | Результат |
|---|---|
| Workspace all-targets, default/custom-protocol/stage761-test-driver | PASS |
| `presentator-pptx` | 34 PASS, 1 ignored; real corpus 21/2/4 regions и malformed relationship rejection |
| Fleet protocol serde/capability/security | 20/20 PASS |
| Application hyperlink lifecycle | 2/2 PASS |
| ShowCoordinator | 226/226 PASS |
| Agent navigation / Chairman lifecycle | 26/26 и 38/38 PASS |
| OOXML Host | 19/19 PASS |
| Windows `esc_hook::tests` | 8/8 PASS |
| Frontend typecheck/store/preview/OOXML/production build | PASS |
| Application/API probes | PASS; API 40/40 |
| Tauri shell/executor | PASS |
| Agent production/lifecycle/stage | PASS |
| Role Switch probe/GUI | PASS; 5 internal transitions и 2 GUI transitions, same HWND |
| WebView2 | PASS, 159.0.4402.55 |
| UI symbol scan / `git diff --check` | PASS |
| Debug PDF/Image/10s Video | PASS; video surface embedded |

Общий фильтр `hotkey` дополнительно запустил два unrelated Legacy GUI tests и получил FAIL на
`Option::unwrap()` в `operator::tests::video` и `operator::tests::routing`; production change
эти файлы не затрагивает. Изолированные Windows hotkey regressions повторно PASS. Эти два FAIL
не скрываются и не относятся к двум сохранённым short-video Labs.

### Реальные Debug Labs

- Standalone internal-link: capture → Accepted → observed 2 → обычный GoTo(1) → duplicate/
  conflict/stale rejection → Close → static preview.
- 21-region primary link, First, Last, NextAction, Previous, LastViewed, current-slide,
  text-run 1/2, image, transparent, group, rotated, overlap, hidden-order и animation-time.
- Native PowerPoint diagnostic: 16 наблюдений, включая hidden/current/repeated/LastViewed и
  четвёртый slide Back.
- Native+Raster internal-link: оба участника подтвердили target, затем обычный GoTo(1), Close.
- Shared Chairman: Operator link 1→3, Explicit Next/Previous, Native real hyperlink 1→3 через
  observation, Operator Next 3→4, назначение сохранено, revoke и дальнейший Next PASS.
- Explicit concurrent: Operator+Chairman Next дали 2 independent outcomes 1→2→3.
- Hyperlink recovery: real link 1→3, Native offline, обычный absolute GoTo(5), restart,
  RestoreDevice 5 за 1334 мс, RestoreAll Native/Raster 5 за 20 мс, тот же OOXML generation,
  source link replay=false. Native restored animation phase честно `visual_phase_unknown=true`.

Промежуточные runner FAIL (foreground fullscreen Native и неверные координаты clipped Back)
сохранены как diagnostic evidence и не выдаются за production PASS.

## 11. Release проверки и метрики

Штатная сборка `scripts\build_release.ps1 -SkipTests` после production frontend build
завершилась PASS. Итоговый `target\release\presentator.exe`: **108577280 bytes**, SHA-256
`18df84772b7f6ea50a3735d1a2b89c32818b243dc3d746e35ec5b395e8a9ec46`.

| Release проверка | Результат |
|---|---|
| Application/API probes | PASS; API 38/38 |
| Tauri shell/executor, WebView2 | PASS |
| Agent production/lifecycle/stage | PASS |
| Role Switch probe/GUI | PASS |
| Real standalone hyperlink + dedup/stale/conflict | PASS |
| Native+Raster hyperlink и последующий GoTo/Close/static | PASS |
| Shared Chairman Operator/Explicit/Native observation hyperlink | PASS |
| Hyperlink reconnect/RestoreDevice/RestoreAll | PASS; target 5, source replay=false |
| PDF/Image/10s Video | PASS; embedded video surface |
| External HTTP security route | ConfirmationRequired, shell_open=false, broadcast=false |
| OOXML Controller→Agent Role Switch | PASS; `ooxml_released=true` |

Все времена ниже — one-host application observed conditions, не pixel visual latency.
ACK не приравнивается к физической визуальной задержке.

| Метрика | Фактическое Debug значение |
|---|---:|
| Hyperlink analysis, 2 slides/1 region | 2366 мкс |
| Hyperlink analysis, 5 slides/21 regions | 7543 мкс |
| Standalone Host activation Accepted | 193 мкс; повторная probe activation 53 мкс |
| Standalone real click → OOXML observed | 707 мс, включая runner/poll |
| Group real click → OOXML semantic outcome | 39 мс outcome; 657 мс runner→observed condition |
| Hyperlink → Native+Raster observed | 910 мс runner→оба observed |
| Chairman Native hyperlink → OOXML outcome | 48 мс correction outcome |
| Chairman hyperlink physical input → OOXML/group condition | 1570 мс, включая runner/poll |
| Native RestoreDevice после hyperlink | 1334 мс |
| InteractiveIntent JSON ActivateHyperlink | 551 bytes |
| Существующие Next/Previous/GoTo JSON | 245/249/269 bytes |
| Final Native/Raster queue depth | 0/0; corrections=0, reconciliation=false |
| Final standalone duplicate/conflict/stale | duplicate not executed; conflict/stale rejected |
| Final explicit hyperlink Chairman Lab | 2 accepted Explicit keyboard intents; 1 observation correction |
| Debug PDF process tree | 390,6 MiB; 23,44% одного core; 8 процессов |
| Debug Image process tree | 364,8 MiB; 21,09% одного core; 8 процессов |
| Debug Video process tree | 479,2 MiB; 28,12% одного core; 8 процессов |
| Release real click → OOXML/group observed | 604 мс; semantic outcome 46 мс; оба Agent 604 мс |
| Release Chairman Native hyperlink → OOXML outcome | 126 мс; full input→group condition 1266 мс |
| Release RestoreDevice / RestoreAll после hyperlink | 827 / 20 мс |
| Release OOXML process tree | 508,7 MiB; 23,44% одного core; 7 процессов |
| Release external-link OOXML process tree | 531,3 MiB; 10,16% одного core; 7 процессов |
| Release PDF/Image/Video RAM | 360,0 / 333,3 / 438,4 MiB; 7 процессов |
| Release PDF/Image/Video CPU | 25,78 / 22,66 / 24,48% одного core |

Это малые one-host samples, не percentile SLA. Final queue snapshot не является измерением
пикового depth. Release EXE size/SHA-256 и hashes evidence зафиксированы в review manifest.

## 12. Known limitations и PENDING

- Два отдельных физических Native Agent, несколько мониторов/DPI, длительный soak и
  pixel-level visual sync — PENDING.
- Точные rotated contours/transparent holes и сложные trigger-controlled visibility — PENDING.
- Native explicit hyperlink mouse input и same-slide hyperlink observation — документированное
  ограничение; доступен только подтверждённый position fallback.
- Сложные animation/automatic groups/Previous остаются Partial/Unknown.
- Same-host occluded Raster RestoreAll pixel paint не заявляется; в этой проверке оба observed
  positions подтверждены, что не является аппаратным pixel PASS.
- Физические mixed-version Agent Labs исключены владельцем; capability unit coverage сохранено.
- Полный Fleet Lab, Vinteo smoke, Clippy/audit и полный cargo test не запускались.
- Два FAIL короткого standalone video остаются для №14.3/№15; два unrelated Legacy hotkey
  test FAIL перечислены выше.

## 13. Handoff №14.2 — trigger activation

1. Начать с существующего `InteractiveRegionId`, добавив trigger identity отдельно от
   relationship/action. Сохранить material SHA + persistent slide + native Shape.Id; не
   превращать `source_shape_index` или координаты в runtime identity.
2. Сопоставить OOXML timing tree trigger с конкретной фигурой и группой. Не распространять
   simple Appear Next/Previous mapping на click triggers без реального PowerPoint comparison.
3. Добавить typed trigger action в существующий InteractiveIntent с отдельной capability и
   существующим Controller ordering/dedup/rate/ACK lifecycle. Повторная осознанная активация
   получает новый id; duplicate delivery не повторяет trigger.
4. OOXML trigger должен проходить trusted Host → существующий Coordinator/FIFO и публиковать
   фактический before/after semantic outcome. Не создавать второй Player или очередь.
5. Для Native Chairman сначала исследовать доказанный trigger observation. До доказанного
   explicit input не рекламировать capability и не выводить Shape identity из SlideChanged.
6. Добавить corpus с несколькими triggers одной фигуры, overlapping/animated targets, stale
   source slide, Close/revoke во время trigger, reconnect/Restore без replay и реальные
   WebView/Native clicks. Отделить Supported/Unknown/Unsupported и pixel PENDING.

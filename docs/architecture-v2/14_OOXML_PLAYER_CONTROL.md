# 14. Управление OOXML Player (пакет №2.1)

Пакет №2.1 дорабатывает изолированный прототип
`prototypes/ooxml-controller/`. Production-модули Presentator, Fleet Protocol 4,
Native Agent и старый операторский PowerPoint не изменялись.

## 1. Статус и решение

**Пакет №2.1 и FIX №2.1.1 завершены.** FIX №2.1.1 впоследствии прошёл
физическую проверку владельца: автоматические анимации работают корректно в
проверенных сценариях. Это не расширяет PASS на весь корпус, сложный CSS-backtrack,
внутренние гиперссылки, DPI и физические Agent.

Подтверждено на исходной технической проверке:

- Next во время последней активной анимации завершает её и **не** переключает
  слайд; следующий Next переключает.
- Быстрые команды имеют явный результат; очередь ограничена, переполнение
  возвращает `queueFull`, устаревшее поколение отменяется.
- Базовый step-level Previous восстанавливает визуальное состояние предыдущего
  шага и не перезапускает медиа/триггеры.
- Состояние runtime содержит реальные `stepIndex/stepCount/phase/
  animationRunning` и не выводится из одного `requestAnimationFrame`.
- Open/Close имеют поколение, ограниченное ожидание, отклонение Promise при
  ошибке и идемпотентное закрытие.
- Миниатюры доступны для 35/105 слайдов, готовятся лениво и не конкурируют с
  активной анимацией.
- Wheel в Tauri WebView2 идёт ~60 fps, p95 16,9 мс, без кадров >33 мс.

Решение Architecture v2 остаётся **C — контролируемый пилот**: локальная
модификация OOXML доказана, но официального upstream in-container/step API пока
нет; внутренние гиперссылки остаются ограничением парсера.

## 2. Точные причины дефектов

### 2.1. Next завершал последнюю анимацию и менял слайд

Причина находилась в `advanceMainSequence` (`ooxml-ui`, файл
`render/animation-playback-seek.ts`):

```ts
if (!controller || !controller.hasMoreSteps()) {
  return false;
}
if (shouldSeekAnimationGroup(active.group, active.endAtMs, nowMs)) {
  // fast-forward the active group and stay
  return true;
}
```

`hasMoreSteps()` означает «есть ли клик-группы **после активной**», а не «есть
ли ещё не проигранные». Когда запускается последняя группа, `hasMoreSteps()`
уже false. Следующий Next возвращал `false` до seek-ветки; вызывающий
`resolveShowForward` трактовал это как «анимации кончились» и переходил на
следующий слайд, одновременно завершая активный эффект.

Исправление: при наличии активной seek-группы вызывать upstream
`advanceMainSequence` через прокси, у которого `hasMoreSteps()` для этого
вызова true. Upstream seek-ветка остаётся авторитетной (DOM-анимации, таймеры,
opacity cleanup, auto-advance). В `vendor/.../patches/0005` приложен чистый
upstream-патч с переносом проверки после seek-ветки.

### 2.2. Быстрые Next

Старый адаптер:

- вызывал `viewer.next()` и ждал один `requestAnimationFrame`;
- классифицировал результат по `isComplete()` до вызова и номеру слайда;
- не имел поколения, ограниченной очереди и отмены;
- не различал запуск, досрочное завершение и поглощённый seek.

Из-за этого seek, завершающий активную группу, выглядел как потерянный шаг; на
последней группе срабатывал дефект 2.1. Новый runtime возвращает
`animationStarted`, `animationCompleted`, `animationReverted`, `slideChanged`,
`held`, `endOfShow`; каждый OperationId имеет статус. Один клик во время
анимации по-прежнему может быть «завершением текущей группы» — это семантика
PowerPoint, а не потеря: команда имеет результат `animationCompleted`.

### 2.3. Previous

В upstream нет step-level backtrack: `prev()` откатывает только слайд. Локальный
`TrackedPresentationAnimationController` считает запущенные группы и умеет
восстановить состояние до последней группы: `reset()` + повторные `advance()` с
далёкими часовыми метками, затем `computeStates()` и commit в DOM. Медиа-команды
и триггеры при восстановлении не исполняются; сложные накопленные эффекты могут
восстановиться не попиксельно. Если групп не было, Previous идёт на предыдущий
слайд; слайд, открытый назад, показывает builds завершёнными, а следующий
Previous перезапускает его.

### 2.4. Lifecycle

Старый `onError` разрешал Promise загрузки и мог оставить состояние `opened`.
Новый `open`:

- создаёт поколение и локальный `pendingLoad`;
- при `onError` отклоняет загрузку, уничтожает viewer и не объявляет opened;
- имеет тайм-аут 60 с;
- игнорирует callbacks другого поколения/viewer;
- после ошибки очищает `fileName` и оставляет явную фазу `error`.

`close` инвалидирует поколение, снимает таймер, очищает миниатюры, уничтожает
viewer и идемпотентен. Close во время анимации и подготовки миниатюр проверен.

## 2.5. FIX 2.1.1 — автоматически запущенные группы

Дефект: текстовая анимация запускалась автоматически при открытии слайда, но
Next во время её появления завершал текст и одновременно переключал слайд.

Причина: `enterSlide()` запускает первый auto-build отдельным таймером:

```ts
const active = controller;
const timer = window.setTimeout(() => {
  const group = active.advance();
  if (group) {
    playGroup(active, group, ctx);
    scheduleAutoAdvanceChain(active, ctx);
  }
}, first.autoAdvanceDelayMs ?? 0);
```

`scheduleAutoAdvanceChain()` в shared runtime делает то же для автоматического
продолжения. Оба маршрута вызывают `advance()`/`playGroup()`, но **не вызывают
`markAnimationGroupActive()`**. Поэтому `activeGroup.group` оставался `null`,
`shouldSeekAnimationGroup()` не видел активную группу, а на последней группе
`hasMoreSteps()` уже был false — Next уходил в переход слайда.

Исправление: единый прокси вокруг `PresentationAnimationController` в
`presentation-playback.ts` (`trackStartedGroups`). Любой `advance()` — ручной,
slide-entry auto, auto-chain, with/after previous — возвращает группу, которая
сразу регистрируется существующим `markAnimationGroupActive(activeGroup, group,
nowMs)`. Второго механизма управления нет; `advanceMainSequence`,
`scheduleAutoAdvanceChain`, `playGroup` и `shouldSeekAnimationGroup` остаются
upstream. Прокси не регистрирует пустую blocked-группу (`steps.length === 0`).

Следствия:

- `getState()` видит auto-группу: `phase=running`, `animationRunning=true`,
  корректные `stepIndex/stepCount`;
- Next вызывает существующую seek-ветку, завершает группу и остаётся на слайде;
- timers очищаются; завершённый эффект не перезапускается;
- auto-chain и with/after previous не превращаются в отдельный пользовательский
  клик;
- On Click FIX 2.1 продолжает работать через тот же прокси.

### 2.5.1. Целевые проверки FIX 2.1.1

| Сценарий | Результат |
|---|---|
| A. Автоматический запуск при открытии | PASS: `phase=running`, step 1/1 |
| B. Next во время auto | PASS: opacity 0.27→1, слайд не изменился, `animationCompleted` |
| C. Повторный Next | PASS: переход на слайд 2 |
| D. Next после естественного завершения | PASS: обычный переход |
| E. With Previous | PASS на `auto-chain.pptx` |
| F. After Previous | PASS: второй auto-build входит в группу, завершается вместе |
| G. Несколько последовательных auto | PASS: два auto-текста завершаются в одной группе |
| H. Auto на последнем слайде | PASS: завершение, затем `endOfShow`, без закрытия |
| I. Auto + click-группа | PASS: после auto остаётся отдельный click-шаг |
| J. Регрессия On Click FIX 2.1 | PASS на `long-animation.pptx` |
| K. Устаревший auto-timer | PASS: после seek ожидание 3,5 с не перезапускает эффект |
| L. Close во время auto | PASS: `closed`, 0 миниатюр, повторное открытие работает |

Ограничение: синтетический `auto-text.pptx` анимирует текстовый shape целиком
(Fade); анимация по буквам/словам из реального PPTX владельца не проверена —
это остаётся физической приёмкой. Сопоставление с PowerPoint через COM не дало
достоверного чтения `SlideShowView.SlideIndex` в текущем окружении; статус
сравнения — PENDING, а не PASS.

## 3. Контракт адаптера

`OoxmlAdapter` — стабильная граница; App не обращается к store/renderer.

```ts
open(bytes, fileName): Promise<void>
close(): Promise<void>
nextStep(): Promise<ActionOutcome>
previousStep(): Promise<ActionOutcome>
completeCurrentStep(): Promise<ActionOutcome>
goToSlide(index): Promise<ActionOutcome>
getState(): AdapterState
getCapabilities(): Capabilities
subscribeEvents(listener): () => void
```

`AdapterState`:

```ts
generation, loaded, loading, fileName,
slideIndex, slideCount,
stepIndex, stepCount: number | null,
phase: 'idle'|'loading'|'ready'|'running'|'complete'|'seeded'|'error'|'closed',
animationRunning, isComplete, isAtEnd, presenting, lastAction
```

`ActionOutcome.kind`:

- `animationStarted` — группа запущена/следующий шаг начат;
- `animationCompleted` — активная группа завершена без смены слайда;
- `animationReverted` — Previous восстановил предыдущий шаг;
- `slideChanged` — сменился слайд;
- `endOfShow` — достигнут конец показа;
- `held` — состояние не изменилось (например, Previous в начале);
- `rejected`, `cancelled`, `unsupported`, `error`.

`stepIndex` — число фактически запущенных клик-групп, `stepCount` — точное
число групп. Total считается один раз на слайд отдельным probe-контроллером и
кэшируется; при недоступности возвращается `null`, а не вымышленное число.

Состояние `animationRunning` для групп с CSS проверяет `getAnimations()` на
целевых элементах; для групп без CSS используется временное окно. GUI
обновляется только при изменении сигнатуры фазы/шага, а не каждый кадр.

### 3.1. Локальный API viewer

В vendored viewer добавлены документированные методы:

```ts
enterInContainerPresentation(): void
getPresentationState(): PresentationRuntimeState
completeCurrentStep(): boolean
getDeckThumbnailModel(): DeckThumbnailModel
```

`enterInContainerPresentation` заменяет прямое обращение к внутреннему store в
адаптере; `getPresentationState` объединяет `presentationPlayback.getState()` и
store-поля; `getDeckThumbnailModel` отдаёт уже разобранные слайды, layout/master
и media URLs, чтобы не вызывать `loadSlideThumbnail` (новый `PptxHandler`) для
каждой миниатюры.

## 4. Очередь, поколения и отмена

`CommandDispatcher`:

- ёмкость FIFO **32**; при переполнении запись получает `queueFull` и причину;
- OperationId `g<generation>-op-<seq>`;
- история 200 записей, в UI показываются последние 10;
- `FleetSimulator` хранит отдельно `accepted` и `settled` (по 200);
- `cancelPending` отменяет очередь и помечает выполняемую операцию; adapter
  дополнительно проверяет generation;
- `cancelGeneration` отменяет только команды указанного поколения;
- Open/Close отменяют ожидающие навигационные команды, не дожидаясь всей
  очереди.

Open и Close не считаются завершёнными по одному кадру: результат — фактическое
завершение adapter-операции или явная ошибка.

## 5. Воспроизводимая модификация OOXML

Выбран вариант **C: локальная source-сборка необходимых upstream-пакетов**.

- `vendor/pptx-vanilla-viewer/src` — исходники `viewers/pptx/packages/vanilla/src`
  upstream commit `f9cd986...` (тесты удалены).
- `vendor/pptx-vanilla-viewer/dist` — собранный `tsup` runtime; закоммичен,
  поэтому чистый `npm ci` прототипа не требует node_modules upstream.
- `vendor/pptx-viewer-locales` — собранный внутренний locale bundle.
- `patches/0001`–`0004` — изменения playback/controls/PptxViewer и новый
  tracked controller.
- `patches/0005` — рекомендуемый чистый upstream-патч `advanceMainSequence`.
- `src/vendor/ooxml-ui-pptx.ts` — runtime shim поверх установленного
  `ooxml-ui/pptx`; исправляет только порядок seek/early-return, не переписывает
  минифицированный JS.

Сборка:

```powershell
cd prototypes\ooxml-controller\vendor\pptx-vanilla-viewer
npm ci
npm run build
```

Проверено: после удаления `node_modules` и `npm ci` сборка `dist` успешна.
Алиас Vite:

```ts
pptx-vanilla-viewer -> vendor/pptx-vanilla-viewer/dist/index.js
ooxml-ui/pptx       -> src/vendor/ooxml-ui-pptx.ts
ooxml-ui/pptx-upstream -> node_modules/ooxml-ui/dist/pptx/index.mjs
```

npm-пакет `pptx-vanilla-viewer@4.10.1` остаётся установленным **только для
типов**; runtime берётся из vendored dist.

## 6. Результаты Previous

Проверено на `effects-corpus.pptx` (visibility до/после) и `wheel`:

| Сценарий | Результат |
|---|---|
| C1 Previous после Appear | PASS: шаг 1→0, visibility восстановлена |
| C2 после Disappear | PASS |
| C3 после Fade | PASS |
| C4 после Wheel | PASS: второй overlay скрыт |
| C5 после нескольких групп | PASS на wheel (2→1) |
| C6 во время активной анимации | PASS: откат к предыдущему шагу, без смены слайда |
| C7 повторный Next после Previous | PASS: группа снова запускается |
| C8 возврат с последующего слайда | PASS: seeded, следующий Previous перезапускает слайд |

Ограничение: восстановление проверено по visibility/step и базовым визуальным
состояниям; сложные накопленные transform/opacity/fill/mask комбинации не
сравнивались попиксельно. Медиа и триггеры намеренно не перезапускаются.

## 7. Lifecycle и миниатюры

- Ошибка загрузки (ZIP без `presentation.xml`) даёт фазу `error`, сообщение и не
  оставляет opened; следующий корректный файл открывается.
- Close во время анимации: 0 дочерних элементов viewer, 0 миниатюр, фаза
  `closed`; повторное открытие работает.
- Close во время подготовки 105 миниатюр: старые узлы очищаются, новый файл
  открывается без ошибок.
- 10 циклов open/close: ошибок нет; heap 46→78 МБ (ленивые chunk’и + runtime;
  длительный soak не проводился).
- 35 слайдов: 35 кнопок, 9 готовых миниатюр сразу, 18 после прокрутки, переход
  на 35.
- 105 слайдов: 105 кнопок, 9 сразу, 18 после прокрутки, переход на 105.
- Миниатюры строятся из уже разобранной модели (`getDeckThumbnailModel`), а не
  через повторный `PptxHandler` на каждый слайд; рендер ограничен видимой
  областью и паузой во время активной анимации.

## 8. Единый маршрут ввода

- Next/Previous кнопки и ArrowLeft/Right, PageUp/PageDown используют один
  `canNavigate`: загрузка/закрытие блокируют, активная анимация — нет.
- Keyboard listener регистрируется один раз в capture-фазе, не пересоздаётся
  на каждый render и останавливает внутренний keyboard-путь движка для
  навигационных клавиш.
- Клик по пустой сцене и по неинтерактивной фигуре перехватывается capture
  listener’ом адаптера и уходит в dispatcher.
- `data-pptx-anim-trigger`, `data-pptx-action`, медиа и ссылки остаются
  классификацией движка; триггер не создаёт лишний Next.
- Миниатюры не имеют прямого fallback-вызова `goToSlide`; без dispatcher клик
  игнорируется.
- Внутренняя ссылка `ppaction://hlinksldjump`: парсер помечает фигуру
  `data-pptx-action=click`, но не привязывает target к модели; клик инертен.
  E2 — **FAIL/ограничение парсера**, не PASS. Внешняя ссылка E6 безопасна: нет
  навигации/внешних запросов.

## 9. Wheel и плавность

Измерение в **Tauri WebView2**, не headless:

- 151 кадр за 2,5 с ≈ 60,4 fps;
- p50 16,7 мс, p95 16,9 мс, p99 16,9 мс, max 17 мс;
- 0 кадров >33 мс, 0 >50 мс;
- 5 DOM-мутаций за окно;
- фаза после завершения — `ready`, шаг 2/3.

Причина прежнего субъективного отличия не подтверждена как потеря кадров:
рендерер в Tauri выдаёт ровные кадры. Возможны различия easing/длительности
Wheel относительно PowerPoint. Попиксельное сравнение не выполнялось.
Диагностическое состояние обновляется только при смене сигнатуры, поэтому
React не перерисовывается каждый кадр.

## 10. Матрица пакета 2.1

| Проверка | Статус |
|---|---|
| A1 Next во время последней анимации + следующий слайд | PASS |
| A2 последняя анимация последнего слайда | PASS |
| A3 несколько последовательных групп | PASS (wheel/effects) |
| A4 параллельная группа | PASS: 1 шаг/2 группы, seek не меняет слайд |
| A5 automatic after previous | PARTIAL: эффект выполняется, точный autorun не сравнивался |
| A6 delay | PARTIAL: не отдельный fixture |
| B1 3 Next ×120 мс | PASS по результатам: start/complete/start, 3 записи |
| B2 10 Next | PASS: все операции имеют результат |
| B3 быстрые Next/Previous | PASS в базовом сценарии |
| B4 удержание ArrowRight | PASS: все шаги, затем end-of-show/held без падения |
| B5 быстрые кнопки | PASS |
| B6 смешанные кнопки/клавиатура | PASS: один dispatcher |
| B7 переполнение очереди | PASS: 13 из 45 `queueFull` с причиной |
| Block generation/cancel | PASS: старая колода не влияет на новую |
| Open/Close | PASS: ошибка, close во время анимации/миниатюр, 10 циклов |
| F1 35 слайдов | PASS |
| F2 105 слайдов | PASS |
| F3 навигация во время подготовки | PASS |
| F4 смена материала во время подготовки | PASS |
| G1 Wheel | PASS по кадрам; визуальное сравнение PARTIAL |
| G2 полупрозрачные фигуры | PASS |
| G3 видео | PASS |
| G4 аудио | PASS |
| G5 offline | PASS |
| G6 Tauri Controller | PASS |
| G7 egui lifecycle | PASS |
| G8 Agent без WebView2 | PASS |
| E1 обычный клик | PASS через dispatcher |
| E2 внутренняя гиперссылка | FAIL/PENDING: parser не отдаёт target |
| E3 триггер | PASS |
| E4 клик по медиа | PARTIAL: движок, отдельный smoke не завершён |
| E5 клик по миниатюре | PASS |
| E6 внешняя ссылка | PASS: нет навигации/запросов |
| Deep Previous CSS state | PARTIAL: visibility/step, не все transform/fill/mask |
| Physical acceptance | PASS для проверенных владельцем сценариев FIX №2.1.1; остальной корпус не покрыт |

## 11. Сборка и проверки

Артефакт текущей сборки:

- Release EXE: `prototypes\ooxml-controller\src-tauri\target\release\presentator-ooxml-prototype.exe`.
- Размер: **18 875 392 байт**.
- SHA-256: `0C09125F3B3E6F6921FDB217159C20F533ADCF5E240C53B77515E90CB490907D`.

Выполнено:

- `npm ci` прототипа и vendored viewer.
- `npm run typecheck`, `npm run build`.
- `cargo check` прототипа.
- `npx tauri build --no-bundle`.
- `git diff --check`, `scripts/scan_ui_symbols.py`.
- Реальные сценарии в браузере Edge и Tauri WebView2 через CDP.

Не выполнялось (запрещено/не требовалось):

- полный `cargo test` Presentator, Clippy, audit;
- полный Release Presentator, Fleet Lab, Vinteo;
- физическая приёмка владельцем, DPI 125/150 %, несколько мониторов;
- отсутствие WebView2 на чистой машине;
- попиксельное сравнение Wheel/Morph с PowerPoint.

## 12. Ограничения и следующий шаг

1. Официального upstream API in-container/step пока нет; используется
   локальная source-сборка и shim. При обновлении upstream нужно перенести
   патчи.
2. Внутренние `ppaction://hlinksldjump` не навигируют: парсер не связывает
   `r:id` с target; нужен upstream-фикс парсера.
3. Previous восстанавливает базовые состояния; сложные накопленные эффекты,
   медиа-состояние и триггеры не гарантируются.
4. Быстрый клик во время анимации семантически завершает группу; это не потеря,
   но UI должен объяснять `animationCompleted`.
5. Память/длительный soak и 200-слайдовые презентации не проверены; 105
   проверено.
6. Физическая приёмка на реальных PPTX и устройствах остаётся обязательной.

Физическая проверка FIX №2.1.1 владельцем завершена для проверенных сценариев.
Пакет №3 затем выполнил очистку без изменения OOXML runtime; его результаты —
[15_CLEANUP_RESULTS.md](15_CLEANUP_RESULTS.md).

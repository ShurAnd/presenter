# 13. Проверка OOXML, Tauri 2 и WebView2

Пакет №2 Architecture v2. Изолированный прототип, проверка реального
ChristopherVR/ooxml, а не только README. Production-модули Presentator,
Fleet Protocol 4, Native-runtime Agent и старый операторский PowerPoint не
изменялись.

## 1. Итог

**Пакет №2.0 завершён с ограничениями; пакет №2.1 и FIX №2.1.1 завершены.**
FIX №2.1.1 прошёл физическую проверку владельца в проверенных сценариях;
остальной корпус, DPI и отмеченные ниже ограничения этим не закрываются.
**Решение: C — OOXML пригоден для контролируемого пилота; замена операторского
PowerPoint сейчас — NO-GO.**

Документ описывает исходную проверку 2.0. Доработка управления, Previous,
очереди, lifecycle, миниатюр и Wheel — в
[14_OOXML_PLAYER_CONTROL.md](14_OOXML_PLAYER_CONTROL.md). В 2.1 локальная
source-сборка OOXML доказала возможность исправлять runtime: Next во время
последней анимации больше не переключает слайд, базовый step-level Previous
работает, команды имеют явные результаты и поколения.

Что подтверждено практически:

- PPTX открывается и рисуется в обычном HTML-контейнере без Fullscreen.
- 16:9 и 4:3, текст, изображения, таблицы, диаграммы, SmartArt, прозрачность,
  наложение объектов и масштабирование при изменении размера окна работают
  на проверочном корпусе.
- Прямые анимационные шаги (Appear/Disappear/Fade/Wheel, последовательные
  группы), интерактивный триггер по клику на фигуру, встроенное видео и аудио,
  переход Morph и внутренние переходы работают.
- Tauri 2 + React + TypeScript + Vite + WebView2 собираются в автономный EXE
  без dev server, CDN и Node.js на машине пользователя.
- Один EXE с режимами `controller` (Tauri), `egui` (eframe) и `agent`
  (headless, без Tauri/WebView2) проверен по варианту B — повторный запуск
  того же файла с другими аргументами.
- Внешние гиперссылки блокируются, произвольный filesystem/shell IPC не
  выдан, CSP и capabilities ограничены.

Что остаётся блокирующим для production:

- Официального публичного API «показ в контейнере» и step state/events нет.
  В 2.1 используется локальная source-сборка с документированными методами;
  это нужно поддерживать при обновлении upstream.
- Step-level Previous реализован базово через восстановление состояния; сложные
  накопленные transform/opacity/fill/mask, медиа и триггеры не гарантируются.
- Внутренняя ссылка `ppaction://hlinksldjump` не навигирует: парсер не отдаёт
  target в модели. Внешние ссылки безопасно блокируются.
- Быстрый клик во время анимации завершает активную группу; это семантика
  PowerPoint, но UI обязан показывать `animationCompleted`, а не «потерю».
- Реальный корпус пользователя, DPI 125/150 %, несколько мониторов,
  200-слайдовые презентации и длительная нагрузка не проверены. Отсутствие
  WebView2 физически не проверялось.

## 2. Исходное состояние и метод

- Ветка: `v3.2`.
- Исходный HEAD: `5180ff9cec02f17b1e7b7c3cce5d9393d63d23e0`
  («docs(architecture-v2): audit existing architecture and define migration
  roadmap»).
- Версия Presentator: 3.2.0; Fleet Protocol 4; `.fleet` 2;
  `.presentatorpack` 1.
- Рабочее дерево на старте чистое.
- Прототип создан только в `prototypes/ooxml-controller/`; production-код не
  менялся.
- OOXML изучен по исходному коду upstream-репозитория, а не только по
  README. Для проверки использовались реальные fixtures upstream, две
  синтетические презентации, созданные через PowerPoint COM, и браузер
  Edge/WebView2, управляемый Playwright по CDP.
- Полный `cargo test` Presentator, Clippy, `cargo audit`, полный Release
  Presentator, Vinteo и Fleet Lab в этом пакете не запускались.

Машина проверки:

| Параметр | Значение |
|---|---|
| ОС | Windows 10 Pro 10.0.19045, x64 |
| CPU | Intel Core i7-8700K, 6 ядер / 12 потоков |
| RAM | 15,9 ГБ |
| WebView2 Runtime | 158.0.4370.61 (Evergreen) |
| Node.js / npm | 26.13.0 / 11.20.0 (только сборка) |
| Rust | 1.98.1 |

## 3. Зафиксированные версии, лицензии и происхождение

### 3.1. OOXML

| Компонент | Версия / коммит |
|---|---|
| ChristopherVR/ooxml | commit `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996` |
| `pptx-vanilla-viewer` | **4.10.1** (используется прототипом) |
| `pptx-react-viewer` | 5.10.1 (исследован, не используется) |
| `ooxml-core` | 2.14.1 |
| `ooxml-ui` | 2.13.1 |
| npm lock | `prototypes/ooxml-controller/package-lock.json` |
| Лицензия | Apache-2.0 |

`pptx-vanilla-viewer` — zero-framework binding. Он выбран потому, что его
`next()`/`prev()` хотя бы в состоянии показа используют общий build-aware
шаг. React-handle `goNext`/`goPrev` в `pptx-react-viewer` — обычный
`activeSlideIndex ± 1`, то есть переход по слайдам, а не по анимационным
шагам. `setMode('present')` в React-биндинге также входит в Fullscreen.

### 3.2. Транзитивные npm-зависимости

| Пакет | Версия | Лицензия | Назначение |
|---|---|---|---|
| `jszip` | 3.10.2 | MIT (двойная MIT OR GPL-3.0) | ZIP-контейнер PPTX |
| `fast-xml-parser` | 5.12.1 | MIT | XML |
| `dompurify` | 3.5.1 | MPL-2.0 OR Apache-2.0 | Санитизация HTML |
| `lucide` | 1.89.0 | ISC | Иконки |
| `opentype.js` | 2.0.0 | MIT | Шрифтовые метрики |
| `html2canvas-pro` | 2.6.6 | MIT | Экспорт PNG (не используется прототипом) |
| `jspdf` | 4.2.1 | MIT | Экспорт PDF (не используется прототипом) |
| `react` / `react-dom` | 19.3.1 | MIT | Оболочка UI |
| `vite` | 8.4.2 | MIT | Сборка frontend |
| `typescript` | 7.0.2 | Apache-2.0 | Проверка типов |
| `@vitejs/plugin-react` | 6.3.1 | MIT | React plugin |

Полные тексты Apache-2.0, NOTICE upstream и THIRD-PARTY-LICENSES лежат в
`prototypes/ooxml-controller/licenses/`. Перечень лицензий прототипа —
`prototypes/ooxml-controller/THIRD_PARTY.md`.

### 3.3. Tauri и Rust

| Компонент | Версия |
|---|---|
| `tauri` | 2.13.0 |
| `tauri-build` | 2.8.0 |
| `@tauri-apps/cli` | 2.13.0 |
| `eframe` / `egui` | 0.31.1 |
| `webview2-com` (транзитивно) | 0.39.1 |
| `tauri-runtime-wry` | 2.13.0 |

Точные версии Rust-зависимостей зафиксированы в
`prototypes/ooxml-controller/src-tauri/Cargo.lock`. Плавающих `latest` в
готовом прототипе нет.

## 4. Что представляет собой OOXML Player

### 4.1. Устройство

ChristopherVR/ooxml — монорепозиторий с ядром `ooxml-core`, общим UI
`ooxml-ui` и пятью bindings (React, Vue, Angular, Svelte, vanilla).
`pptx-vanilla-viewer` содержит собственный vanilla-renderer и использует
`ooxml-core`/`ooxml-ui` для парсинга, геометрии, анимаций и общих элементов
управления.

Отрисовка — DOM + SVG + HTML, не canvas:

- текст — HTML-элементы с измеренными шрифтовыми метриками;
- фигуры — SVG/HTML, таблицы — HTML, диаграммы и SmartArt — DOM/SVG;
- изображения и медиа — `<img>`, `<video>`, `<audio>` с `blob:` URL;
- слайд целиком масштабируется CSS `transform: scale(...)` и вписывается в
  контейнер.

Это даёт хорошую читаемость текста и таблиц, но означает, что точность
зависит от браузерного шрифтового стека, а не от рендерера PowerPoint.

### 4.2. Публичный API

Основная точка входа:

```ts
createPptxViewer(container: HTMLElement, options?: PptxViewerOptions): PptxViewerInstance
```

Проверенные публичные методы `PptxViewerInstance`:

| Метод | Поведение |
|---|---|
| `loadFile(blob \| ArrayBuffer \| Uint8Array)` | Загрузить PPTX из памяти |
| `loadUrl(url)` | Загрузить по URL (прототип не использует) |
| `next()` / `prev()` | Следующий/предыдущий **слайд**; в состоянии `presenting` — build-aware шаг |
| `goToSlide(index)` | Перейти к слайду (clamp) |
| `getSlideCount()` / `getCurrentSlide()` | Количество/текущий слайд |
| `enterPresentation()` / `exitPresentation()` | Войти/выйти из **настоящего Fullscreen** |
| `setEditable(false)` / `setReadOnly(true)` | Отключить редактирование |
| `setShowToolbar(show)` | Скрыть/показать toolbar |
| `destroy()` | Освободить DOM, listeners, Blob URL, handler |
| `onLoad` | Загрузка завершена |
| `onSlideChange(index)` | Смена слайда |
| `onPresentationChange(presenting)` | Вход/выход из Fullscreen |
| `onHyperlinkClick(link)` | Перед переходом; `false` отменяет |
| `onError(message, error)` | Ошибка загрузки/сохранения |

Опции, важные для прототипа: `source`, `editable: false`, `readOnly: true`,
`showToolbar: false`, `showThumbnails: false`, `showCompatibilityToasts:
false`, `allowExternalContent: false`, `googleFonts: false`.

### 4.3. Ключевая развилка: `next()` и режим показа

В исходниках vanilla-binding:

```ts
next: () => {
  const state = store.get();
  if (!state.presenting) {
    goToSlide(state.currentSlide + 1);
    return;
  }
  const step = resolveShowForward({
    currentIndex: state.currentSlide,
    currentSlide: state.slides[state.currentSlide],
    showOrder: showOrder(),
    endOfShow: state.endOfShow,
    loop: state.presentationProperties.loopContinuously === true,
    endWithBlackSlide: getEndWithBlackSlide?.() !== false,
    zoomExcursion: playback.peekZoomExcursion(),
    advanceBuild: () => playback.advance(),
  });
  // ... build step / slide / end-of-show
}
```

То есть **`next()` является анимационным шагом только при
`state.presenting === true`**. Публичный `enterPresentation()` выставляет этот
флаг, но одновременно вызывает browser Fullscreen API. Публичного
`enterPresentation({ fullscreen: false })` или иного «показа в контейнере»
нет.

Прототип обходит это, выставляя внутренний store:

```ts
viewer.store.set({ presenting: true, endOfShow: false });
```

Это позволило проверить движок в обычном контейнере, но является
**неподдерживаемой зависимостью от внутренностей**. В production её
использовать нельзя.

### 4.4. Анимационный runtime

Внутри `ooxml-ui/pptx` есть:

- `TimelineEngine` — чистая машина клик-групп: `advance()`, `peekNext()`,
  `advanceInteractive(triggerShapeId)`, `advanceHover(...)`;
- `PresentationAnimationController` — обёртка для одного слайда;
- `PresentationPlayback` в vanilla-binding — проигрывание групп, CSS
  keyframes, медиа-команды, auto-advance, переходы.

Публично ни `TimelineEngine`, ни `PresentationAnimationController`, ни
`PresentationPlayback` не экспонированы как стабильный API. Прототип читает
`viewer.renderer.presentationPlayback.isComplete()` только для диагностики.

`isComplete()` означает «все клик-группы текущего слайда раскрыты», а не
«анимация сейчас не проигрывается». Публичного `isAnimating()` нет.

### 4.5. Previous

`prev()` в состоянии показа вызывает `resolveShowBackward`. Для того же
слайда это не откат анимационного шага: движок либо переходит на предыдущий
слайд, либо возвращает `held`. В исходниках прямо зафиксировано:

> This engine has no granular "step backward through this slide's own
> click-groups" operation (going Previous is slide-level; see
> `PresentationAnimationController.completeAll`).

Практическая проверка Wheel-сценария: после двух шагов Previous вернул
`held`, второй overlay остался видимым. Это одно из главных ограничений для
Presentator: физическая стрелка «назад» в PowerPoint откатывает шаг, а OOXML
сейчас — нет.

**2.1:** в локальной source-сборке добавлен базовый step-level Previous
(`TrackedPresentationAnimationController` + `retreat()`); Appear/Disappear/
Fade/Fly/Wipe/Zoom/Spin/Wheel/Motion Path восстанавливаются по visibility/step.
Сложные накопленные CSS-состояния, медиа и триггеры не гарантируются. **FIX
2.1.1** добавил единый controller proxy, поэтому автоматически запущенные
группы (slide-entry, with/after previous, auto-chain) также завершаются Next без
смены слайда. См. `14_OOXML_PLAYER_CONTROL.md`.

### 4.6. Триггеры, гиперссылки, медиа

- **Интерактивные триггеры** поддержаны: `TimelineEngine.hasInteractiveSequence`,
  `advanceInteractive`, `interactiveTriggerShapeIds`. Синтетическая
  `trigger-click.pptx` (button → Fade oval) проверена: овал скрыт, клик по
  canvas не раскрывает его, клик по кнопке раскрывает.
- **Гиперссылки**: `onHyperlinkClick` вызывается до действия; возврат `false`
  отменяет переход. Внешняя ссылка `https://example.com/...` была
  заблокирована, новых окон и сетевых запросов нет. Внутренняя ссылка на
  слайд в прототипе отдельно не проверялась.
- **Медиа**: встроенные `video`/`audio` декодируются в `blob:` URL.
  `audio-embed.pptx` проиграл аудио до конца; `media-start-modes.pptx`
  после шага показал автоматически играющее видео (`currentTime` рос,
  `paused=false`). Внешнего API Play/Pause/Stop у instance нет; клик по
  медиа-фигуре обрабатывает сам движок.

### 4.7. Редактор и контейнер

- `editable: false`, `readOnly: true`, `showToolbar: false`,
  `showThumbnails: false` убирают редактор и лишние панели.
- В состоянии показа движок всё равно монтирует собственную нижнюю панель
  показа; прототип скрывает её CSS, потому что навигацию ведёт свой
  dispatcher.
- Проигрыватель работает внутри обычного `<div>`; размеры и позиция
  контейнера соблюдаются. Полноэкранный режим не требуется для отрисовки,
  но и публичного «показа без Fullscreen» нет.

### 4.8. Известные ограничения upstream

- Нет публичного in-container show API.
- Нет публичного step index/step count/step events.
- Нет step-level Previous.
- Нет внешнего API управления встроенным медиа и триггерами.
- `goNext` в React-handle — слайд+1, не шаг.
- Шрифты: `googleFonts:false`; используется системный шрифтовой стек, полной
  подстановки шрифтов PowerPoint нет.
- Большой bundle: основной JS ≈ 8,78 МБ minified (≈ 2,6 МБ gzip) из-за
  парсера, рендереров, диаграмм, SmartArt, экспорта.
- Память WebView2 высокая для настольного приложения (см. раздел 7).
- Быстрые клики во время активной анимационной группы могут быть
  проглочены gating-логикой `nextAc`/`concurrent`.
- ZIP/XML обрабатываются движком; отдельных лимитов на zip bomb и глубину
  XML прототип не задаёт.

## 5. Прототип

### 5.1. Состав

```text
prototypes/ooxml-controller/
├── src/
│   ├── App.tsx                    # минимальный React-shell
│   ├── main.tsx
│   ├── styles.css
│   └── engine/
│       ├── OoxmlAdapter.ts        # единственный слой, знающий про player
│       └── CommandDispatcher.ts   # OperationId + Fleet-симулятор
├── src-tauri/
│   ├── src/lib.rs                 # Tauri entry
│   ├── src/main.rs                # modes: controller/egui/agent
│   ├── tauri.conf.json            # CSP, окно, build
│   ├── capabilities/default.json  # только core:default
│   └── Cargo.toml / Cargo.lock
├── fixtures/                      # проверочный PPTX-корпус
├── scripts/                       # генераторы fixtures через PowerPoint COM
├── licenses/                      # Apache-2.0, NOTICE, THIRD-PARTY
├── THIRD_PARTY.md
├── package.json / package-lock.json
├── vite.config.ts
└── README.md
```

### 5.2. Адаптер

`OoxmlAdapter` предоставляет ровно проверяемые операции:

```ts
open(bytes, fileName): Promise<void>
close(): Promise<void>
nextStep(): Promise<ActionOutcome>
previousStep(): Promise<ActionOutcome>
goToSlide(index): Promise<ActionOutcome>
getState(): AdapterState
getCapabilities(): Capabilities
subscribeEvents(listener): () => void
```

`ActionOutcome.kind`:

- `animation` — шаг анимации выполнен (слайд не изменился);
- `slide` — слайд изменился;
- `endOfShow` — достигнут конец показа;
- `held` — движок не изменил состояние (например, Previous на первом шаге);
- `unsupported` — операция недоступна;
- `error` — ошибка исполнения.

`getCapabilities()` явно возвращает:

```ts
open: true
close: true
nextStep: 'partial-internal'
previousStep: 'partial-internal'
goToSlide: 'public-implemented'
inContainerPresentation: 'partial-internal'
animationStepObservation: 'partial'
hyperlinksAndTriggers: 'engine-internal-unverified'
media: 'engine-internal-unverified'
```

Это честная карта: `nextStep`/`previousStep` работают, но для показа в
контейнере используется внутренний флаг; step observation — только
«завершено/не завершено».

### 5.3. Единый маршрут команд

```text
User Input → CommandDispatcher → OoxmlAdapter → OOXML Player
                         ↘ FleetSimulator (одна запись OperationId)
```

- Каждый ввод получает `op-N`.
- Очередь `tail` не даёт двум adapter-вызовам выполняться одновременно.
- FleetSimulator получает каждую операцию ровно один раз.
- Событие `onSlideChange` не создаёт новую команду.
- Операция имеет результат `animation/slide/held/endOfShow/error`.
- Ограничение: очередь сериализует вызовы, но не ждёт завершения анимации;
  движок может проглотить клик (см. 7.6).

Клик по canvas и клик по гиперссылке обрабатываются движком и **не**
проходят через dispatcher. Это осознанно показано в диагностике; для
production нужен единый input layer на стороне движка или его API.

### 5.4. Интерфейс

- Кнопка открытия локального PPTX.
- Центральная область текущего слайда.
- Горизонтальная лента миниатюр.
- Previous/Next, счётчик слайдов.
- Индикатор «шаги завершены / есть шаги / неизвестно».
- Кнопка закрытия.
- Компактная диагностика: capabilities, последнее действие, состояние
  движка, последние OperationId.

### 5.5. Один EXE

Прототип использует вариант B — повторный запуск того же EXE с другими
аргументами:

```powershell
presentator-ooxml-prototype.exe --mode=controller   # Tauri + WebView2
presentator-ooxml-prototype.exe --mode=egui         # eframe window
presentator-ooxml-prototype.exe --mode=egui --auto-close
presentator-ooxml-prototype.exe --mode=agent        # headless, без Tauri
```

Вариант A (переключение Tauri и egui внутри одного процесса) не
реализовывался: у Tauri/eframe разные event loop и требования к main thread,
а WebView2 добавляет собственные ограничения. Один EXE не требует одного
event loop; вариант B выбран как более надёжный.

## 6. Сборка и запуск

### 6.1. Требования для запуска

- Windows 10/11 x64.
- Microsoft Edge WebView2 Runtime (Evergreen) — только для режима
  `controller`.
- Node.js **не нужен**.
- Microsoft PowerPoint **не нужен**.
- Интернет **не нужен**.

### 6.2. Сборка

```powershell
cd prototypes\ooxml-controller
npm ci
npm run typecheck
npm run build
npx tauri build --no-bundle
```

Готовый файл:

```text
prototypes\ooxml-controller\src-tauri\target\release\presentator-ooxml-prototype.exe
```

### 6.3. Проверочный корпус

| Файл | Проверка |
|---|---|
| `wheel-transparent-table.pptx` | 3 полупрозрачных Wheel-overlay поверх таблицы, один слайд |
| `trigger-click.pptx` | Интерактивный триггер: кнопка раскрывает овал |
| `effects-corpus.pptx` | 11 слайдов: Appear, Exit, Fade, Fly, Wipe, Zoom, Spin, Wheel, Motion Path, sequential/parallel, text |
| `smartart-chart-table-mix.pptx` | SmartArt cycle/hierarchy/pyramid, bar chart, table |
| `slide-size-centering.pptx` | 4:3 и центрирование |
| `master-layout-inheritance-fills.pptx` | Master/layout/fills |
| `fidelity-showcase.pptx` | Общая точность отрисовки |
| `transitions-animations.pptx` | Переходы и анимации |
| `morph-shape-swap.pptx` | Morph-переход, 2 слайда |
| `media-start-modes.pptx` | Встроенное видео и режимы старта |
| `audio-embed.pptx` | Встроенное аудио |
| `hyperlink-action.pptx` | Внешняя гиперссылка (должна блокироваться) |
| `animation-after-effect.pptx`, `animation-builds-color.pptx`, `canvas-interaction.pptx` | Дополнительные upstream-fixtures |

Синтетические файлы созданы скриптами `scripts/make-wheel-fixture.ps1`,
`scripts/make-effects-fixture.ps1` и `scripts/make-trigger-fixture.ps1`.
PowerPoint использовался только как авторский инструмент; прототип от него
не зависит. Пользовательские презентации в репозиторий не включены.

## 7. Результаты проверок

### 7.1. Сборка

| Проверка | Результат |
|---|---|
| `npm ci --no-audit --no-fund` | PASS, 122 пакета, lock-файл воспроизводим |
| `npm run typecheck` | PASS |
| `npm run build` | PASS |
| `cargo check` в `src-tauri` | PASS |
| `npx tauri build --no-bundle` | PASS |
| `git diff --check` | PASS (перед коммитом) |
| Полный `cargo test` Presentator | NOT RUN — запрещён заданием |
| Clippy, `cargo audit` | NOT RUN — запрещены заданием |
| Полный Release Presentator | NOT RUN — не требовался |

### 7.2. Размеры и производительность

Значения ниже относятся к пакету 2.0. Актуальные размеры/замеры 2.1 —
в `14_OOXML_PLAYER_CONTROL.md`.

| Показатель | Значение |
|---|---|
| Release EXE | **17 289 216 байт** |
| SHA-256 EXE | `D554C902D4ABCCF79B18914E297AE84E901A35086A8E97547A4E9240F5EC8E2E` |
| Frontend dist | 15 125 914 байт, 90 файлов |
| Основной JS | 8 775,99 кБ minified; 2 599,30 кБ gzip |
| CSS | 211,38 кБ; 29,87 кБ gzip |
| Запуск: окно | 408 мс |
| Запуск: CDP готов | 985 мс |
| First contentful paint | 728 мс |
| DOMContentLoaded | 644 мс |
| Открытие wheel PPTX | 446 мс до имени, 502 мс до первой миниатюры |
| Открытие PPTX 36,8 МБ (12 слайдов, медиа) | 1 168 мс до имени, 1 386 мс до первой миниатюры |
| 10 циклов open/close wheel | 190–311 мс на открытие |
| RAM: процесс EXE | 24,4 МБ WS |
| RAM: WebView2-потомки | 452,6 МБ WS после закрытия; 556,5 МБ с открытой колодой |
| CPU в простое | 0 % за 5 с (12 логических потоков) |
| Анимация | ≈47,4 fps в headless Edge на 1-секундном Wheel-эффекте; не замер Tauri |
| Реакция на Next | состояние применяется до следующего кадра (≤16 мс) |

Сумма Working Set процессов WebView2 завышена: общие страницы учитываются в
каждом процессе. Это не RSS приложения. Память после 10 циклов не
вернулась полностью к стартовой (JS heap 44 → 84 МБ после второй колоды,
65 МБ после close); утечка не доказана, но длительный soak нужен.

### 7.3. Один EXE: lifecycle

| Сценарий | Результат |
|---|---|
| `--mode=agent` | `PROTOTYPE_MODE=agent tauri_initialised=false`, exit 0, 0 процессов-потомков WebView2 |
| `--mode=egui --auto-close` | окно создано и закрыто за 638 мс, exit 0, 0 WebView2, 0 оставшихся процессов |
| `--mode=controller` | окно «Presentator OOXML Feasibility», 1 прямой дочерний `msedgewebview2.exe` (плюс его потомки) |
| Закрытие controller | чистое, 0 оставшихся процессов |
| Повторный controller после egui/agent | PASS |
| egui после controller | PASS |
| Одновременное переключение внутри процесса | не реализовывалось; вариант A не проверен |

Это доказывает минимальный lifecycle одного EXE по варианту B. Это **не**
доказывает перенос production Agent runtime и ShutdownBarrier.

### 7.4. WebView2

- Runtime 158.0.4370.61 обнаружен в системе, приложение запускается.
- `agent` не инициализирует Tauri/WebView2 (проверено по отсутствию
  дочерних процессов).
- Отсутствие WebView2 физически не проверялось: нет чистой машины без
  Runtime. Flutter/Edge-установка системы не менялась. Статус — **PENDING**.
- Tauri 2 использует Evergreen Runtime. Offline Fixed Version и
  автоматическая установка не реализованы; для production нужен отдельный
  установщик/проверка и понятное окно диагностики.
- Прототип не требует WebView2 для `agent`, что важно для Agent-устройств.

### 7.5. Offline и внешние ресурсы

- Собранный EXE загружает ассеты из `http://tauri.localhost` и не требует
  Vite dev server.
- CDP-перехват всех запросов при открытии и переключении слайдов не выявил
  ни одного внешнего URL; запросы только к `tauri.localhost`, `data:`,
  `blob:`.
- CDN, Google Fonts, телеметрия и удалённые шрифты не используются
  (`googleFonts:false`, `font-src 'self' data:`).
- Node.js на машине пользователя не нужен.
- Любая гиперссылка с URL вне `ppaction:` блокируется до перехода
  (`http`, `https`, `file`, `mailto` и т.п.); новых окон нет. Внешняя
  `https://example.com/...` проверена, состояние диагностики —
  `external link blocked: ...`.
- Статус: **PASS для встроенных ассетов и локального PPTX; WebView2 Runtime
  остаётся внешней предпосылкой**.

### 7.6. Быстрые Next/Previous и удержание

Wheel-колода, 3 последовательных overlay-шага:

| Сценарий | 2.0 | 2.1 |
|---|---|---|
| 3 клика Next с интервалом 120 мс | 2 из 3 групп, результат неоднозначен | 3 записи: `animationStarted`, `animationCompleted`, `animationStarted` |
| 10 keydown ArrowRight по 50 мс | все шаги, затем end-of-show/held | то же, каждая операция имеет результат |
| Next с паузой 2,2 с | каждый шаг применяется | то же |
| Previous после двух шагов | `held`; второй overlay видим | шаг 2→1, overlay 2 скрыт (`animationReverted`) |
| Previous на первом шаге | `held` | `held` (остаётся на слайде) |

Вывод 2.0: dispatcher не теряет OperationId, но не может гарантировать
исполнение каждого Next; решение принимает gating движка. В 2.1 добавлены
ограниченная очередь, поколения, явные результаты и локальный source-патч
seek-ветки; подробности — `14_OOXML_PLAYER_CONTROL.md`.

### 7.7. Ошибки файлов и лимиты

| Сценарий | Результат |
|---|---|
| `.txt` | «Выберите файл PPTX/PPSX/POTX/PPTM» |
| Пустой/не-ZIP `.pptx` | «это не ZIP-контейнер PPTX» |
| Файл > 256 МБ | отклоняется до чтения в память (проверка размера в UI) |
| Валидный PPTX после ошибок | открывается, предыдущая колода не разрушена |
| 36,8 МБ PPTX | открывается за 1,17 с, ошибок нет |

Ограничение 256 МБ — прототипное. Оно не заменяет лимиты upstream и не
защищает от zip bomb/XML-глубины; это follow-up.

### 7.8. Визуальная проверка

Скриншоты: `docs/architecture-v2/evidence/`.

- 16:9 и 4:3: корректное вписывание, чёрные поля/центрирование, контент не
  обрезается.
- Таблица, bar chart, SmartArt cycle/hierarchy/pyramid — визуально
  корректны на синтетическом корпусе.
- Wheel-overlay: полупрозрачность, порядок появления, конечное состояние —
  совпадают с PowerPoint-референсом; точная покадровая траектория masked
  reveal не сравнивалась.
- Morph: переход 1→2 происходит без ошибок; покадровая точность не
  сравнивалась.
- Шрифты: на тестовой машине используется системный стек; полная подстановка
  шрифтов конкретной презентации не гарантируется.

## 8. Матрица совместимости

Статусы: **PASS** — проверено и соответствует; **PARTIAL** — работает с
ограничениями; **FAIL** — не соответствует; **PENDING** — физически не
проверено; **UNSUPPORTED** — операции нет.

### 8.1. Внешний вид

| Сценарий | PPTX | Ожидание PowerPoint | Факт OOXML | Статус |
|---|---|---|---|---|
| 16:9 | smartart-chart-table-mix, effects-corpus | Вписано, пропорции | Вписано, пропорции | PASS |
| 4:3 | slide-size-centering | Вписано, центрировано | 960×720, контент видим | PASS |
| Текст и шрифты | fidelity-showcase, effects-corpus | Системные/встроенные шрифты | Системный стек, метрики близки | PARTIAL |
| Изображения | animation-after-effect, fidelity-showcase | Без искажений | Без искажений | PASS |
| Таблицы | smartart-chart-table-mix | Сетка, заливки, текст | Корректно | PASS |
| Диаграммы | smartart-chart-table-mix | Bar chart, легенда, оси | Корректно | PASS |
| SmartArt | smartart-chart-table-mix | Cycle/hierarchy/pyramid | Корректно | PASS |
| Градиенты | fidelity-showcase | Градиентные заливки | Базово корректно, не сверялось попиксельно | PARTIAL |
| Прозрачность | wheel-transparent-table | 45 % overlay | 45 % overlay | PASS |
| Группы фигур | fidelity-showcase | Групповые трансформации | Базово | PARTIAL |
| Поворот объектов | effects-corpus, fidelity-showcase | Поворот по OOXML | Базово | PARTIAL |
| Наложение объектов | wheel-transparent-table | Overlay поверх таблицы | Корректно | PASS |
| Фон и master | master-layout-inheritance-fills | Наследование layout/master | Открывается, базово | PARTIAL |
| Масштаб при resize | все | Вписаться в контейнер | CSS scale, без обрезки | PASS |
| DPI 125/150 % | — | Чёткий текст | Не проверено | PENDING |
| Несколько мониторов | — | Перенос окна | Не проверено | PENDING |

### 8.2. Анимации

| № | Сценарий | Факт OOXML | Статус |
|---|---|---|---|
| 1 | Появление | Appear, шаг выполнен | PASS |
| 2 | Исчезновение | Exit, шаг выполнен | PASS |
| 3 | Выцветание | Fade | PASS |
| 4 | Вылет | Fly In авторизован, шаг выполнен; точность не сверялась | PARTIAL |
| 5 | Вытирание | Wipe авторизован, шаг выполнен | PARTIAL |
| 6 | Масштабирование | Zoom авторизован, шаг выполнен | PARTIAL |
| 7 | Вращение | Spin (emph preset 8), шаг выполнен | PARTIAL |
| 8 | Колесо с одной спицей | Wheel(1), 3 overlay по клику | PASS |
| 9 | Движение по траектории | Motion path авторизован | PARTIAL |
| 10 | Несколько последовательных | 3 шага на слайде | PASS |
| 11 | Несколько параллельных | with/after previous авторизованы | PARTIAL |
| 12 | Запуск вместе с предыдущей | withPrevious | PARTIAL |
| 13 | Запуск после предыдущей | afterPrevious | PARTIAL |
| 14 | Задержка запуска | delay-условия поддержаны | PARTIAL |
| 15 | Повторение эффекта | repeat-атрибуты не проверялись | PENDING |
| 16 | Анимация текста | 3 абзаца Fade | PARTIAL |
| 17 | Досрочное завершение эффекта | не проверено отдельно | PENDING |
| 18 | Быстрые последовательные Next | 2.0: 2/3; 2.1: start/complete/start, 3 записи | PASS (учёт); seek-семантика |
| 19 | Previous во время анимации | 2.1: откат к предыдущему шагу, без смены слайда | PASS (базово) |
| 20 | Previous после завершения | 2.1: `animationReverted`, состояние восстановлено | PASS (базово) |
| 21 | Последний шаг последнего слайда | end-of-show, без закрытия/падения | PASS |
| 22 | Переход к произвольному слайду | thumbnail/goToSlide на слайд 10 | PASS |

Особый Wheel-сценарий:

| Проверка | Статус |
|---|---|
| Начальное скрытое состояние | PASS |
| Прозрачность | PASS |
| Плавное круговое раскрытие | PARTIAL (не покадрово) |
| Направление раскрытия | PARTIAL |
| Конечное состояние | PASS |
| Последовательность кликов | PASS при паузах; 2.1: rapid-команды учитываются |
| Досрочное завершение | PASS (2.1 seek) |
| Обратная навигация | PASS (2.1 базовый Previous) |

### 8.3. Интерактивность и медиа

| Сценарий | Факт | Статус |
|---|---|---|
| Внутренняя гиперссылка | 2.1: `data-pptx-action=click`, target не в модели; клик инертен | FAIL (парсер) |
| Переход на конкретный слайд по ссылке | не проверено | PENDING |
| Кнопка возврата | не проверено | PENDING |
| Интерактивный триггер | button → Fade oval | PASS |
| Клик по анимируемой фигуре | триггер работает; клик по самой цели отдельно не проверялся | PARTIAL |
| Встроенное видео | 3-секундный ролик играет, `currentTime` растёт | PASS |
| Встроенное аудио | 0,05-секундный файл проигран до конца | PASS |
| Автоматический запуск медиа | media-start-modes | PASS |
| Запуск медиа по клику | движок поддерживает click-триггер; отдельный клик не проверялся | PARTIAL |
| Play/Pause/Stop извне | публичного API нет | UNSUPPORTED |
| Повторение медиа | не проверено | PENDING |
| Автоматические переходы слайдов | не проверено | PENDING |
| Обычные переходы | transitions-animations открывается | PARTIAL |
| Morph | переход происходит, точность не сверялась | PARTIAL |

Для Fleet/NativeAction:

- можно передать: open, close, next step, goTo slide, базовые переходы;
- требуют расширения: previous step (сейчас нет), точный step index,
  подтверждение шага, запуск триггера, управление медиа;
- текущий NativeAction не покрывает step-level backward и медиа-контроль.

### 8.4. Платформа, offline и безопасность

| Сценарий | Факт | Статус |
|---|---|---|
| Локальная сборка frontend | Vite build | PASS |
| Встраивание ресурсов в EXE | Tauri assets, без dev server | PASS |
| Отсутствие CDN | внешних запросов нет | PASS |
| Отсутствие обязательного HTTP-сервера | Tauri protocol | PASS |
| Отсутствие Node.js у пользователя | EXE работает | PASS |
| Локальная загрузка PPTX | `<input type=file>` → bytes | PASS |
| Локальные изображения/медиа | blob/data URL | PASS |
| Внешние шрифты | `googleFonts:false` | PASS |
| Телеметрия | не обнаружена | PASS |
| WebView2 присутствует | 158.0.4370.61 | PASS |
| WebView2 отсутствует | не проверено | PENDING |
| Один EXE, вариант B | controller/egui/agent | PASS |
| Agent без Tauri/WebView2 | headless mode | PASS |
| Production Agent runtime | не переносился | PENDING |
| Ограниченные capabilities | `core:default` | PASS |
| CSP | задан в Tauri и HTML | PASS |
| Ограничение IPC | только core | PASS |
| Ограничение filesystem | нет fs plugin/shell | PASS |
| Запрет внешней навигации | ссылки блокируются | PASS |
| Повреждённый PPTX | ошибка, без падения | PASS |
| Лимит размера | 256 МБ guard | PASS |
| ZIP/XML без зависания | 36,8 МБ открылся за 1,17 с | PARTIAL |
| Освобождение ресурсов | 10 циклов, память не полностью | PARTIAL |
| Производительность анимации | ≈47 fps headless | PARTIAL |

## 9. Необходимые изменения OOXML

Для production-пилота недостаточно адаптера. Нужен один из вариантов:

### 9.1. Минимальный upstream API (предпочтительно)

Добавить в `PptxViewerInstance` документированный объект
`presentation`:

```ts
interface PresentationApi {
  enter(options?: { fullscreen?: boolean }): Promise<void>;
  exit(): Promise<void>;
  getState(): {
    slideIndex: number;
    stepIndex: number;       // 0..stepCount, -1 = нет шагов
    stepCount: number;
    isComplete: boolean;
    isAtEnd: boolean;
  };
  nextStep(): PresentationStepResult;       // без Fullscreen
  previousStep(): PresentationStepResult;   // новый backtrack, не slide-level
  completeCurrentStep(): PresentationStepResult;
  executeTrigger(elementId: string): PresentationStepResult;
  subscribe(listener: (event: PresentationStepEvent) => void): () => void;
}
```

Требования к семантике:

- `nextStep` различает animation step / slide change / end-of-show;
- `previousStep` откатывает шаг на текущем слайде, а не только слайд;
- `getState` отражает реальный `ClickIndex/ClickCount`;
- события шага не создают команды;
- `enter({fullscreen:false})` не вызывает browser Fullscreen;
- внешний `executeTrigger` не дублирует DOM-клик;
- медиа-контроль — отдельный capability (`play/pause/stop/seek`), если нужен
  Fleet.

### 9.2. Допустимый минимальный патч

Если upstream не готов:

- экспонировать существующие `presenting`/`presentationPlayback` как
  документированный experimental API;
- добавить `previousStep` через новый backtrack в `TimelineEngine`
  (это не «маленькая правка»: нужна история групп и откат CSS/visibility);
- добавить step events из `PresentationPlayback`;
- не использовать `store` и `renderer` напрямую в production.

Патч должен быть отдельным документом с версией, тестами и списком
изменённых файлов. Масштабное переписывание движка в пакете №2 не
выполнялось.

## 10. ADR: выбор варианта

| Вариант | Оценка |
|---|---|
| A — OOXML без значительных изменений | Нет: нет in-container show, step API, step-level Previous |
| B — OOXML после небольшой адаптации | Нет: одной адаптации недостаточно; backward step и публичный show API отсутствуют |
| **C — OOXML частично, нужен Raster и доработки** | **Да, выбран** |
| D — OOXML не подходит | Нет: forward rendering/animations/triggers/media работают |

**Решение: C — контролируемый пилот.**

**2.1:** выбран вариант локальной source-сборки vanilla viewer; он доказывает
возможность исправлять runtime и поддерживать патчи в Git. Официального
upstream API по-прежнему нет, поэтому решение C не меняется на B.

Условия пилота:

1. OOXML используется для read-only предпросмотра/пульта Controller, не для
   замены операторского PowerPoint.
2. Raster-путь сохраняется как резервный для слайдов/презентаций, где OOXML
   расходится с PowerPoint.
3. Agent продолжает использовать Microsoft PowerPoint (Native).
4. До production-интеграции upstream должен предоставить public
   in-container + step + previous API либо согласованный патч.
5. Реальный корпус пользователя и физические DPI/мониторы должны быть
   проверены до удаления старого операторского окна.

### 10.1. Предварительные технические решения

| Решение | Статус |
|---|---|
| Tauri 2 | GO — сборка, lifecycle, offline assets |
| WebView2 Evergreen | GO условно: нужен absence test и установщик |
| React + TypeScript | GO для оболочки; adapter изолирован |
| Независимый adapter | GO; текущий adapter заменить на public API |
| Один EXE | GO, вариант B (relaunch same EXE) |
| Переключение modes | GO, вариант B; ShutdownBarrier ещё не перенесён |
| Offline | GO для assets; WebView2 — внешняя зависимость |
| OOXML как основной операторский движок | NO-GO до public API и физической приёмки |

## 11. Выполненные и невыполненные проверки

### Выполнено

- `npm ci`, `npm run typecheck`, `npm run build`.
- `cargo check` прототипа.
- `npx tauri build --no-bundle`.
- Запуск Release EXE и открытие реальных PPTX через WebView2/CDP.
- 16:9, 4:3, текст, изображения, таблицы, диаграммы, SmartArt, прозрачность,
  наложение, resize.
- 11-слайдовый animation corpus и Wheel-overlay.
- Интерактивный триггер, внешняя гиперссылка, встроенное видео/аудио.
- Morph-переход (факт перехода).
- Быстрые Next/Previous, key hold.
- Повреждённые файлы, лимит размера, 36,8 МБ deck.
- Offline-запросы (CDP), lifecycle одного EXE, память/CPU, startup.
- `git diff --check` перед коммитом.

### Не выполнено / PENDING

- Полный `cargo test` Presentator — запрещён.
- Clippy, `cargo audit` — запрещены.
- Полный Release Presentator, Vinteo, Fleet Lab — не требовались.
- WebView2 absence на чистой машине.
- DPI 125/150 %, несколько мониторов.
- Реальный корпус пользователя и длительный soak.
- Покадровое сравнение Wheel/Morph/Fly/Wipe/Zoom/Spin с PowerPoint.
- Внутренняя гиперссылка/кнопка возврата.
- Автоматические переходы и repeat.
- Досрочное завершение эффекта.
- Step-level Previous (FAIL, не PENDING).
- Production Agent runtime/ShutdownBarrier.
- Вариант A одного процесса.

## 12. Артефакты

| Артефакт | Путь |
|---|---|
| Запускаемый прототип | `prototypes/ooxml-controller/src-tauri/target/release/presentator-ooxml-prototype.exe` |
| Размер EXE | 17 289 216 байт |
| SHA-256 EXE | `D554C902D4ABCCF79B18914E297AE84E901A35086A8E97547A4E9240F5EC8E2E` |
| Исходный код | `prototypes/ooxml-controller/` (без `node_modules`, `dist`, `target`) |
| Проверочные PPTX | `prototypes/ooxml-controller/fixtures/` |
| Документация | этот файл, `README.md`, `fixtures/README.md`, `THIRD_PARTY.md` |
| Скриншоты | `docs/architecture-v2/evidence/` |
| Версия OOXML | `pptx-vanilla-viewer` 4.10.1, commit `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996` |
| Review archive | `review_packages/Presentator_review_20261209_003416.zip` — исходники прототипа, документация, evidence и затронутые корневые документы; без `target`, `node_modules`, `dist` и пользовательских материалов |

Инструкция запуска:

```powershell
cd D:\rust_projects\presenter
.\prototypes\ooxml-controller\src-tauri\target\release\presentator-ooxml-prototype.exe --mode=controller
```

Открыть PPTX кнопкой «Открыть PPTX». Файл не загружается в сеть, Node.js не
нужен. Для режима controller требуется WebView2 Runtime.

## 13. Рекомендации по дальнейшей миграции

1. Не начинать массовый перенос GUI и не удалять операторский PowerPoint.
2. Согласовать с upstream public Presentation API (раздел 9).
3. До этого использовать OOXML в пилоте только для read-only
   предпросмотра/диагностики и сохранять Raster fallback.
4. Проверить на 5–10 реальных презентациях пользователя: шрифты, таблицы,
   SmartArt, видео, Wheel, Morph, последний слайд.
5. Добавить физическую проверку WebView2 absence и установщик Evergreen.
6. После public API — повторить матрицу, включая step-level Previous,
   быстрые Next, медиа и триггеры.
7. Только после этого рассматривать пакет №3 и удаление старого
   операторского PowerPoint.

Пакет №3 самостоятельно не начат.

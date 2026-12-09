# 04. Аудит системы тестирования

Это исходный аудит пакета №4, актуализированный по его исходному HEAD после
пакета №3. Фактическая новая структура, реестр соответствий, метрики и проверки:
[16_TEST_REORGANIZATION.md](16_TEST_REORGANIZATION.md).

## 1. Исходная структура на HEAD пакета №4

Все тесты принадлежат одному binary target `src/main.rs`; библиотечного crate и
Rust integration target в `tests/` нет. Поэтому формально это unit-тесты внутри
crate, хотя по поведению среди них есть loopback integration и native E2E.

| Показатель | Значение |
|---|---:|
| Тестовые функции по `#[test]`/`#[tokio::test]` | 1 714 |
| Не ignored / ignored | 1 667 / 47 |
| Test-only файлы | 14 |
| Файлы с inline `#[cfg(test)]` modules | 54 |
| Rust integration files в `tests/` | 0 |
| Тестовые строки по методике пакета №3 | 44 805 |
| Уникальные имена / повторные имена | 1 714 / 0 |
| Имена с префиксом `stage`/`test_stage` | 364 |

Отсутствие одинаковых имён не означает отсутствие дублирования: один сценарий
повторяется с разными `stageN` и небольшими вариациями. Обратное тоже верно:
серии быстрых переходов часто защищают разные граничные условия и не должны быть
объединены без сохранения assertions.

### Файлы с наибольшим числом тестов

| Файл | Тесты | Ignored | Основная тема |
|---|---:|---:|---|
| `commands_flow_tests.rs` | 272 | 0 | Classic/App/GUI/Fleet смешаны; после пакета №3 |
| `show_coordinator.rs` | 195 | 0 | Навигация, recovery, chairman, video |
| `vinteo/tests.rs` | 106 | 0 | Vinteo application/worker |
| `agent_show.rs` | 95 | 1 | Agent runtime и форматы |
| `preview.rs` | 84 | 0 | Cache, worker, snapshots |
| `operator_runtime.rs` | 80 | 0 | PPT navigation + общий local lifecycle |
| `fleet/tests.rs` | 64 | 2 | Сетевые/integration Fleet |
| `ppt.rs` | 59 | 0 | StepPlan, HWND, lifecycle, COM policy |
| `ui_operator.rs` | 58 | 0 | GUI + application routing + video |
| `render.rs` | 47 | 4 | PDF/image/queue |
| `fleet/transfer.rs` | 40 | 0 | Cache/resume/publish |
| `net_loopback_tests.rs` | 36 | 1 | Старый transport |
| `pptx_analysis.rs` | 31 | 1 | OOXML analysis |
| `fleet/protocol.rs` / `ppt_flow_tests.rs` | 28 / 28 | 0 / 0 | Wire compatibility / Host queues |
| `fleet/trust.rs` / `fleet/sync.rs` | 27 / 26 | 0 / 0 | Trust / sync scheduler |
| `src/tests.rs` / `regression_tests.rs` | 26 / 25 | 11 / 0 | Старые E2E / старые регрессии |
| `ui_fleet.rs` | 24 | 0 | Fleet application + recovery |
| `agent_video.rs` / `vinteo/http_tests.rs` | 21 / 21 | 3 / 0 | Video / HTTP |

Остальные файлы содержат от 1 до 20 тестов; сумма всех файлов на HEAD пакета №4
равна 1714. Числа актуализированы после удаления семи узких UI-тестов в пакете №3;
это статический подсчёт атрибутов, а не результат запуска test harness.

## 2. Внешние зависимости и ignored

47 ignored не являются одной категорией «ручных тестов»:

| Группа | Количество | Требование и рекомендация |
|---|---:|---|
| `ppt_stage12_native_tests.rs` | 14 | Реальный PowerPoint/COM; KEEP как отдельный native suite с явным opt-in. Operator-specific заменить позже, preview/Raster/Native сохранить |
| `video_stage12_native_tests.rs` | 5 | Реальные Windows media/window; KEEP в native media suite |
| `agent_video.rs` + `agent_show.rs` | 3 + 1 | Реальный video engine/AgentShow; KEEP, не переводить в вечный SKIP |
| `render.rs` | 4 | PDFium smoke, soak, zoom fixture, benchmark; разделить test/soak/bench |
| `src/tests.rs` | 11 | Старый network E2E; DEFER_DELETE после удаления legacy transport |
| `fleet/tests.rs` | 2 | Реальные video + два Agent; Raster + PowerPoint; KEEP hardware/native integration |
| `video.rs` | 2 | Interactive z-order и loop/offscreen; первый KEEP native, второй REVIEW/manual soak |
| `health.rs` | 2 | Фактический sampler/cost; KEEP platform tests |
| `pptx_analysis`, `net_loopback`, `watchdog` | по 1 в соответствующих файлах | Внешние PPTX, stress и HKCU; разнести native/stress/platform |
| **Итого** | **47** | Точные имена/строки находятся непосредственно перед `#[ignore]`; тесты в пакете не запускались |

Ignored не означает бесполезность. Например, `ppt_stage12_native_tests.rs:57-1070`
содержит уникальные сценарии PowerPoint lifecycle, preview, чужого документа и Raster.
Напротив, визуальный успех не доказывается no-panic тестом egui Context.

## 3. Классификация по функциональным группам

| Группа | Класс | Решение и уникальные проверки, которые нужно сохранить |
|---|---|---|
| Protocol DTO (`fleet/protocol.rs`, 28) | KEEP | Старые/новые capabilities, unknown/default fields, release semantics, max message; перенести без изменения JSON |
| Fleet connection (`fleet/tests.rs`, `presentation_tests.rs`) | KEEP + REWRITE | HMAC/pinning, reconnect, session ids, heartbeat, command result; отделить от App constructors |
| Transfer/cache (`transfer.rs` 40, `sync.rs` 26) | KEEP + PARAMETERIZE | Offsets 10/50/90 %, SHA/prefix, partial TTL, pin, parallel/rate, cancel/full queues; объединять только одинаковые arrange/assert |
| Offline (`fleet/offline.rs`, 11) | KEEP | Pack v1, traversal/symlink/duplicate/encrypted entries, `.part`, pinned objects, SHA после import/export |
| Show navigation (`show_coordinator.rs`, 195) | KEEP + PARAMETERIZE + REWRITE | Latest target, actual slide/click, Native/Raster, stale session/show/operation, boundaries; вынести нейтральные fixtures |
| Chairman (`show_coordinator`, Fleet tests) | KEEP | Appointment/authority/ack epoch, A→B→C, legacy Agent, отзыв offline/error/close; не потерять при разбиении |
| Restore/recovery (`show_coordinator`, `fleet/recovery.rs`, `ui_fleet.rs`) | KEEP + PARAMETERIZE | Continue/cleanup, retired, material change during offline, saved timer, click restore, write failure; table-driven reconnect matrix |
| PPT step planning (`ppt.rs:352-803`) | KEEP + REWRITE | Adjacent Next/Previous, `-2`, unknown ClickCount, guard границ; тестировать core вместо COM |
| Operator PPT correction | DEFER_DELETE + REWRITE | Удалить HWND/Hide/Show/physical arrows после OOXML; универсальные generation, stale completion и bounded operations перенести |
| Native PPT Agent/Classic | KEEP | Open/Close/Recover, real PowerPoint, focus/z-order, embedded media; не классифицировать как operator-only |
| COM preview/Raster | KEEP + REWRITE | Headless export, SHA identity, A→B→A, user document ownership, shutdown; адаптировать интерфейс engine adapter |
| Preview (`preview.rs` 84, `preview_app.rs` 20) | KEEP + PARAMETERIZE + REWRITE | Cache key, cancellation, late events, safe snapshot, corrupted JPEG, cleanup; таблица A/B/C вместо копий полного сценария |
| Local runtime (`operator_runtime.rs`, 80) | Смешанный | PDF/image/video open/release/standalone KEEP; PPT correction DEFER; direct `App` fixtures REWRITE |
| Operator UI (`ui_operator.rs`, 58) | REWRITE + DEFER_DELETE | Video route/capability и active-material preview перенести в application; компоновка старого egui удалить с GUI; contrast helpers можно сохранить |
| Classic commands (`commands_flow_tests.rs`, 279) | REWRITE + MERGE | Open/Close, list persistence, keyboard, audio, focus, error handling; разбить файл, а не выбрасывать целиком |
| Старый transport (`src/tests.rs`, `net_loopback_tests.rs`, `net.rs`) | DEFER_DELETE | До решения сохранить как единственный regression legacy; после удаления transport не переносить в Fleet |
| Vinteo (`tests.rs` 106, `http_tests.rs` 21, client/wire) | KEEP + REWRITE | Redirect/auth/security, retry/backoff, worker lifecycle, DPAPI binding; App-specific assertions перенести в Application API |
| PDF (`render.rs`, `agent_pdf.rs`, `pdf_preview.rs`) | KEEP + PARAMETERIZE | PDFium/Hayro, cancel/reopen, page identity, wrong SHA/size, actual presentation; общая матрица engines |
| Video (`agent_video.rs`, `video_flow_tests.rs`, native files) | KEEP + PARAMETERIZE | State transitions, stale operation, seek tolerance, mute before Start, natural end, close; native visual z-order отдельно |
| Image/Raster (`agent_image`, `agent_raster`, `raster`) | KEEP | First frame, bounds, decode failure, pin, manifest, actual shown; не смешивать анимированный image с animated background |
| Platform (`display`, `health`, `registry`, `watchdog`, `lockfile`) | KEEP + MANUAL | Pure parsing/decision KEEP; реальные мониторы/HKCU/focus требуют isolated Windows runner |
| GUI no-panic/frame tests | REWRITE или MANUAL | Если проверяется только отсутствие panic — сохранить widget test временно; визуальное выравнивание, DPI и z-order перенести в чек-лист, не объявлять автоматически доказанным |

### Повторяющиеся сценарии и безопасное объединение

1. `ppt_flow_tests.rs:364-468` повторяет Host Open с разными опциями. Оставить один
   table-driven тест параметров и отдельные тесты ownership/shutdown.
2. `ppt_flow_tests.rs:126-340` содержит много Close/EndGuard вариантов. Их нельзя
   просто слить: stale generation, failed close, no document, previous release и
   worker restart проверяют разные инварианты. PARAMETERIZE только входные случаи
   с одним ожидаемым правилом.
3. `show_coordinator.rs:9504-10474` повторяет reconnect/recovery setup. Вынести
   матрицу `(online, same show, same material, position, mode) → expected commands`,
   сохранив отдельные тесты для retired, local exit и Chairman.
4. `preview.rs` и `preview_app.rs` повторяют A→B→A и late export. Общий сценарий
   должен проверять identity/generation один раз на каждом уровне: engine cache и
   application routing. Это не дубль, если assertions на разных уровнях.
5. `commands_flow_tests.rs:3090-3132` объединяет missing/corrupt/listed/unlisted
   список файлов; подходит table-driven storage test с отдельным regression на
   сохранение slide directories.
6. Тесты быстрых 5/6/7/8 Next (`operator_runtime.rs:6681`, `7528`, `7569`) должны
   стать параметризованной последовательностью, но уникальные Previous, timeout,
   blocked Next и last-slide guards остаются отдельными.

**Доказанных кандидатов DELETE среди уникальных регрессий сейчас нет.** Удаление
возможно после исчезновения соответствующей подсистемы (DEFER_DELETE) или после
переноса того же assertion в новый публичный контракт (REWRITE).

## 4. Целевая организация

После появления library crates тесты размещаются рядом с чистыми модулями для unit
и в workspace `tests/` для публичных контрактов. Не создавать новый монолит
`tests/all.rs`.

```text
tests/
├── test_support/          # builders, temp dirs, deterministic clocks
├── fleet/                 # connection, reconnect, heartbeat, trust
├── protocol/              # golden JSON и backward compatibility
├── transfer/              # chunks, resume, limits, cancellation
├── cache/                 # SHA, pin, publish, partial, offline import
├── materials/             # PPTX analysis, thumbnails, manifests
├── navigation/            # slides, animation steps, latest intent
├── media/                 # embedded PPT media и видео state machine
├── restore/               # recovery, reconnect, Restore, force finish
├── pdf/  video/  image/   # общие engine contracts
├── vinteo/                # client, worker, credentials, application
├── storage/               # config, profiles, atomic writes, formats
├── platform/              # pure policy + отдельные Windows adapters
└── integration/           # Application API и несколько реальных workers
```

Дополнительно:

- `native-windows/` — PowerPoint, PDFium, libmpv/MFPlay, HWND, мониторы, HKCU;
  явный opt-in и изолированный desktop.
- `hardware/` — Controller + физические Agent, DPI, несколько мониторов, Wi-Fi;
  PASS/FAIL/SKIP фиксируются честно.
- `stress/` и `benchmarks/` не смешивать с быстрым набором.
- Для Application API использовать fake engines и fake clock; реальный COM не
  подменять ложным «визуально подтверждено».

## 5. Правила реорганизации

1. Сначала записать текущий контракт и assertions, затем переместить тест.
2. Не ставить цель по количеству тестов или проценту сокращения.
3. Один сценарий должен иметь понятное функциональное имя без обязательного `stageN`.
4. История FIX остаётся в Git/документации; имена тестов описывают инвариант.
5. Нативный тест запускается отдельным runner и не блокирует кроссплатформенный core.
6. Тест должен завершаться по реальному событию/состоянию, а не считать timeout успехом.
7. Полный прогон временно отключён владельцем; этот документ не содержит новых
   результатов выполнения и не меняет тестовый код.

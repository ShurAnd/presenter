# Проверки Presentator

## Общие правила

Проверки выбираются по затронутой подсистеме. Полный `cargo test`, Clippy, audit,
Release, длительные Fleet Lab и Vinteo smoke запускаются только с явным разрешением
задания. Не тестируются старые/mixed-version Agent; capability guards сохраняются.

Падающий тест не удаляется и не ослабляется. Исторический PASS, наличие теста или
`cargo check` не выдаются за текущий прогон. Same-host probes не заменяют физическую
приёмку PowerPoint, мониторов, DPI, сети и звука. Открытые FAIL находятся в `../backlog.md`.

## Базовые команды

```powershell
cargo check --locked --workspace --all-targets
git diff --check
python scripts/scan_ui_symbols.py
```

Frontend по затронутой области:

```powershell
npm --prefix frontend ci
npm --prefix frontend run typecheck
npm --prefix frontend run selftest:store
npm --prefix frontend run selftest:preview
npm --prefix frontend run selftest:ooxml
npm --prefix frontend run selftest:dragdrop
npm --prefix frontend run build
```

Диагностические probes перечислены в `../architecture/TAURI.md`. Для PSE production
зависимости и corpus описаны в `../architecture/PSE.md`.

## Постоянные входы

- `../../tests/fixtures/3.0/` — синтетические PDF, PPTX, Image, Video и Audio;
  генерация описана в локальном README.
- `../../tests/fixtures/ooxml/fixtures/` — PSE corpus анимаций, hyperlinks, triggers,
  media, fidelity и навигации.
- `../../tests/fixtures/ooxml/scripts/` — необязательные generators через PowerPoint COM.
- `../../tests/fixtures/interactive/` — интегрированный PPTX, coordinates и Clean reference.

Fixtures являются входами и не перезаписываются runners. Для новых UI-сценариев создаются
компактные специализированные PPTX на 2–5 слайдов с крупными контрастными объектами;
сложные случаи разделяются. Оригинальные материалы владельца не копируются в Git.

## Visual Lab automation

`tests/fixtures/visual-lab/` содержит quick/render/lifecycle/full/reconciliation JSON. Запуск:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite quick
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite render
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite lifecycle
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite reconciliation -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite full -Configuration Release
```

`-Scenario <id>` выбирает один сценарий, `-Build` выполняет одну сборку. Результаты и PNG не
добавляются в Git. Обязательные FAIL/UNCONFIRMED/UNKNOWN/NOT_TESTED возвращают ненулевой код.
Подробности capture, render evidence и Q01–Q18 — в `VISUAL_TEST_LAB.md`.

## Выходные результаты

Runners самостоятельно создают `target/test-results/<scenario>/` или явно переданный
выходной каталог. `review_packages` не требуется для сборки и проверок. Временные файлы
также можно размещать в игнорируемой `.tmp/`. Логи, screenshots, diagnostic dumps и
временные профили не добавляются в Git без отдельной необходимости.

Перед UI click получается актуальный DOM rect текущего слайда, проверяются foreground,
HWND/PID, DPI, видимая область и доступность цели. После неудачи сначала исследуется
причина; слепой подбор координат запрещён.

## Ручная приёмка

- `FLEET_LAB.md` — локальный Controller и несколько Agent.
- `VISUAL_TEST_LAB.md` — одновременный Operator и 1–3 Agent в раскладке 2×2.
- `FLEET_ENROLLMENT.md` — файл подключения, приглашения и доверие.
- `PDFIUM_TESTS.md` — реальные PDF и renderer.
- `PPT_FOCUS_TESTS.md` — PowerPoint focus/window scenarios.
- `VINTEO_TESTING.md` — физический кодек и ВКС.

Физическая приёмка №14.4.7, отказы переключения материалов и длительный soak остаются
в backlog до фактического выполнения владельцем.

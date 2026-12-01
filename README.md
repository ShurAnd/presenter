# Presentator

Программа для показа презентаций. Controller — полноценное рабочее место:
локальный показ PDF, PowerPoint, видео и картинок, Vinteo и управление парком
Agent. Agent — облегчённое приложение компьютера показа или планшета, которое
подключается к Controller по защищённому Fleet WSS/TLS. Один exe, без установки
и без Python.

- **Версия:** 3.2.0 (ветка `v3.2`). Стабильная v2.5.4 — тег `v2.5.4`, ветка `v2-stable`.
- **Платформа:** Windows 10/11 x64 (PowerPoint через COM, libmpv, PDFium).
- **Сборка:** `cargo build --release` → `target/release/presentator.exe`.
- **Fleet:** автоматическая передача материалов Controller → Agent, локальный
  кэш, удалённый PowerPoint, PDF и изображения, выбор «этот компьютер»/отдельных/
  всех Agent и групповые Next/Prev/GoTo с фактическими позициями и ручной
  синхронизацией. Этапы 4–6.3 и сокращённый 6.6 реализованы:
  **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**; приёмка на
  физических компьютерах и планшетах отложена. Синхронизация шагов анимации,
  удалённые видео/аудио (отложены) и независимые группы пока не реализованы.
- **Навигация для ИИ-агентов:** [`AGENTS.md`](AGENTS.md).

## ВКС Vinteo

Вкладка «ВКС», настройки подключения, вызовы, завершение участника и разовая
диагностика реализованы; протокол проверен на физическом Vinteo ГТ2-1080
(ПО 2.9.7.1). Интеграция выключена по умолчанию; перед рабочим использованием
учитывать ограничения из [дизайна](docs/design/VINTEO_INTEGRATION.md) и
[проверок](docs/testing/VINTEO_TESTING.md).

## Быстрый старт

```powershell
# PDFium не хранится в git; скрипт скачает его и вошьёт в exe вместе с иконкой
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1

# либо обычная сборка, если vendor\pdfium\pdfium.dll уже на месте
cargo build --release
```

Запуск:

```text
presentator.exe                 # Controller (полный Presentator и Fleet)
presentator.exe --mode controller
presentator.exe --mode agent    # облегчённый Agent управляемого устройства
presentator.exe --mode classic  # устаревший алиас Controller
presentator.exe --add file.pdf  # добавить файл в локальный список
```

Классические `--server`, `--connect`, `--net` и `--watchdog --server` больше не
запускают старую сеть. Удалённые устройства подключаются только как Fleet Agent.
Старые сетевые записи автозапуска удаляются при обновлении, если принадлежат
текущему EXE.

Режимы Controller и Agent переключаются в работающем окне: Controller — выбор в
«Настройках», Agent — кнопка «Перейти в Controller». Перезапуск EXE не нужен;
при активных подсистемах запрашивается подтверждение.

## Документация

- [`PROJECT.md`](PROJECT.md) — полная сводка: цель, архитектура, протокол, решения,
  что проверено и что осталось.
- [`docs/README.md`](docs/README.md) — индекс документации.
- [`docs/releases/3.1.0.md`](docs/releases/3.1.0.md) — текущий релиз с интеграцией Vinteo.
- [`docs/backlog.md`](docs/backlog.md) — открытые задачи, включая Vinteo.
- [`tests/fixtures/3.0/README.md`](tests/fixtures/3.0/README.md) — тестовые файлы
  и чек-лист ручной проверки.

## Структура

| Папка | Что внутри |
|---|---|
| `src/` | исходники программы и тесты |
| `docs/` | релизы, тесты, история этапов, снимки |
| `scripts/` | сборка, проверки, генерация тестовых файлов |
| `tests/fixtures/` | тестовые медиафайлы (PDF, PPTX, видео, звук, картинки) |
| `vendor/` | вшитые libmpv и PDFium |
| `assets/` | иконка и стандартный фон |

Историю изменений по этапам смотрите в `docs/history/`; это архивные отчёты,
их команды и пути могут относиться к старым версиям.

## Проверки

```powershell
cargo check --all-targets
cargo test                       # нативные/e2e — вручную
cargo test vinteo                # новые тесты ВКС
cargo clippy --all-targets
```

Релиз 3.1.0: 540 passed, 0 failed, 29 ignored (включая 139 тестов Vinteo).
Автоматические тесты не заменяют испытания на физическом оборудовании: протокол
Vinteo проверен на ГТ2-1080 ПО 2.9.7.1 (16/16 и 28/28 ручных испытаний).

Нативные тесты PowerPoint, видео и реестра запускаются скриптами
`scripts/verify_*.ps1` на тестовом рабочем столе.

## Сторонние компоненты

- **libmpv / FFmpeg** — динамически загружаемая DLL, вшита в exe
  (`vendor/libmpv`). Сборка shinchiro распространяется по GPL; при передаче
  программы третьим лицам учитывайте требования лицензии.
- **PDFium** — BSD-3-Clause, DLL вшита в exe (`vendor/pdfium`).
- **egui / eframe**, **tokio**, **pdfium-render**, **hayro** и остальные крейты —
  см. `Cargo.toml` и лицензии соответствующих проектов.

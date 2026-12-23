# Presentator

Presentator — Windows-приложение для показа PowerPoint, PDF, изображений, видео
и локального аудио. Controller объединяет рабочее место оператора, Vinteo и Fleet;
Agent получает материалы по WSS/TLS и показывает их из проверенного локального кэша.

- **Версия:** 3.2.0, рабочая ветка `v3.2`.
- **Платформа:** Windows 10/11 x64.
- **Поставка:** один `presentator.exe`, без Python и Node.js на компьютере пользователя.
- **Форматы:** Application API 1, Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1.

## Запуск

```text
presentator.exe                         # сохранённая роль, по умолчанию Controller
presentator.exe --mode controller
presentator.exe --mode agent            # управляемое устройство
presentator.exe --mode classic          # совместимый alias Controller
presentator.exe --add file.pdf          # добавить файл
presentator.exe --profile work          # изолированный профиль
presentator.exe --ui legacy             # прежний egui GUI
```

Controller и Agent можно переключать после подтверждённого освобождения ресурсов.
`--lab` включает локальный стенд; см. `docs/testing/FLEET_LAB.md`. Старые `--server`,
`--connect` и `--net` не запускают прежний сетевой транспорт.

## Основные возможности

- PSE по умолчанию и Native PowerPoint, PDFium/Hayro, Video/Image и локальный Audio;
- единая группа Agent с Next/Previous/GoTo и фактическими позициями;
- embedded media, hyperlinks, scoped triggers и group/per-device controls;
- Restore, Chairman, Force Finish/ForceReset и Selective Sync;
- SHA-256 кэш, докачка, офлайн-пакеты и аварийное восстановление;
- фон, таймер, часы, мониторы и Vinteo ГТ2-1080.

Удалённое аудио, независимые одновременные группы и точная playhead synchronization
не реализованы. Остальные ограничения — в `PROJECT.md` и `docs/backlog.md`.

## Сборка

В полном репозитории на Windows x64:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Результат: `target\release\presentator.exe`. Скрипт собирает frontend, готовит PDFium
и встраивает PDFium/libmpv. Подробности: `docs/design/SINGLE_EXE_BUILD.md`.

Базовые проверки разработки:

```powershell
cargo check --locked --workspace --all-targets
npm --prefix frontend run typecheck
npm --prefix frontend run build
git diff --check
```

Полный `cargo test`, Clippy, audit, Release и аппаратные стенды запускаются по правилам
`AGENTS.md`. Автоматические проверки не заменяют физическую приёмку.

## Репозиторий

| Путь | Назначение |
|---|---|
| `src/`, `crates/` | Rust composition, application и libraries |
| `frontend/` | React/TypeScript production GUI и PSE adapter |
| `vendor/` | PDFium, libmpv и source-built OOXML viewer |
| `assets/` | Фон и иконки |
| `tests/fixtures/` | Постоянные входы тестов |
| `scripts/` | Сборка, проверки и диагностика |
| `docs/` | Текущая архитектура, форматы, приёмка и релизы |

`target/`, `node_modules/`, `frontend/dist/`, `.tmp/` и результаты диагностики не
входят в Git. Для архива исходников и актуальной документации:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\export_project.ps1
```

## Документация и сторонние компоненты

- `PROJECT.md` — актуальное устройство приложения.
- `AGENTS.md` — постоянные правила разработки.
- `CHANGELOG.md` — значимые изменения.
- `docs/README.md` — навигатор по профильной документации.

PDFium — BSD-3-Clause; libmpv/FFmpeg использует подготовленную shinchiro/GPL сборку;
ChristopherVR/ooxml — Apache-2.0. Сведения и лицензии OOXML находятся в `frontend/vendor/ooxml/`.

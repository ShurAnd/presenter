# Документация Presentator

Актуальная документация — в [`../PROJECT.md`](../PROJECT.md). Здесь — релизы,
отчёты о тестировании, дизайн-заметки и архив этапов разработки.

## Горячее резервирование (18.12.2026, исходники v3.1)

- [Отчёт о реализации](design/HOT_STANDBY.md) — два управляющих соединения,
  маршрутизация всех команд, SHA-256, синхронизация файлов и поведение при отказах.
- [Проверка резервирования](testing/HOT_STANDBY.md) — fixtures, целевые тесты и
  пошаговая проверка владельцем на двух физических компьютерах.

## Текущий релиз: 3.1.0 (27.11.2026)

Интеграция Vinteo ГТ2-1080 (ПО 2.9.7.1): ручное подключение/отключение, вызовы,
завершение конкретного участника, разовая диагностика, DPAPI, восстановление
связи. Совместимость подтверждена физическими испытаниями (16/16 и 28/28).
История этапов 1–4.1 и решения — [дизайн](design/VINTEO_INTEGRATION.md),
[тестирование](testing/VINTEO_TESTING.md), [релиз 3.1.0](releases/3.1.0.md).

## Релизы

- [`releases/3.1.0.md`](releases/3.1.0.md) — интеграция Vinteo: ручное подключение,
  вызовы, завершение, диагностика, DPAPI.
- [`releases/3.0.3.md`](releases/3.0.3.md) — сервер закрывает молчащие соединения,
  временный файл настроек у каждой копии программы свой.
- [`releases/3.0.2.md`](releases/3.0.2.md) — белый фон плеера в тёмной теме,
  сброс «Показать курсор» при смене роли окна (оператор → сервер).
- [`releases/3.0.1.md`](releases/3.0.1.md) — визуальные правки после проверки
  3.0.0 на двух компьютерах: компактные шапка, список и превью, иконка клавиатуры.
- [`releases/3.0.0.md`](releases/3.0.0.md) — новый интерфейс, две темы,
  разделение `App`, исправления по ревью.
- [`releases/2.5.2.md`](releases/2.5.2.md) — порядок окон «видео — сцена».
- [`releases/2.5.1-update.md`](releases/2.5.1-update.md) — обновление 2.5.1.
- [`releases/2.4.1-update.txt`](releases/2.4.1-update.txt) — обновление 2.4.1.

## Тестирование

- [`testing/`](testing/) — отчёты по этапам 2–10, аудит, инвентарь тестов.
- [`testing/PPT_FOCUS_TESTS.md`](testing/PPT_FOCUS_TESTS.md) — проверка фокуса
  PowerPoint на живом показе.
- [`testing/PDFIUM_TESTS.md`](testing/PDFIUM_TESTS.md) — проверка PDFium.
- [`testing/AUDIT_STAGE10.md`](testing/AUDIT_STAGE10.md) — аудит и план.
- [`testing/VINTEO_TESTING.md`](testing/VINTEO_TESTING.md) — тесты и порядок
  исследования веб-интерфейса Vinteo (HAR-чеклист).
- [`../tests/fixtures/3.0/README.md`](../tests/fixtures/3.0/README.md) — тестовые
  файлы 3.0 и чек-лист ручной проверки.

## Дизайн и сборка

- [`design/VINTEO_INTEGRATION.md`](design/VINTEO_INTEGRATION.md) — интеграция
  управления кодеком ВКС Vinteo: архитектура, настройки, статус протокола.
- [`design/APPLY_SINGLE_EXE.md`](design/APPLY_SINGLE_EXE.md) — как применялись
  патчи «один exe» (историческая инструкция).
- [`design/SINGLE_EXE_BUILD.md`](design/SINGLE_EXE_BUILD.md) — сборка одного exe
  с PDFium и libmpv.

## История

- [`history/`](history/) — отчёты этапов 11–17 и точечные исправления
  (фокус, окна PowerPoint, видео, фон).
- [`history/patches/`](history/patches/) — патчи этапов 11 и 4.

Это архивные документы. Команды, пути и номера версий в них относятся ко времени
написания; актуальные инструкции — в корневом `README.md` и `PROJECT.md`.

## Backlog

- [`backlog.md`](backlog.md) — открытые задачи по Vinteo, разделение настроек
  сервера/клиента и технический долг прежних этапов.

## Снимки

- [`screenshots/light.png`](screenshots/light.png) — светлая тема.
- [`screenshots/dark.png`](screenshots/dark.png) — тёмная тема.
- [`screenshots/empty.png`](screenshots/empty.png) — пустой список.
- [`screenshots/network_client_connected.png`](screenshots/network_client_connected.png) —
  клиент 3.0.0 подключён к серверу, список и состояние пришли по сети.
- [`screenshots/network_client_next.png`](screenshots/network_client_next.png) —
  после команды «Вперёд» с клиента: слайд 2 из 10.
- [`screenshots/network_server_slide2.png`](screenshots/network_server_slide2.png) —
  сцена сервера после удалённой команды.

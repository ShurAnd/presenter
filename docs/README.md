# Документация Presentator

Читайте только документы, относящиеся к задаче. История доступна через Git и не нужна
для понимания каждого нового изменения.

## Входные документы

- `../README.md` — запуск, сборка и краткое описание.
- `../AGENTS.md` — постоянные правила разработки, безопасности и проверок.
- `../PROJECT.md` — актуальные возможности, архитектура и ограничения.
- `../CHANGELOG.md` — краткая история значимых изменений.
- `backlog.md` — только открытые задачи, FAIL, ограничения и приёмка.

## Архитектура и контракты

- `architecture/README.md` — границы, Cargo Workspace и прикладные владельцы.
- `architecture/APPLICATION_API.md` — инварианты Application API v1.
- `architecture/APPLICATION_API_CONTRACT.json` — машинный контракт команд и DTO;
  не сокращать как текстовый отчёт.
- `architecture/RUNTIME.md` — показ, identity, навигация, Close, ForceReset и recovery.
- `architecture/FLEET.md` — Controller/Agent, Protocol 4, синхронизация и участие.
- `architecture/PSE.md` — PSE/Native/Raster, интерактивность и vendored viewer.
- `architecture/TAURI.md` — production shells, hosts, IPC, resources и probes.
- `architecture/ARCHITECTURE_V3.md` — аудит HEAD 1c38a36 и целевая Architecture v3;
  отделяет текущее устройство от проектируемого.
- `architecture/ROADMAP_V3.md` — поэтапная миграция, риски, откат и измеримые критерии приёмки.

## Профильные решения и форматы

- `design/FLEET_SECURITY.md` — WSS/TLS, pinning, trust, HMAC, DPAPI и лимиты.
- `design/OFFLINE_PACK.md` — формат `.presentatorpack` v1, export/import и безопасность.
- `design/VINTEO_INTEGRATION.md` — ВКС Vinteo, worker, credentials и настройки.
- `design/SINGLE_EXE_BUILD.md` — одно-EXE сборка, PDFium и libmpv.

## Проверки и fixtures

- `testing/README.md` — политика проверок и актуальные диагностические входы.
- `testing/FLEET_LAB.md` — локальный стенд Fleet.
- `testing/VISUAL_TEST_LAB.md` — одновременный Operator и 1–3 Agent в раскладке 2×2.
- `testing/FLEET_ENROLLMENT.md` — регистрация и подключение Agent.
- `testing/PDFIUM_TESTS.md` — проверки PDFium.
- `testing/PPT_FOCUS_TESTS.md` — ручные сценарии фокуса PowerPoint.
- `testing/VINTEO_TESTING.md` — приёмка Vinteo на оборудовании.
- `../tests/fixtures/3.0/README.md` — общие синтетические медиаfixtures.
- `../tests/fixtures/ooxml/fixtures/README.md` — PSE/PPTX corpus.
- `../tests/fixtures/interactive/README.md` — интегрированные interactive входы.

## Релизы

`releases/` содержит примечания к выпускам 2.x–3.x. Эти документы относятся к своим
версиям и не заменяют текущий `PROJECT.md`.

## Структура

```text
docs/
├── README.md
├── backlog.md
├── architecture/   # текущая архитектура и машинные контракты
├── design/         # безопасность, форматы, Vinteo и сборка
├── testing/        # действующие инструкции проверок
└── releases/       # примечания к выпускам
```

Не создавайте отдельный отчёт для каждого FIX. Обновляйте существующий профильный
документ, удаляйте закрытые задачи из backlog и сообщайте результаты проверок в ответе.

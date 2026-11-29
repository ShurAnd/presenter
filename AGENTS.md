# AGENTS.md — навигация для ИИ-агентов

Компактная точка входа. Сначала прочитать этот файл, затем только разделы
`PROJECT.md` и документов, относящиеся к заданию. Не читать весь проект
целиком без необходимости.

## Назначение

Presentator — Windows-приложение для показа презентаций, PDF, изображений,
видео и аудио. Основной режим — **Controller**: пять вкладок («Презентации»,
«Плеер», «ВКС», «Агенты», «Настройки»), локальный показ, Vinteo и Fleet.
**Agent** — облегчённое управляемое устройство с кэшем и удалённым показом
PowerPoint по командам Controller.

Версия приложения — **3.2.0**. Fleet Protocol — **4**. Формат `.fleet` — **2**.
Не менять их без отдельного согласования.

## Архитектура

- Controller и Agent — режимы одного процесса (`--mode controller|agent`,
  `--profile`, `--lab`). Переключение выполняется без перезапуска EXE.
- Fleet — единственный штатный удалённый транспорт: WSS/TLS, pinning
  сертификата Controller, индивидуальный HMAC-секрет Agent.
- Списки презентаций и аудио Controller — единственный источник истины.
- Agent хранит полученные материалы в `%APPDATA%\presenter\profiles\<profile>\cache\`
  (`objects/`, `incoming/`, `index.json`), проверяя SHA-256.
- Этап 4 реализует удалённый запуск, замену и закрытие PowerPoint на Agent,
  подтверждение Shown/HWND, отдельный фокус, подтверждаемое закрытие и защиту
  используемого кэша. Синхронное управление слайдами, выбор устройств, группы и
  удалённый PDF/видео не реализованы — это этап 5 и позже.

## Карта подсистем

| Подсистема | Основные файлы |
|---|---|
| Точка входа, окно, смена режимов, ShutdownBarrier | `src/main.rs` |
| Список, команды, добавление/загрузка материалов, аудио | `src/commands.rs`, `src/ui.rs`, `src/ui_player.rs` |
| Локальный показ PPTX/PDF/видео/изображений | `src/ppt.rs`, `src/render.rs`, `src/video.rs`, `src/stage.rs`, `src/screen.rs` |
| Fleet Controller, сессии, протокол | `src/fleet/controller.rs`, `src/fleet/protocol.rs` |
| Fleet Agent, переподключение, cache worker | `src/fleet/agent.rs` |
| Показной runtime Agent | `src/agent_show.rs`, `src/ppt.rs` |
| Синхронизация материалов и отмена передач | `src/fleet/sync.rs` |
| Кэш, SHA-256, бинарные блоки, лимиты | `src/fleet/transfer.rs` |
| Доверие, сертификаты, приглашения | `src/fleet/trust.rs`, `src/fleet/tls.rs`, `src/fleet/enrollment.rs` |
| UI Fleet Controller/Agent | `src/ui_fleet.rs`, `src/ui_fleet_agent.rs` |
| Vinteo | `src/vinteo/`, `src/ui_vinteo.rs` |
| Профили и пути данных | `src/profile.rs`, `src/config.rs` |
| Локальный стенд | `src/fleet/lab.rs`, `scripts/start_fleet_lab.ps1` |

## Точка входа для этапа 5

Этап 5 — выбор целевых устройств и синхронизация слайдов PowerPoint. Реализацию
не начинать без отдельного задания. Опорные места:

| Что | Где |
|---|---|
| `AgentShow`, координатор жизненного цикла показа | `src/agent_show.rs`; `PptPhase`/`LaunchInput`/`launch_step` — `src/main.rs` |
| PowerPoint Host и COM Bridge | `src/ppt.rs`: `Host`, `PptEvent`, `mod bridge`, `close_show_confirmed` |
| Сетевые команды показа | `src/fleet/protocol.rs`: `PresentationCommand`, `PresentationStatus` |
| Отказ команды без подмены фактического состояния | `src/fleet/controller.rs`: `FleetEvent::PresentationRejected`; обработка — `src/ui_fleet.rs` |
| Ожидающие операции Controller | `src/ui_fleet.rs`: `pending_presentations`, `pending_matches`, `close_presentation_target`; тип — `src/fleet/mod.rs` |
| Текущие авторизованные сессии | `src/fleet/agent.rs`: `current_session`, очередь `(session_id, command)`; `src/fleet/controller.rs`: targets `(AgentId, session_id)` |
| Снимок материалов и готовности | `src/fleet/sync.rs`: `Snapshot.materials`, `FileMeta` |
| Защита кэша | `src/fleet/transfer.rs`: `pin`/`unpin`, `ensure_presentation_alias`; UI — `src/ui_fleet_agent.rs` |
| ShutdownBarrier и смена режимов | `src/main.rs`; показной Host — `AgentPowerPoint` |
| Тесты и стенд | `src/fleet/presentation_tests.rs`, `src/ppt_flow_tests.rs`, тесты `agent_show`, `scripts/test_fleet_stage4.ps1`, `scripts/start_fleet_lab.ps1` |

Направление этапа 5: выбор одного/нескольких/всех Agent, Next/Prev, переход на
абсолютный номер, фактическая позиция слайда, индикация синхронизации, защита от
накопленного рассогласования и ошибки отдельных Agent. Переиспользовать
`PresentationCommand`/`PresentationStatus`, сессии, pending-операции и COM Host;
не создавать второй COM-движок.

## Документация

- `PROJECT.md` — полная сводка, история, известные ограничения.
- `docs/README.md` — индекс документов.
- `docs/design/FLEET_INTEGRATION.md` — архитектура и протокол Fleet.
- `docs/design/FLEET_SECURITY.md` — TLS, доверие, передача файлов.
- `docs/design/FLEET_MIGRATION_MAP.md` — карта переиспользования старого кода.
- `docs/testing/FLEET_LAB.md` — локальный стенд и ручные сценарии.
- `docs/backlog.md` — технический долг и открытые задачи.

## Текущее состояние

- Этапы 3, 3.1 и 3.2 реализованы; этап 3 принят пользователем.
- Ручная приёмка этапа 3: **16 PASS, 0 FAIL, 9 SKIP**; пропущенные сценарии
  перенесены на физические устройства, а не считаются пройденными.
- Этапы 4, 4.1 и 4.2 реализованы и зафиксированы: удалённый запуск, замена и
  закрытие PowerPoint, состояния по Agent, безопасное разрешение кэша по SHA-256
  и расширению, session-bound команды, подтверждение HWND и закрытия, pin кэша,
  отдельные ожидания Controller, корректная проверка COM-документа и безопасное
  завершение runtime.
- Статус этапа 4: **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.
  Ручная приёмка отложена до физических компьютеров/планшетов; чек-лист —
  `docs/testing/FLEET_STAGE4.md`.
- Автоматические тесты этапа 4.2: **853 passed, 0 failed, 29 ignored**; Fleet
  **211**, Vinteo **140**. Реальные COM-испытания: **12 PASS, 0 FAIL, 10 SKIP**.
  Протокол остаётся 4, формат `.fleet` — 2.
- Следующий этап — **выбор целевых устройств и синхронизация слайдов
  PowerPoint** (запланирован, не начат).

## Правила разработки

### Переиспользование

- Сначала искать существующую функцию/компонент, затем писать новое.
- `add_files`/`add_local`, `Cmd` → `App::act`/`App::apply`, общие пути профилей,
  `safe_name`, существующие COM/PDF/видео/аудио-подсистемы переиспользовать.
- Не дублировать списки презентаций, кэш не является вторым списком.
- Не возвращать Classic, старый сервер/клиент, общий пароль, резервный сервер
  и вкладку «Сеть».

### Fleet

- Работать только внутри авторизованной WSS-сессии; Agent не может загружать
  файлы на Controller.
- Не менять Fleet Protocol 4, `.fleet` 2, ControllerId/AgentId и доверие без
  отдельного согласования.
- Новые сообщения/поля — только с обратной совместимостью и capability.
- Соблюдать лимит сообщения 64 КиБ; данные — ограниченными бинарными блоками.
- Передачи и отмену привязывать к `session_id` и `transfer_id`; не терять
  `FileCancel` при заполненных каналах.
- Не удалять готовый кэш и пользовательские исходники автоматически.

### COM, показ и ShutdownBarrier

- PptLaunch, COM-активацию, автофокус, TopMost, PDFium/Hayro, Vinteo не ломать
  без прямой необходимости.
- Действия показа — через `Cmd` и существующий `App::act`/`apply`.
- Фоновые workers, файловые операции, хеширование и кэш должны иметь
  подтверждаемое завершение и входить в `ShutdownBarrier`.
- Тайм-аут не считать подтверждением завершения; новый runtime не создавать при
  незавершённых конфликтующих ресурсах.
- Не завершать чужие/физические процессы Agent при закрытии Controller.

## Тестирование

Перед изменениями фиксировать базу тестов. После изменений выполнять:

```powershell
cargo check --all-targets
cargo test fleet
cargo test vinteo
cargo test
cargo clippy --all-targets
cargo audit
python scripts/scan_ui_symbols.py
git diff --check
powershell -ExecutionPolicy Bypass -File scripts/build_release.ps1
```

- Не увеличивать ignored без обоснования.
- Не выдавать наличие тестов или статический анализ за успешный прогон.
- Для передачи файлов проверять фактическое содержимое/SHA-256 на диске.
- Локальный стенд: `scripts/start_fleet_lab.ps1`; подробности в
  `docs/testing/FLEET_LAB.md`.
- Release: `target\release\presentator.exe`.

## Git

- Работать в `v3.2`; не менять `origin/v3.0`.
- Не выполнять commit, push, merge или tag без явной команды пользователя.
- Перед коммитом проверить `git status`, `git diff`, отсутствие секретов,
  сертификатов, приватных ключей, пользовательских материалов, кэшей,
  временных файлов, журналов и артефактов сборки.
- Секреты, токены, cookies, пароли и приватные ключи не хранить в Git/логах.

## Известные ограничения

- Полноэкранный PPTX/PDF/видео: автофокус не прошёл ручную приёмку; TopMost
  работает без гарантии клавиатурного ввода; возможно моргание PPTX и редкая
  потеря первоначального фокуса.
- Многомониторные испытания отложены.
- Передача Fleet не продолжается с байтового смещения.
- Источник проверяется по размеру/mtime; постоянного watcher нет.
- Готовые объекты перепроверяются по SHA-256 при переподключении.
- Одинаковое содержимое с разными расширениями использует жёсткие ссылки на
  один проверенный объект; удалённый показ пока ограничен PowerPoint.
- Часть замечаний независимого анализа — архитектурные риски, а не
  подтверждённые ошибки; полный список — `docs/backlog.md`.
- Локальный стенд не заменяет испытания физической сети и планшетов.

## Экономия контекста

- Сначала `AGENTS.md`, затем нужный раздел `PROJECT.md`/документа.
- Использовать поиск по символам и выборочное чтение.
- Не читать `target/`, бинарные файлы, изображения, журналы, тестовые видео без
  необходимости.
- Не перечитывать все исходники при каждом задании.
- В отчёте указывать только реально выполненные проверки и известные ограничения.

# 06. Целевая архитектура Cargo Workspace

> **Текущее состояние (пакеты №5/5.3).** Workspace ещё не введён. В binary crate
> появился `src/application/`: headless runtime восстановления, команды, события,
> snapshot, scheduler, а с 5.3 — authoritative Fleet ingress и `AgentRegistry`.
> `ShowCoordinator`, материалы, Vinteo и операторские движки пока остаются в
> egui-адаптере; это не соответствует целевой схеме ниже и будет переноситься
> в следующих срезах №5 и пакетах №6–8. Фактические границы:
> [17_APPLICATION_SEPARATION.md](17_APPLICATION_SEPARATION.md),
> [18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md).

## 1. Предлагаемая структура

Концепция уточнена по фактическим зависимостям. Создаётся ограниченное число
крупных crates; отдельный crate для каждого небольшого helpers-файла не нужен.

```text
Presentator/
├── apps/
│   ├── desktop/                 # presentator.exe, composition root, mode/CLI
│   │   ├── src/main.rs
│   │   ├── src/tauri_controller.rs
│   │   └── build.rs             # Windows resources; packaging только здесь
│   ├── controller-ui/           # React + TypeScript, статический offline bundle
│   │   ├── src/
│   │   ├── src/engines/ooxml/   # TypeScript OOXML adapter
│   │   └── package.json         # только build-time Node/Bun tooling
│   └── agent-ui/                # сохраняемый egui Agent как library crate
│       └── src/lib.rs
├── crates/
│   ├── core/                    # MaterialKind, ShowPosition, ids, RGBA, errors
│   ├── application/             # headless runtime, use cases, ShowCoordinator
│   ├── api/                     # AppCommand/AppEvent/AppSnapshot, без UI toolkit
│   ├── fleet/                   # Protocol 4, WSS, trust, sync, offline, lab core
│   ├── materials/               # PPTX XML, preview, thumbnails, preparation
│   ├── engines/                 # engine contracts + Native/Raster/PDF/video/image
│   ├── platform-windows/        # Win32, COM, HWND, DPAPI, MF, monitors, jobs
│   ├── storage/                 # config, profiles, cache, recovery, atomic IO
│   ├── vinteo/                  # HTTP client, wire, worker, Vinteo state machine
│   ├── diagnostics/             # journal facade, health DTO, shutdown tracking
│   └── legacy-ui/               # Classic и старый Controller egui до удаления
├── tests/                       # публичные integration contracts и test_support
├── assets/
├── vendor/
├── scripts/
├── docs/
├── Cargo.toml                   # [workspace], общие версии/features
└── Cargo.lock
```

`api` оправдан отдельным crate как стабильный контракт для Tauri, тестов и возможного
другого UI. `application` владеет исполнением и не экспортирует egui-типы.
`legacy-ui` временный: это позволяет не поддерживать бесконечно два полных GUI.
Android Agent не создаётся; переносимость ограничивается чистыми core/Fleet/ports.

## 2. Ответственность crates

| Crate | Что входит | Что запрещено |
|---|---|---|
| `core` | Материалы, позиции, capabilities, ids, Command/OperationId, нейтральные ошибки, RGBA image buffer | GUI, Tokio, Win32, сеть, файлы, COM |
| `api` | Команды, события, snapshots, progress, cancellation, revisions | eframe/Tauri/React, конкретный transport/dвижок |
| `application` | `Application` loop, use cases, ShowCoordinator, AgentShow command machine, preview/offline/recovery orchestration | Виджеты, HWND, прямые COM/Win32, `egui::Context` |
| `fleet` | Protocol 4 DTO, TLS, auth, sessions, Controller/Agent network, transfer scheduler, pack format | Показ, виджеты, Controller UI state |
| `materials` | PPTX ZIP/XML, preview cache keys, snapshot safety, thumbnail manifests/preparation | React/egui textures; сетевые команды |
| `engines` | Engine traits, state machines, Native PowerPoint, Raster, PDF, video, image adapters | Прямой вызов из GUI; обязательный OOXML Rust dependency |
| `storage` | Конфиги, профили, locks, cache objects, durable recovery, atomic files | Сетевые команды, Win32 imports в универсальных модулях |
| `platform-windows` | COM/IDispatch, HWND/focus/z-order, DPAPI, monitors, MFPlay/libmpv load, PDFium extract, jobs/registry | ShowCoordinator, настройки GUI, Fleet policy |
| `vinteo` | Vinteo API, HTTP security, worker, backoff, модель ВКС | egui и управление презентациями |
| `diagnostics` | Log trait, structured diagnostics, health model, shutdown registry | Бизнес-команды и UI |
| `legacy-ui` | Classic, текущие панели Controller на время миграции | Владение критическим состоянием после перехода на Application |
| `apps/agent-ui` | Отрисовка Agent/сцены и локальный ввод | Самостоятельный Fleet client или второй ShowCoordinator |
| `apps/desktop` | CLI, выбор режима, Tauri/egui lifecycle, компоновка портов | Бизнес-правила и детали протокола |

## 3. Разрешённые зависимости

```text
core ───────────────────────────────────────────────┐
api ───────────────> core                           │
diagnostics ───────> core                           │
storage ───────────> core, diagnostics              │
materials ─────────> core, storage, diagnostics     │
fleet ─────────────> core, storage, diagnostics     │
vinteo ────────────> core, diagnostics              │
platform-windows ──> core, diagnostics              │
engines ───────────> core, materials, storage,      │
                     diagnostics, platform-windows  │
application ───────> core, api, fleet, materials,   │
                     engines, storage, vinteo,      │
                     diagnostics                    │
legacy-ui ─────────> api (и временно application)   │
agent-ui ──────────> api                            │
desktop ───────────> api, application, agent-ui,    │
                     legacy-ui, platform-windows    │
controller-ui ─────> только IPC API apps/desktop    │
```

Правила:

- Обратные рёбра `core → application`, `storage → fleet`, `fleet → application`,
  `engines → application`, `application → desktop` запрещены.
- GUI не импортирует `fleet`, `engines`, `storage` или `platform-windows` напрямую.
- `core` не импортирует `fleet::protocol::FileMeta`: нейтральный `FileMeta`/MaterialId
  находится в core, а Fleet сохраняет serde mapping и прежний JSON.
- Platform-specific реализации подключаются через traits и `cfg(target_os)`;
  `cfg` не должен расползаться по доменной логике.
- `ShowCoordinator` возвращает планы доменных действий, но не вызывает
  `ControllerHandle`; исполнитель находится в application.
- Events движков поступают в application через порт, а не через `App::poll` и egui.

## 4. Владельцы пяти категорий состояния

| Категория | Примеры из текущего App | Новый владелец |
|---|---|---|
| Доменное | `ActiveShow`, Participant, ShowPosition, ChairmanAuthority, MaterialKind | `core` для типов; `application::ShowCoordinator` для инвариантов |
| Прикладное | Выбранные цели, recovery prompt, pending operations, catalog, Vinteo session | `Application` и соответствующие use-case state machines |
| Движков | `ppt::Host`, PdfRuntime, VideoRuntime, RasterRuntime, PreviewWorker | `EngineRegistry`/engine instances; application владеет их lifecycle, не их internals |
| Инфраструктура | ControllerHandle, AgentHandle, cache, config store, jobs, ShutdownBarrier | Fleet/storage/application runtime services |
| Исключительно GUI | Вкладка, hover, scroll, splitter, theme, dialog visibility, текстовый ввод, textures | React state или egui UI; не попадает в durable/domain snapshot |

Выбор строки материала не должен менять активный материал. Выбор устройств — наоборот,
прикладное состояние, потому что влияет на следующий запуск. Pending Seek имеет две
части: положение ползунка визуально, а operation id/подтверждения — в application.

## 5. Функции, обязанные работать без GUI

- Fleet Controller/Agent network, heartbeat, reconnect, сессии и доставка результатов.
- ShowCoordinator ticks, recovery, Restore, Force Finish, Chairman timeout/revoke.
- Передача/докачка/отмена, cache validation/pin/publish, офлайн import/export.
- Подготовка миниатюр, SHA-256, PPTX analysis, preview queue, Raster export.
- AgentShow обработка команд и подтверждение фактического состояния.
- Vinteo worker, reconnect/backoff и применение настроек.
- Список материалов, конфигурация, durable recovery и ShutdownBarrier.
- Таймеры мероприятия/сцены; GUI лишь форматирует их snapshot.

Это не требование сделать весь движок headless: видео/PDF могут требовать окно, но
их командная машина и таймауты не должны останавливаться из-за отсутствия repaint.

## 6. Требования к новому Controller GUI

- Tauri 2 + React + TypeScript + WebView2; светлая тема по умолчанию, тёмная опция.
- Однострочные компактные списки и статусные иконки вместо длинных статусов.
- Большой текущий слайд в центре, миниатюры под ним, стрелки непосредственно под ним.
- Одни кнопки для локального/группового управления; маршрут решает Application.
- Активный материал закрепляет центральный предпросмотр; выбор другой строки его
  не заменяет до завершения показа.
- Отдельного операторского окна Microsoft PowerPoint нет.
- Полностью локальная работа без интернета, обязательного web server и Node.js.
- WebView2 проверяется при запуске Controller; Agent новых системных зависимостей
  не получает.
- Портативность и существующие CLI/lab сохраняются; по возможности один EXE.
- GUI получает readonly snapshots и отправляет commands; не владеет show_id,
  авторизованными сессиями, COM, файлами и распределением по Agent.

## 7. Порядок внедрения структуры

1. В текущем crate отделить чистые типы и `ShowCoordinator` от GUI.
2. Вынести application event loop, сохранив существующие handles и workers.
3. Перенести модули в папки без одновременной смены протокола.
4. Ввести Workspace и перемещать по одному вертикальному срезу с тестами.
5. Зафиксировать Application API и подключить сначала legacy UI как client.
6. Только после этого добавить Tauri/React и OOXML adapter.

Это уменьшает размер каждого проверяемого изменения и не требует «большого взрыва»
с одновременной заменой GUI, движка, сети и форматов.

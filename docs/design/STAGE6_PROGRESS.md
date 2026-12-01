# STAGE6_PROGRESS — накопительный журнал этапа 6

Дата начала: 30.11.2026. Версия приложения 3.2.0, Fleet Protocol 4,
`.fleet` 2. Этап 6.1 завершён; **6.2 (удалённый PDF) — WIP — PARTIALLY
IMPLEMENTED**, не принят. Документ ведёт Kimi Code по мере подэтапов.

## Исходное состояние

- Ветка `v3.2`, этап 5 завершён и закоммичен отдельно.
- Работает Controller/Agent, Fleet WSS/TLS, PowerPoint runtime,
  `ShowCoordinator`, `PreviewEngine`, режим оператора, ShutdownBarrier.
- 6.1 завершён. В 6.2 добавлены исходники удалённого PDF, но реальный Open PDF
  ещё не принят; изображения/видео/аудио удалённо не реализованы.
- Передача архитектуры: `docs/design/STAGE6_HANDOFF.md`.

## Правила ведения

- Отмечать только фактически выполненные подэтапы.
- Для каждого подэтапа фиксировать: цель, изменённые файлы, новые тесты,
  целевые регрессии, реальную проверку, известные ограничения.
- Не повторять полный комплекс тестирования без необходимости; полный комплекс —
  на 6.6.
- Не создавать полный архив ревью после каждого подэтапа.
- Не менять Protocol 4 и `.fleet` 2 без отдельного согласования.

## Подэтапы

| Подэтап | Статус | Комментарий |
|---|---|---|
| 6.1 — общая архитектура удалённого показа | ВЫПОЛНЕН | контракты форматов, capability, целевая регрессия и реальный PowerPoint smoke PASS |
| 6.2 — удалённый PDF | **WIP — PARTIALLY IMPLEMENTED** | runtime/preview/UI добавлены; реальный Open PDF не принят, работа не завершена |
| 6.3 — удалённые изображения | НЕ НАЧАТ | один слайд/список, состояние показа |
| 6.4 — удалённое видео | НЕ НАЧАТ | Start/Pause/Resume/Stop/Restart, без seek/временной синхронизации |
| 6.5 — удалённое аудио | НЕ НАЧАТ | тот же командный контракт, выбор устройств со звуком |
| 6.6 — интеграция и полная приёмка | НЕ НАЧАТ | полный комплекс проверок и Release |

## Журнал

Ведётся ниже. 6.1 завершён; 6.2 сохранён как незавершённая реализация и требует
продолжения другим агентом (Агент X).

### 6.1 — аудит и план реализации

Исходная база проверена: ветка `v3.2`, HEAD `7f0f7b818386da9b0dc0d1afa9277e141df1db90`, рабочая копия чистая.

PowerPoint-специализация найдена в следующих местах:

- `ui_fleet.rs`, `ui.rs`, `ui_operator.rs`: фильтр PPTX, готовность по `remote_show`/`powerpoint`, запуск, подписи и навигация;
- `show_coordinator.rs`: `target_slide`, `current_slide`, `SlideCommand` с нулевым слайдом у Close и безусловная навигация;
- `agent_show.rs`: вход `Open` непосредственно запускает существующий PPT runtime; кэш pin/resolve, active/finishing/queued, статусы и Close уже общие по жизненному циклу, а `PptPhase`, HWND, COM generation/request и фокус должны остаться в PPT-ветке;
- `fleet/protocol.rs`, `fleet/controller.rs`, `fleet/agent.rs`: старые `pdf/video/image` описывают только локальные движки; нужен отдельный список удалённо поддерживаемых форматов с безопасным default;
- `fleet/transfer.rs`: проверка SHA-256, размера, управляемого пути и alias общая; фильтр PowerPoint относится только к выбору runtime, а не к безопасности кэша;
- `main.rs`, `preview_app.rs`, `ppt.rs`: COM release, pending/restart и ShutdownBarrier остаются без изменений; новый runtime в 6.1 не добавляется.

План:

1. Ввести единый `MaterialKind`, `ShowPosition` и команду Coordinator без не имеющего смысла номера слайда у Close; PowerPoint использует индексированную позицию и прежний wire `GoToSlide`.
2. Добавить `AgentCapabilities::remote_show_materials` с serde default. Отсутствие поля у старого Agent означает только прежний PowerPoint по `remote_show`; локальные `pdf/video/image` поддержку удалённого показа не доказывают.
3. Пропустить существующий PPT через общий вход AgentShow и единый Coordinator; неподдерживаемые форматы/операции отклонять до создания runtime и без изменения фактического показа.
4. Централизовать распознавание расширений и использовать его в локальном добавлении, кэше, Controller и UI. Оператор показывает неподдерживаемые материалы с причиной, но не предлагает несуществующие операции.
5. Добавить целевые тесты совместимости и жизненного цикла, выполнить сокращённую регрессию 6.1 и реальный PPT smoke при доступном окружении.

### 6.1 — реализация и автоматические проверки

Реализовано:

- `src/material.rs`: единые `MaterialKind::{PowerPoint, Pdf, Image, Video, Audio}`, списки расширений и `ShowPosition::{Indexed, Single, NotApplicable}`. Неизвестная фактическая позиция — `None`; видео/аудио не получают номер слайда.
- `AgentCapabilities::remote_show_materials: Vec<MaterialKind>` с `#[serde(default)]`. Новый Agent объявляет только `powerpoint`; старый Agent без поля безопасно получает прежнюю PowerPoint-capability по `remote_show`. Локальные `pdf/video/image` в расчёт удалённой готовности не входят.
- `ActiveShow` хранит распознанный `kind` и нейтральную позицию. `Participant.current_position` использует `Option<ShowPosition>`. `ShowCommand.position` у Close равен `NotApplicable`, а не фиктивному слайду 0; прежнее имя `SlideCommand` оставлено alias. Навигация неиндексированных материалов отклоняется без смены цели.
- `AgentShow::open` — общий вход, `open_powerpoint` — существующий COM runtime. `AgentPresentation`/`QueuedOpen` хранят kind. Pin, resolve, active/finishing/queued, state_seq, Close и подтверждение освобождения остаются общими; PptPhase/HWND/COM generation/request/focus не вынесены в новую абстракцию.
- `Cache::material_candidate`/`ensure_material_alias` и `AgentHandle::resolve_material` обслуживают известные форматы через прежние SHA-256, размер, управляемый путь и pin. Это не объявляет соответствующие runtime реализованными.
- Controller перед Open проверяет формат по capability. UI запускает только PowerPoint; оператор распознаёт остальные материалы, показывает причину и отключает запуск. Навигация и hotkeys зависят от kind; компоновка и PreviewEngine не менялись.
- Wire PowerPoint `Open`/`Close`/`GoToSlide` и `PresentationStatus.current_slide` сохранены. Protocol 4 и `.fleet` 2 не изменены.

Выполненные проверки (все PASS, журналы `target/stage61-*.log`):

- `cargo test material::` — 2 passed;
- `cargo test fleet::protocol::` — 14 passed;
- `cargo test show_coordinator::` — 43 passed;
- `cargo test agent_show::` — 28 passed;
- `cargo test ui_operator::` — 28 passed;
- `cargo test stage51` — 15 passed; `cargo test ui_remote_only_group` — 1 passed;
- `cargo test preview` — 83 passed, 9 ignored;
- `cargo test shutdown` — 13 passed, 1 ignored;
- `cargo test ppt` — 105 passed, 12 ignored;
- `cargo test fleet` — 220 passed;
- `cargo check --all-targets`, `git diff --check`, `python scripts/scan_ui_symbols.py` — PASS.

Реальный smoke: **PASS**, Debug EXE, один реальный локальный Agent, отдельные временные профили, порт 15936, сценарий завершён с кодом 0. Подтверждены передача A/B и SHA-256 кэша, Open→Shown, фактические COM-позиции, ручная синхронизация, Next/Prev/GoTo/Home/End, A→B→A с освобождением прежнего документа, Close→Idle, повторный Open, пять циклов Open/Close, завершение Agent/Controller и отсутствие лишнего PowerPoint. Условные Close до Shown не пойманы (SKIP); reconnect/физические устройства/многомониторность и UI-очистка кэша — SKIP. Автооткрытие оператора использовалось сценарием, но визуальная сверка current/next отдельно не автоматизирована. Для существующего coordinate fallback потребовались временные поправки тестового скрипта; они отменены и не входят в изменения, ограничение записано как O61-01. Журнал: `target/stage61-real-smoke-final.log`.

#### Передача 6.2: конкретное подключение PDF

1. В `AgentShow::open` добавить ветку `Some(MaterialKind::Pdf)` и отдельный PDF runtime, не меняя `open_powerpoint`; использовать общие `resolve_material`, pin, current/finishing/queued и монотонный статус.
2. Объявить `MaterialKind::Pdf` в `remote_show_materials` только после фактического runtime. После этого Controller и готовность UI начнут использовать существующую типизированную проверку.
3. Сохранить wire `GoToSlide` как абсолютный индекс страницы для Protocol 4; на границе UI/Coordinator использовать `ShowPosition::Indexed`, фактическую страницу по-прежнему передавать в `current_slide`, Unknown оставлять `None`.
4. Подтверждать запуск и закрытие фактическим состоянием PDF renderer/window; тайм-аут и завершение worker освобождением не считаются. Новый worker включается в ShutdownBarrier.
5. Убрать PowerPoint-only guard запуска для PDF и добавить PDF-предпросмотр отдельно; не вызывать PPT PreviewEngine для PDF. Проверить A→B→A PowerPoint↔PDF, retired и поздние события обоих поколений.

### 6.2 — WIP — PARTIALLY IMPLEMENTED (не принят)

Исходная точка 6.2: ветка `v3.2`, HEAD `6022ed57ce733fc50b1be5414891249433a1254a`.
Функциональный код этим сохранением не менялся.

#### Что уже реализовано

- `src/agent_pdf.rs` (новый): `PdfPosition` (desired/total/shown, подтверждение
  фактической показанной страницы), `PdfRuntime` на отдельном worker-потоке,
  рендер страниц через существующий `render::Renderer`, prefetch, latest desired,
  `stop_async`/подтверждаемое освобождение.
- `src/pdf_preview.rs` (новый): отдельный PDF preview renderer без COM
  PowerPoint, события Open/Render/Close и независимая очередь.
- `src/agent_show.rs`: общий `open` диспетчеризует `MaterialKind::Pdf` в
  `open_pdf`, PowerPoint остаётся в `open_powerpoint`; добавлены PDF runtime,
  current/finishing/queued, `pdf_release`, poll страниц и подтверждение
  освобождения.
- `src/material.rs`: `has_remote_runtime`, `position_label` для PDF/страницы.
- `src/fleet/protocol.rs`, `src/fleet/agent.rs`: `remote_show_materials` включает
  `Pdf`; старые поля и wire Protocol 4 сохранены.
- `src/fleet/transfer.rs`, `src/fleet/tests.rs`: проверки кандидата/псевдонима PDF
  и тесты capability.
- `src/show_coordinator.rs`: сообщения и навигация с учётом страницы PDF.
- `src/render.rs`: `spawn_prepare`, учёт prepare-workers в ShutdownBarrier,
  `Out::PdfPreviewClosed`.
- `src/preview.rs`, `src/preview_app.rs`: PDF preview route, `on_rendered`,
  `pending_export_key`, `cancel_rendered`, отдельный `PdfPreview` и его опрос;
  PowerPoint-предпросмотр не используется для PDF.
- `src/main.rs`: модули `agent_pdf`/`pdf_preview`, поле `App::pdf_preview`,
  инициализация и ShutdownBarrier.
- `src/commands.rs`, `src/commands_flow_tests.rs`, `src/ui*.rs`: маршрутизация,
  UI-подписи/готовность/запуск PDF и ограничения оператора.

#### Фактически выполненные проверки (из журналов `target/stage62-*`)

- `cargo test agent_pdf` — 5 passed.
- `cargo test pdf_preview` — 2 passed.
- `cargo test agent_show` — 32 passed.
- `cargo test show_coordinator` — 43 passed.
- `cargo test ui_operator` — 28 passed.
- `cargo test fleet` — 221 passed.
- `cargo test preview` — 85 passed, 9 ignored.
- `cargo test ppt` — 105 passed, 12 ignored.
- `cargo check --all-targets` — PASS.
- Реальный smoke: передача четырёх материалов, PDF SHA-256 в кэше и выбор Agent —
  PASS; **первый реальный Open PDF не принят** (повторная попытка также),
  сценарий остановлен. Функция не считается рабочей.

#### Что ещё требует завершения

1. Диагностировать и исправить отказ реального Open PDF на Agent/Controller.
2. Подтвердить фактическую страницу, Next/Prev/GoTo/Home/End, границы и
   синхронизацию группы на реальном PDF.
3. Проверить Close/повторный Open, A→B→A PowerPoint↔PDF, retired, поздние
   события и освобождение renderer/worker.
4. Проверить PDF-предпросмотр current/next/thumbnails, недоступность PDF и
   отсутствие COM PowerPoint для PDF.
5. Проверить capability старого Agent, готовность UI, ShutdownBarrier и
   отсутствие лишних процессов/окон.
6. Выполнить целевую регрессию затронутых подсистем и реальную проверку; затем
   обновить статус 6.2 и передать 6.3.

Продолжение выполняет другой агент (Агент X). До завершения 6.2 не объявлять
удалённый PDF реализованным, не начинать 6.3, не менять Protocol 4/`.fleet` 2.

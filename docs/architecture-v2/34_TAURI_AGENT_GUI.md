# Пакет №11.2 — Agent на React/Tauri

Дата: 12 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Agent API 1.
Базовый HEAD экспорта: `24ef61dd2302b48db292be435422d01d40f5c05a`.
Изменения пакета №11.1 в рабочем дереве сохранены.

## 1. Решение и границы

Controller и Agent теперь по умолчанию запускают Tauri/WebView2:

```text
presentator.exe --mode controller
presentator.exe --mode agent
presentator.exe --mode controller --ui tauri
presentator.exe --mode agent --ui tauri
```

`--ui legacy` явно сохраняет старый GUI для сравнения и диагностики. Ошибка Tauri
или отсутствие WebView2 показывает диагностику и инструкцию; автоматического
перехода на egui нет. Роль выбирается существующим bootstrap до создания Runtime.
React получает её командой `frontend_role`, а не из localStorage.

Agent не создаёт Controller `ApplicationHandle`, `ShowCoordinator`, AudioService,
VinteoService или React-компоненты Controller. Controller не создаёт Agent Runtime.
Controller frontend загружается динамическим импортом только после получения роли
`controller`; Agent имеет отдельные `AgentApp`, клиент и DTO.

Переключение роли внутри Tauri не реализовано и отложено к №11.3. Локальный показ
Controller не изменён и отложен к №11.4. OOXML, Fleet Protocol 4, `.fleet` 2,
`.presentatorpack` 1, recovery и форматы кэша не менялись.

## 2. Архитектура Agent Runtime

Единственный прикладной владелец остаётся `AgentApp` из `src/ui/agent/mod.rs`.
Для Tauri он создаётся один раз в потоке `presentator-agent-runtime` и принадлежит
`AgentRuntimeHandle` (`src/ui/agent/runtime.rs`). Legacy использует тот же тип и
тот же `poll`, а не параллельную реализацию.

Runtime владеет:

- `FleetState`, одним `AgentHandle`, завершающимися worker и reconnect;
- одним `SharedCache`, статистикой, передачей и очисткой;
- `OfflineImportService` и одним `AgentShow`;
- сценами, Chairman, ShowReturn, диагностикой и shutdown.

`AgentApp::poll()` больше не принимает `egui::Context`. Автоподключение и
лабораторный disconnect перенесены из egui update в общий poll. Fleet wake идёт в
bounded command queue с coalescing; сетевой worker самостоятелен и не ждёт React.
В ожидании Runtime проверяет состояние каждые 120 мс, во время показа — каждые
20 мс. React опрашивает события каждые 250 мс. Свёрнутое или скрытое WebView не
останавливает поток.

Tauri `AgentState` (`src/ui/tauri/agent.rs`) находится в managed state процесса.
Page reload очищает только frontend subscriptions. `ShellState` в lifecycle содержит
ровно один вариант: `Controller(ControllerState)` или `Agent(AgentState)`.

Очередь команд Agent ограничена 64 элементами, результаты — 128 request_id,
subscriptions — 16. Повторный request_id возвращает сохранённый результат без
повторного действия. Идентификаторы session/show/operation/generation/revision
передаются десятичными строками, безопасными для JavaScript.

## 3. Agent API

Реализация: `src/ui/agent/runtime.rs`, IPC: `src/ui/tauri/agent_ipc.rs`.
Это отдельный компактный API роли, а не доступ React к Fleet и не набор Controller DTO.

Snapshot содержит:

- роль, RuntimeInstanceId, revision и lifecycle;
- имя, AgentId, профиль, адрес Controller и неэкспортируемые признаки доверия;
- connection state, session_id, heartbeat activity и число worker;
- cache count/bytes/limit/clear state, transfer progress;
- offline import progress/summary/errors;
- PresentationStatus с фактической позицией, Native/Raster и видеотелеметрией;
- SceneState, Chairman authority и ShowReturn;
- безопасное описание кандидата `.fleet` без токена, секрета и DER.

Команды: Connect/Disconnect, SaveSettings, чтение/применение/отмена `.fleet`,
импорт/отмена кэша, подтверждённая очистка, CloseShow, ReturnShow, Chairman Video/
Media, тема и lab-only Drop/Retry/SkipNext. Результат `accepted` подтверждает приём
команды Runtime; фактический показ и подключение читаются из последующих snapshots.

`agent_snapshot_and_subscribe` → `agent_poll_events` реализуют coalesced snapshot
events. Пропуск промежуточных revisions не меняет фактическое состояние: ответ
всегда содержит последний полный snapshot. Неизвестная подписка пересоздаётся
frontend; reload не пересоздаёт Runtime.

Файловые диалоги выполняет Rust IPC. Токены, HMAC, DPAPI-blob, секреты и приватные
ключи в DTO и журнал не попадают.

## 4. Устранение egui из физического показа

`AgentShow::poll`, `tick`, запуск PowerPoint и window guard не требуют egui Context.
Сворачивание/восстановление главного окна выполняется Win32.

Для PDF/Raster/Image добавлен `AgentFrame` (`src/engines/image/frame.rs`):
ширина/высота и разделяемый RGBA-буфер. Существующие worker, PDFium/Hayro renderer,
декодеры, prefetch, identity и ограничения памяти сохранены. `TextureHandle` и
загрузка в GPU через egui удалены из этих Agent runtime.

`src/ui/agent/native_stage.rs` создаёт специализированное Win32/GDI-окно:

- borderless fullscreen на выбранном существующим `display::target` мониторе;
- TopMost и существующая Z-order политика PowerPoint/video;
- contain для материала и cover для фона;
- фон, часы и таймер через GDI;
- клавиши PDF, двойной Escape/щелчок и Chairman video;
- подтверждение кадра только после реального `WM_PAINT` текущего frame_id.

`PdfPosition`, Raster desired/shown и PresentationStatus обновляются после этого
подтверждения. Новый PDF renderer и новый видеодвижок не создавались. Native
PowerPoint COM, libmpv/MFPlay и существующие подготовка кадров используются прежние.

При инициализации Tauri DWM titlebar вызывается на UI-потоке. Вызов из фонового
Runtime во время setup блокировал ожидание главного окна; это найдено и исправлено
production probe.

## 5. React GUI

Файлы: `frontend/src/AgentApp.tsx`, `agentApi.ts`, `agentTypes.ts`, общие tokens в
`styles.css`. Светлая и тёмная темы, компактный layout от 380×560, русские статусы.

Функциональное соответствие Legacy:

| Область | Новый Agent |
|---|---|
| Имя, адрес/порт, auto-reconnect | Настройки через Agent API |
| Подключение/отключение, WSS и авторизация | Карточка соединения |
| `.fleet` файл и вставленный текст | Проверка кандидата, warning, Apply/Cancel |
| Текущий материал, фаза, слайд/страница | Только фактический snapshot |
| Native/Raster, видеостатус и позиция | Карточка мероприятия |
| Кэш, объём, лимит, передача | Карточка кэша и progress |
| `.presentatorpack` и отдельные материалы | Rust file picker → OfflineImportService |
| Очистка кэша | Подтверждение, остановка и reconnect |
| ShowReturn | Кнопка возврата по фактическому разрешению |
| Chairman navigation | Существующая нативная сцена/COM |
| Chairman video/media | React controls и нативные горячие клавиши |
| Identify, lab Drop/Retry/Skip | Сохранены |
| Диагностика и темы | Сохранены без секретов |
| Смена роли внутри Tauri | Не входит; пакет №11.3 |

Реальные Release screenshots:

- `docs/screenshots/agent-tauri-main.png`;
- `docs/screenshots/agent-tauri-compact.png`;
- `docs/screenshots/agent-tauri-dark.png`.

## 6. Lifecycle

Запуск создаёт один Runtime до frontend readiness. Подключение, reconnect, показ и
импорт продолжаются при свёрнутом окне. Reload заменяет subscription, но сохраняет
RuntimeInstanceId и сетевой worker.

CloseRequested отменяет немедленное закрытие и запускает shutdown в отдельном потоке.
Runtime прекращает reconnect, останавливает Fleet, отменяет импорт, закрывает
AgentShow и ждёт фактические done flags показа/COM/PDF/video/cache/import. После
подтверждения lifecycle становится `stopped`. Timeout даёт `unconfirmed` со списком
ресурсов; он не публикуется как успешное освобождение. Tauri завершает процесс после
ограниченного ожидания и журналирует неподтверждённые ресурсы.

Лабораторные PowerShell Controller-скрипты явно используют `--ui legacy`; создаваемые
ими Agent-процессы идут через обычный bootstrap и запускаются на Tauri. Это сохраняет
существующий Lab UI до переноса остальных панелей Controller.

## 7. Производительность Release

Метод: Windows, `target/release/presentator.exe`, Working Set корневого процесса и
его потомков, 5-секундный CPU sample. CPU выражен в процентах одного ядра (100% =
одно полностью занятое ядро). Для групп Agent суммируются последовательные
5-секундные измерения каждого процесса; это ориентировочная сумма, а не одновременный
системный профиль. Число WebView2 — фактически найденные потомки на момент замера;
общие процессы браузера делают зависимость нелинейной.

| Состояние | Agent | RAM, МиБ | WebView2 | CPU, % ядра |
|---|---:|---:|---:|---:|
| Ожидание Tauri | 1 | 302,0 | 6 | 0,00 |
| Ожидание Legacy egui | 1 | 51,9 | 0 | 0,31 |
| Подключён Tauri | 1 | 317,3 | 6 | 10,00 |
| Подключены Tauri | 2 | 419,2 | 7 | 13,12 |
| Подключены Tauri | 5 | 744,8 | 10 | 21,25 |
| Подключены Tauri | 10 | 1242,7 | 15 | 34,99 |
| Физический показ | — | PENDING | PENDING | PENDING |

Tauri в ожидании занял примерно на 250 МиБ больше Legacy (около 5,8×). Основная
причина — WebView2/Chromium и React runtime; Agent GUI не является «легче» egui по RAM.
Совместное использование WebView2-процессов снижает средний прирост при нескольких
Agent. Controller chunk в Agent не загружается, дополнительных WebView и визуальных
эффектов нет. Пустые IPC/snapshot-проверки уже ограничены интервалами.

Возможные следующие оптимизации после отдельных измерений: сокращение browser
process/features для компактной роли, более дешёвый общий WebView host, дальнейшее
coalescing telemetry и отдельный headless service режим. Они не выдаются за
реализованные. CPU подключённого Agent и показ требуют профилирования до оптимизации.

## 8. Проверки

### Технические PASS

- `cargo metadata --locked --format-version 1 --no-deps`;
- `cargo check --locked`;
- `cargo check --locked --workspace --all-targets`;
- `cargo check --locked --features custom-protocol`;
- `cargo check --locked --features stage761-test-driver`;
- frontend typecheck/build, `SNAPSHOT_STORE_SELFTEST OK`,
  `PREVIEW_RESOURCE_SELFTEST OK`;
- `python scripts/scan_ui_symbols.py`, `git diff --check`;
- Release через `scripts/build_release.ps1 -SkipTests`; полный cargo test не запускался.

Release probes:

```text
APPLICATION_API_PROBE OK scenarios=37 ... shutdown=confirmed
APPLICATION_PROBE OK ... state_removed=true
DESKTOP_APPLICATION_PROBE OK image_projection=2
TAURI_SHELL_PROBE OK ... shutdown_confirmed=true
TAURI_FRONTEND_PROBE OK role=controller api=1 ... lifecycle=running
TAURI_EXECUTOR_PROBE OK ... local_open=active local_close=idle runtime_stopped=true
AGENT_PRODUCTION_PROBE OK role=agent api=1 ... lifecycle=running
AGENT_LIFECYCLE_PROBE OK ... reload=same_runtime workers=1 shutdown_confirmed=true
AGENT_STAGE_PROBE OK surface=win32_gdi ... wm_paint=confirmed
WEBVIEW2 OK version=159.0.4402.55
```

Адресные тесты: Agent API 2/2, Image 3/3, PDF 8/8, Raster 7/7,
`agent_reconnects_after_server_restart` 1/1. Fleet cache publish/bad SHA, offline
roundtrip, bad SHA/version, standalone import и Raster manifest — по одному PASS.

Реальные Windows Lab на Release:

- два Tauri Agent зарегистрировались по WSS с уникальными AgentId;
- Controller закрыл только свои Agent;
- Lifecycle smoke: ровно один Offline после WM_CLOSE и Offline после ручного
  Disconnect при живом Agent;
- Stage4 дошёл до `Agent online, both materials ready, all Agents explicitly selected`,
  подтвердив реальную передачу двух материалов, но не смог выполнить Open из-за UI
  Automation и завершился FAIL.

### Обязательная матрица

| № | Проверка | Результат |
|---:|---|---|
| 1–4 | Controller/Agent Tauri, изоляция Runtime, production без Vite | PASS Release probes |
| 5 | `.fleet` | PASS parse/write/registration tests; ручной picker PENDING |
| 6–8 | Connect/Disconnect/авторизация | PASS реальные Lab |
| 9 | Reconnect | PASS адресный server restart test |
| 10 | Передача файла | PASS реальная передача двух материалов в Lab |
| 11–12 | SHA-256 и кэш | PASS адресные tests + Lab |
| 13 | `.presentatorpack` | PASS roundtrip/Raster tests; ручной picker PENDING |
| 14 | Native PowerPoint | PENDING: UI Automation не выполнил Open |
| 15–18 | Raster/PDF/Video/Image | Unit/probe PASS; физический показ PENDING |
| 19–21 | Фон/таймер/часы | Код перенесён; визуальная приёмка PENDING |
| 22–24 | Chairman/Restore/смена материала | PENDING физической приёмки |
| 25 | Работа при свёрнутом GUI | Headless Runtime PASS; физический minimized scenario PENDING |
| 26 | Reload WebView | Same Runtime/subscription probe PASS; ручной reload PENDING |
| 27 | Shutdown | PASS Debug/Release и Lab |
| 28–29 | Два Agent и независимые профили | PASS Release Lab; 5/10 также запущены и подключены |
| 30 | Нет повторных subscriptions/workers | PASS lifecycle probe и Offline smoke |

### Известные FAIL

Параллельный модуль `fleet::tests::transfer`: 6 PASS, 6 timeout FAIL.
`automatic_file_sync_delivers_verified_materials_to_agent_cache` повторён с `--exact`
и снова FAIL через 15 с на «первый материал не синхронизирован». Отдельный экспорт
исходного HEAD показал тот же FAIL в той же строке; следовательно, этот конкретный
отказ воспроизводится без изменений №11.2. Остальные пять timeout не объявлены PASS.
Сетевой crate и протокол пакет не менял; реальные Lab-передача и кэш работают.

Native PowerPoint Stage4 не считается PASS: автоматика не нашла элементы Legacy
Controller и не отправила Open. Старое фото Stage4, перезаписанное этим прогоном,
восстановлено; в review входят только новые реальные Agent screenshots.

## 9. Ограничения и handoff №11.3

Актуализация: пакет №11.3 реализован; действующий lifecycle и проверки находятся в
[35_TAURI_ROLE_SWITCH.md](35_TAURI_ROLE_SWITCH.md). Ниже сохранён исходный handoff №11.2.

- Физическая матрица форматов, Chairman, Restore, minimized/reload и мониторы/DPI
  остаётся PENDING. `cargo check` и no-panic probes не заменяют её.
- Значительный прирост RAM WebView2 требует учитывать бюджет 5–10 Agent.
- Tauri не имеет переключения роли. В №11.3 нужно переиспользовать `ShellState`,
  дождаться подтверждённого Agent/Controller shutdown, затем заменить managed state
  и представление без второго Runtime и без разрыва WebView reload semantics.
- Legacy и зависимости сохранены для сравнения. Удаление — только после функциональной
  и физической приёмки.
- №11.4 должен отдельно решить локальный показ Controller; текущий StageHost не затронут.


## Дополнение №14.4.5 — PSE Agent и часы

Agent Settings содержит сохраняемый «Движок PPTX»: Native, PSE или Raster. Он применяется к
следующему показу; forced selection Operator не перезаписывает профиль. Во время PSE AgentApp
использует общий `OoxmlPlayer` с Agent transport, `controls=false`, fullscreen selected monitor
и скрытым курсором. Нативный фон скрывается на время PSE и восстанавливается после Closed.
PSE bridge не является отдельным renderer и не открывает frontend доступ к cache paths.

Обычные часы используют 24-часовой `HH:mm`; таймер сохраняет секунды. Нативный WM_PAINT использует
offscreen bitmap + BitBlt, overlay-only update не пересоздаёт RGBA→BGRA копию. Scene ACK отправляется
после фактически нарисованного frame. Подробные проверки и PENDING: `53_PSE_AGENT_ENGINE_SELECTION.md`.

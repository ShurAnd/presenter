# 02. Инвентаризация проекта

## 1. Методика и границы подсчёта

Снимок сделан на HEAD `8f3e3f4496e9e43e55c85c6bb7c0eedfdd516a2c` до появления
документов аудита. Учитывались только фактические файлы на диске и `git ls-files`.
`target`, `vendor` и собственный `src` не смешивались.

- Rust-строки: `str.splitlines()` для 91 `src/**/*.rs`.
- Тестовые строки: все 14 test-only файлов плюс области `#[cfg(test)] mod ... { ... }`.
  Для границ inline-модулей использовалось сопоставление скобок после маскирования
  строк и комментариев. Это **оценка по строкам**, а не rustc AST: атрибуты тестовых
  модулей, helpers и fixtures входят в тестовый код.
- Тестовые функции: атрибуты `#[test]` и `#[tokio::test]`; ignore обнаружен между
  атрибутом и сигнатурой. Полученные 1721 = 1674 неигнорируемых + 47 ignored,
  что совпадает по количеству с ранее заявленным историческим прогоном, но не
  подтверждает его в этом пакете.
- Байты — фактический размер файлов, не объём Git-объектов после сжатия.
- `cargo metadata --locked` и `cargo tree --locked` выполнены без изменения манифеста
  и lock-файла. Cargo докачал недостающие registry-пакеты вне репозитория; это не
  сборка и не запуск тестов.

## 2. Общая статистика

| Показатель | Значение |
|---|---:|
| Отслеживаемые Git-файлы | 347 |
| Суммарный размер отслеживаемых файлов | 81 187 384 байта |
| Собственные Rust-файлы | 91 |
| Все строки `src/**/*.rs` | 131 523 |
| Рабочий код, оценка | 86 623 строки |
| Тестовый код, оценка | 44 900 строк |
| Размер `src` | 6 108 832 байта |
| Test-only Rust-файлы | 14 |
| Файлы со встроенными test modules | 54 |
| Тестовые функции | 1 721 |
| Ignored | 47 |
| `tests/**/*.rs` integration tests | 0 |
| Markdown в `docs` / корневые Markdown | 77 / 4 |
| Все файлы документации `docs` | 178 |
| Размер `docs` | 9 667 777 байт |
| Скрипты `scripts` / дополнительные корневые скрипты | 29 / 4 |
| Основные ресурсы `assets` | 4 файла, 837 532 байта |
| Тестовые fixtures | 67 файлов, 41 470 237 байт |
| Сторонние компоненты `vendor` | 5 файлов, 52 353 459 байт |
| Артефакты `target` | 25 549 файлов, 42 100 181 721 байт |
| Локальные `review_packages` | 12 файлов, 34 648 004 байта |

`src` содержит только Rust-файлы. Проверенных сгенерированных `.rs` в Git нет;
winresource создаёт ресурсы при сборке, а `target` содержит производные файлы и не
относится к исходному коду. В `vendor` четыре отслеживаемых файла занимают
45 141 939 байт; `vendor/pdfium/pdfium.dll` игнорируется. Из 41,47 МБ fixtures
18 600 146 байт отслеживаются; остальное — локальные/временные файлы.

Игнорируемые каталоги существуют, но `git ls-files --others --exclude-standard`
был пуст. Поэтому корректная формулировка исходного состояния: нет изменений и
**нет неотслеживаемых неигнорируемых файлов**; build artifacts при этом есть.

## 3. TOP-30 собственных исходных файлов

«Прод./тест» — оценка по описанной методике. Предлагаемое место относится к
целевой структуре из документа 06; перенос выполняется только после разделения
обязанностей, а не механическим перемещением гигантских файлов.

| # | Файл | Строк | Прод./тест | Назначение и смешанные обязанности | Разделение и целевое место |
|---:|---|---:|---:|---|---|
| 1 | `src/show_coordinator.rs` | 13 335 | 7 391 / 5 944 | Группа, участники, Native/Raster, председатель, видео, recovery/Restore; 195 тестов | Разделить навигацию/video/recovery/chairman по модулям `application::show`; домен сохранить |
| 2 | `src/agent_show.rs` | 8 092 | 5 348 / 2 744 | Команды Agent, scene, chairman, Native/PDF/Raster/image/video, статусы | `application::agent_show` + тонкие engine adapters; сцену и командную машину отделить |
| 3 | `src/operator_runtime.rs` | 8 048 | 5 436 / 2 612 | Локальный lifecycle PPT/PDF/image/video, навигация, Hide/Show, viewport | `application::local_show`; PPT correction удалить после OOXML; egui отделить |
| 4 | `src/ppt.rs` | 7 744 | 6 689 / 1 055 | COM bridge, Native показ, HWND/focus, предпросмотр, медиа, анимации | `engines::powerpoint` и `platform-windows::{com,window}`; категории A–D из документа 01 |
| 5 | `src/ui_fleet.rs` | 7 192 | 6 364 / 828 | Fleet GUI + сетевой разбор + запуск + recovery + scene + navigation + lab | Бизнес-операции в `application::{fleet,show,recovery}`; виджеты временно в legacy UI |
| 6 | `src/ui_operator.rs` | 7 028 | 5 126 / 1 902 | Controller workspace, материалы/устройства, видеопульт, offline export, окна | Новый React GUI; команды и readiness в application; чистые layout helpers проверять отдельно |
| 7 | `src/preview.rs` | 5 403 | 3 279 / 2 124 | Cache keys, очередь, workers, snapshot safety, decode, GPU LRU | `materials::preview` для диска/RGBA; textures только в UI adapter |
| 8 | `src/commands_flow_tests.rs` | 4 666 | 0 / 4 666 | 279 тестов Classic, GUI, Fleet, настроек и recovery | Разбить по контрактам в `tests/{application,classic,fleet,storage}`; не переносить монолит |
| 9 | `src/fleet/sync.rs` | 3 535 | 1 990 / 1 545 | Желаемые материалы, session IO, scheduler, лимиты, докачка | `fleet::sync`; cache за storage interface, чистый scheduler отделить от Tokio IO |
| 10 | `src/fleet/tests.rs` | 3 085 | 0 / 3 085 | 64 сетевых/integration сценария Fleet | `tests/fleet/{connection,transfer,chairman,raster}`; общие Sandbox helpers |
| 11 | `src/fleet/controller.rs` | 2 950 | 2 705 / 245 | WSS server, auth/session, command queues, rate limits, control results | `fleet::controller`; не менять Protocol 4 и session semantics |
| 12 | `src/fleet/agent.rs` | 2 849 | 2 723 / 126 | Reconnect, WSS, heartbeat, cache worker, chairman channels | `fleet::agent`; Windows lab/diagnostics и DPAPI вынести |
| 13 | `src/commands.rs` | 2 468 | 2 468 / 0 | Classic Cmd, список файлов, PPT lifecycle/focus, preview, event poll | `application::classic` + catalog repository; отдельный poll не привязывать к GUI |
| 14 | `src/main.rs` | 2 425 | 2 425 / 0 | Composition root, все главные state structs, shutdown/mode switch, eframe | `apps/desktop` только composition; состояния разойдутся по application/engines/UI |
| 15 | `src/material_prep.rs` | 2 170 | 1 873 / 297 | Подготовка миниатюр всех форматов, manifest lifecycle, repair/cleanup | `materials::preparation`; scheduling в application, файловые операции в storage |
| 16 | `src/preview_app.rs` | 2 168 | 1 500 / 668 | Связь App/ShowCoordinator/PreviewEngine, snapshot ownership, COM/PDF events | `application::preview`; владение snapshot отделить от React/egui |
| 17 | `src/vinteo/tests.rs` | 2 136 | 0 / 2 136 | 106 тестов ВКС, App orchestration и worker | `tests/vinteo`; state machine отделить от тестов GUI |
| 18 | `src/fleet/transfer.rs` | 2 131 | 1 331 / 800 | Chunk codec, SHA, cache, partial resume, safe publish | Codec в `fleet::transfer`; Cache/Incoming в `storage::cache` |
| 19 | `src/fleet/trust.rs` | 2 084 | 1 364 / 720 | Trust store, invitations, HMAC auth, device administration | `fleet::trust`; persistence и SecretStore отделить интерфейсами |
| 20 | `src/fleet/protocol.rs` | 1 971 | 1 137 / 834 | Protocol 4 DTO/capabilities и serde compatibility | `fleet::protocol`; сохранить поля и compatibility tests |
| 21 | `src/fleet/offline.rs` | 1 917 | 1 470 / 447 | Pack v1, export/import jobs, ZIP security, cache publish | `fleet::offline` + application operations; UI model удалить из core job |
| 22 | `src/ui.rs` | 1 735 | 1 735 / 0 | Общие widgets, Classic list/keys, старые network/health windows | Полезное Classic во временный egui UI; React общий дизайн не копировать механически |
| 23 | `src/ui_fleet_agent.rs` | 1 713 | 1 701 / 12 | Agent GUI + connect/import/cache + show event routing | `apps/agent-ui` + `application::agent`; poll вне eframe |
| 24 | `src/pptx_analysis.rs` | 1 680 | 1 055 / 625 | Безопасный ZIP/XML анализ, анимации/медиа/зависимости | Переносимый `materials::pptx_analysis`; почти готов к извлечению |
| 25 | `src/render.rs` | 1 660 | 754 / 906 | PDFium/Hayro, render queue, images, previews, egui textures | `engines::{pdf,image}`; нейтральный RGBA и отдельный egui texture adapter |
| 26 | `src/video.rs` | 1 373 | 1 246 / 127 | libmpv/MFPlay, native windows, playback commands/z-order | `engines::video` + `platform-windows::media`; не переписывать backend |
| 27 | `src/vinteo/mod.rs` | 1 322 | 1 322 / 0 | Vinteo public API/state и прикладные App actions/poll/config | `vinteo` для клиента/state; `application::vinteo` для App methods |
| 28 | `src/fleet/recovery.rs` | 1 198 | 856 / 342 | DTO активного мероприятия, atomic/coalesced durable writes | `storage::recovery`; mapping в application |
| 29 | `src/agent_video.rs` | 1 111 | 564 / 547 | Agent video state machine, backend trait, absolute operations | `engines::video::runtime`; backend остаётся заменяемым |
| 30 | `src/net_loopback_tests.rs` | 1 088 | 0 / 1 088 | 36 тестов старого WebSocket transport | `tests/legacy_network`; DEFER_DELETE только вместе со снятием старого transport |

## 4. Временные и производные файлы

- `target` занимает около 42,10 ГБ и содержит 25 549 файлов, включая coverage,
  несколько сборочных профилей, smoke-output, DLL/EXE/PDB и журналы. Это кандидат
  на локальную очистку, но не содержимое коммита.
- В `review_packages` находятся 11 ZIP и один TXT, всего около 34,65 МБ. Каталог
  игнорируется Git (`.gitignore:20`).
- Найдено **35** игнорируемых `.presentator-preview-*` в `tests/fixtures`: 28
  временных PPTX, 6 копий видео и одна копия PNG. Текущий `PreviewTemp` уже использует
  отдельный service root (`src/preview_temp.rs:47-66`), поэтому старые снимки рядом
  с fixtures не нужны текущему коду. Удалять их можно в пакете №3 только по списку
  и после сравнения с источником; маской по всему диску пользоваться нельзя.
- В `docs/testing` хранятся 41 исторический LOG/TXT размером 1 131 863 байта.
  Это задокументированная история испытаний, а не доказанный мусор; в текущем
  пакете они сохраняются.
- `docs/history/patches` содержит два PATCH (49 762 байта); сохранить как историю.
- Локальные fixtures не считать мусором только из-за отсутствия в Git: нативные
  сценарии используют их и переменные окружения.

## 5. Итоговые метрики и потенциал

| Метрика | Текущее значение | Потенциал оптимизации |
|---|---:|---|
| Файлы собственного кода | 91 Rust | Разделить по ответственности; число файлов само не цель |
| Строки рабочего кода | ≈86 623 | Сокращение возможно после удаления legacy/A-кода; процент заранее не обещать |
| Строки тестового кода | ≈44 900 | Parameterize/merge повторов без потери уникальных assertions |
| Тестовые функции | 1 721, из них 47 ignored | Произвольной цели сокращения нет |
| Кандидаты на удаление | 1 доказанно невызываемый GUI module + 35 старых temp snapshots; отдельно local artifacts | Большие A/legacy области — только после замены/решения владельца |
| Кандидаты на объединение | 10 функциональных групп из документа 03 | Прежде всего helpers и тестовые fixtures, не разные протоколы |
| Крупные файлы | 7 файлов по >5 000 строк | Разделить по доменным обязанностям |
| Прямые зависимости | 23 (22 normal + 1 build) | Неиспользуемые прямые crate не доказаны; features проверить позже |
| GUI-зависимые прикладные функции | ≥45 маршрутов, явно перечисленных в документе 01 | Перенести в Application API и собственный runtime loop |
| Windows-зависимые модули | 47 файлов содержат platform markers, включая test-only | Точное разделение по адаптерам в документе 10; тесты не считать production API |

Потенциал сокращения нельзя честно перевести в процент до фактической очистки:
значительная часть кода относится к сохраняемым Agent/Classic/Fleet и должна быть
перенесена, а не удалена.

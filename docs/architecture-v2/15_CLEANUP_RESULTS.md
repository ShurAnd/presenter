# 15. Результаты очистки — пакет №3

## 1. Границы и исходное состояние

- Ветка: `v3.2`.
- Исходный HEAD: `dccd9a5ffe70f7611088d0f97378aef8d3c5e8d2`.
- На старте HEAD совпал с заданием, рабочее дерево было чистым, включая
  отсутствие неотслеживаемых неигнорируемых файлов.
- Версия 3.2.0, Fleet Protocol 4, `.fleet` 2 и `.presentatorpack` 1 сохранены.
- Не начинались Workspace, Tauri-миграция, пакет №4, перенос модулей или замена
  Application Runtime. Не изменялись OOXML runtime, патчи и алгоритмы анимаций.
- FIX №2.1.1 отмечен как физически проверенный владельцем в проверенных
  сценариях. Это не закрывает остальные ограничения OOXML.

Логические коммиты кода:

- `d2cbecc` — `refactor(cleanup): remove verified unused code and files`;
- `cfc8860` — `refactor(cleanup): consolidate redundant helpers`.

Последующий commit отделяет снятие доказанно лишних подавлений и документацию.
Окончательный HEAD определяется по Git после завершения пакета.

## 2. Методика метрик

До и после применён один скрипт подсчёта:

- учитываются пути из `git ls-files`; байты — фактический размер файлов;
- собственный Rust — только tracked `src/**/*.rs`;
- test-only файлы, test helpers и inline `#[cfg(test)] mod` отделены от
  production сопоставлением модулей/скобок после маскирования строк и комментариев;
- тестовые функции — атрибуты `#[test]` и `#[tokio::test]`;
- собственный TypeScript — tracked `.ts/.tsx` прототипа вне `vendor` и
  `node_modules`;
- документация — все tracked файлы `docs/**`, включая исторические LOG/TXT и
  изображения; корневые Markdown учитываются отдельно;
- scripts — tracked `.ps1/.py/.sh/.cmd/.bat` в `scripts`, `assets`, `prototypes`
  и корне;
- прямые зависимости — normal, build и target-specific из `Cargo.toml`;
- сторонний OOXML — `vendor/pptx-vanilla-viewer/src`; generated resources —
  его `dist` и `vendor/pptx-viewer-locales`;
- локальные `target`, `node_modules` и review-архивы не смешиваются с исходниками.

Методика одинакова для обеих точек. Небольшие отличия от первоначального аудита
в разграничении test helpers не влияют на сравнение «до/после». Сторонний OOXML
не исключается из общего размера tracked файлов и дополнительно показан отдельно.

## 3. Сравнительные метрики

| Метрика | До | После | Разница |
|---|---:|---:|---:|
| Собственные Rust-файлы | 91 | 90 | −1 |
| Строки рабочего Rust-кода | 86 635 | 86 184 | −451 |
| Строки тестового Rust-кода | 44 888 | 44 805 | −83 |
| Тестовые функции | 1 721 | 1 714 | −7 |
| Собственные TypeScript-файлы | 8 | 8 | 0 |
| Прямые Cargo-зависимости | 23 | 23 | 0 |
| Явные подавления `dead_code` | 107 | 74 | −33 |
| Документационные файлы `docs` | 200 | 201 | +1 |
| Размер `AGENTS.md`, байты | 130 497 | 18 188 | −112 309 |
| Размер `PROJECT.md`, байты | 360 433 | 21 399 | −339 034 |
| Размер `docs/README.md`, байты | 29 186 | 10 629 | −18 557 |
| Общий размер `docs`, байты | 10 688 137 | 10 699 161 | +11 024 |
| Количество скриптов | 39 | 39 | 0 |
| Tracked файлы | 1 035 | 1 036 | +1 |
| Размер tracked файлов, байты | 91 236 555 | 90 775 201 | −461 354 |
| Сторонние исходники OOXML, файлы/байты | 510 / 2 452 344 | 510 / 2 452 344 | 0 / 0 |
| Сгенерированные ресурсы OOXML, файлы/байты | 35 / 4 155 371 | 35 / 4 155 371 | 0 / 0 |

Локальные снимки preview не входили в tracked bytes и поэтому не уменьшают Git
метрики. Основной выигрыш документации — удаление исторической нагрузки из
`AGENTS.md`, `PROJECT.md` и `docs/README.md`; уникальные архивы намеренно сохранены.

## 4. Удалённый код и основания

| Компонент | Доказательство и границы удаления |
|---|---|
| `src/ui_net.rs`, `mod ui_net` | `network_panel` не имел production-вызовов; модуль существовал только под `allow(dead_code)`. Старые DTO, transport helpers и конфигурация не удалялись |
| `App::alarm_bar` | Не вызывался из update; относился к удалённой вкладке «Сеть» и старому reserve UI |
| `App::health_window` | Вызовы были только в двух no-panic тестах; health collector и журнал сохранены |
| `App::reserve_window` | Использовался только удалённым `network_panel` и собственным тестом |
| `App::version_bar` | Не вызывался из production; несовпадение версий по-прежнему журналируется при получении State |
| `version_cmp` | После удаления баннера остался только тест самого helper |
| `level_color` | После удаления окон остался только тест цвета, production не использовал функцию |
| `Ui::{health_open,reserve_form,version_hidden}` | Состояние только удалённых окон; не сериализуется и не входит в формат конфигурации |
| `App::save_reserve` | Вызывался только удалённым редактором резервного сервера |
| `App::merge_servers_from_disk` | Не имел production/test вызовов; чистая функция `merge_servers` и её регрессии сохранены |
| `PreviewEngine::{image_cached,raster_state,request_thumbnail}` | Не имели production/test вызовов, не участвуют в serde/FFI/callback; вызывающие `set_thumbnail_range`, `state`, `PreviewCache::contains` сохранены |

`cargo check --all-targets` дополнительно обнаружил production-вызовы
`VideoPhase::label` при проверке кандидата. Метод сохранён, удалено только лишнее
подавление. Это не считается удалённым компонентом.

Удалены семь тестов, проверявших исключительно удалённые элементы:

- `ui_draw_health_window_empty_and_real_samples`;
- `ui_draw_health_window_closes_when_neither_server_nor_client`;
- `ui_draw_alarm_on_connection_loss_and_reconnect_countdown`;
- `ui_draw_reserve_editor_with_invalid_and_valid_port`;
- `ui_draw_health_warning_when_remote_server_is_overloaded`;
- `ui_versions_compare_numerically_not_lexicographically`;
- `ui_health_level_colors_distinguish_all_severities`.

Тест `ui_draw_help_window_and_version_mismatch_banners` не удалён целиком: он
сохранён как `ui_draw_help_window`. Остальные тесты не перемещались и не
переписывались. Автоматические тесты не запускались.

## 5. Удалённые файлы и локальные снимки

Tracked:

- `src/ui_net.rs` — невызываемый GUI модуль, основание выше.

Локальные игнорируемые, удалённые по явному заданию пакета:

- 32 файла `tests/fixtures/.presentator-preview-*.pptx`, общий размер 965 408
  байтов. Все имели SHA-256
  `8d104e27b614b343fa0f0611b985509848cc3f357135da7c3f9217e93a34eed7`,
  совпадающий с `tests/fixtures/stage12_three_slides.pptx`.
- Исходный аудит видел 35 файлов (28 PPTX + 6 video + 1 PNG); на фактическом
  HEAD осталось 32 PPTX. Метрика актуализирована, отсутствующие три файла не
  считаются удалёнными этим пакетом.
- Исходная fixture, OOXML corpus и все остальные проверочные материалы сохранены.
  Никакие одноимённые файлы вне `tests/fixtures` не удалялись.

Не удалялись `target`, `node_modules`, старые Release EXE, review-архивы,
неотслеживаемые уникальные fixtures, резервные копии и пользовательские файлы.

## 6. Консолидация и зависимости

### Base64

Ручные `b64/unb64` в `src/vinteo/credentials.rs` заменены на
`base64::engine::general_purpose::STANDARD`, уже используемый Fleet. DPAPI,
Windows LocalFree, хранение blob и сообщение о повреждении сохранены. При чтении
ASCII whitespace по-прежнему удаляется. STANDARD строго проверяет padding;
некорректный blob отклоняется вместо частичного декодирования.

### Не объединено

- `net::safe_name` и offline `safe_name`: sanitizer и validator имеют разные контракты.
- Atomic writers: различаются locks, coalesce, critical flush и ownership.
- Image decode: различаются limits, animated frames, SHA и pin lifecycle.
- Aspect-fit: integer export sizes и egui float/Rect не сведены в универсальный helper.
- PDF adapters, command mapping, ShowCoordinator/Config wrappers: переносятся в
  поздних архитектурных пакетах, а не ради сокращения нескольких строк.
- Preview hard-link publish и config rename остаются разными механизмами безопасности.

### Cargo

Удалённых зависимостей и features нет. Все **23** прямые зависимости
(22 normal + 1 build) имеют фактические ссылки в исходниках/build script.
`base64` теперь используется и Vinteo. `Cargo.toml` и `Cargo.lock` не менялись;
версии не обновлялись. PDFium/Hayro и Fleet/Vinteo TLS сохранены по отдельным
требованиям.

## 7. Реестр `dead_code` после очистки

Было **107 явных + 1 `cfg_attr`** в 33 файлах. Стало **74 явных + 1 `cfg_attr`**
в 29 файлах. Ниже перечислен каждый оставшийся символ; общее решение строки
относится ко всем перечисленным в ней элементам.

| Файл | Символы | Решение и причина |
|---|---|---|
| `agent_show.rs` | `video_status` | KEEP: фактический runtime snapshot используется тестами; `video_command` production, подавление снято |
| `lockfile.rs` | `LockFile::path` | KEEP: диагностика тестов |
| `main.rs` | `Net::autostart` | DEFER №4: только legacy состояние/тест; удалять с классификацией старого транспорта |
| `material_prep.rs` | `PrepTask::name`, `OpenState::request_seq` | KEEP: диагностика/подтверждение подготовки; не удалять по одному read warning |
| `fleet/agent.rs` | `AgentHandle::resolve_raster_slide`, `CacheRequest::ResolveRaster` | KEEP: Raster cache API и worker callback |
| `network.rs` | `switch_to_reserve` | DEFER №4: связан с legacy reserve/resume; не переносить в Fleet как второй протокол |
| `pptx_analysis.rs` | `AnimationConfidence` | KEEP: полная сериализуемая модель достоверности |
| `preview_app.rs` | `raster_status_text` | DEFER №5: диагностический API; решение при отделении application от GUI |
| `profile.rs` | `ProfilePaths` helpers | KEEP: профили/lab/tests; отдельные методы используются разными конфигурациями |
| `preview.rs` | `MAX_CACHE_BYTES`, `MAX_CACHE_FILES`, `PreviewCache::{open,contains,enforce_limits,set_limits}`, `PreviewEngine::{texture_count,thumbnail_range,set_defer_optional_exports}`, `WorkerCommand::Hash`, `PreviewWorker::hash` | KEEP/DEFER №4–6: cache limits и cancellation покрыты unit/native tests; production Raster helpers найдены и их подавления сняты |
| `registry.rs` | public/Windows/non-Windows `delete`, `RegDeleteValueW`, `ERROR_FILE_NOT_FOUND` | KEEP: conditional compilation, FFI, watchdog и HKCU tests |
| `raster.rs` | `slide_status` | KEEP: внутренний readiness API Raster |
| `fleet/transfer.rs` | `Cache::open`, `partial_offset`, `raster_manifest`, `begin_resume` | KEEP: cache/resume/offline/Raster API и регрессии |
| `ppt.rs` | `ProcessFallback`, `DocumentProbeError`, `document_state_from_probe`, `current_generation` | KEEP: lifecycle policy, tests и `cfg_attr(not(test))`; COM не затрагивался |
| `fleet/mod.rs` | `FleetState::save` | DEFER №4–5: полный wrapper используется тестами; секционная запись рабочая |
| `fleet/config.rs` | `load`, `save` | DEFER №4: тестовые/ручные entry points; не удалять вместе с форматом |
| `fleet/controller.rs` | `start` | KEEP до №4: тестовый wrapper; production использует `start_with_sync` |
| `fleet/registry.rs` | `Rejection`, `rejections`, `note_rejection` | KEEP/DEFER №20: ограниченная диагностическая история отказов |
| `fleet/raster.rs` | `RasterManifest::is_complete`, `RasterSlideQuery::new` | KEEP: проверка готовности и публичный query API |
| `show_coordinator.rs` | `start`, `video_control_all`, `video_control_agent`, `video_set_muted_all`, `video_set_muted_agent`, `video_status`, `video_desired_muted`, `video_command_failed`, `video_command_rejected`, `video_ready_count`, `video_participant_count`, `restore_agent` | KEEP/DEFER №5: контракты навигации/video/recovery и уникальные тесты; второй координатор не создавать |
| `fleet/sync.rs` | `RasterSlideTransferState`, `Handle::start` | KEEP/DEFER №4: preparation states и тестовый wrapper с обычными лимитами |
| `ui_operator.rs` | `PrepSummary::kind` | KEEP до выделения Application snapshot |
| `watchdog.rs` | `autostart_command`, `set_autostart` | KEEP: CLI/registry и ignored HKCU roundtrip; UI автозапуска не возвращать |
| `vinteo/wire.rs` | `msg`, `url`, `number`, `kind`, `presentation`, `players`, `IncomingRaw::id` | KEEP: поля serde нужны разбору/совместимости внешнего протокола |
| `vinteo/config.rs` | `save`, `save_to` | KEEP/DEFER №4: тесты и ручное сохранение; lock/write semantics сохранить |
| `vinteo/models.rs` | `CallState` | KEEP: полный доменный набор состояний кодека |
| `vinteo/mod.rs` | `PendingCall::peer` | KEEP: диагностика/тесты |
| `vinteo/client.rs` | `VinteoClient::new` | KEEP до №4: тестовый wrapper; production использует cancellable constructor |
| `vinteo/protocol.rs` | `AuthOutcome` | KEEP: полный контракт аутентификации |

Удалены только доказанно лишние элементы. Production-использование подтверждено
для снятых подавлений в `agent_video`, `agent_show`, `video`, `fleet/protocol` и
Raster/Preview API; `cargo check --all-targets` не выявил новых warnings для них.

## 8. Кандидаты для пакета №4

1. Разделить test-only helpers и production API: `controller::start`,
   `sync::Handle::start`, `fleet::config::{load,save}`, `FleetState::save`,
   `VinteoClient::new`, `vinteo::config::{save,save_to}`.
2. Решить legacy reserve/resume как единый контракт: `switch_to_reserve`,
   `continue_resume`, `Net::resume`, `Net::autostart` и соответствующие тесты.
   Не удалять `net.rs` целиком: Classic использует DTO и `Cmd`.
3. Разобрать warnings старого транспорта: `srv_tx`, `thumb_frame`, `SrvEvent`,
   `start_server`, `serve_client`, `SERVER_SILENCE`, `toggle_server`,
   test-only `upsert_server`. Сохранить полезные Classic/serde элементы.
4. Сопоставить каждый тест с KEEP/MERGE/PARAMETERIZE/REWRITE/DEFER/MANUAL по
   документу 04; не ставить цель по количеству тестов.
5. Вынести повторяющиеся builders из `show_coordinator`, `ui_operator`,
   `fleet/tests` только после сохранения уникальных assertions.
6. Сопоставить `verify_stage13…17`, coverage stage13–17 и `stage13_process.ps1`
   с уникальными native регрессиями; не удалять по названию этапа.
7. Разобрать корневые export/review scripts только после проверки внешнего
   использования. В этом пакете все 39 скриптов сохранены.

Для пакетов №5–9 оставлены ShowCoordinator wrappers, ConfigRepository,
низкоуровневый atomic writer, общий bounded decode и numeric aspect-fit.
Операторский A-код и его специфические тесты — только после OOXML parity в №17.

## 9. Сторонний OOXML и Player Only

В пакете не изменено ни одного файла `prototypes/ooxml-controller/`.
Сохранены upstream commit, 510 tracked исходных файлов, патчи, 30 файлов dist,
5 файлов locale bundle, lock-файлы, LICENSE, NOTICE, THIRD-PARTY-LICENSES,
опубликованные npm types и проверочные PPTX.

Предварительные кандидаты для пакета №21, **не для удаления сейчас**:

- `src/ai.ts`, `viewer/ai/`, `ai-assistant-registry` — AI UI/bridge;
- `viewer/editor/`, ribbon edit tabs, table/style editors, crop/chart/shape
  property panels — редактор и панели редактирования;
- `viewer/collab/`, presence/external sync — совместное редактирование;
- `viewer/autosave/`, recovery/version history — сохранение редактора;
- `viewer/export/` — print/SVG/GIF/video/export UI; сначала доказать, что показ
  и thumbnails не используют общие rasterize/canvas helpers;
- building-blocks/toolbar/ribbon/context menus и остальной editor chrome;
- лишние локали — только после выбора языковой политики и проверки bundle;
- dev/test setup и build-only компоненты — после отделения production entry point.

Для каждого кандидата сначала построить import graph от read-only entry point,
затем измерить dist/startup/memory и выполнить визуальную регрессию. Нельзя
удалять каталог только по имени: playback может разделять модели, media, render,
fonts и canvas helpers с редактором.

## 10. Отложенные задачи OOXML

Сохранены для распределения по Roadmap:

1. Неоднозначность `isComplete`.
2. Двойное подтверждение отменённых операций.
3. Несогласованность generation.
4. Гонка фоновой загрузки миниатюр.
5. Ограничения Previous, включая сложные накопленные CSS/медиа состояния.
6. Внутренние гиперссылки `ppaction://hlinksldjump`.
7. Маршрутизация интерактивных действий.
8. Оптимизация Wheel и визуальное сравнение с PowerPoint.
9. Оптимизация памяти, длительный soak и большие колоды.
10. Облегчённая сборка Player Only — кандидаты раздела 9, пакет №21.

Эти пункты не считаются решёнными физической приёмкой отдельных сценариев FIX.

## 11. Локальные артефакты и место на диске

На старте измерено:

| Область | Файлы | Байты |
|---|---:|---:|
| Корневой `target` | 25 550 | 42 100 187 436 |
| `prototypes/ooxml-controller/src-tauri/target` | 8 217 | 3 268 836 135 |
| Node modules прототипа | 30 590 | 450 542 282 |
| Node modules vendored viewer | 16 336 | 304 561 046 |
| `review_packages` | 16 | 46 621 418 |

Это локальные неотслеживаемые/игнорируемые ресурсы. Ничего из списка не удалялось.
Размер служебных metrics-файлов в `target` на последующих измерениях меняет итог
на килобайты и не имеет значения для очистки.

Рекомендации владельцу, только отдельным решением:

- сначала удалять отдельные устаревшие coverage/smoke профили внутри `target`,
  сохранив текущие Debug/Release и нужные доказательства;
- не запускать `cargo clean` или массовое удаление ради пакета очистки;
- review ZIP архивировать вне репозитория по политике хранения владельца;
- `node_modules` восстановимы через lock-файлы, но не удаляются без необходимости;
- `.gitignore` уже покрывает `/target`, `/review_packages`, `*.log`,
  `.presentator-preview-*`, профили и секретные/временные материалы; прототип имеет
  собственные ignore rules. Случайно отслеживаемых build artifacts не найдено.

## 12. Проверки и ограничения приёмки

Выполнено:

- `cargo check --all-targets` — PASS на итоговом коде; существующие warnings
  относятся к сохранённому legacy transport и перечислены для пакета №4;
- `git diff --check` — PASS;
- проверка ссылок на удалённые Rust symbols и preview paths;
- SHA-256 сверка всех 32 preview-дублей с исходной fixture;
- статическая проверка всех прямых Cargo-зависимостей;
- проверка отсутствия изменений OOXML, манифестов и lock-файлов;
- проверка Markdown-ссылок и рабочего дерева на финальной контрольной точке.

Не выполнялось по ограничениям задания:

- полный или целевой `cargo test`;
- Clippy, cargo audit;
- Fleet Lab, Vinteo smoke;
- Release Presentator и повторная сборка неизменённого OOXML;
- физическая приёмка функциональности после очистки.

Поэтому отсутствие функциональных регрессий полностью не доказано. Следующий
пакет №4 начинается с классификации и реорганизации тестов, а не с удаления
оставшихся компонентов по количеству warnings.

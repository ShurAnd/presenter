# 16. Реорганизация тестов — пакет №4

## 1. Границы и результат

- Ветка: `v3.2`; исходный HEAD: `c66c3c84e68551f46405f9216e955b1c266a3d40`.
- На старте HEAD совпал с заданием, рабочее дерево было чистым. Версия 3.2.0,
  Fleet Protocol 4, `.fleet` 2 и `.presentatorpack` 1 не изменялись.
- Cargo Workspace, отделение production-логики от GUI, перенос GUI, изменения
  Fleet/OOXML runtime и форматы данных не выполнялись.
- Тесты размещены в функциональных модулях того же binary crate. Общие builders
  ограничены полным `App` и уникальным временным каталогом; универсальный
  `TestContext` и новый тестовый framework не создавались.
- Перемещены 1084 тестовые функции, переименованы 316. Удалённых без замены
  тестов нет. Восемь функций заменены тремя table-driven тестами с восьмью
  именованными случаями; ещё две проверки Shutdown объединены.
- Статически обнаружено 1708 функций и 47 ignored. После раскрытия таблиц
  проверяются 1713 сценариев. Исходные уникальные контракты сохранены; одна
  повторная функция Shutdown не считается отдельным уникальным сценарием.
- Никакие автоматические тесты не запускались. Числа являются статическим
  подсчётом атрибутов, а не подтверждённым списком Cargo test harness или PASS.

## 2. Новая организация

```text
src/
├── test_support/
│   ├── app.rs                    # полный App только для App-level contracts
│   └── temp.rs                   # изолированный уникальный каталог
├── commands/
│   ├── flow_tests.rs             # общие Classic helpers и module declarations
│   └── flow_tests/               # application, commands, storage, navigation,
│                                 # powerpoint, scene, video_commands, audio, show
├── show_coordinator/
│   ├── tests.rs                  # минимальные ParticipantSeed/status builders
│   └── tests/                    # navigation, animations, participants, chairman,
│                                 # chairman_recovery, reconnect, recovery, restore, video
├── agent_show/tests/             # lifecycle, navigation, formats, recovery, video_runtime
├── operator_runtime/tests/       # lifecycle, navigation, animations, documents,
│                                 # legacy_powerpoint
├── preview/tests/                # cache, worker, snapshots, thumbnails
├── ui_operator/tests/            # routing, preview, video, layout
├── fleet/
│   ├── tests/                    # connection, security, presentation, transfer, application
│   └── sync/tests/               # transfer, recovery, materials
├── vinteo/tests/                 # configuration, worker_lifecycle, calls, application
├── ppt/
│   ├── flow_tests/               # open, queues, lifecycle
│   └── stage12_native_tests/     # lifecycle, preview, raster; opt-in native
├── net/loopback_tests/           # authentication, commands, transfer, resilience
├── tests/                        # application, storage, legacy_e2e
└── regression_tests/             # application, storage, media
```

Остальные небольшие unit-тесты оставлены рядом с production-модулем. Внешние
файлы подключаются через `#[cfg(test)] mod ...;`; корневой `tests/` не
используется как мнимый integration target. Публичность production-структур не
расширялась. Вспомогательные функции остались в родительском test module и
доступны дочерним suites без нового глобального контекста.

### Перемещение исходных монолитов

| Исходное расположение | Новое расположение | Перемещено |
|---|---|---:|
| `commands_flow_tests.rs` | `commands/flow_tests*` | 272 |
| `show_coordinator.rs`, основной inline tests | `show_coordinator/tests*` | 195 |
| `agent_show.rs`, основной inline tests | `agent_show/tests*` | 74 |
| `operator_runtime.rs` | `operator_runtime/tests*` | 80 |
| `preview.rs` | `preview/tests*` | 84 |
| `ui_operator.rs` | `ui_operator/tests*` | 58 |
| `vinteo/tests.rs` | `vinteo/tests/*` | 106 |
| `fleet/tests.rs` | `fleet/tests/*` | 64 |
| `ppt_flow_tests.rs` | `ppt/flow_tests*` | 28 |
| `net_loopback_tests.rs` | `net/loopback_tests*` | 36 |
| `src/tests.rs` | `src/tests/*` | 26 |
| `regression_tests.rs` | `regression_tests/*` | 25 |
| `fleet/sync.rs`, основной inline tests | `fleet/sync/tests*` | 20 |
| `ppt_stage12_native_tests.rs` | `ppt/stage12_native_tests*` | 16 |
| **Итого** | поведение и assertions сохранены | **1084** |

У `agent_show.rs` остались небольшие специализированные inline suites; у
`fleet/sync.rs` — отдельный Raster suite. Они не были механически объединены с
основными тестами. Самый большой новый standalone suite содержит 965 строк.
`ppt.rs` содержит 1055 тестовых строк, распределённых между несколькими inline
modules, а не один новый монолит.

## 3. Актуальный реестр контрактов

Категории соответствуют заданию: KEEP, MOVE, MERGE, PARAMETERIZE, REWRITE,
DELETE, DEFER_DELETE, MANUAL. MOVE здесь означает уже выполненное размещение;
REWRITE относится к дальнейшему отделению от App/GUI и не является отложенным
удалением проверки.

| Группа | Контракт и ключевые assertions | Fixtures/зависимости | Действие |
|---|---|---|---|
| Fleet Protocol DTO | Handshake, HMAC fields, capabilities, старые/новые Agent, unknown/default JSON, max message | Минимальные DTO; без App/GUI/Windows | KEEP |
| Fleet connection | TLS/pinning, heartbeat, reconnect, session identity, stale messages, bounded queues | Loopback WSS, generated test identity, случайные порты | MOVE + KEEP |
| Fleet security | Enrollment, trust, HMAC secret, approval, certificate identity, безопасность credentials | In-memory SecurityStore, temp dirs | MOVE + KEEP |
| Fleet presentation | Operation ID, capability rejection, command outcomes, independent statuses | Controller/Agent loopback; App только в application cases | MOVE + REWRITE |
| Fleet scheduler | Parallel/rate limits, selective sync, cancellation, offline/reconnect, material removal | Real scheduler/workers, temp sources | MOVE + KEEP |
| Transfer/cache | SHA-256, offsets 10/50/90 %, resume, corrupt content, atomic publish, partial retention | Реальные файлы и SHA; без подмены механизма | KEEP + PARAMETERIZE при совпадении |
| Pinning/aliases | Подмена pinned alias отклоняется; после unpin восстанавливаются проверенные bytes | PDF/PPSX table, реальный Agent cache | PARAMETERIZE |
| Offline packages | Pack v1, SHA, traversal, symlink/reparse, duplicates, encrypted entries, `.part`, pinned objects | Временные packs и cache | KEEP |
| Navigation | Next/Previous/GoTo, Native/Raster, latest target, last-slide guard, stale ack, generation | Минимальный ShowCoordinator, synthetic statuses | MOVE + KEEP |
| Animations | ClickIndex/ClickCount, временный ноль, быстрые Next, Previous, unknown/conflicting counts | Recording backend; без физического PowerPoint | MOVE + KEEP |
| Participants | Connect/disconnect, Selective Sync, material A→B→A, capabilities, Force Finish | ParticipantSeed/FileMeta builders | MOVE + KEEP |
| Chairman | Appointment/authority epoch, capture/revoke, legacy Agent, offline/reconnect | ShowCoordinator + Fleet session tests | MOVE + KEEP |
| Restore/recovery | Continue/cleanup, retired shows, saved timer/click, changed material, partial offline | ShowCoordinator, ActiveShowStore, temp files | MOVE + KEEP |
| Agent lifecycle | Open/Close/reopen/cancel, late completion, session/show identity, resource release | AgentShow с fake channel; native cases отдельно | MOVE + KEEP |
| Agent formats | PDF/image/Raster/video actual state, pin lifetime, corrupt input, first frame | Synthetic files; реальные engine tests ignored | MOVE + KEEP |
| Operator lifecycle | Local PDF/image/video/PowerPoint, close during open, latest material, repeat open | Часть App-level; минимизация в пакете №5 | MOVE + REWRITE |
| Operator correction | Physical arrows, visibility, echo suppression, correction budget, stale visibility | Старая operator PowerPoint реализация | 9 DEFER_DELETE; универсальные cases KEEP/REWRITE |
| Host PowerPoint | Open parameters, priority queue, generation, Close/Closed, failed close, EndGuard | In-memory Host worker; без COM | MOVE + MERGE/PARAMETERIZE |
| Native PowerPoint | Real open/close/recover, чужой документ, preview/Raster export, process termination | PowerPoint/COM, isolated desktop, PRESENTATOR_STAGE12_NATIVE | KEEP + MANUAL |
| Preview cache | Identity/profile, corrupted JPEG, A→B→A, limits, pin/protection, atomic files | Temp PreviewCache; COM только native | MOVE + KEEP |
| Preview worker/snapshots | Cancellation, late export/decode, source change, safe snapshot, stale generation | Реальный worker и temp files | MOVE + KEEP |
| Classic commands/storage | Open/Close, list persistence, missing/corrupt files, keyboard, errors, legacy DTO | `test_app`, synthetic items; без PowerPoint | MOVE + REWRITE |
| Classic scene/audio/video | Background/timer/clock, Esc, local audio, video state transitions | `test_app`, in-memory channels | MOVE + KEEP |
| Operator UI | Routing/capabilities, active preview, video route, contrast and enabled rects | egui Context без визуального PASS | MOVE + REWRITE/MANUAL |
| PDF | PDFium/Hayro selection, page identity, cancel/reopen, wrong SHA/size | Synthetic unit + external PDF native | KEEP + MANUAL |
| Video | State transitions, stale operation, Seek tolerance, mute before Start, natural end | Channel unit + native media ignored | KEEP + MANUAL |
| Image/Raster | Bounds, decode failure, first frame, manifest, actual shown | Synthetic RGBA/files; native Raster отдельно | KEEP |
| Vinteo configuration | Auth settings, credential binding, masked Debug, concurrent updates, DPAPI | Temp config; физический codec отсутствует | MOVE + KEEP |
| Vinteo worker | Retry/backoff, poll, errors, lifecycle, cancellation, stale responses | MockDevice + real worker/channels | MOVE + KEEP |
| Vinteo calls | Dial/hangup, participants, operation freshness, coded errors | MockDevice; hardware compatibility не доказывается | MOVE + KEEP |
| Platform | Registry policy, watchdog, monitors, health parsing, ShutdownBarrier | Pure unit + HKCU/native/manual groups | KEEP + MANUAL |
| Legacy loopback | Старый password/hello/upload/commands и limits; path traversal отдельно | 127.0.0.1:0, isolated Sandbox | 35 DEFER_DELETE; path safety KEEP/REWRITE |
| Legacy ignored E2E | Старый server/client против внешнего процесса | Недоступный пользователю transport | 11 DEFER_DELETE |
| Legacy reserve/resume | Старые reserve selection и remote filename/slide resume | App + legacy DTO | 12 DEFER_DELETE |
| GUI-only placement | Старый enabled/disabled Rect layout | egui layout, не visual acceptance | 1 DEFER_DELETE после нового GUI |

### Классификация ignored (47)

| Группа | Количество | Условия и решение |
|---|---:|---|
| `ppt/stage12_native_tests/{lifecycle,preview,raster}` | 14 | Реальный PowerPoint/COM, isolated desktop, `PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND`; KEEP/MANUAL |
| `video_stage12_native_tests.rs` | 5 | Windows video/window, native media и fixtures; KEEP/MANUAL |
| `agent_video.rs` + `agent_show.rs` | 3 + 1 | Реальный video engine и AgentShow; KEEP/MANUAL |
| `render.rs` | 4 | PDFium smoke, soak, zoom fixture, benchmark; не смешивать с быстрым suite |
| `src/tests/legacy_e2e.rs` | 11 | Внешний старый server/client; DEFER_DELETE, в текущем продукте не запускать |
| `fleet/tests/connection.rs` | 2 | Real video + два Agent; Raster + PowerPoint; KEEP hardware/native |
| `video.rs` | 2 | Interactive z-order и loop/offscreen; MANUAL/soak |
| `health.rs` | 2 | Фактический sampler/cost; platform-only |
| `pptx_analysis.rs` | 1 | Внешний PPTX; KEEP external fixture |
| `net/loopback_tests/resilience.rs` | 1 | 50 reconnect stress; запуск только отдельным opt-in |
| `watchdog.rs` | 1 | HKCU roundtrip с восстановлением состояния; isolated Windows user |
| **Итого** | **47** | Ни один не запускался и не был удалён в пакете №4 |

## 4. Реестр объединения и параметризации

| Старый тест | Новый тест/случай | Сохранённые assertions | Причина |
|---|---|---|---|
| `stage8_host_open_sends_cursor_and_all_open_parameters` | `host_open_forwards_cursor_and_all_options`: `windowed_export_cursor` | Cursor 4, generation, path, windowed, monitor, export path, width | Тот же Host Open contract |
| `stage8_host_open_without_slide_export_retains_none` | тот же тест: `windowed_without_export` | Cursor 3, отсутствие export path, все параметры Open | Тот же контракт с другими входами |
| `stage9_host_open_forwards_all_options_and_cursor_setting` | тот же тест: `second_monitor_export_cursor` | Два Cursor 4, полный Open, отсутствие лишних запросов | Эквивалентная проверка на другом monitor |
| `stage9_host_open_default_cursor_and_no_slide_cache` | тот же тест: `default_cursor_without_cache` | Cursor 3, source/windowed/monitor/slides/width | Эквивалентная проверка без cache |
| `resolve_material_rejects_substituted_pinned_pdf_alias` | `resolve_material_rejects_substituted_pinned_alias`: `pdf` | Одинаковый size, pinned rejection, unpin recovery, bytes, Agent stop | Общий alias contract |
| `resolve_material_rejects_substituted_pinned_alias` | тот же тест: `ppsx` | Те же assertions для presentation alias | Параметр — extension, не новый контракт |
| `stage_double_escape_returns_clock_to_background_first` | `double_escape_returns_clock_and_timer_to_background_first`: Clock | Два Esc, visible Stage, Background, dirty | Общий scene contract |
| `stage_double_escape_returns_timer_to_background_first` | тот же тест: Timer | Два Esc, visible Stage, Background; ложное dirty не выдумывалось | Тот же сценарий для Timer |
| `stage8_host_shutdown_sends_quit_and_discards_mock_worker` | `host_shutdown_sends_quit_once_and_clears_worker` | Worker cleared, один Quit, пустой channel | Дублирующийся baseline |
| `stage9_host_shutdown_sends_quit_and_clears_worker` | тот же тест | Дополнительно сохранён повторный Shutdown/idempotence | Объединение без потери сильного assertion |

Отдельные быстрые 5/6/7 Next уже были table-driven. Пять Next с проверкой
очереди до drain и восемь Next через два анимационных слайда оставлены отдельно:
это другие contracts. Похожие EndGuard, reconnect, COM metadata, A→B→A preview и
Native/Raster тесты не объединены по сходству setup: различаются generation,
capability, terminal events, cache layer и assertions. Удалений DELETE нет.

## 5. Имена и сохранение уникальных регрессий

Проанализированы 356 имён с префиксом `stage`/`test_stage` после объединений.
Для 316 не-native функций удалён только исторический числовой префикс;
функциональная часть сохранена. Проверены глобальные коллизии, scripts,
coverage/native filters и активная документация. Ссылок на переименованные тесты
в scripts нет; 31 ссылка в семи активных документах обновлена.

Сохранены 28 native/ignored имён для совместимости физических runners. Ещё 15
имён начинаются со `stage_` как название сцены (`stage_z_order`, `stage_policy`,
`stage_double_escape`), а не как исторический этап: 12 сохранены без изменения,
3 получили такое функциональное имя после удаления числового префикса.
Таким образом метрика текстового префикса равна 43, из них исторических — 28.

Обязательные семейства регрессий сохранены:

- Fleet: handshake, HMAC, TLS/pinning, heartbeat, reconnect, session identity,
  capabilities, старые Agent, bounded queues, operation IDs, stale messages,
  cancellation.
- Transfer/cache: SHA-256, partial/resume, rate/parallel, content verification,
  atomic publish, retention, pin, offline packs, traversal и ZIP safety.
- Navigation: Native/Raster, Next/Previous, animation steps, last slide,
  временный нулевой ClickCount, rapid actions, stale ack, generation, Chairman,
  Restore, Force Finish, Selective Sync.
- Engines/lifecycle: Native Agent и Classic, COM preparation, preview/Raster,
  PDF/video/image, close during open, repeat open, cancel, foreign PowerPoint
  documents, resource release и ShutdownBarrier.
- Vinteo: authentication, worker lifecycle, retry/backoff, connection errors,
  responses, credential masking/binding и DPAPI.

Это реестр наличия assertions в исходниках, а не утверждение об их выполнении.

## 6. Test-only wrappers и `dead_code`

Удалены как полностью невызываемые wrappers:

- `fleet::config::{load,save}`;
- `FleetState::save`;
- `vinteo::config::save`.

Только тестами используемые API переведены с `#[allow(dead_code)]` на
`#[cfg(test)]`: `controller::start`, `sync::Handle::start`, `HttpApi::new`,
`vinteo::config::save_to`, `AgentShow::video_status`, `Host::current_generation`,
`DocumentProbeError`/`document_state_from_probe`, `upsert_server`, тестовые
PreviewCache/PreviewEngine helpers и `Cache::{open,partial_offset,begin_resume}`.

`PreviewWorker::hash` и `WorkerJob::Hash` нельзя было делать test-only:
`cargo check` подтвердил production-вызов из `thumbnails.rs`. Они сохранены в
production, как и `raster_manifest` и `RasterSlideQuery::new`; лишние подавления
сняты. ShowCoordinator video/recovery API, Raster query/readiness, diagnostics,
profile и platform APIs сохранены для следующих архитектурных пакетов.

`Net::autostart` и `watchdog::autostart_enabled` удалены отдельно: поле только
записывалось и не читалось production; тест лишь присваивал его перед
независимыми assertions. Проверка, что старые server/client не стартуют,
сохранена. Это не удаление legacy transport или конфигурационной совместимости.

Явных `#[allow(dead_code)]`: 74 → 46. Новые подавления для скрытия последствий
реорганизации не добавлялись.

## 7. Старый сетевой транспорт

| Класс | Компоненты и решение |
|---|---|
| A. Текущие режимы | Classic `Cmd`/`App::act/apply`, `StateMsg`/`ItemInfo`, local/remote DTO, health/media/scene mapping, `Net` channel ownership, `SrvEvent` dispatch. Сохранены; Fleet не заменяется старым transport |
| B. DTO/конфигурация | `Config::{ip,port,password,servers,reserve,mirror}`, `SavedServer`, merge/serde compatibility. Старые поля не удалены; `upsert_server` стал test-only |
| C. Тесты действующих контрактов | Classic commands, config merge, DTO compatibility, remote state mapping, path sanitization, disabled-autostart invariant. KEEP/REWRITE при переносе в storage/Application API |
| D. Недоступная функциональность | `switch_to_reserve`, reserve/resume runtime, `start_server`, `serve_client`, `toggle_server`, `SERVER_SILENCE`, `thumb_frame`, старые network loopback/E2E. DEFER_DELETE до выделения нейтральных DTO; transport целиком не удалён |
| E. Доказанно лишнее | `Net::autostart`, `watchdog::autostart_enabled` и четыре unused config wrappers удалены; production-вызовов и независимых assertions не было |

`Net::srv_tx` сохранён как channel ownership legacy state. `SrvEvent` используется
Classic dispatcher и loopback tests; внутренний тип не является основанием для
создания второго штатного транспорта. Старый transport не переносился в Fleet.

В первичный список DEFER_DELETE включены 68 тестов: 35 loopback (path traversal
сохранён отдельно), 11 ignored E2E, 12 reserve/resume, 9 operator-specific и 1
GUI Rect layout. Это кандидаты после замены подсистем, а не разрешение удалить
их сейчас. Generation, operation identity, bounded queues, stale completions,
Restore, last-slide guard и navigation authority остаются KEEP/REWRITE.

## 8. Скрипты и проверочные материалы

Все 39 scripts сохранены. `verify_stage13…17`, coverage runners,
`stage13_process.ps1`, Fleet Lab и native smoke не удалены: они содержат уникальные
native filters и понадобятся физической приёмке. Переименованных unit-тестов они
не вызывают.

Исправлены `scripts/verify_stage17.ps1` и
`scripts/coverage_report_stage17.ps1`: фильтр `stage17_native_video_repeat…`
заменён на существующий `stage16_native_video_repeat_loops_then_stops_cleanly`.
Ранее отфильтрованный native repeat сценарий мог фактически не попасть в runner;
теперь ссылка соответствует исходнику. Сами scripts не запускались.

Все 28 tracked fixtures сохранены, включая PPTX/PDF/video/image/config corpus.
OOXML fixtures и сторонние материалы не изменялись. В `tests/fixtures/3.0`
обнаружены семь локальных ignored `.presentator-preview-*`: шесть MP4 совпадают
по SHA-256 с `video_10s.mp4`, PNG — с `image_1920x1080.png`. Они не удалены,
поскольку неотслеживаемые fixtures запрещено удалять без отдельного согласования;
в tracked-метрики они не входят.

## 9. Метрики

Методика пакета №3 применена к исходному и итоговому дереву. Два пункта на границе
inline wrappers калиброваны к опубликованному baseline пакета №3; дельты
вычислены одним скриптом. Статический подсчёт не является `cargo test --list`.

| Метрика | До | После | Разница |
|---|---:|---:|---:|
| Собственные Rust-файлы | 90 | 163 | +73 |
| Строки рабочего Rust-кода | 86 184 | 86 160 | −24 |
| Строки тестового Rust-кода | 44 805 | 44 814 | +9 |
| Статически обнаруженные тестовые функции | 1 714 | 1 708 | −6 |
| Фактические сценарии после раскрытия таблиц | 1 714 | 1 713 | −1 duplicate |
| Ignored | 47 | 47 | 0 |
| Test-only файлы | 14 | 87 | +73 |
| Файлы с inline test modules | 54 | 51 | −3 |
| Явные подавления `dead_code` | 74 | 46 | −28 |
| Текстовый префикс `stage`/`test_stage` | 364 | 43 | −321 |
| Исторические числовые stage-имена без функционального `stage_` | 349 | 28 | −321 |
| Крупнейший тестовый файл/inline test region, строк | 5 944 | 1 055 | −4 889 |
| Общие test helpers | 0 централизованных | 2 | +2 |

Дополнительно:

- удалено тестов без замены: **0**;
- объединено: **2 функции Shutdown в 1**;
- параметризовано: **8 функций в 3 теста, 8 именованных сценариев**;
- перемещено: **1084 функции**;
- переименовано: **316 функций**;
- сохранено сценариев после параметризации: **1713**, включая все уникальные
  регрессии исходного реестра;
- кандидатов DEFER_DELETE в первичном списке: **68**;
- самый большой новый standalone test suite: **965 строк**;
- измерений времени тестирования нет: тесты не запускались.

Рост test-only файлов — следствие разбиения, а не добавления нового набора
проверок. Небольшой рост тестовых строк связан с module declarations/imports;
не было цели сократить их любой ценой.

## 10. Проверки и ограничения

Выполнено на контрольных точках и на итоговом коде:

- `cargo check --all-targets` — PASS; это компиляция, не выполнение assertions;
- проверка всех новых module declarations, `cfg(test)` и ссылок на переименования;
- статический подсчёт функций, ignored, строк, stage-имён и `dead_code`;
- сопоставление перемещённых/объединённых сценариев по реестру;
- `git diff --check` — PASS;
- проверка отсутствия изменений `prototypes/ooxml-controller/`, `Cargo.toml` и
  `Cargo.lock`.

Не выполнялось по прямому запрету: полный/частичный `cargo test`,
`cargo test --list`, целевые и ignored/native tests, Clippy, cargo audit,
Fleet Lab, Vinteo smoke, Release и физическая приёмка. Существующие warnings
legacy transport не объявляются новыми дефектами и не скрыты.

## 11. Рекомендации для Workspace и пакета №5

1. В пакете №5 сначала перевести application workflows на минимальные state
   structures и fake engine/clock interfaces; не расширять `test_app` в новый
   универсальный TestContext. Полный App оставить только для legacy adapters.
2. Перенести generation, operation identity, bounded queues, stale completion,
   Restore, navigation authority и last-slide guard в Application API tests до
   удаления operator-specific correction. Не переносить HWND/SetParent semantics.
3. При Workspace unit-тесты оставить в соответствующих crates. Public integration
   contracts разместить в конкретных package targets или отдельном integration
   crate; виртуальный Workspace не обнаруживает произвольный корневой `tests/`.
4. Fleet Protocol golden/compatibility tests держать рядом с Protocol 4; cache,
   transfer и offline tests — рядом с соответствующими crates. Не смешивать
   legacy DTO compatibility с новым Fleet transport.
5. Native Windows, hardware, soak/stress и benchmarks вынести в отдельные opt-in
   runners после разрешения их запуска. Объединять stage13–17 runners можно
   только после сопоставления всех фильтров и физической приёмки.
6. В пакете №5 не удалять 68 DEFER_DELETE candidates автоматически. Сначала
   заменить универсальные contracts, затем удалять старую реализацию в
   предусмотренных Roadmap пакетах; operator runtime — не раньше №17.
7. Перед следующим архитектурным пакетом получить отдельное разрешение владельца
   на целевые автоматические тесты. `cargo check` не должен использоваться как
   доказательство функционального PASS.

Пакет №5 самостоятельно не начинался.

# 12. Риски, приёмка и итог аудита

## 1. Критические риски

| Риск | Доказательство / неопределённость | Уровень | Обязательная мера |
|---|---|---|---|
| OOXML не воспроизводит нужный PPTX corpus | Сайт библиотеки не оценивает PowerPoint по stability policy; анимации/медиа не проверены | Критический | №2 corpus/go-no-go; никакого удаления Native до паритета |
| Tauri и eframe не могут безопасно делить один процесс | Сейчас один eframe loop и переключение режима (`main.rs:2238-2399`) | Критический | №2 prototype Controller↔Agent; fallback на binaries только с согласования |
| Прикладная логика останавливается без repaint | Все основные ticks вызываются из `App::update` (`main.rs:1755-1901`) | Критический | Собственный Application loop до Tauri; headless recovery/heartbeat tests |
| Обратные управляющие циклы | Текущий operator имеет suppression/catch-up/correction (`operator_runtime.rs:3365-4252`) | Высокий | CommandId/OperationId/causality; telemetry не создаёт command |
| Потеря Fleet compatibility | ShowCoordinator и DTO тесно связаны с Protocol 4 | Критический | Golden serde tests, unchanged ids/session/capability semantics |
| Ошибочное удаление общего PowerPoint | `ppt.rs` содержит A/B/C/D, `operator_runtime` содержит другие engines | Высокий | Удалять только A в №17 после отдельных B/C/D tests |
| Потеря уникальных регрессий | 1721 tests, 44 900 строк, 364 stage-prefixed names | Высокий | Assertion-level mapping, PARAMETERIZE без произвольной цели |
| Неподтверждённое закрытие ресурсов | Существуют ShutdownBarrier, pending exit, неотменяемый MF ReadSample | Высокий | Close только по факту; timeout не успех; worker остаётся учтённым |
| Подмена материала/снимка | Preview/Fleet используют SHA, generations, request ids и ownership | Критический | Сохранить identity checks и A→B→A/late event tests |
| Секреты попадают в snapshot/log/archive | DPAPI/HMAC/invites и пользовательские пути существуют в App | Критический | Public DTO allowlist, secrets scan, review archive только docs |
| Долгая блокировка GUI/worker | COM, Media Foundation, hash/render и сеть работают через workers | Высокий | Bounded operations, cancellation на безопасных границах, no forced kill |
| Потеря физических окон/мониторов | Большинство прежних visual/hardware acceptance были PENDING/SKIP | Высокий | Изолированный Windows desktop и физические Agent обязательны |
| Неожиданные системные зависимости | Tauri/WebView2 и npm могут нарушить portable offline Agent | Высокий | Проверка чистой машины, offline bundle, Agent без WebView2 |
| Лицензии новых пакетов | OOXML/npm/Tauri transitive dependencies ещё не зафиксированы | Средний/высокий | License inventory/NOTICE в №2 и перед Release |
| Потеря пользовательских файлов при cleanup | Игнорируемые fixtures/artifacts смешаны с рабочими файлами | Высокий | Только точный список/SHA; никаких глобальных масок и reset |
| Оптимизация ухудшает корректность | Большие preview/render/transfer caches и очереди | Средний | Сначала измерения и correctness regression, затем hotspot |

## 2. Критерии завершения архитектурной миграции

- Application продолжает heartbeat, recovery, transfer, timers и command lifecycle
  без GUI/repaint.
- Controller Tauri/React и Agent egui используют один Application API, но не делят
  UI toolkit внутри core.
- OOXML capabilities доказаны на реальном corpus; неподдерживаемые операции явны.
- Native PowerPoint Agent/Classic, Raster, PDF, video, image и COM export сохранены.
- Fleet Protocol 4, `.fleet` 2, pack v1, configs, SHA cache, resume, reconnect,
  heartbeat, Chairman, Restore, Force Finish, Selective Sync, Vinteo, scene и CLI/lab
  проходят соответствующие проверки.
- Нет второго ShowCoordinator или прямого доступа GUI к network/COM/files.
- Windows code изолирован; core/protocol/PPTX analysis не требуют Windows crate.
- Старый operator PowerPoint удалён только после feature parity и физической приёмки.
- Все ранее PENDING hardware сценарии имеют актуальный PASS/FAIL/SKIP; старые
  исторические результаты не подменяют текущие.
- Offline clean-machine запуск и packaging проверены; секреты/пользовательские
  материалы не входят в репозиторий и review archives.

## 3. Приёмка текущего пакета

Выполнено исследование и создание документации. Для завершения применяются только:

- `git diff --check`;
- `git status --short --branch` и сравнение списка изменений с исходным snapshot;
- проверка ссылок/наличия 13 документов `architecture-v2`;
- подтверждение, что `src`, `Cargo.toml`, `Cargo.lock`, `build.rs`, тесты и assets
  не изменялись;
- один документационный commit с только разрешёнными Markdown;
- ZIP integrity и SHA-256 компактного архива.

**Не запускались:** полный и целевой `cargo test`, Clippy, cargo audit, Release,
cargo check, Fleet Lab, Vinteo и GUI/native smoke. `cargo check` не требовался,
поскольку рабочий код не изменялся. `cargo metadata/tree --locked` использовались
только для чтения зависимостей; манифест и lock не менялись.

## 4. Рекомендации для пакета №2

1. Не подключать OOXML/Tauri к production до результата proof.
2. Зафиксировать точный OOXML commit и совместимые версии всех пакетов; приложить
   Apache-2.0/NOTICE/third-party inventory и оценить размер offline bundle.
3. Собрать минимальный PPTX corpus из существующих fixtures: 4:3/16:9, animations,
   media, hyperlinks, external links, fonts, charts/SmartArt, damaged ZIP/XML.
4. Проверить Open/render/Next/Previous/GoTo/Close, late callbacks, cancel, memory и
   фактическую position. Сформировать capability matrix без предположений.
5. Построить отдельный Tauri 2 + React + TypeScript offline shell без HTTP server;
   проверить WebView2 detection и понятную ошибку на чистой Windows.
6. Проверить статическую линковку и последовательность Controller→Agent→Controller
   с egui в одном EXE, ShutdownBarrier и запуск Agent при отсутствии WebView2.
   Если это не доказано, остановить миграцию и запросить решение о двух EXE.
7. Проверить передачу документа/изображений без большого base64 JSON и без Node.js
   на пользовательском компьютере.
8. Результат — ADR с go/no-go и измерениями, а не начало полной реализации №10–12.

## 5. Итоговые выводы

- Архитектурный центр тяжести — не сеть и не отдельный COM bug, а центральный `App`
  и GUI-driven event application.
- Fleet, Protocol, ShowCoordinator, PPTX analysis и cache содержат значительную
  ценную логику, пригодную для извлечения без переписывания.
- Наибольшие файлы должны быть разделены по доменным обязанностям, а не по случайным
  строкам или номерам FIX.
- Замена operator PowerPoint не означает удаление `ppt.rs`/`operator_runtime.rs`
  целиком. Native Agent/Classic, preview/Raster и общие lifecycle сохраняются.
- Количество тестов не является целью. Сначала функциональные контракты и безопасная
  регрессионная сеть, затем удаление старой реализации.
- Одно-EXE Tauri+egui, OOXML fidelity и WebView2-free Agent остаются недоказанными
  до пакета №2; документация специально не выдаёт их за готовые решения.

Итоговый HEAD и хэш review archive фиксируются после документационного commit в
итоговом отчёте и manifest архива; исходный HEAD остаётся указанным в README.

## Стейт №5.7 (итоговый аудит)

Пакет №5 технически завершён: прикладные владельцы RuntimeState, ShowRuntime,
PlaybackRuntime, AudioService, SyncService, PreviewService, RasterService,
OfflineExportService, VinteoService и SceneService проверены по production
routes. GUI использует commands и read-only snapshots; SceneService исправлен
для closing-групп, per-target сцен, точной session/operation correlation и
bounded Applied deadline; Vinteo получил command validation, mode guard,
stale-generation probe и разделённый shutdown. Offline получил generation-aware
cancel, нормализацию destination и Raster orchestration state; terminal
Finished повторяется bounded. Физическая приёмка и Release probe описаны в
`23_PACKAGE5_ACCEPTANCE.md`; карта владельцев и handoff №6 — в
`24_PACKAGE5_AUDIT_AND_HANDOFF.md`. Физические окна, сеть, COM/GPU и Vinteo
остаются PENDING до проверки владельцем.
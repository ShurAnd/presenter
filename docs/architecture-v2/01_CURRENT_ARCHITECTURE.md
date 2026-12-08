# 01. Текущая архитектура

## 1. Модель процесса и режимы

Сейчас существует один binary crate и один `presentator.exe`. `Cargo.toml:1-4`
задаёт версию 3.2.0; `src/main.rs:3-59` объявляет все модули в корне crate.
`main()` сначала инициализирует профиль, затем читает режим и запускает eframe
(`src/main.rs:176-236`).

- `AppMode::parse` принимает `controller`, `agent` и совместимый alias `classic`;
  отдельного третьего `AppMode` нет (`src/fleet/mod.rs:41-69`). Classic — это
  функциональность локального показа внутри Controller, а не отдельный runtime.
- `Runtime::{Controller, Agent}` переключается внутри `AppShell` без перезапуска
  процесса (`src/main.rs:2091-2195`). Перед созданием нового режима старый проходит
  `ShutdownBarrier` (`src/main.rs:2156-2171`, `2328-2380`).
- `profile::CliOptions` и `parse_args` поддерживают `--profile`, `--auto-connect`,
  `--lab`, `--lab-agents`, `--lab-port`, `--lab-disconnect-after`
  (`src/profile.rs:17-25`, `76-148`). `--mode` и `--add` разбираются отдельно в
  `main.rs`; старый `--watchdog` обрабатывается в `src/main.rs:183-202`.
- `AppShell` одновременно является владельцем жизненного цикла и eframe-окна. Это
  главное препятствие к независимому application runtime.

## 2. Центральное состояние

`App` (`src/main.rs:1001-1106`) содержит одновременно:

- доменные списки и текущий Classic-показ: `session`, `stage`, `player`;
- приложение Fleet: `fleet`, `show_control`, `remote_scene`;
- восстановление: `active_show_store`, `recovery_prompt` и связанные поля;
- движки: `ppt`, `render`, `operator_runtime`, `pdf_preview`, `video_thumbs`;
- материалы: `preview`, `material_identity`, `thumbnail_store`, `thumb_prep`,
  `raster`, `offline`, `preview_worker`, `pptx_analysis`;
- GUI: `ctx`, `ui`, `operator`, выбор и текстуры;
- старую сеть `net` и Vinteo.

Вложенные состояния также смешаны: `Ui` содержит не только вкладки и строки ввода,
но и критический `selected` и подтверждение команд (`src/main.rs:959-994`);
`PptState` содержит COM, фокус, поколения и навигацию (`src/main.rs:847-889`);
`Net` содержит старые сервер/клиент, health и reconnect (`src/main.rs:892-930`).

`ShowCoordinator` — исключение и лучший кандидат на раннее извлечение. Он владеет
`selected_targets`, `active`, `retired`, сессиями, председателем, режимами и Restore
(`src/show_coordinator.rs:928-956`), но не импортирует egui и не обращается к `App`.
Его входы и выходы — типы `StartPlan`, `NavigationPlan`, `OpenCommand`,
`PresentationStatus` (`src/show_coordinator.rs:644-919`). Текущая зависимость от
`fleet::protocol` нужно разрешить переносом нейтральных типов в `core`, а не
переписыванием координатора.

## 3. Карта 30 подсистем

В таблице «извлечение» оценивается архитектурная возможность, а не готовый план
одного коммита. `mpsc` без уточнения означает `std::sync::mpsc`; сетевые workers
используют также Tokio channel/watch/Notify.

| # | Подсистема, расположение и входы | Состояние, интерфейсы и фоновые задачи | Зависимости и извлечение |
|---:|---|---|---|
| 1 | Запуск: `src/main.rs:176`, `profile::init` (`src/profile.rs:152`), `AppShell` (`src/main.rs:2106`) | `Runtime`, `SwitchPhase`, `ShutdownBarrier`; eframe update и close | eframe + Win32 HWND; в `apps/desktop`, с headless application вне shell |
| 2 | Classic: `Cmd`, `App::act/apply` (`src/commands.rs:182`, `230`), `Show` (`src/main.rs:740`) | `Session`, `ShowKind`, `StageState`; события `EventBus`/`Out` | Смешаны PDF/PPT/video/image и старая сеть; выделить use cases Classic без GUI |
| 3 | Controller: `App::new_with_ctx` (`src/main.rs:1164`), `App::update` (`1755`) | Центральный `App`, `FleetState`, `ShowCoordinator` | Прямая зависимость от egui; разделить на application и Tauri/React |
| 4 | Agent runtime: `AgentShow::new/handle/poll` (`src/agent_show.rs:981`, `1145`, `3046`) | `AgentShow`, текущий `PresentationStatus`, released statuses | egui в poll/textures, COM/PDF/video/image/Raster; отделить командную машину от сцены |
| 5 | Операторский GUI: `operator_workspace`, `operator_window` (`src/ui_operator.rs:1447`, `3613`) | `OperatorState` (`167`) и часть критического состояния в `App` | Полностью egui; заменить React, доменные операции вынести до замены |
| 6 | Agent GUI: `AgentApp::new_with_ctx/poll/update` (`src/ui_fleet_agent.rs:67`, `167`, `1148`) | `AgentApp`: Fleet, cache jobs, `AgentShow` (`8-53`) | egui + Windows; сохранить в `apps/agent-ui`, сетевую машину вынести |
| 7 | Fleet Controller: `start_with_sync` (`src/fleet/controller.rs:739`), `ControllerHandle` (`411`) | Snapshot, sessions, control ops; Tokio runtime, mpsc, oneshot, Semaphore | Не зависит от egui; хорошо выделяется в `crates/fleet` |
| 8 | Fleet Agent: `start_with_cache` (`src/fleet/agent.rs:817`), `AgentHandle` (`186`) | Snapshot, session, presentation watch/release, chairman channels; cache worker | Не зависит от egui; выделяется, но DPAPI и lab Windows изолировать |
| 9 | Протокол: `Capability`, `AgentToController`, `ControllerToAgent`, `PresentationCommand` (`src/fleet/protocol.rs:35`, `398`, `825`, `942`) | serde DTO; `encode/decode_*` (`1118-1133`), лимит сообщений | Чистый Rust/serde; Protocol 4 не менять, вынести в `fleet::protocol` |
| 10 | Передача файлов: `sync::Handle` (`src/fleet/sync.rs:424`), `Manager` (`613`), бинарные блоки (`transfer.rs:36`) | desired materials, transfer states, limiter; отдельный worker и Tokio sessions | Fleet + SHA + файлы; разделить transport scheduler и cache API |
| 11 | Кэш: `Cache`, `Incoming`, `VerifiedObject` (`src/fleet/transfer.rs:332`, `1027`, `1190`) | `index.json`, partial checkpoint, pin, SHA-256, publish | Файловая логика без GUI, но `net::safe_name`; в `storage::cache` |
| 12 | Офлайн-пакеты: `ExportRequest`, `start_export`, `start_import` (`src/fleet/offline.rs:338`, `431`, `1436`) | `PackManifest`, jobs/progress/cancel; потоковый ZIP | Fleet cache + ZIP + SHA; сохранить `.presentatorpack` v1, UI отделить |
| 13 | Подготовка: `ThumbnailPrep` (`src/material_prep.rs:130`), `thumbnail_prep_tick` (`389`) | Очередь, manifest, workers; `PreviewWorker` и общий COM | egui Context для wake/textures, PPT/PDF/video; в `materials`, scheduler в application |
| 14 | Мероприятия: `ActiveShow`, `SavedActiveShow` (`src/show_coordinator.rs:861`, `src/fleet/recovery.rs:88`) | Текущая группа и durable snapshot | Разделить runtime intention и storage DTO; в application + storage |
| 15 | Группы: `start_with_modes`, `close_active`, `force_finish_active` (`src/show_coordinator.rs:2043`, `3416`, `3485`) | Participants, selected targets, retired | Уже независимы от GUI; диспетчеризацию из `ui_fleet` вынести |
| 16 | ShowCoordinator: `next/prev/go_to/on_status` (`src/show_coordinator.rs:4443`, `4561`, `4685`, `5601`) | Цель, фактические позиции, capabilities, pending/inflight | Чистая логика + `jlog`; перенести с тестами почти без переписывания |
| 17 | OperatorRuntime: `OperatorRuntime` (`src/operator_runtime.rs:337`), `operator_runtime_tick` (`1823`) | Локальный material, release, PPT correction, PDF/image/video | Смешаны App, egui и четыре движка; сохранить общий lifecycle, удалить только PPT-специфику после OOXML |
| 18 | Native PowerPoint: `ppt::Host` (`src/ppt.rs:2593`), `open_identified` (`3672`), COM `bridge::run` (`4745`) | Поколения, managed HWND, owned process, два канала Req | Win32 + COM + application callbacks; в `engines::powerpoint` + `platform-windows` |
| 19 | Raster: `RasterPreparation` (`src/raster.rs:40`), `RasterRuntime` (`src/agent_raster.rs:62`) | PNG manifest, latest desired, pin, textures | Preview/Fleet cache + egui; экспорт и показ разделить, нейтральный RGBA отделить |
| 20 | PPTX XML: `analyze_pptx` (`src/pptx_analysis.rs:249`), `PptxAnalysis` (`52`) | ZIP/Quick XML, animation/media/external dependency model | Нет GUI/Windows; независимый `materials::pptx_analysis` |
| 21 | PDF: `Renderer` (`src/render.rs:345`), `PdfPreview` (`src/pdf_preview.rs:22`), `PdfRuntime` (`src/agent_pdf.rs:64`) | PDFium/Hayro, очереди, page positions, GPU textures | Три уровня одной возможности; общий render core, отдельные lifecycle, без слияния интерфейсов «в один большой» |
| 22 | Видео: `Video` (`src/video.rs:64`), `VideoRuntime` (`src/agent_video.rs:102`) | libmpv/MFPlay, play/pause/seek/mute, native HWND | Windows media + channel + egui callers; в engines + platform-windows/media |
| 23 | Изображения: `ImageRuntime` (`src/agent_image.rs:15`), `render::load_image` (`src/render.rs:186`) | Async decode, bounds, `ColorImage`/texture | `image` + egui; общий decode в engines/image, GPU только в UI |
| 24 | Vinteo: `VinteoState` (`src/vinteo/mod.rs:214`), `start` (`153`), `worker::run` (`src/vinteo/worker.rs:45`) | ВКС state machine, HTTP worker, credentials | reqwest + DPAPI + App; клиент/worker в `vinteo`, orchestration в application |
| 25 | Фон/таймер/время: `Background` (`src/background.rs:204`), `Timer` (`src/screen.rs:10`), `SceneState` (`src/fleet/protocol.rs:233`) | Монотонный Timer, animated frames, remote scene revisions | Домен Timer отделим; отрисовка egui и Agent scene остаются адаптерами |
| 26 | Restore/recovery: `restore_all` (`src/show_coordinator.rs:3612`), `ActiveShowStore` (`src/fleet/recovery.rs:463`) | Recovery/DisplayTransition, atomic durable state, tick | Координатор независим; GUI dispatch в `ui_fleet` вынести |
| 27 | Окна/фокус: `display.rs:21-42`, `stage.rs:28`, `ppt.rs:589-729`, `2200` | Monitors, scene, TopMost, focus probe, Esc hook | Win32/HWND; в platform-windows, без переноса в универсальное ядро |
| 28 | Конфигурация/DPAPI: `Config` (`src/config.rs:7`), `FleetConfig` (`src/fleet/config.rs:17`), `credentials::protect` (`src/vinteo/credentials.rs:8`) | JSON, atomic writes, file locks, DPAPI blobs | Профили переносимы, DPAPI нет; `SecretStore` как порт и Windows adapter |
| 29 | Диагностика: `journal.rs:16-48`, `health.rs:58`, `169`, `watchdog.rs:70` | Журнал, health collector, watchdog, `jlog` из ядра | Win32 performance/registry/Job Objects; logging trait в diagnostics, sampler в platform |
| 30 | Сборка: `build.rs:4-26`, `scripts/build_release.ps1:6-36`, `mpv.rs`, `pdfium_bundle.rs` | winresource, встроенные ZIP/DLL, Release script | Windows x64 + SDK ресурсы; выделить packaging, не смешивать с core |

## 4. Что фактически находится внутри GUI-слоя

Ниже перечислены **не менее 45 конкретных прикладных маршрутов**, а не методы
отрисовки. Это консервативная нижняя оценка связанности; вспомогательные функции
и каждый обработчик кнопки отдельно не увеличивают счёт.

| Область | Доказательства и текущие побочные эффекты | Целевой интерфейс |
|---|---|---|
| Единая команда | `App::act/apply` выбирает Fleet/старую сеть/локальный runtime (`commands.rs:182-236`) | `Application::submit(AppCommand)` |
| Открытие/закрытие | `fleet_start_presentation` проверяет готовность, меняет группу, сохраняет recovery и рассылает Open (`ui_fleet.rs:2023-2388`); `close_show` (`commands.rs:637`) | `StartShow`, `CloseShow`, `ForceFinish` |
| Навигация | `show_next/show_prev/show_go_to` (`ui_fleet.rs:3812`, `3828`, `3956`), `presentation_prev/next` (`3850`, `3886`) | `Navigate`, результат через revision/event |
| Выбор участников | `ShowCoordinator::set_target_selected` вызывается из устройств; диспетчеризация в `ui_fleet.rs:2793` | `SetTargetSelected`, `StartShow` со snapshot targets |
| Fleet lifecycle | `fleet_controller_start/stop`, `fleet_agent_start/stop` (`ui_fleet.rs:1117`, `1196`, `6076`, `6146`) | `StartFleetController`, `StopFleetController`, Agent equivalents |
| События сети | `fleet_poll` меняет registry, sessions, ShowCoordinator, scene и GUI (`ui_fleet.rs:298-988`) | Входной `TransportEvent` в application loop |
| Файловая синхронизация | `fleet_publish_materials` (`ui_fleet.rs:1037`), `dispatch_navigation_plan` (`2793`) | MaterialCatalog events + `FleetDispatcher` |
| Recovery | `fleet_recovery_continue`, `fleet_recovery_state_tick`, `fleet_recovery_save_critical` (`ui_fleet.rs:1514`, `1608`, `1824`) | `ContinueRecovery`, `FinishRecoveredShow`; durable store вне GUI |
| Restore/Sync | `show_synchronize`, `show_restore_targets`, `show_control_tick` (`ui_fleet.rs:4007`, `4095`, `4113`) | `Synchronize`, `Restore`; plans исполняет application |
| Chairman Lock | `show_assign_chairman`, `show_cancel_chairman`, `show_capture_control` (`ui_fleet.rs:4028-4084`) | `AssignChairman`, `CancelChairman`, `CaptureControl` |
| Видео/медиа | `fleet_video_control/seek` (`ui_fleet.rs:2391`, `2426`), `operator_video_control` (`ui_operator.rs:4083`) | `VideoControl`, `MediaControl`; capability проверяет application |
| Операторские движки | `operator_runtime_open_standalone/open_current/close_material` (`operator_runtime.rs:691`, `946`, `1477`) | `OpenLocalMaterial`, `CloseLocalMaterial`; без egui viewport в команде |
| PPT reverse loop | `operator_runtime_on_ppt_event`, `operator_runtime_process_intent`, physical arrows (`operator_runtime.rs:3365`, `4252`, `2659`) | `EngineObservation` с causality; никакого автоматического AppCommand из telemetry |
| Preview/materials | `preview_tick`, `preview_select_item`, `preview_dispatch` (`preview_app.rs:61`, `702`, `535`) | `SelectPreview`, `PrepareMaterial`; worker события в application |
| Офлайн export | `offline_export_start/tick` (`ui_operator.rs:2391`, `2630`) | `ExportPack`, `CancelOperation`, progress events |
| Agent cache | `import_cache_files`, `poll_cache_import`, `start_cache_clear` (`ui_fleet_agent.rs:432`, `495`, `594`) | `ImportMaterials`, `ClearCache`, `CancelOperation` |
| Vinteo | `act_vinteo`, `poll_vinteo`, `vinteo_sync`, `vinteo_apply` (`src/vinteo/mod.rs:474`, `569`, `746`, `1173`) | `VinteoCommand`, `VinteoEvent`; worker не зависит от repaint |
| Настройки | `save_cfg` (`main.rs:1730`), `FleetState::save_section` (`fleet/mod.rs:286`), вызовы из панелей | `UpdateConfig` с валидацией и отдельным ConfigStore |
| Classic files | `add_local/add_files/load_list/save_list` (`commands.rs:1683`, `1717`, `1602`, `1568`) | `AddMaterials`, `RemoveMaterial`, catalog repository |

### Прямое использование egui

- `preview.rs:9` импортирует `Context`, `TextureHandle`, `ColorImage`, то есть даже
  дисковый preview engine не является GUI-независимым crate без предварительного
  разделения RGBA и GPU.
- `operator_runtime.rs:250-260` хранит `ColorImage`/`TextureHandle`, а
  `4582-4818` создаёт viewport и рисует PDF/image внутри runtime.
- `agent_pdf.rs:146`, `agent_raster.rs:230`, `agent_image.rs:37` получают egui
  Context в poll; подтверждение показа завязано на TextureHandle.
- `ShowCoordinator` таких зависимостей не имеет; это доказывает возможность
  извлечения без общей переработки доменной модели.

## 5. Работа из GUI tick и её риски

`App::update` последовательно вызывает `fleet_poll`, публикацию материалов,
`show_control_tick`, recovery, operator ticks, offline export, Classic poll,
preview, thumbnails, Vinteo, PPT focus и PPT show (`src/main.rs:1755-1901`).
`AgentApp::poll` аналогично доставляет сетевые команды в `AgentShow`
(`src/ui_fleet_agent.rs:167-230`). Сетевые потоки продолжают работу сами, но
**применение их событий, recovery, открытие/закрытие, таймауты и переходы состояния
зависят от вызова GUI update**.

Запланированные `request_repaint_after` (`main.rs:1892`, `operator_runtime.rs:1858`,
`1967`) уменьшают вероятность остановки, но не создают независимый контракт:
свернутое/скрытое окно, приостановленный рендер или другой GUI toolkit не обязаны
сохранять эту периодичность. В новой архитектуре `Application::run` должен иметь
собственный `tokio::select!`/interval или эквивалентный поток, а UI лишь будить
отображение после публикации нового snapshot.

## 6. Границы операторского PowerPoint

В исходниках нет `SetParent`, `PptHost` или Mixed DPI hosting: поиск по `src`
не дал совпадений. Старый SetParent остаётся только в исторических документах.
Оконный slideshow и отдельная демонстрация на физическом экране ниже не смешиваются.

### A — удалить после доказанной замены операторского PowerPoint

- `Host::open_operator` и его operator-флаги (`src/ppt.rs:3695-3722`).
- `Req::OperatorVisibility`, `Host::operator_visibility` и bridge-обработчик
  (`src/ppt.rs:499`, `3800`, `5003-5152`).
- `OperatorWindowIdentity`, `hide_operator_slideshow`, `show_operator_slideshow`
  (`src/ppt.rs:1897-2089`) и скрытие служебных рамок (`2902-2985`).
- PPT-часть `OperatorRuntime`: коррекции, suppression/catch-up, очередь шагов,
  visibility recovery и пассивные стрелки. Точки входа:
  `operator_runtime_physical_arrow_tick` (`src/operator_runtime.rs:2659`),
  `operator_runtime_on_ppt_event` (`3365`), `operator_ppt_pump` (`5084`).
- Связанные Hide/Show controls в `ui_operator.rs:1768-2029` и тесты, которые
  проверяют именно старое окно, а не универсальный контракт навигации.

### B — сохранить для Agent, Classic и физического экрана

- `Host::open_identified`, Next/Previous/GoTo/NativeAction, Close/Recover
  (`src/ppt.rs:3665-3667`, `3725-3910`, `3980-4038`).
- Удержание TopMost и относительного Z-order Agent (`2200-2252`), reveal окна
  фактического показа (`4110-4252`), Esc hook (`2277-2538`).
- Проверка поколений, владения процессом, подтверждение закрытия и ограниченный
  restart (`2548-3527`, `6147-6409`). Это не операторская специфика.

### C — сохранить или адаптировать

- COM IDispatch/VARTYPE слой (`src/ppt.rs:4370-4622`).
- Headless PreviewOpen/Export/Close (`3920-3957`, `7164-7477`), экспорт PNG/JPEG
  и Raster, Zoom, `media_report`, XML/COM animation metadata.
- Заимствование активного документа по SHA (`7201-7245`) и защита чужого документа
  (`7287-7323`). OOXML не отменяет Raster Agent и подготовку миниатюр.

### D — перенести в независимое ядро

- `next_step_decision`, `StepPlan`, `sequential_step_guard` (`src/ppt.rs:76`,
  `220`, `295`) как навигационные решения, если OOXML имеет эквивалентные шаги.
- `material::navigation_availability` (`src/material.rs:182`).
- `ShowCoordinator::next/prev/go_to/native_action` и проверка сессии/show/generation
  (`src/show_coordinator.rs:4443`, `4561`, `4685`, `4705`).
- Понятия operation id, причинности и фактической позиции; старые временные
  600/1200-мс эвристики не должны становиться контрактом нового движка.

**Итог:** нельзя удалять `ppt.rs` или `operator_runtime.rs` целиком. Второй также
содержит PDF/image/video lifecycle, который остаётся нужен после замены PPTX.

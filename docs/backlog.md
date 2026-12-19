# Backlog Presentator

Здесь находятся только открытые задачи, известные ограничения и незавершённая приёмка.
Статусы: **OPEN** — требуется работа; **FAIL** — воспроизведён дефект; **OWNER PENDING** —
нужна приёмка владельца; **LIMITED** — документированное функциональное ограничение;
**BLOCKED** — нет необходимого входа или доказанного маршрута. Старые PASS не заменяют
проверку текущего HEAD.

| ID | Приоритет | Подсистема | Задача | Статус |
|---|---|---|---|---|
| OPS-001 | P0 | Operator/Runtime | Обеспечить восстановление при зависшем Application/Agent Runtime и WebView: Supervisor, независимый Emergency Controller и heartbeat; текущий Runtime остаётся SPOF | OPEN |
| OPS-002 | P0 | Engines/Runtime | Устранить блокировку нового материала при зависшем `AgentShow.finishing`; ввести Player Supervisor без выдачи timeout за release и изолировать отказ от остальных Agent | OPEN |
| PSE-001 | P0 | PSE lifecycle | Устранить intermittent PSE Open Failed; связать причину с фактическим lease/player state и повторяемым сценарием | OPEN |
| PSE-002 | P0 | React/PSE | Исправить потерю Open при втором StrictMode attach и неатомарные `pending/detach`; проверить replay policy для одноразовых действий | FAIL |
| RESET-001 | P0 | ForceReset/Agent | Разделить Closed/ResourceReleased/BackgroundPainted/BackgroundVisible; PSE Reset не должен подтверждаться до фактического release; `is_painted` не доказывает отсутствие перекрытия | OPEN |
| RESET-002 | P1 | ForceReset/Fleet | Обеспечить приоритет Reset на всём маршруте React→Runtime→ControllerReq→WSS→Agent→Player; проверить saturation, backpressure и честный terminal result | OPEN |
| RESET-003 | P0 | ForceReset/Agent | Устранить ложный Idle при `force_resets.len() >= 16`: вытесненный busy player сейчас подтверждается без release/фона; коалесцировать повторы без продления первого deadline | FAIL |
| LIFE-001 | P0 | AgentShow lifecycle | `close_finishing()` при ошибке постановки прежнего PSE Close меняет общий status нового материала на Failed; записывать ошибку только старому lifecycle | FAIL |
| NAV-001 | P0 | Agent navigation | `reset_goto_for_show()` оставляет команды сбрасываемого ShowId из-за `retain_show`; удалить именно target и запретить replay после Reset/reconnect | FAIL |
| RESET-004 | P1 | ForceReset/Identity | Ограничить `force_reset_floor` текущей session/Controller boundary; проверить меньший operation ID после смены Controller, reconnect/restart и отката часов | OPEN |
| COORD-001 | P1 | Coordinator | `agent_reporting_wrong_mode_fails_without_reopen_loop`: FAIL только в текстовом assertion «Картинки»; заменить проверкой Native→Raster, Failed и отсутствия reopen | FAIL |
| COORD-002 | P1 | Coordinator | `mixed_start_preserves_modes_for_scoped_rejoin`: устранить противоречие active Start modes и next-mode persistence; тест сейчас падает до rejoin | FAIL |
| COORD-003 | P1 | Coordinator | `native_status_cannot_claim_raster_participant_is_synchronized`: FAIL только в ожидании «PPTX»; проверять Native→Raster error и OutOfSync | FAIL |
| PROBE-001 | P2 | Diagnostics | Обновить устаревший `--application-probe`: ожидание recovery prompt несовместимо с отключённым восстановлением прежнего Operator show; FAIL воспроизведён на 1c38a36 | FAIL |
| QUEUE-001 | P1 | Runtime/Queues | Устранить unbounded Agent release/rejection/cache, Sync Input и PPT channels; сделать журнал bounded async без `flush()` под глобальным Mutex в caller | OPEN |
| FLEET-004 | P1 | Fleet Controller | Не останавливать весь Controller при критическом FleetEvent overflow; обеспечить per-Agent terminal buffers/resync и тест paused Runtime | OPEN |
| STAGE-001 | P0 | StageHost/Recovery | Вынести фон/Z-order/монитор/DPI/cursor из AgentShow в persistent StageHost; подтверждать FirstFrame и фактическую видимость, исключить desktop flash при player crash/reset | OPEN |
| ARCH-001 | P1 | Architecture v3 | Выполнять поэтапную миграцию по `architecture/ROADMAP_V3.md`; исходники, доказательства и границы отказов — `architecture/ARCHITECTURE_V3.md` | OPEN |
| TEST-001 | P2 | Native diagnostics | Восстановить SHA-matching `Presentator_1421_coordinates.json` и `Presentator_143_media_coordinates.json`; в исходном дереве они отсутствовали, runners принимают явный `-CoordinatesFile` | BLOCKED |
| PHYS-1447 | P0 | Приёмка №14.4.7 | На физических Agent проверить duplicate Start/Preparing, PSE↔Image, PDF→PPTX→Image, Close ошибок, оба Reset, Restore, Chairman и новый Start | OWNER PENDING |
| FAULT-001 | P1 | Lifecycle | Выполнить реальный GUI fault-injection Image → Close → PPTX и серии отказов при переключении материалов; проверить изоляцию старого Failed | OPEN |
| SOAK-001 | P1 | Все подсистемы | Длительный soak PPT/PDF/Image/Video, open/close, reconnect и Reset с памятью, handles, очередями, звуком и отзывчивостью | OWNER PENDING |
| PHYS-001 | P0 | Fleet/Agent | Провести приёмку нескольких физических Agent, реального Wi-Fi, Windows 10, DPI 125/150 % и нескольких мониторов | OWNER PENDING |
| MEDIA-001 | P1 | Audio/Embedded media | Проверить слышимый звук, остаточный звук после Close/Stop и фактический per-device mute на каждом типе Agent | OWNER PENDING |
| MEDIA-002 | P2 | Video/Fleet | Исследовать и при необходимости реализовать синхронизацию playhead/clock/drift между Agent; текущей временной синхронизации нет | LIMITED |
| MEDIA-003 | P1 | Video/Thumbnails | Устранить риск непрерываемого синхронного Media Foundation `ReadSample`; сохранить bounded worker и ShutdownBarrier | OPEN |
| MEDIA-004 | P2 | Video preview | Получить исходный MPEG и подтвердить libmpv preview fallback; сейчас маршрут не включён | BLOCKED |
| MEDIA-005 | P2 | Video orientation | Проверить исходное видео с rotation metadata, Stop/Restart/Close и 4:3 на физическом устройстве | OWNER PENDING |
| PSE-003 | P1 | PSE fidelity | Проверить реальный корпус пользователя, шрифты, image-heavy PPTX, SmartArt/Morph и визуальное соответствие PowerPoint | OWNER PENDING |
| PSE-004 | P2 | PSE navigation | Расширить сложный Previous, arbitrary WithPrevious/AfterPrevious и pixel/auto-phase sync; UNKNOWN/LIMITED не выдавать за synced | LIMITED |
| PSE-005 | P2 | PSE resources | Оценить полный prewarm/lazy-load и уменьшение bundle без скрытого fallback и нарушения lifecycle | OPEN |
| PSE-006 | P2 | PSE input | Подтвердить PSE Chairman keyboard на физических устройствах; typed hyperlink/trigger Chairman остаётся ограниченным | OWNER PENDING |
| NATIVE-001 | P1 | Native PowerPoint | Проверить быстрые Next/Previous, automatic phases, Previous с OnClick и Close во время recovery на физических Agent | OWNER PENDING |
| NATIVE-002 | P1 | Native identity | Разрешить same-host `ambiguous_or_unconfirmed` при двух одинаковых `screenClass` HWND; не назначать HWND только по PID | OPEN |
| NATIVE-003 | P2 | Native triggers/media | Сложные triggers, произвольная групповая trigger sync и typed Chairman media/trigger input не поддержаны | LIMITED |
| FLEET-001 | P1 | Fleet transfer | Проверить реальные большие файлы до 10 ГиБ, докачку при повторных обрывах, управление под нагрузкой и Wi-Fi latency | OWNER PENDING |
| FLEET-002 | P1 | Fleet enrollment | Проверить `.fleet`/clipboard, ручное подтверждение, trust после restart и замену сертификата на физических устройствах | OWNER PENDING |
| FLEET-003 | P2 | Fleet scale | Подтвердить масштабную группу, Selective Sync, Offline/Reconnect, ForceReset недоступного Agent и отсутствие блокировки группы | OWNER PENDING |
| OFFLINE-001 | P2 | Offline import | Проверить реальный носитель, частичные ошибки, pinned objects, большие пакеты и внешние зависимости PPTX на другом компьютере | OWNER PENDING |
| VINTEO-001 | P2 | Vinteo | Повторить текущую приёмку на реальном кодеке, включая reconnect, favorites и смену настроек; не выполнять команды активной конференции без разрешения | OWNER PENDING |
| INPUT-001 | P2 | Drag & Drop | Проверить реальные Explorer Drop в список/центр/Player, смешанные форматы, дубликаты и отсутствие autoplay | OWNER PENDING |
| WINDOW-001 | P1 | Fullscreen/Focus | Проверить первоначальный фокус, клавиатуру, Z-order, скрытие курсора и отсутствие мелькания на физических мониторах | OWNER PENDING |
| RASTER-001 | P2 | Raster/PDF/Image | Подтвердить визуально отсутствие перекрытий; нарисованная текстура не является аппаратной гарантией | OWNER PENDING |
| IMAGE-001 | P3 | Animated images | При необходимости поддержать удалённую анимацию GIF/APNG/WebP; сейчас показывается первый кадр | LIMITED |
| AUDIO-001 | P3 | Remote audio | Отдельное решение об удалённом аудиопоказе; сейчас аудио доступно только локально | LIMITED |
| GROUP-001 | P3 | Architecture | Независимые одновременные группы показа не реализованы и требуют отдельного архитектурного задания | LIMITED |
| PREVIEW-001 | P2 | Preview/PPTX | Решить перенос внешних абсолютных ресурсов и watcher исходников; сейчас внешние зависимости автоматически не упаковываются | OPEN |
| BUILD-001 | P2 | WebView2 | Проверить чистую машину без WebView2, offline установку Runtime и понятную диагностику | OWNER PENDING |
| BUILD-002 | P3 | Distribution | Рассмотреть установщик и обновление только отдельным заданием; текущая поставка — один EXE | OPEN |
| BUILD-003 | P3 | Cross-platform checks | Выполнить доступные non-Windows checks нейтральных crates; production приложение остаётся Windows | OPEN |
| OOXML-001 | P2 | Vendored viewer | При обновлении upstream контролируемо перенести patches, пересобрать dist/locales и повторить PSE matrix | OPEN |

## Правила ведения

Выполненные строки удаляются. Новая запись содержит воспроизводимую проблему или явно
отложенное решение, без истории исправлений, размеров сборок и журналов. Подробный
контракт хранится в профильном документе, а фактическая проверка сообщается в ответе агента.

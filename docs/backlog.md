# Backlog Presentator

Здесь находятся только открытые задачи, известные ограничения и незавершённая приёмка.
Статусы: **OPEN** — требуется работа; **FAIL** — воспроизведён дефект; **OWNER PENDING** —
нужна приёмка владельца; **LIMITED** — документированное функциональное ограничение;
**BLOCKED** — нет необходимого входа или доказанного маршрута. Старые PASS не заменяют
проверку текущего HEAD.

| ID | Приоритет | Подсистема | Задача | Статус |
|---|---|---|---|---|
| OPS-001 | P0 | Operator/Runtime | Обеспечить восстановление при зависшем Application Runtime и WebView: независимый Emergency Controller и heartbeat; Runtime и сам in-process Supervisor остаются SPOF | OPEN |
| PSE-001 | P0 | PSE lifecycle | Продолжить поиск intermittent PSE Open/Close Failed и `pse_close_timeout` на физических Agent; attach race исправлен, одиночные same-host серии проходят, длинная combined matrix иногда оставляет следующий Start queued | OPEN |
| SWITCH-001 | P0 | Recovery/Visual Lab | `Video → reconnect → PPTX` (`switching-stress/switch-061`): `p1553-stress-r1` оставил PSE Agent в Preparing без нового Open; `p1553-stress-r2`/fault-r3 дали participant_count_mismatch на границе присоединения. Сохранять UNCONFIRMED до доказанного Start/Shown/release; не приравнивать успешный isolated replay к исправлению | OPEN |
| QUEUE-002 | P2 | Engines/Queues | Ограничить PDF/Image/Video result channels с сохранением terminal release и latest-frame semantics | OPEN |
| RES-001 | P1 | Resources/Switching | Исследовать устойчивый рост private bytes/handles в `switching-stress`: `p1553-stress-r5` показал private 649510912→3241381888 B к switch-100; `p1553-stress-r7` повторил рост 655454208→3441954816 B, после Reset 3074770688 B. Нужны per-PID allocation/cache attribution и повторяемая серия; малый working-set drift не считать доказательством утечки | OPEN |
| FLEET-004 | P0 | Fleet Controller | Не останавливать весь Controller при критическом FleetEvent overflow; обеспечить per-Agent terminal buffers/resync и тест paused Runtime | OPEN |
| ARCH-001 | P1 | Architecture v3 | Выполнять поэтапную миграцию по `architecture/ROADMAP_V3.md`; исходники, доказательства и границы отказов — `architecture/ARCHITECTURE_V3.md` | OPEN |
| TEST-001 | P2 | Native diagnostics | Восстановить SHA-matching `Presentator_1421_coordinates.json` и `Presentator_143_media_coordinates.json`; в исходном дереве они отсутствовали, runners принимают явный `-CoordinatesFile` | BLOCKED |
| PHYS-1447 | P0 | Приёмка №14.4.7 | На физических Agent проверить duplicate Start/Preparing, PSE↔Image, PDF→PPTX→Image, Close ошибок, оба Reset, Restore, Chairman и новый Start | OWNER PENDING |
| FAULT-001 | P1 | Lifecycle | Выполнить физические серии отказов движков при переключении материалов; детерминированные Supervisor faults реализованы, навсегда зависший in-process COM/WebView требует process isolation | OPEN |
| NATIVE-004 | P0 | Native/Startup | Расследовать intermittent первый Start: `p1553-lifecycle-r4`, `mixed-lifecycle/start-pptx` получил Failed после `Run` без подтверждённого slideshow HWND; PSE остались Shown, Native resource подтверждённо освобождён. Не принимать PPTFrameClass редактора и не повторять Start вслепую | OPEN |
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
| PSE-006 | P2 | PSE input | Подтвердить PSE Chairman keyboard на физических устройствах: same-host Win32 input доходит до HWND, но React key event не наблюдается, production defect не доказан; typed hyperlink/trigger Chairman ограничен | OWNER PENDING |
| PSE-007 | P1 | PSE preparation | Восстановить навсегда зависший in-process analyzer через owned process в №15.12; deadline/panic/tombstones реализованы, Rust thread принудительно не завершается | OPEN |
| NATIVE-001 | P1 | Native PowerPoint | Проверить быстрые Next/Previous, automatic phases, Previous с OnClick и Close во время recovery на физических Agent | OWNER PENDING |
| NATIVE-002 | P1 | Native identity | Разрешить same-host `ambiguous_or_unconfirmed` при двух одинаковых `screenClass` HWND; не назначать HWND только по PID | OPEN |
| NATIVE-005 | P1 | Native/Probe | Исследовать intermittent reconciliation после absolute recovery: `p1553-production-r4` имел observed target=2, но `requires_reconciliation=true`, `last_outcome=absolute_slide_recovery`; `p1553-production-r5` получил not_required и подтверждённый Close. Повторить production PPT probe без ослабления semantic guards | OPEN |
| NATIVE-003 | P2 | Native triggers/media | Сложные triggers, произвольная групповая trigger sync и typed Chairman media/trigger input не поддержаны | LIMITED |
| FLEET-001 | P1 | Fleet transfer | Проверить реальные большие файлы до 10 ГиБ, докачку при повторных обрывах, управление под нагрузкой и Wi-Fi latency | OWNER PENDING |
| FLEET-002 | P1 | Fleet enrollment | Проверить `.fleet`/clipboard, ручное подтверждение, trust после restart и замену сертификата на физических устройствах | OWNER PENDING |
| FLEET-003 | P2 | Fleet scale | Подтвердить масштабную группу, Selective Sync, Offline/Reconnect, ForceReset недоступного Agent и отсутствие блокировки группы | OWNER PENDING |
| OFFLINE-001 | P2 | Offline import | Проверить реальный носитель, частичные ошибки, pinned objects, большие пакеты и внешние зависимости PPTX на другом компьютере | OWNER PENDING |
| VINTEO-001 | P2 | Vinteo | Повторить текущую приёмку на реальном кодеке, включая reconnect, favorites и смену настроек; не выполнять команды активной конференции без разрешения | OWNER PENDING |
| VINTEO-002 | P1 | Vinteo lifecycle | Разобрать 7 воспроизводимых FAIL остановки worker, freshness, смены адреса/устройства и сохранения настроек; дополнительный intermittent `unresolved_belongs_to_origin_not_login` требует race-диагностики, однократный PASS не закрывает проблему | FAIL |
| TEST-003 | P2 | Test fixtures | Обновить 68 legacy tests к Application Runtime/текущим routes; задать file-transfer/platform capabilities в 7 Fleet fixtures и исправить длину RGBA в 1 image fixture; пять preview-app fixtures используют detached `transitional_mut` при `ShowSnapshot.active()=None`; assertions и production contract не ослаблять | OPEN |
| VIS-001 | P1 | Visual Lab environment | Получить три последовательных full PASS на свободном desktop/дополнительном мониторе: `p1553-full-f4/f6/f7` остановлены внешним Kimi Code PID 7284, HWND 0x103bc, `video-motion/video-first`; проверка перекрытия сохранена | OWNER PENDING |
| INPUT-001 | P2 | Drag & Drop | Проверить реальные Explorer Drop в список/центр/Player, смешанные форматы, дубликаты и отсутствие autoplay | OWNER PENDING |
| WINDOW-001 | P1 | Fullscreen/Focus | Проверить первоначальный фокус, клавиатуру, Z-order, скрытие курсора и отсутствие мелькания на физических мониторах | OWNER PENDING |
| STAGE-001 | P2 | StageHost/PDF/Image | Same-host Visual Lab проверяет capture/offenders автоматически; подтвердить отсутствие перекрытий и качество на физических устройствах/DPI | OWNER PENDING |
| IMAGE-001 | P3 | Animated images | При необходимости поддержать удалённую анимацию GIF/APNG/WebP; сейчас показывается первый кадр | LIMITED |
| AUDIO-001 | P3 | Remote audio | Отдельное решение об удалённом аудиопоказе; сейчас аудио доступно только локально | LIMITED |
| GROUP-001 | P3 | Architecture | Независимые одновременные группы показа не реализованы и требуют отдельного архитектурного задания | LIMITED |
| PREVIEW-001 | P2 | Preview/PPTX | Решить перенос внешних абсолютных ресурсов и watcher исходников; сейчас внешние зависимости автоматически не упаковываются | OPEN |
| BUILD-001 | P2 | WebView2 | Проверить чистую машину без WebView2, offline установку Runtime и понятную диагностику | OWNER PENDING |
| BUILD-002 | P3 | Distribution | Рассмотреть установщик и обновление только отдельным заданием; текущая поставка — один EXE | OPEN |
| BUILD-003 | P3 | Cross-platform checks | Выполнить доступные non-Windows checks нейтральных crates; production приложение остаётся Windows | OPEN |
| OOXML-001 | P2 | Vendored viewer | При обновлении upstream контролируемо перенести patches, пересобрать dist/locales и повторить PSE matrix | OPEN |

## №15.5.5 — память и подтверждение PSE release

RES-001 остаётся открытым. Дополнительно проверить достоверность подтверждения освобождения PSE: `engine.close().finally()` выполняет `ooxmlDetach`, а `viewer.destroy()` может подавлять ошибку. Нужен отдельный evidence проверки фактического release; в рамках удаления Raster эта проблема не исследуется.

## Правила ведения

Выполненные строки удаляются. Новая запись содержит воспроизводимую проблему или явно
отложенное решение, без истории исправлений, размеров сборок и журналов. Подробный
контракт хранится в профильном документе, а фактическая проверка сообщается в ответе агента.

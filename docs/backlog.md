# Backlog Presentator

Обновлено для пакета №3 (7.6.4.4, 7.6.5, 7.6.4.5): этапы 6.2, 6.3, сокращённый 6.6, видео 6.4.1–6.4.4, анализ PPTX 6.7.1, шаги Native-анимаций 6.7.2, встроенное медиа 6.7.3, финальная интеграция 6.7.4, интерактивная групповая навигация локального PowerPoint Controller 6.7.5, визуальный HOTFIX анимаций 6.7.6, управление групповым показом, надёжная передача файлов и восстановление после reconnect завершены. Аудио 6.5 отложено. Сохранены технический долг Fleet, результаты ручной приёмки, задачи Vinteo и прежние сетевые задачи. Квадратики вместо символов (пункт 3.0.1) закрыты в 3.0.2:
`scripts/scan_ui_symbols.py` чист, прогонять его перед каждым релизом.

## Architecture v2, пакет №14.4.7 — Show Lifecycle & Emergency Recovery

Причины, семантика ForceReset и фактические проверки:
`architecture-v2/55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1447-01 | Оригинальные материалы владельца | **NOT TESTED:** `test (2).txt` и исходные PPTX/PDF/JPG отсутствуют на стенде. Проверены специализированные эквивалентные fixtures, SHA оригинального JPG не подтверждён |
| AV2-1447-02 | Физические Agent и визуальный PSE transition | **OWNER PENDING:** same-host PSE/PDF/Image/Native/Raster и background frames PASS; физические мониторы, DPI, Windows 10 и звук проверяет владелец |
| AV2-1447-03 | React StrictMode mount | **PENDING/intermittent:** один Chairman-запуск получил PSE Open Failed после двойного mount/attach, повторный полный сценарий PASS. Гонка не объявляется устранённой |
| AV2-1447-04 | Fault injection Image → Close → PPTX | **NOT TESTED:** реальный GUI-сценарий не выполнен; unit/release lifecycle проверены отдельно |
| AV2-1447-05 | Coordinator baseline | **3 исходных FAIL:** те же ошибки воспроизведены на чистом HEAD. Остальные 29 participants PASS; long-animation runners не выдаются за PASS |
| AV2-1447-06 | `--application-probe` recovery | **Исходный FAIL:** ожидание prompt несовместимо с удалённым recovery Operator из №14.4.6; актуальный Application API probe — 44 Debug и 42 Release scenarios PASS |

## Architecture v2, пакет №14.4.6 — Fleet Stability & PSE Optimization

Причины и проверки: `architecture-v2/54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1446-01 | Физический Fleet/PSE lifecycle | **OWNER PENDING:** Start→Stop→Start, restart Operator с прежним `fleet_active_show`, возврат Agent к фону, цифры+Enter, PSE identity и Restore на физических устройствах |
| AV2-1446-02 | MPEG preview | **BLOCKED:** оригинальный MPEG отсутствует; headless libmpv screenshot не подтверждён и не включён. MF path сохранён, циклы/negative cache исправлены. Нужны исходный файл и отдельная media-host задача |
| AV2-1446-03 | Физические Agent/звук/DPI | **OWNER PENDING:** фон до первого PSE кадра, Close Preparing/Failed, MPEG playback и слышимый звук проверить на Windows 10 планшетах |
| AV2-1446-04 | Большие файлы | **NOT TESTED:** лимит 10 ГиБ и арифметика проверены без файлов; реальная передача не выполнялась по решению владельца. PSE остаётся 256 МиБ |
| AV2-1446-05 | Полный prewarm/lazy-load PSE | **PENDING:** реализованы metadata-only preparation и cache 8; полный скрытый player и переработка vendored lazy resources не выполняются без отдельного профилирования |

## Architecture v2, пакет №14.4.5 — PSE Agent & Engine Selection

Архитектура, выбор движка, semantic sync, ресурсы и проверки:
`architecture-v2/53_PSE_AGENT_ENGINE_SELECTION.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1445-01 | PSE Agent на физических планшетах | **OWNER PENDING:** fullscreen, выбранный монитор/DPI, последовательные и быстрые Next/Previous, auto/OnClick, hyperlink/trigger/media, Close/reopen и фон проверить на отдельных устройствах. Same-host Debug PASS не заменяет приёмку |
| AV2-1445-02 | PSE Chairman keyboard input | **PENDING:** authority delivery/explicit ACK и сохранение движка доказаны; same-host foreground guards не позволили подтвердить серию реальных клавиш. Не выдавать за полный Chairman PASS |
| AV2-1445-03 | PSE Chairman hyperlink/trigger input | **Unsupported:** explicit Chairman contract для этих действий остаётся Native-only; Operator PSE → PSE Agent hyperlink/trigger проверен отдельно |
| AV2-1445-04 | Звук и ресурсы | **OWNER PENDING:** слышимый звук, отсутствие остаточного звука, слабый Windows 10 планшет, большие image-heavy PPTX и длительный soak. Debug CPU/RAM измерены, но не являются isolated benchmark |
| AV2-1445-05 | Произвольные PSE visual phases | **LIMITED:** покадровая синхронизация произвольных анимаций, SmartArt/Morph и расширение эффектов не входят в пакет; прежние LIMITED/UNKNOWN guards сохранены |

## Architecture v2, HOTFIX №14.4.4 — Native Animation Dispatch

Причина регрессии, первоначальное изучение semantic→Native mapping, ожидание временного
ClickCount=0 и адресные проверки: `architecture-v2/52_NATIVE_ANIMATION_DISPATCH.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1444-01 | Последовательные Native OnClick | **Debug/Release и реальный same-host Native PowerPoint PASS:** слайды 5–7 оригинала `b9462878…c585`, первый/последующие Next, automatic completion и Previous; появление объектов подтверждено кадрами. Физические устройства владельца — OWNER PENDING |
| AV2-1444-02 | Automatic/сложные фазы | **LIMITED/UNKNOWN сохранены:** ожидание ClickCount bounded, unknown mapping изучается одним guarded action; произвольная pixel/auto-phase синхронизация и blind correction не добавляются |
| AV2-1444-03 | Ручная приёмка | **OWNER PENDING:** повторить обычные Next/Previous на слайдах 5–7 на физических Native Agent, проверить каждый видимый эффект, быстрые серии и Close во время ожидания/recovery |

## Architecture v2, FIX №14.4.3 — Playback Consistency & Runtime Recovery

Первопричины, семантика Previous/Video Stop, освобождение ресурсов и адресные проверки:
`architecture-v2/51_PLAYBACK_CONSISTENCY.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1443-01 | Automatic/сложные PPTX phases | **LIMITED/UNKNOWN:** absolute Native ClickIndex используется только при доказанном ACK mapping. Промежуточная auto-phase не считается синхронизированной по одному номеру слайда; ручная Sync доступна без blind Next |
| AV2-1443-02 | Физическая приёмка playback | **OWNER PENDING:** rapid PPTX, Previous с четырьмя OnClick, большой PDF с клавиатурой/миниатюрами, Video Stop без слышимого остаточного звука, Close Preparing/Error и сцены на физических Agent |
| AV2-1443-03 | Same-host Native identity | **PENDING/FAIL стенда:** при PDF→PPTX один PID имел два `screenClass` HWND и получил `ambiguous_or_unconfirmed`. Не присваивать HWND только по PID; проверить на отдельных физических Agent |
| AV2-1443-04 | Физический Drag & Drop | **OWNER PENDING:** routing MP3/WAV/multiple/mixed и duplicate paths проверен frontend selftests; реальные Explorer Drop в список/центр/Player, одиночное добавление и отсутствие autoplay проверяются владельцем |
| AV2-1443-05 | `chairman_media_targets_selected_shape_without_loop` | **Закрыто в №14.4.5:** устаревшее assertion заменено на действующий `operator_rights_preserved`; полный Chairman/recovery набор 45 PASS. Production media route не изменялся для устранения старого FAIL |
| AV2-1443-06 | Повторный autosave без пути мероприятия | **Закрыто в №14.4.6:** без пути autosave/shutdown не выполняет циклических попыток; dirty сохраняется до выбора пути, ошибки реальной записи остаются видимыми |

## Architecture v2, FIX №14.4.2 — Fleet Setup GUI & Playback Polish

Первопричины, изменения и адресные проверки:
`architecture-v2/50_FLEET_SETUP_AND_PLAYBACK_POLISH.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1442-01 | Произвольная automatic animation phase | **LIMITED:** поддерживаются initial completion и semantic mappings, подтверждённые Native ACK. Неизвестная фаза возвращает UNKNOWN/LIMITED без blind Next; промежуточный кадр arbitrary WithPrevious/AfterPrevious не заявляется |
| AV2-1442-02 | Физический импорт и подключение новых Agent | **OWNER PENDING:** владелец проверит .fleet/clipboard, ручное подтверждение, trust после restart и остановку сервера. Backend export/формат и GUI проверены, лабораторное подключение не выдаётся за физическую приёмку |
| AV2-1442-03 | Cursor и Native PPTX на физических устройствах | **PENDING:** `WM_SETCURSOR` probe PASS; фон→PDF/Video/Image/Raster→фон, настройки, роли и managed trigger clicks проверяются владельцем |
| AV2-1442-04 | Видео 17937200309030462768.mp4 и rotation metadata | **PENDING:** исходный файл недоступен в предоставленных материалах. Static MF orientation исправлен и проверен asymmetric fixture; нужны повторная проверка Stop/Restart/Close, 4:3 и metadata поворота на физическом устройстве |
| AV2-1442-05 | Повторяющийся autosave_failed | **Закрыто в №14.4.6:** без пути повторные попытки отключены; после Save As автосохранение возобновляется, реальная ошибка записи сохраняет dirty |

## Architecture v2, FIX №14.4.1 — Runtime stability

Первопричины, изменения и адресные Debug/Release проверки:
`architecture-v2/49_RUNTIME_STABILITY.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-1441-01 | Произвольные AfterPrevious/WithPrevious цепочки | **LIMITED:** один guarded Native Next и один absolute recovery при расхождении; ClickIndex не доказывает всю auto-phase. `VisualPhaseUnknown` сохраняется, бесконечные относительные коррекции запрещены. Повторная физическая приёмка владельца — PENDING |
| AV2-1441-02 | Повторные `Materials autosave_failed` | **Закрыто в №14.4.6:** путь проверяется до autosave/shutdown; повторяющейся ошибки нет, dirty/рабочие материалы сохраняются до явного сохранения |
| AV2-1441-03 | Физическая приёмка runtime fixes | **PENDING:** владельцу повторить PPTX → MP4 → Start → Close → PPTX, Close Preparing/Error и Next/Previous на исходном PPTX на двух физических Native Agent |

## Architecture v2, пакет №14.3 — Embedded PPTX media

Актуальные границы и проверки: `architecture-v2/47_PPTX_EMBEDDED_MEDIA.md`.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-143-01 | Физический звук embedded media | **PENDING:** подтверждены decoder/Player state и position; WASAPI meter недоступен, слышимый звук не заявляется |
| AV2-143-02 | Embedded per-device mute | **Реализовано и проверено в Debug №14.4:** group/scoped OOXML и Native `MediaFormat.Muted` readback с capability; физическая слышимость каждого устройства — PENDING. Windows endpoint не глушится |
| AV2-143-03 | Native Chairman media input | **Unsupported:** конкретная typed identity не получена, COM Events повторно не исследовать |
| AV2-143-04 | Release Close из FIX №14.2.1 | **PENDING/невоспроизводимый historical FAIL:** прежние Clean Debug/Release PASS. В №14.4 отдельно исправлены attach race и authority claimed terminal Close; совпадение с исходным единичным FAIL без его trace не утверждается. Timeout не увеличивался |
| AV2-143-05 | Media timing/reconnect/physical matrix | **PENDING:** сложные timing sequences, два физических Native Agent, multi-monitor/DPI и playhead sync не заявляются. Restart/material-change/restart/Restore проверены в интегрированном Debug №14.4; см. `48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md` |

## Architecture v2, пакеты №2/2.1 — OOXML/Tauri

Отчёты: `docs/architecture-v2/13_OOXML_FEASIBILITY.md`,
`docs/architecture-v2/14_OOXML_PLAYER_CONTROL.md`. Решение C: контролируемый
пилот, замена операторского PowerPoint — NO-GO до закрытия пунктов ниже.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-02-01 | Публичный in-container show API OOXML | **PARTIAL/2.1:** локальный `enterInContainerPresentation()` добавлен в vendored viewer; официального upstream API нет |
| AV2-02-02 | Step API и события | **PARTIAL/2.1:** локальные `getPresentationState()` и точные step index/count/phase; публичных upstream step events нет |
| AV2-02-03 | Step-level Previous | **PARTIAL/2.1:** базовый backtrack работает для Appear/Disappear/Fade/Fly/Wipe/Zoom/Spin/Wheel/Motion Path по visibility/step; сложные CSS-состояния, медиа и триггеры не гарантируются |
| AV2-02-04 | Быстрые Next | **PASS по учёту/2.1:** очередь 32, поколения, `animationStarted/Completed`, queueFull; быстрый клик может завершить текущую группу (семантика PowerPoint) |
| AV2-02-05 | Триггеры/медиа извне | **Открыто:** триггеры работают кликом, но публичного `executeTrigger` и media Play/Pause/Stop API нет |
| AV2-02-06 | Внутренние гиперссылки, возврат, авто-переходы, repeat, досрочное завершение | **FAIL/PENDING:** `hlinksldjump` не навигирует (парсер не отдаёт target); досрочное завершение seek проверено, остальные сценарии — PENDING |
| AV2-02-07 | Реальный корпус пользователя и точность шрифтов | **PENDING:** проверены синтетические/upstream fixtures; нужны 5–10 реальных презентаций и сравнение с PowerPoint |
| AV2-02-08 | WebView2 absence / offline installer | **PENDING:** Runtime 158.0.4370.61 есть; чистая машина без WebView2, Fixed Version и установщик не проверялись |
| AV2-02-09 | DPI 125/150 %, несколько мониторов | **PENDING:** физическая проверка не выполнялась |
| AV2-02-10 | Память и длительный soak | **PARTIAL:** 10 циклов open/close и 105 слайдов без ошибок; heap 46→78 МБ, длительный soak нужен |
| AV2-02-11 | Один EXE, вариант A | **Не проверено:** переключение Tauri↔egui внутри одного процесса; вариант B (relaunch) работает |
| AV2-02-12 | Production Application API/ShutdownBarrier | **Не начато:** минимальный lifecycle прототипа не заменяет перенос Agent runtime |
| AV2-02-13 | Размер bundle | **Открыто/2.1:** основной JS ≈12,5 МБ minified из-за vendored viewer; нужен tree-shaking |
| AV2-02-14 | ZIP/XML лимиты | **PARTIAL:** 256 МБ guard и повреждённый файл обработаны; zip bomb/глубина XML не тестировались |
| AV2-02-15 | Поддержка локальных патчей OOXML | **Открыто:** vendored source/patches/dist; при обновлении upstream нужен контролируемый перенос 0001–0005 |
| AV2-02-16 | Автоматически запущенные анимации | **Исправлено FIX 2.1.1:** единый controller proxy регистрирует slide-entry/auto-chain группы через `markAnimationGroupActive`; Next завершает auto-эффект и остаётся на слайде. Проверенные сценарии прошли физическую приёмку владельца; реальная by-letter презентация и PowerPoint-сравнение — PENDING |

## Architecture v2, пакет №3 — очистка

Выполнены только доказанные удаления старого сетевого GUI, Base64 helper и
сокращение основной документации. Оставшиеся legacy/test candidates и предварительный
список OOXML Player Only: `docs/architecture-v2/15_CLEANUP_RESULTS.md`.
Пакет №4 завершён отдельно; полный тестовый прогон не запускался.

## Architecture v2, пакет №5 — граница GUI/application

Отчёт: `docs/architecture-v2/17_APPLICATION_SEPARATION.md`. Создан
`src/application/` с командами/событиями/snapshot/scheduler/runtime;
восстановление мероприятия и его сроки перенесены из GUI. Остальные
подсистемы пока остаются в egui-адаптере.

| ID | Тема | Статус/ограничение |
|---|---|---|
| AV2-05-01 | Прикладной runtime и scheduler | **PASS по компиляции/probe:** отдельный поток, bounded queues, deadline scheduler, `--application-probe`; полный soak и GUI-приёмка PENDING |
| AV2-05-02 | Восстановление мероприятия | **Перенесено:** `ActiveShowStore`, prompt, load/flush/discard, 250-мс observation и finish poll принадлежат runtime; реальный reconnect/restore PENDING |
| AV2-05-03 | Fleet dispatch/events | **PARTIAL 5.3:** authoritative `Receiver<FleetEvent>` и `AgentRegistry` перенесены в `FleetService`; GUI получает `FleetSnapshot`/`FleetForward`. ShowCoordinator/effect dispatch ещё в GUI |
| AV2-05-03b | ShowCoordinator/effect ports | **Не перенесено:** нужны `ShowSnapshot`, `FleetCommandSink`, `ShowEffectSink`/UI-thread контракт, material/raster lookup и transaction rollback. Отчёт: `18_FLEET_SHOW_SEPARATION.md` |
| AV2-05-04 | Материалы и подготовка | **Не перенесено:** `Session.items`, `Out::Prepared`, renderer/PPT worker и thumbnails остаются в GUI/движках |
| AV2-05-05 | Vinteo/offline/operator engines | **Не перенесено:** worker'ы уже фоновые, но state machines и UI-форма связаны с `App` |
| AV2-05-06 | Snapshot для нового GUI | **PARTIAL:** есть recovery/fleet registry/server/operations/metrics; show/materials/preview/Vinteo — следующие срезы и пакет №9 |
| AV2-05-07 | Полный Application API | **Отложено до №9:** EventSeq/reconnect, отмена длительных операций, стабильные ResourceId |
| AV2-05-08 | DEFER_DELETE реестр | **Расхождение:** отчёт №4 содержит 68, машинный реестр — 59 записей. Списки не являются разрешением на удаление; нужна сверка перед №6 |

| ID | Тема | Статус/ограничение |
|---|---|---|
| O671-01 | Точность OOXML-анализа | 6.7.1 обнаруживает структурные динамические элементы, но не гарантирует визуальную идентичность Native/Raster и не вычисляет точное число шагов сложной временной шкалы |
| O671-02 | Старые PPT/PPS | Без PowerPoint не анализируются; обычный показ сохранён, GUI честно показывает ограничение |
| O671-03 | Внешние зависимости | Существование проверяется только на Controller и на момент анализа; файлы не передаются Agent, интернет-ресурсы не загружаются |
| O672-01 | 6.7.2 — шаги Native-анимаций | **Выполнено:** `slide_animations`, `click_index/click_count`, `GoToClick`, шаговая навигация Next/Prev, индикация и реальный COM-smoke на одном Native Agent |
| O672-02 | Два Native Agent на одной lab-машине | Реальный smoke не подтверждён: lab Agent делят один экземпляр PowerPoint, второе окно показа не создаётся. Нужны разные машины/сессии или отдельные экземпляры PowerPoint |
| O672-03 | Смешанная Native/Raster-группа | Реальный GUI-smoke SKIP из-за того же единого PowerPoint на стенде; маршрутизация Native клика и Raster slide-only покрыта unit-тестом |
| O672-04 | Триггеры, встроенное видео и автоматия | ClickIndex не подтверждает завершение визуального эффекта; сложные триггеры и автоэффекты по времени не синхронизируются. В 6.7.4 добавлены обычные шаги председателя и явное управление выбранным медиа, но не триггеры |
| O673-01 | 6.7.3 — встроенное медиа Native | **Выполнено:** `embedded_media`, список медиа, Shape.Id, Play/Pause/Resume/Stop/Restart, индивидуальное управление, GUI и реальный smoke |
| O673-02 | Громкость встроенного медиа | `MediaFormat.Volume/Muted` в активном slideshow не устанавливаются, у `Player` нет громкости; кнопки mute не добавлены |
| O673-03 | Автозапуск и переходы | Авторские PlayOnEntry/анимации оставлены PowerPoint; в синтетическом тесте автозапуск через GotoSlide не сработал, дополнительный Play не отправлялся. 6.7.4 не гарантирует отсутствие авторского автозапуска |
| O673-04 | Два Native Agent / Native+Raster | Реальный медиа-smoke выполнен на одном Native Agent; два Native и смешанная группа — SKIP из-за общего PowerPoint на lab-машине |
| O674-01 | 6.7.4 — Native по умолчанию и председатель | **Выполнено:** Native default, Raster только вручную, председатель всегда Native, шаги без смены слайда, гиперссылки, явные медиакоманды председателя и тесты |
| O674-02 | 6.7.4 — recovery шага и Restore 8.8 | **Выполнено:** optional `click_index/click_count`, отложенное явное продолжение после рестарта, Restore без полного GotoSlide для исправного Native |
| O674-03 | Штатный медиаплеер PowerPoint | Действия пользователя в нативном Player не распознаются достоверно; поддержаны только явные команды панели председателя |
| O674-04 | Реальный multi-device smoke 6.7.4 | Один Native Agent и Release проверяются отдельно; два Native Agent/смешанная группа/физические планшеты — SKIP, нужна ручная приёмка |
| O675-01 | 6.7.5 — интерактивная навигация Controller | **Выполнено:** локальные слайды/шаги становятся целью группы только при точной identity и власти оператора; нет обратного GoTo, повторов эха и автоматических медиакоманд; Native/Raster/старые Agent используют существующие команды |
| O675-02 | Реальный GUI smoke 6.7.5 | **SKIP:** автоматические мышь/клавиатура/фокус/полноэкранные окна запрещены условиями этапа. Гиперссылки, шаги, оконный/полноэкранный режимы, смешанная группа, председатель и Restore переданы в ручной чек-лист `STAGE6_PROGRESS.md` |
| O676-01 | 6.7.6 — визуальные анимации | **Выполнено:** `StepPlan`, последовательные `Next`/`Previous` вместо `GotoClick`; абсолютный механизм только для сброса/`-2`/восстановления |
| O676-02 | Реальная визуальная приёмка 6.7.6 | **SKIP:** запрещены полноэкранные окна и имитация ввода на рабочем компьютере. Нужен ручной чек-лист на физических Agent; `ClickIndex` не считается визуальным PASS |
| O676-03 | 6.7.6 FIX — безопасность шагов | **Исправлено:** `ClickCount` старого слайда не применяется к новому, после `GotoSlide` проверяется диапазон нового; перед каждым Next/Previous — generation, слайд, ClickIndex/ClickCount; последняя/первая анимация не закрывает показ и не уводит слайд; неизвестная позиция прекращает серию |
| O68-01 | 6.8 | План: отдельная утилита PPTX Merger для связанных презентаций и видео |

## Пакет №1 — управление групповым показом

| ID | Тема | Статус/ограничение |
|---|---|---|
| O763-01 | 7.6.3 — принудительное завершение | **Выполнено:** Closing можно освободить без ожидания зависших Agent; председатель отозван, старые операции остановлены, Close отправлен доступным, retired/session/show_id сохранены, Cleanup не восстанавливает мероприятие после рестарта |
| O763-02 | Реальная приёмка force finish | **SKIP:** 24 физических планшета, зависший Agent и возврат после Offline требуют ручной проверки; unit-тесты покрывают состояния ShowCoordinator |
| O764-01 | 7.6.4.4.1 — выборочная синхронизация | **Выполнено:** команды только реально рассинхронизированным Shown-участникам; учитываются SHA/show_id, Native/Raster, шаг, pending/inflight, Offline и неизвестная позиция; Sync не восстанавливает runtime |
| O764-02 | Реальная приёмка выборочной синхронизации | **SKIP:** 24 Agent и смешанная Native/Raster-группа на физических устройствах — ручная проверка; сетевой трафик инструментально не измерялся |
| O899-01 | 8.9.9 — компактная индикация | **Выполнено:** одна строка «Показ открыт/Подготовка/Открыто/Завершение: N/N»; подробности остаются в таблице устройств, карточке и журналах |
| O899-02 | Визуальная приёмка 8.9.9 | **SKIP:** полноэкранные/интерактивные окна не автоматизировались; 24 планшета и DPI 125/150 % — ручная проверка |

## Пакет №2 — надёжная передача файлов

| ID | Тема | Статус/ограничение |
|---|---|---|
| O7641-01 | 7.6.4.1 — стабильная индикация | **Выполнено:** known/online/ready разделены, Offline не теряет ранее подтверждённое наличие, повторный Cached обязателен, удаление/NeedUpload/AgentRemoved инвалидируют known |
| O7641-02 | Реальная индикация 24 Agent | **SKIP:** 24 физических планшета, 8 получателей и 2 Offline на реальном Wi-Fi — ручная проверка; unit-тесты состояния PASS |
| O7642-01 | 7.6.4.2 — докачка | **Выполнено:** `resume_transfer`, prefix-SHA, стабильный `.part`, TTL, новый transfer_id, Resume только по согласию capability, полный SHA-256 перед публикацией; Protocol 4 сохранён |
| O7642-02 | Реальный обрыв и Wi-Fi | **SKIP:** loopback-обрыв 21 % измерен (3 276 800 → 688 128 сохранено → 2 588 672 передано); реальные 10/50/90 % на нестабильном Wi-Fi и повторные обрывы — ручная проверка |
| O7643-01 | 7.6.4.3 — нагрузка на сеть | **Выполнено:** 1–4 параллельных файла, общий лимит Мбит/с, live-применение, rate limiter, приоритет управляющих сообщений, резерв слота Raster |
| O7643-02 | Задержки в реальном Wi-Fi | **SKIP:** локальный loopback-стенд не выдаётся за 24 планшета; измерение задержки Next/Heartbeat при реальной передаче — ручная проверка |

## Пакет №3 — надёжность сетевого подключения

| ID | Тема | Статус/ограничение |
|---|---|---|
| O7644-01 | 7.6.4.4 — reconnect показа | **Выполнено:** recovery сравнивает slide+ClickIndex, absolute_click capability, старые Agent fallback, без лишних Open; видео и председатель сохранены |
| O7644-02 | Реальный reconnect 24 Agent | **SKIP:** физические планшеты и реальные обрывы 1–20 с — ручная приёмка; unit-матрица 24 участников и loopback PASS |
| O765-01 | 7.6.5 — смена .fleet | **Исправлено:** намерение подключения сохраняется до подтверждённого finished старого worker; повторный импорт/отмена/ручное отключение и сохранение секретов учтены. Точная причина аварийного закрытия не установлена |
| O765-02 | Реальная смена .fleet | **SKIP:** медленный worker, недоступный Controller и активный показ на физическом устройстве — ручная проверка |
| O7645-01 | 7.6.4.5 — матрица сети | **Выполнено:** Coordinator/Transfer/Raster/видео регрессии, loopback-обрывы, rate/parallel, stale session, force finish; измерения loopback зафиксированы |
| O7645-02 | Реальная сеть и задержки | **SKIP:** 24 планшета, стабильность Wi-Fi, задержки управления под нагрузкой и длительная нагрузка — ручная приёмка |

Итог пакета: целевые модули **975 passed, 0 failed, 27 ignored** (без двойного подсчёта); Release 80 477 184 байт, SHA-256 `E7F864209A4954DF859FC3E96DFDD94B24C9A3A9B0AFCBCF5A13CFC2E5E8AAA8`. Реальная сеть и физические Agent остаются на ручную приёмку.

## Пакет №5 — интерактивный PowerPoint в окне оператора 8.10

| ID | Тема | Статус/ограничение |
|---|---|---|
| O810-01 | Win32 host SetParent | **Исправлено:** PID из `Host::powerpoint_pid`, DPI preflight до styles/SetParent, подтверждённый attach/detach, rollback parent/styles/owner/rect/visibility/enabled |
| O810-02 | Интеграция и матрица | **Исправлено:** Fullscreen только при выбранном Controller + Fullscreen; иначе автоматическое оконное встраивание. Независимый локальный показ всегда встроенный; старый `operator_ppt_interactive` не блокирует, статическое превью вынесено отдельно |
| O810-03 | Группа без Controller | **Исправлено:** операторский runtime не входит в participants/счётчики, связан с group_id/show_id/SHA; навигация идёт через `NavigationPlan.operator`, pending/expected защищает от запоздавшей позиции и обратного перехода |
| O810-04 | Жизненный цикл/TopMost | **Исправлено:** detach при Close/force finish/material change/shutdown, точечное исключение TopMost, защита от повторного SetParent, конкуренции окон и закрытия viewport при неудачном detach |
| O810-05 | Реальная визуальная приёмка | **SKIP:** гиперссылки, анимации, видео, мышь/клавиатура, DPI, мониторы и перемещение окна требуют opt-in проверки на рабочем столе владельца |
| O810-06 | Единый цикл управления | **Исправлено:** отказ Next/Previous не двигает локальный PowerPoint; Sync/Restore/Recovery и поздняя готовность приводят runtime к цели, источник не получает обратную команду |
| O810-07 | Mixed DPI hosting | **Исправлено (визуальная проверка SKIP):** host создаётся при `DPI_HOSTING_BEHAVIOR_MIXED`, RAII восстанавливает поток; preflight/post-attach проверяют контексты, parent, styles, TopMost, PID и геометрию; process awareness не меняется |
| O810-08 | Область следующего слайда | **Исправлено:** отдельная панель PPTX/PDF удалена, центральная область использует всю ширину; миниатюры, навигация, масштаб и кэширование следующего слайда сохранены |
| O810-09 | CloseFailed | **Исправлено:** подтверждение по идентичности HWND/PID/класса/заголовка, а не голому `IsWindow`; встроенный HWND учитывается через host; процесс PowerPoint не завершается |
| O810-10 | Счётчик Agent при закрытии | **Исправлено:** в основном сообщении — уникальные Agent, в подробностях — операции Close, включая retired-показы |
| O810-11 | Фон во встроенном режиме | **Исправлено:** stage не создаётся/не ожидается для встроенного PowerPoint; обычный fullscreen и Agent сохранены |
| O810-12 | Цикл detach | **Исправлено:** parent через `GetAncestor(GA_PARENT)`, owner отдельно, desktop принимается как top-level; Closing + COM Close внутри host, ограниченные повторы, pending open |
| O810-13 | Миниатюры встроенного показа | **Исправлено:** `thumbnail_only`, заимствование активного Presentation через существующий PptWorker, без второй копии; при Closing экспорт запрещён |
| O810-14 | Остаточные GUI 8.10.7 | **Исправлено:** активная запись по item_id, скрытый host при статическом превью, target=1 для изображения, компактная шапка; реальная визуальная приёмка — SKIP |
| O811-01 | Сцена Agent 8.11.1 | **Реализовано:** отдельное состояние scene без show_id, фон/таймер/часы на существующей сцене; реальные Agent — SKIP |
| O811-02 | Фон и Close 8.11.2 | **Реализовано:** групповой Close + SceneCommand, фон остаётся, Controller не создаёт локальную сцену без выбора; реальная приёмка — SKIP |
| O811-03 | Таймер и часы 8.11.3 | **Реализовано:** SceneTimer с revision/elapsed, локальный отсчёт Agent, без ежесекундной рассылки; измерение задержки — SKIP |
| O811-04 | Единый GUI 8.11.4 | **Реализовано:** существующие кнопки, capability scene_control, SceneStatus и reconcile при reconnect; сохранение сцены после перезапуска Controller — ограничение |

## Пакет №6 FIX — навигация, звук, GUI и надёжность сцены

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX-01 | SceneStatus Mutex | **Исправлено:** один захват snapshot, проверка сессии/ревизии, loopback с heartbeat и shutdown |
| O6FIX-02 | Откат навигации | **Исправлено:** одна COM-команда, одна pending-цель, путь ожидания, отказ/timeout; последовательные анимации сохранены |
| O6FIX-03 | Звук отдельного видео | **Усилено:** явный unmute при создании libmpv/MFPlay, журнал движка/aid/volume/audio-device; причина на планшетах не установлена, слышимость — SKIP |
| O6FIX-04 | Ширина Controller | **Исправлено:** 1040 логических точек по порогу 960 + компактное меню и поля; вписывание в рабочую область |
| O6FIX-05 | PDFium при старте | **Исправлено:** Controller всегда сначала PDFium, fallback Hayro с причиной, PdfPreview использует фактический движок; Agent не затронут |
| O6FIX-06 | Сцена по устройствам | **Исправлено:** RemoteSceneTarget на Agent, фиксированная область, ревизии, accepted/applied, reconnect без чужих устройств; полный restart Controller — ограничение |
| O6FIX-07 | Физическая приёмка FIX | **SKIP:** быстрые переходы на реальном PowerPoint, слышимость на планшетах, 24 физических Agent, DPI/маленький экран |

## Пакет №6 FIX №2 — навигация, превью, GUI и фон

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX2-01 | GotoCompleted и очередь | **Исправлено:** успешный GotoCompleted освобождает одну операцию; timeout только диагностируется; pending заменяется; click=-1/-2 не блокируют подтверждение |
| O6FIX2-02 | Приоритет COM | **Исправлено:** navigation/Close/Activate/Media в priority-очереди существующего worker; необязательный preview export откладывается; второй worker не создаётся |
| O6FIX2-03 | JPG-превью | **Исправлено:** изображение не ждёт COM-документ, target=1, декодирование и downscale без COM; устаревшие результаты отбрасываются с причиной |
| O6FIX2-04 | Панель материалов | **Исправлено:** нет Raster-блока, завершённого показа и поиска; «Запустить» в верхней панели, «Восстановить» янтарная, Close красная, Sync синяя |
| O6FIX2-05 | Фон часов/таймера | **Исправлено:** Agent использует `background::load`, фон рисуется перед часами/таймером; визуальная проверка — SKIP |
| O6FIX2-06 | Замеры задержек | **SKIP:** добавлены OPERATOR_NAV_* и PREVIEW_DEFERRED, реальный замер по журналу не проводился |

## Пакет №6 FIX №3 — COM-навигация и закрытие фона

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX3-01 | Fast path COM | **Исправлено:** переход и чтение позиции/шага до GotoCompleted; `Presentation.Saved`, `media_report`, `PreviewExport` и `MediaPoll` откладываются до 120 мс тишины priority-очереди |
| O6FIX3-02 | Expected, Pos и timeout | **Исправлено:** `Pos` не освобождает выполняемую команду и pending; expected снимают GotoCompleted/ошибка/timeout; timeout запускает сверку и не блокирует навигацию навсегда |
| O6FIX3-03 | Фон Agent | **Исправлено:** двойной Escape и двойной щелчок закрывают самостоятельный фон, не затрагивая материал/часы/таймер; Controller получает `operation_id=0` и не считает скрытый фон подтверждённым |
| O6FIX3-04 | Реальная визуальная приёмка | **SKIP:** быстрые 20 Next/Previous на встроенном PowerPoint, двойной Escape/щелчок на планшете, DPI и mixed Native/Raster требуют ручной проверки владельца |

## Пакет №6 FIX №4 — стабильность PowerPoint и восстановление runtime

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX4-01 | Ложное Ended | **Исправлено:** Ended только при подтверждённом отсутствии документа/процесса; busy, Unknown и пропавший HWND сохраняют runtime, диагностика без повторов каждый кадр |
| O6FIX4-02 | Потеря COM-документа | **Исправлено:** полный путь документа, повторное чтение Presentations, закрытие только своего файла; ограниченный `Recover` при явном Open/Restore, защита от устаревших generation |
| O6FIX4-03 | Restore операторского PowerPoint | **Исправлено:** восстанавливается даже без галочки «Этот компьютер», не входит в счётчики, исправные Agent не перезапускаются, позиция и шаг догоняются, при председателе нет обратного управления |
| O6FIX4-04 | Очередь предпросмотра | **Исправлено:** MediaPoll схлопывается, PreviewExport при переполнении завершается явной ошибкой, добавлен 20-секундный страховочный timeout |
| O6FIX4-05 | Raster в Native-группе | **Исправлено:** окно Raster нужно только фактическому Raster-участнику, явной подготовке или recovery; capability Native-устройств сама по себе не создаёт PNG |
| O6FIX4-06 | Реальная визуальная/физическая приёмка | **SKIP:** исчезновение PowerPoint на живой машине, два Agent, DPI, 142 слайда и переключение Native→Raster требуют ручной проверки владельца |
| O6FIX4-07 | Ранняя видеокоманда | **Открыто (пакет №7):** `VIDEO_COMMAND_REJECTED reason=VideoRuntime не запущен` возможен до готовности runtime; после Ready команда выполняется. Переработка видеоплеера в этот пакет не входит |

## Пакет №6 FIX №5 — анимации, Recovery и окна

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX5-01 | Шаг 1/0 и 382 коррекции | **Исправлено:** target_click нормализуется по подтверждённому ClickCount; недостигнутый шаг не подтверждается; недопустимая цель подавляется до смены состояния/нового намерения |
| O6FIX5-02 | Последовательные анимации | **Исправлено:** один Next/Previous за COM-вызов, продолжение цели после подтверждения; Native Agent продолжает одним шагом. Визуальное завершение эффекта COM достоверно не сообщает — нужна физическая приёмка |
| O6FIX5-03 | Аварийный PowerPoint | **Частично:** Busy/Unknown/Exited и PID reuse, контекст WER/HRESULT/exit code; CFG-сбой `0xC0000409`, `FAST_FAIL_GUARD_ICALL_CHECK_FAILURE` не воспроизведён и первопричина не установлена. Нужен дамп/сравнительные испытания |
| O6FIX5-04 | Промежуточное окно | **Исправлено кодом:** slideshow скрывается сразу после Run; фактическое отсутствие мелькания — SKIP |
| O6FIX5-05 | Recovery-встраивание | **Исправлено:** операторский runtime принудительно оконный/встроенный, не «независимый», Restore ждёт окно/встраивание/позицию; физическая проверка — SKIP |
| O6FIX5-06 | Мерцание фона Agent | **Гипотеза устранена:** сцена не меняет AlwaysOnTop↔Normal под Native PowerPoint. Причина на физическом планшете не подтверждена — SKIP |
| O6FIX5-07 | Предпросмотр после сбоя | **Исправлено:** потеря COM снимает export_inflight, после восстановления failed-запросы ставятся заново; ожидание миниатюр не вечное |

## Пакет №6 FIX №6.1 — видимость и запуск Native PowerPoint на Agent

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX6-01 | Регрессия скрытия slideshow | **Исправлено кодом:** Native Agent/полноэкранный/Classic только опускаются по Z-order; после FIX №6.2 `SW_HIDE`/host-путь удалены полностью. Реальная физическая проверка — SKIP |
| O6FIX6-02 | Reveal без восстановления видимости | **Исправлено:** проверка поколения, HWND/PID/класса до ShowWindow/SetWindowPos, `SW_SHOWNOACTIVATE` для скрытого окна, `SWP_SHOWWINDOW`, ограниченный повтор 1200/50 мс |
| O6FIX6-03 | Относительный Z-order | **Исправлено:** проверка фактического порядка пары до и после `SetWindowPos`, `PPT_REVEAL_ZORDER_UNCONFIRMED` при неудаче, Shown не подтверждается; физическое отсутствие мерцания — SKIP |
| O6FIX6-04 | Ошибка запуска Agent | **Исправлено:** уже показанная сцена сохраняется до подтверждённого освобождения runtime; подключение и повторный Open не затрагиваются |
| O6FIX6-05 | Физическая приёмка FIX №6.1 | **SKIP:** реальный Agent, фон→PowerPoint, повторный запуск, второй монитор и DPI 125/150 % — ручная проверка; журнал исходного отказа не предоставлен |
| O6FIX6-06 | FIX №6.2 | **Выполнено кодом:** SetParent/PptHost/Mixed DPI/встроенное превью удалены, Controller исключён из демонстрационной группы; физическая приёмка — SKIP |

## Пакет №6 FIX №6.2 — удаление встраивания и локального участника Controller

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX62-01 | Z-order Reveal | **Исправлено:** повторная фактическая проверка после SetWindowPos; видимая сцена этого процесса выше показа → ошибка Reveal, без ложного Shown |
| O6FIX62-02 | Идентичность HWND | **Исправлено:** COM HWND проверяется по PID/классу, Win32-fallback требует уникального совпадения и имени документа; неоднозначность отклоняется, `FindWindow` по одному классу удалён |
| O6FIX62-03 | Встраивание PowerPoint | **Удалено:** `ppt_host.rs`, `ppt_embed_tests.rs`, SetParent/Mixed DPI, attach/detach, host-геометрия, interactive preview |
| O6FIX62-04 | Controller в группе | **Удалено:** «Этот компьютер», локальный seed, локальная готовность, локальный фон/часы/таймер; группа только из выбранных Agent |
| O6FIX62-05 | Запуск без устройств | **Исправлено:** локальный показ не открывается, выводится сообщение о выборе устройств |
| O6FIX62-06 | Настройки/Recovery | **Исправлено:** старые поля игнорируются, локальная запись сохранённого мероприятия отбрасывается, удалённые Agent/позиции сохраняются, локальный runtime не восстанавливается |
| O6FIX62-07 | Restore | **Исправлено:** восстанавливаются только реальные Agent; отдельный операторский PowerPoint и ожидание attach удалены |
| O6FIX62-08 | Физическая приёмка | **SKIP:** реальный PowerPoint/два Agent/фон/DPI/24 устройства — ручная проверка |

## Пакет №6 FIX №6.3 — независимая навигация и последовательные анимации

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX63-01 | Конечная цель Agent | **Исправлено:** промежуточный шаг не заменяет `desired_goto`; 0→1→2→3→4 подтверждается только на 4 |
| O6FIX63-02 | Новая команда | **Исправлено:** старое продолжение не перезаписывает новую команду; внутренний COM request_id отделён от operation_id |
| O6FIX63-03 | Нет прогресса | **Исправлено:** повтор без изменения ClickIndex останавливает последовательность без абсолютного обхода |
| O6FIX63-04 | Устаревшие события | **Исправлено:** проверка show_id/session/material/closing выполняется до изменения target_click/target_click_count/подавления |
| O6FIX63-05 | ClickCount | **Исправлено:** Unknown не равен нулю; конфликт Native-отчётов блокирует шаг; Raster не участвует; полностью Raster идёт по слайдам |
| O6FIX63-06 | Локальный участник | **Удалено:** OperatorRuntime, локальные NavigationPlan/подтверждения/медиа/Restore; LOCAL_TARGET только маркер совместимости |
| O6FIX63-07 | HWND | **Исправлено:** pre-Run исключение чужих окон, проверка PID/класса/заголовка, подтверждённое обновление managed_hwnd и WindowChanged |
| O6FIX63-08 | Визуальная приёмка | **SKIP:** реальные анимации/триггеры/медиа/два Native Agent/DPI/24 устройства; ClickIndex не доказывает визуальный эффект |

## Пакет №4 — офлайн-подготовка материалов 6.9

| ID | Тема | Статус/ограничение |
|---|---|---|
| O69-01 | Формат `.presentatorpack` | **Выполнено:** ZIP, `presentator.material-pack` v1, манифест с материалами/Raster, дедупликация объектов по SHA-256; секреты и настройки не включаются |
| O69-02 | Экспорт Controller | **Выполнено:** все/выбранные Native-материалы, Raster по выбору через существующую подготовку, фоновый потоковый worker, прогресс/отмена, публикация после проверки |
| O69-03 | Импорт Agent | **Выполнено:** `.presentatorpack` и отдельные файлы, работа без сети, SharedCache, проверка ZIP/манифеста/путей/размеров/SHA-256, атомарная публикация, RasterManifest, pinned-защита |
| O69-04 | Совместимость с передачей | **Выполнено:** импорт не использует `.part`/sidecar докачки; после FileOffer Agent отвечает Cached, повторной передачи содержимого нет |
| O69-05 | Реальная флешка/24 Agent | **SKIP:** физическая приёмка, длительная нагрузка и внешние зависимости PPTX на разных компьютерах — ручная проверка |

Итог пакета: целевые модули **399 passed, 0 failed**; дополнительно затронутые PowerPoint/видео — PASS. Release 81 012 224 байт, SHA-256 `D7B97211963404B8646A77ABF957EDA1C0BD48B3DA9E585AB40B6B18EA6F0143`.

## HOTFIX 8.4 — приоритет видео и фонового окна

| ID | Тема | Статус/ограничение |
|---|---|---|
| O84-01 | Конкуренция TopMost video/stage | **Исправлено:** один владелец пары при живом HWND, поколение и IsWindow/PID/class, loop spare, все состояния до Closed, GUI/guard не поднимают фон, повтор корректного z-order без SetWindowPos |
| O84-02 | Физическая приёмка 8.4 | **SKIP:** реальное отсутствие мерцания, libmpv/MFPlay, Classic/Controller/Agent/председатель и несколько мониторов подтверждает владелец; интерактивные тестовые окна и ввод не автоматизировались |

## GUI 8.9 — запуск и навигация

| ID | Тема | Статус/ограничение |
|---|---|---|
| O897-01 | 8.9.7 — двойной клик | **Выполнено:** выбранная группа либо локальный запуск; подключённые невыбранные Agent не входят; ошибка группы не откатывается локально |
| O897-02 | 8.9.7 — единые ◀/▶ и Left/Right | **Выполнено:** общий маршрутизатор, приоритет группы, шаги Native, Raster/PDF, stage и отдельное окно оператора, запрет при председателе и текстовом вводе |
| O897-03 | Реальный GUI smoke 8.9.7 | Один экран и мышь/клавиатура доступны; запись GUI-сценария и физические Agent — SKIP/ручная приёмка |
| O898-01 | 8.9.8 — доступность кнопок с анимациями | **Выполнено:** общий расчёт для первого/последнего слайда, шаг привязан к поколению и слайду, группа из `ShowCoordinator`, PDF/Raster без изменений, председатель и Closing блокируют кнопки |
| O898-02 | Визуальный GUI smoke 8.9.8 | Реальный COM-smoke ClickIndex/ClickCount первого и последнего слайда — PASS; визуальные главное/отдельное окна, Native/Raster на физических Agent и DPI — SKIP/ручная приёмка |

## Этап 7.6 — комплексные аварийные испытания

| ID | Тема | Статус/ограничение |
|---|---|---|
| BUG-76-01 | MFPlay `Pos.dur=0` в такте Ready | **Исправлено (`77f02fc`):** `Tick::dur` заполняется сразу, последняя положительная длительность сохраняется; native Open/Close, controls и Fleet smoke PASS |
| TEST-76-01 | Старый native PPT-тест требовал немедленный `current=0` | **Исправлено (`eff3759`):** тест ждёт подтверждённый `Closed` через существующий ограниченный retry; навигация и освобождение PASS |
| O76-01 | REAL PROCESS crash Controller C01–C12 | **SKIP:** unit recovery выполнен, но независимый Agent вне Lab Job Object и надёжная GUI-автоматизация Continue отсутствуют; физическая приёмка обязательна |
| O76-02 | G15 Restore при активном председателе | **SKIP:** отдельный комбинированный сценарий не выполнен; остальные Restore/председатель покрыты целевыми тестами |
| O76-03 | Нестабильный HTTP-тест Vinteo | **Исправлено в 7.6 FIX:** принятый `TcpStream` наследовал неблокирующий режим listener и возвращал `WSAEWOULDBLOCK` (10035), а сервер скрывал ошибку. Сокет переведён в блокирующий режим, добавлены диагностика и ограниченная канальная синхронизация `/main`; 20/20 повторов и 139/139 тестов Vinteo PASS |
| O76-04 | Длительная смешанная GUI-цепочка | Выполнены сопоставимые native серии и 60 PDF rounds; единая 30-минутная PPT→PDF→Image→Video цепочка на физических Agent остаётся ручной приёмкой |
| O76-05 | Полный прогон после Vinteo FIX | **FAILED:** 1421 passed, 1 failed, 47 ignored. Vinteo прошёл; единственный FAIL — `render::stage8_tests::stage87_pdfium_cancel_allows_rename_and_reopen` на ожидании `Out::Page`. Журнал `target/stage76-fix-full-regression.log`; другая подсистема в объём FIX не входит |
| O761-01 | 7.6.1 — независимый Agent и авария Controller | **Выполнено частично:** Controller/Agent запущены отдельными Release-процессами, Agent вне Job Object; после `Stop-Process -Force` Controller Agent и PowerPoint остались живы, recovery-файл сохранил Active. Это доказательство жизненного цикла, не PASS сценария |
| O761-02 | 7.6.1 — C01–C12, C-AGENT, G15 | **SKIP (0 PASS, 0 FAIL, 14 SKIP):** сценарии не завершены. C04 нельзя оценить: внешние GUI-клики во время Continue изменили шаг и закрыли показ; остальные не выполнялись |
| O761-03 | 7.6.1 — драйвер испытаний | **Добавлен feature-gated `stage761-test-driver`:** команды только при `--lab` и `PRESENTATOR_STAGE761_COMMANDS`; использует существующие методы `App`, в обычный Release не компилируется |

Подробная матрица, ресурсы и чек-лист: `design/STAGE7_6_PROGRESS.md`.

## Fleet, этап 6.1 — тестовый стенд

| ID | Тема | Статус/ограничение |
|---|---|---|
| O61-01 | Координатный fallback `test_fleet_stage4.ps1` | Не находит элементы через UI Automation и чувствителен к lab diagnostic preview/окну оператора. Нужны устойчивые локаторы или отдельный сценарий; временные координаты не являются исправлением приложения. |

## Fleet, этап 7.5 — остаточный долг

| ID | Тема | Статус/ограничение |
|---|---|---|
| O75-01 | Native video z-order тест `stage18_native_video_stays_above_stage_and_loop_spare` | **Закрыто в 7.6 (`e94d2d7`):** исходный FAIL был вызван требованием непосредственного соседства. Диагностика подтвердила системное `IME` между video/stage при правильном относительном порядке. Тест проверяет z-order без требования соседства; 3/3 isolated PASS. |
| O75-02 | Физические Agent, реальное отключение сети, DPI 125/150 %, длительная нагрузка | Проверены lab Agent и детерминированные сценарии; аппаратная/сетевая приёмка остаётся ручной. |
| O75-03 | Аварийное завершение реального PowerPoint | **Выполнено в 7.6:** `stage14_native_ppt_process_termination_then_reopen` завершил только собственный POWERPNT и подтвердил Ready/Goto/Close после reopen. Чужие процессы не затрагивались; физическая приёмка сохраняется |

## Fleet, этап 6.2 — остаточный долг

| ID | Тема | Статус/ограничение |
|---|---|---|
| O62-01 | Несколько физических Agent и планшетов для PDF | проверен один lab Agent; настоящий fan-out, разные сети и устройства — SKIP, нужна отдельная приёмка |
| O62-02 | Масштабирование и многомониторность PDF | 125/150 % и несколько мониторов не испытывались; окно сцены подстраивается по фактическому монитору |
| O62-03 | Длительная нагрузка PDF 30–60 мин | короткие smoke не считаются нагрузочным тестом; нужен отдельный прогон |
| O62-04 | UI-ввод цифрового GoTo в реальном smoke | на стенде не удалось надёжно доставить цифры в окно Controller; production-метод `show_go_to` проверен, клавиатурный ввод покрыт детерминированными тестами |
| O62-05 | Визуальная сверка окна оператора | текущая/следующая страница и миниатюры проверены по событиям preview и пропорциям; отдельная визуальная автоматизация не делалась |
| O62-06 | Аппаратная гарантия отсутствия перекрытий PDF | подтверждается фактическая текстура в видимом окне сцены; TopMost/фокус требуют ручной приёмки, как у PPTX |

## Fleet, этап 6.3 — остаточный долг

| ID | Тема | Статус/ограничение |
|---|---|---|
| O63-01 | Несколько физических Agent для изображений | проверен один lab Agent; настоящий fan-out и разные сети — SKIP |
| O63-02 | Многомониторность и 125/150 % для изображений | не испытывались; сцена вписывает изображение целиком |
| O63-03 | Длительная нагрузка изображений 30–60 мин | короткие smoke не считаются нагрузочным тестом |
| O63-04 | Анимация GIF/APNG/WebP | в 6.3 показывается только первый кадр; отдельный движок не добавлялся |
| O63-05 | Визуальная сверка окна оператора с изображением | текущий preview проверен событиями/тестами; отдельная визуальная автоматизация не делалась |
| O63-06 | PDF-кэш при изменении размера показанной страницы | закрыто в 6.6: защищается фактический кадр (`shown_texture`) и текущий ключ; добавлен regression с 16 размерами одной страницы |
| O63-07 | Удалённые видео/аудио | 6.4.1–6.4.4 (локальный видеодвижок, Agent VideoRuntime, сетевой контракт, видеопульт, председатель, восстановление и Restore 8.8) выполнены; 6.5 (аудио) не начат |

## Fleet, этап 6.4.1–6.4.3 — удалённое видео, остаточный долг

| ID | Тема | Статус/ограничение |
|---|---|---|
| O641-01 | Сетевые команды видео и capability | **6.4.2 выполнен:** `video_show`, `VideoControl`, `VideoStatus`, обратная совместимость, групповые операции; активный smoke двух Agent PASS |
| O641-02 | GUI оператора для видео/звука | **6.4.3 выполнен:** общий видеопульт, групповой/индивидуальный mute, состояния и ошибки; реальный GUI smoke двух loopback Agent PASS, физические устройства/DPI — SKIP |
| O641-03 | Председатель и восстановление видео | **6.4.4 выполнен:** `chairman_video`, абсолютные команды через `ShowCoordinator`, сохранение видео в 7.4, `VideoRecovery`, reconnect и Restore 8.8 до Ready без автозапуска; реальный GUI smoke chairman PASS |
| O641-04 | Акустическая проверка mute | состояние движка подтверждено; слышимость на физических устройствах не проверялась |
| O641-05 | Native video z-order | **Закрыто в 7.6 вместе с O75-01 (`e94d2d7`):** подтверждён правильный относительный порядок video/stage/loop spare; тест больше не требует отсутствия системных окон между ними |
| O641-06 | Физические Agent/планшеты | активный smoke выполнен с двумя loopback Agent; физические устройства, отдельные дисплеи и акустика — ручная приёмка |
| O641-07 | Локальное групповое управление Controller | **6.4.3 выполнен:** фактический `VideoPhase`/mute, защита принадлежности группе, быстрые команды и ожидание `VideoEvent::Closed` |
| O643-01 | Визуальная матрица DPI видео | базовый GUI smoke на 1920×1080 PASS; 125/150 %, несколько мониторов и планшеты — ручная проверка |
| O643-02 | Акустическая проверка группового mute | подтверждение движка проверено; фактическая слышимость на физических устройствах — SKIP |
| O644-01 | Независимый аварийный smoke видео | SKIP: lab Agent входят в Job Object Controller и завершаются вместе с ним; нужны отдельные физические Agent вне Job Object |
| O644-02 | Операторские Mute/Restore All/Close через GUI | в 6.4.4 не подтверждены визуально из-за потери фокуса в автоматизации стенда; покрыты `ui_operator::`, `show_coordinator::` и сетевыми тестами, нужна ручная проверка |
| O644-03 | Председатель видео на физическом устройстве | назначение/Start/Pause/Resume/Stop/Restart/revoke проверены на loopback Agent; клавиатура планшета, DPI и несколько устройств — ручная приёмка |

## Fleet, этап 6.6 — отложенная общая контрольная точка

| ID | Тема | Статус/ограничение |
|---|---|---|
| O66-01 | Полный `cargo test`, Release, Clippy, audit, Vinteo, Fleet Lab 2/10 | не запускались в сокращённом 6.6; выполнить после этапа 7 и GUI |
| O66-02 | Физические Agent, сеть, многомониторность, 125/150 %, длительная нагрузка | расширенная приёмка перенесена на общую контрольную точку |
| O66-03 | PDF-кэш при многих размерах показанной страницы | исправлено в 6.6: защищается фактический кадр и текущий ключ, добавлен regression; расширенная нагрузка — на контрольной точке |

## Fleet, этап 5.2.3 — остаточный долг

| ID | Тема | Статус/ограничение |
|---|---|---|
| O523-01 | Переход 1→50→100→1 на 100 слайдах | UI-автоматизация не сфокусировала поле номера при topmost-слайд-шоу; лента и 100 слайдов проверены, точные позиции — SKIP |
| O523-02 | 10 участников в окне оператора | нужен реальный запуск 10 PowerPoint; lab 10 проверен только на регистрацию/закрытие |
| O523-03 | Масштабирование 125/150 % | системные настройки не переключались; компоновка покрыта детерминированными тестами |
| O523-04 | Физические Agent/планшеты | один lab Agent; аппаратная приёмка отложена |
| O523-05 | Длительная нагрузка 30–60 мин | не выполнялась; короткий smoke не считается нагрузочным |
| O523-06 | Остатки снимков/.part после аварии | автоматически не удаляются: безопасность чужих файлов на общем сетевом диске важнее; очистка — только фактически созданных этим процессом после подтверждённого COM |
| O523-07 | Снимок и внешние ссылки PowerPoint | относительные ссылки сохраняются, абсолютные внешние ресурсы — нет |
| O523-08 | Один COM-поток | медленный PowerPoint задерживает и показ, и предпросмотр |
| O523-09 | Автоматическое восстановление desired state | этап 7; сейчас только фактическое состояние и ручная синхронизация |
| O523-10 | Удалённые видео/аудио | PDF закрыт в 6.2, изображения — в 6.3, видео — в 6.4.1–6.4.4; аудио 6.5 отложено |
| O523-11 | Публикация снимка только через `hard_link` | на ФС без жёстких ссылок предпросмотр честно недоступен; удалённое управление работает |
| O523-12 | Подтверждение COM по локальным документам моста | `current == 0`, закрытие канала и завершение потока не считаются освобождением; при невозможности — блокировка предпросмотра |

## Vinteo — этап 2 (26.11.2026): ревью закрыто, протокол по-прежнему не подтверждён

База: архив `Presentator-analysis-20261126-143546.zip` (3.0.3, `v3.0`).
Исправления этапа 2 внесены в исходники; номера версии не меняли.

| ID | Приоритет | Статус | Что сделано |
|---|---|---|---|
| VK-01 | P0 | закрыто | Раздельные счётчики ошибок probe/auth/call_state, задержка `poll × (1 + max)`, предел 6×, минимум интервала, cooldown «Проверить подключение»; тесты частоты запросов |
| VK-02 | P0 | закрыто | Пароль сеанса отдельно от DPAPI-blob; без сохранения на диск не пишется; смена адреса/логина не переносит старый пароль; явное удаление чистит оба; ошибки DPAPI видимы |
| VK-03 | P0 | закрыто | `PendingOp` + номер операции в GUI и `OpState` в исполнителе; Check не снимает блокировку; подтверждение только по свежему состоянию; тайм-аут → сверка; автоматических повторов нет |
| VK-04 | P0 | закрыто | `Arc<AtomicBool>` отмены вне FIFO; проверка перед каждым запросом и непосредственно перед dial/hangup; после отмены очередь не выполняется; разговор не завершается |
| VK-05 | P1 | закрыто | `Freshness` (Unknown/Fresh/Stale), отдельное время подтверждения вызова; успешный probe не делает состояние свежим; таймер заморожен на момент подтверждения; команды при stale запрещены |
| VK-06 | P1 | закрыто | `config::update` — read-modify-write под межпроцессной блокировкой; избранное/пароль/адрес меняются по полям; конфликт индексов избранного решается по адресу |
| VK-07 | P1 | закрыто | Валидация по полям с именем ошибки, сохранение только после успешной подготовки, ошибки DPAPI/записи видны оператору, ложного «применены» нет |
| VK-08 | P1 | закрыто | Same-origin redirect (scheme/host/effective port), запрет HTTPS→HTTP, явная ошибка при превышении тела, очистка URL в ошибках, отдельный класс TLS-ошибки |
| VK-09 | P1 | закрыто | Единые `can_dial`/`can_hangup`/`can_check` для кнопок, избранного и `act_vinteo`; причина недоступности — в подсказке; исполнитель проверяет те же условия |

P2: клиент создаётся в рабочем потоке, повтор запуска не чаще раза в 5 с,
обработка событий GUI порциями, безопасный `checked_sub` для длительности,
безопасные тексты ошибок. Фильтр экспорта `*credentials*` заменён на конкретные
секретные файлы — `src/vinteo/credentials.rs` снова попадает в архив.

Осталось до эксплуатации: подтвердить реальный протокол Vinteo (модель/прошивка,
обезличенный HAR, при необходимости WebSocket-сообщения), заполнить `authenticate`,
`call_state`, `dial`, `hangup` в `client.rs`, проверить на выделенной тестовой
конференции и прогнать регрессии показа. Mock не заменяет реальные испытания.
Подробнее: [дизайн](design/VINTEO_INTEGRATION.md), [чек-лист](testing/VINTEO_TESTING.md).

## Fleet, этап 3 — технический долг после независимого анализа Kimi

Зафиксировано 29.11.2026 по итогам ревью. Это **архитектурные риски и
ограничения статического анализа**, а не все подтверждённые воспроизводимые
ошибки. Исправление не входило в этап 3; учитывать при этапе 4 и последующей
оптимизации.

| ID | Тема | Статус/риск |
|---|---|---|
| F3-K01 | `TRANSFER_TIMEOUT` 120 с и `OFFER_DECISION_TIMEOUT` 180 с согласованы не полностью | требует унификации тайм-аутов |
| F3-K02 | Первоначальный `FileReady` подтверждает SHA-256 по принятым буферам, без повторного чтения уже опубликованного файла с диска | риск доверия к записи; рассмотреть выборочную проверку |
| F3-K03 | Ошибки запуска некоторых workers подавляются через `.ok()` | риск отсутствия диагностики/подтверждения |
| F3-K04 | Очередь событий менеджера синхронизации неограничена | риск роста памяти при аномальной нагрузке |
| F3-K05 | Очередь `CacheJob` неограничена | риск роста памяти при медленном диске |
| F3-K06 | Актуальность источника проверяется по размеру и mtime | не обнаруживает изменение с теми же метаданными |
| F3-K07 | Готовые объекты повторно хешируются при каждом переподключении Agent | дополнительная нагрузка на диск/CPU |
| F3-K08 | Нет продолжения передачи с байтового смещения | прерванный файл передаётся с начала |
| F3-K09 | Одинаковое содержимое с разными расширениями (PPTX/PPSX и т.п.) требует согласованной политики | закрыто на этапе 4: проверенный объект + жёсткая ссылка с нужным расширением |
| F3-K10 | Строгость завершения вспомогательных потоков Fleet требует отдельной проверки | риск задержки/неполного join при аномалиях |
| F3-K11 | Медленная запись/`sync_all` может задерживать heartbeat | риск ложного отключения на очень медленном диске |

Для этапа 4 путь кэша разрешается с правильным расширением: после фактической
проверки SHA-256 создаётся жёсткая ссылка `objects/<sha>.<ext>` без повторной
передачи или копирования содержимого.

Открытые задачи этапа 4: реальная COM-приёмка на одном и нескольких физических
устройствах, фокус/моргание/мониторы, отсутствие PowerPoint и длительные циклы
открытия/закрытия. Mock/сетевые тесты их не заменяют. Связанные медиа PPTX и
внешние шрифты не передаются; автоматического восстановления показа по команде
после reconnect нет (сообщается только фактическое состояние).

## Fleet, этап 4.1–4.2 — исправления независимого ревью

Зафиксировано 29.11.2026. FIX01–FIX10 закрыты в исходниках; протокол 4 и формат
`.fleet` 2 не изменялись. Остаются ограничения, не являющиеся открытыми ошибками:

| ID | Тема | Статус/ограничение |
|---|---|---|
| F4-R01 | Сессия и очередь presentation-команд | закрыто: `session_id` в сообщении и очереди, повторная проверка перед исполнением; старая команда отбрасывается |
| F4-R02 | Коллизии идентификаторов после перезапуска Controller | закрыто: Unix-время + атомарный счётчик; локальное COM-поколение отделено |
| F4-R03 | Подтверждение показа | закрыто: HWND/процесс/класс/видимость/минимизация/геометрия; фокус отдельно; визуальные перекрытия не гарантируются |
| F4-R04 | Подтверждение закрытия | закрыто: конкретное окно и документ, `CloseFailed`, сохранение ресурсов при ошибке |
| F4-R05 | Замена и защита кэша | закрыто: `finishing`, запрет конфликтующего COM Open, pin SHA и псевдонимов |
| F4-R06 | Ожидающие операции Controller | закрыто: отдельная карта, ack/result timeouts, сопоставление по session/operation/show |
| F4-R07 | Pin-состояние хранится в памяти процесса | после аварийного завершения Agent физическое использование файла контролируется ОС; отдельного персистентного pin-файла нет |
| F4-R08 | Идентификаторы на основе времени | практически уникальны, но не криптографический UUID; протокол 4 не расширялся |
| F4-R09 | Несколько одновременных Close/Open на одном Agent | в 5.1 освобождение каждого show_id доставляется отдельным `PresentationState`, Idle без `FileMeta` сопоставляется по авторизованной сессии и show_id; UI по-прежнему хранит одно pending-ожидание на Agent, но перекрытая операция больше не теряет подтверждение закрытия |
| F4-R10 | Окно PowerPoint и DWM | отсутствие перекрытия любым сторонним окном не гарантируется; проверяются принадлежность, видимость, геометрия и фокус |
| F4-R11 | COM-проверка существования документа | закрыто в 4.2: строковый `Presentation.Name`; Alive/Closed/Unknown, Unknown сохраняет ресурсы; Win32-fallback HWND |
| F4-R12 | Гонка сессии при принятии команды | закрыто в 4.2: `session_id` хранится до точки `AgentShow`; Controller использует пары AgentId+session |
| F4-R13 | Отказ команды и фактическое состояние | закрыто в 4.2: отдельное событие `PresentationRejected`, Shown A не перезаписывается ошибкой B, Close выбирает фактический A |
| F4-R14 | Завершение при ошибке закрытия | закрыто в 4.2: успешный ShutdownBarrier только после подтверждённого отсутствия документа; иначе тайм-аут без нового runtime |
| F4-R15 | Реальный Close в промежуточной фазе | UI-скорость не позволяет стабильно попасть между COM Open и Shown; такие прогоны помечаются SKIP, не PASS |
| F4-R16 | Close во время замены A→B | закрыто в этапе 5: `retired` сохраняет A, Close адресуется A и ожидающей B; есть детерминированные тесты, реальная COM-проверка входит в stage5 smoke |

Реальная приёмка FIX01–FIX10 на физическом PowerPoint требует отдельного прогона
`scripts/test_fleet_stage4.ps1`; сетевые тесты с `AgentHandle` не заменяют COM.

## Fleet, этап 5 — ограничения после реализации

- Синхронизируется абсолютный `SlideIndex`, а не шаги анимации, триггеры, переходы
  или кадры. В управляемой группе Next/Prev — абсолютный переход; прежняя
  пошаговая анимация сохранена только для локального показа вне группы.
- Пользовательские показы и скрытые слайды адресуются по индексу документа, а не
  по `CurrentShowPosition`; их расширенная реальная COM-приёмка отдельно не проведена.
- После reconnect восстанавливается наблюдаемое фактическое состояние и доступна
  ручная синхронизация. Автоматическое восстановление желаемого состояния — этап 7.
- F4-R09 закрыт для подтверждения закрытия в 5.1: Agent отправляет освобождение
  каждого show_id отдельным сообщением, `Idle` без `FileMeta` принимается по
  авторизованной сессии и известному show_id, группа ждёт закрытия active и retired.
  Одно pending-ожидание на Agent в UI сохраняется; это больше не блокирует
  подтверждение перекрытой операции, но массовый параллельный UI-опрос не добавлен.
- FIX01–FIX06 этапа 5.1 закрыты кодом и детерминированными тестами: latest desired
  wins с `inflight`, подтверждение A/B, независимый локальный показ, проверяемый
  локальный `GotoChecked`, согласование авторизованной сессии и безопасные Home/End.
- FIX07–FIX10 этапа 5.1.1 закрыты кодом и детерминированными тестами: Idle/Failed
  прежнего show_id не подменяет текущий B; локальный COM освобождается только
  `GotoCompleted`/`Closed`, а не совпадением позиции; retired локального A
  сохраняется до `Closed` конкретного поколения и не снимается позицией B; статус
  `Synchronized` возможен только для подтверждённого `Shown` без ошибок.
  `CloseFailed` допускает повторный `Host::close_generation(gen)`; мост хранит
  `released_gen` конкретного поколения, поэтому `Closed A` не подтверждает B для
  ShutdownBarrier, а общая ошибка COM не считается освобождением.
- Реальный прогон A/B, позднего `Closed A`, `CloseFailed` и индикации
  синхронизации на физическом PowerPoint не выполнялся в этом сеансе и остаётся
  аппаратной приёмкой.
- Финальные прогоны 5.1.1 показали нестабильность существующих тестов:
  `stale_queued_open_from_previous_session_is_not_executed_after_reconnect`
  (тайм-аут reconnect 8 с под полной параллельной нагрузкой) и
  `vinteo::tests::concurrent_updates_do_not_lose_changes` (кратковременная
  блокировка файла настроек). Отдельные и повторные полные прогоны проходят;
  тесты не отключены. Это тестовый тайминг/файловый конфликт, не подтверждённый
  дефект 5.1.1.
- `cargo-audit` в окружении отсутствует; аудит зависимостей не выполнен и не
  считается PASS.
- Реальный smoke 5.1.1 на Release EXE дошёл до 26 PASS (Open/Shown, COM-позиции,
  manual sync, Next/Prev/GoTo/out-of-range/rapid/Home/End) и остановлен из-за
  промаха UI-автоматизации по кнопке закрытия. Закрытие, замены A→B→A,
  CloseFailed/повтор и пять циклов остаются SKIP, а не PASS.
- Close во время замены A→B и позднее освобождение A проверяются детерминированно;
  реальный прогон с двумя одновременными COM-документами на одном Agent остаётся
  аппаратным ограничением и не заявляется PASS.
- Несколько настоящих PowerPoint требуют независимых Windows-сессий/устройств.
  Координаторный тест 10 Agent и лабораторные процессы не являются испытанием 10
  реальных PowerPoint; максимальное число физических планшетов не заявляется.
- Совместный реальный локальный Controller + удалённый Agent, физические планшеты,
  многомониторные конфигурации и длительная нагрузка требуют отдельной приёмки.

### Ранее известный технический долг (сохраняется)

Перечисленные ниже записи не закрывались этапами 4.x и не считаются
исправленными без подтверждения:

- автоматическое восстановление клавиатурного фокуса после Alt+Tab;
- моргание при переходе от фона к PowerPoint;
- пограничные сценарии ошибок COM (busy, частично созданный документ, поздние
  ответы);
- медленные и зависшие файловые операции (`sync_all`, большие файлы, медленный
  диск), риск задержки heartbeat — см. F3-K10/F3-K11;
- нестабильные HTTP-тесты Vinteo: `disconnect_never_falls_back_to_all_participants`
  один раз упал в релизном прогоне и прошёл отдельно/повторно; не игнорировать;
- остальные отложенные замечания этапа 3 — F3-K01…F3-K11 выше;
- многомониторные испытания и физическая сеть/планшеты;
- F4-R07…F4-R16 выше, включая новый пограничный сценарий Close во время A→B.

## FIX №6.4 — независимый оконный runtime оператора

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX64-01 | Последовательные Next между слайдами | **Выполнено:** Agent хранит ограниченную очередь (32) обязательных шагов; переход на следующий слайд идёт только после подтверждения шагов текущего; явный абсолютный переход очищает очередь; переполнение диагностируется и не превращается в абсолютный переход |
| O6FIX64-02 | Тестовый COM backend пяти Next | **Выполнено детерминированно:** Controller → намерения Agent → `step_plan` → `GotoCompleted`; зафиксированы `Next`×4 и `GotoSlide`, отдельные внутренние request_id. Это не физическое воспроизведение анимации PowerPoint |
| O6FIX64-03 | Повторное обнаружение HWND | **Выполнено:** новый HWND принимается только из COM управляемого SlideShowWindow; поиск по PID/классу/заголовку больше не заменяет managed_hwnd. При отсутствии COM-идентичности сохраняется WindowMissing/Unknown |
| O6FIX64-04 | Оконный PowerPoint оператора | **Выполнено в коде:** существующий COM-мост, `ShowType=2`, без SetParent/fullscreen/TopMost/фон-сцены; следует цели группы, шагам и председателю |
| O6FIX64-05 | Оконный PDF оператора | **Выполнено в коде:** отдельный `PdfPreview` на существующем PDFium/Hayro, обычное окно, пропорции, Hide/Show без повторного открытия |
| O6FIX64-06 | Оконные изображения | **Выполнено в коде:** существующий декодер, отдельное окно, пропорции, без повторного декодирования при Hide/Show |
| O6FIX64-07 | Оконное видео | **Выполнено в коде:** libmpv/MFPlay, обычное окно без сцены/TopMost, независимый локальный mute по умолчанию выключен; позиция подключается только при достоверных данных |
| O6FIX64-08 | Опция и Hide/Show | **Выполнено:** единая опция «Запускать материал у оператора» по умолчанию выключена, одна кнопка «Скрыть/Показать/Открыть/Восстановить»; скрытие не закрывает runtime и не влияет на Agent |
| O6FIX64-09 | Визуальная приёмка | **SKIP:** реальные окна PowerPoint/PDF/libmpv/MFPlay, DPI, несколько мониторов, перекрытие окон, закрытие крестиком и визуальные анимации требуют ручной проверки; скрытое окно PowerPoint не гарантирует продолжение визуальных эффектов |
| O6FIX64-10 | Точная синхронизация видео | **Ограничение:** временная синхронизация и seek для выравнивания не входят в 6.4; локальный плеер получает состояние/позицию только при открытии/подключении и доступных командах |
| O6FIX64-11 | Отдельное окно PDF/изображения | **Ограничение:** используется обычный immediate viewport egui; он не является встраиванием внешнего процесса и не гарантирует поведение отдельного нативного приложения при скрытии/минимизации |
| O6FIX64-12 | Целевые проверки и Release | **822 PASS, 24 ignored, 0 FAIL** без полного прогона; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 349 120 байт**, SHA-256 `3844482FFDC42D56FDB2E925211B9B736DE7C0309ED5CD2FF6A91D437500000B`, 2026-12-06 16:27:00 |

## FIX №6.5 — компактный Controller и стабилизация операторского runtime

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX65-01 | BUG-810-27 — бесконечные коррекции PowerPoint | **Исправлено:** фактический прогресс проверяется по позиции после GotoCompleted; 3 успешных вызова без изменения позиции подавляют цель; timeout 4 с, повторная сверка с задержкой 180 мс, защита не снимается одинаковым Pos |
| O6FIX65-02 | BUG-810-28 — ложные намерения отстающего окна | **Исправлено:** `catch_up`, `pending_unknown`, generation/SHA, отсутствие pending/inflight/queue/suppression; поздние Pos и старое намерение не откатывают группу |
| O6FIX65-03 | BUG-810-29 — освобождение runtime | **Исправлено:** единственный closing, неблокирующее подтверждение PPT Closed/CloseFailed и PDF/video done, только последний pending Open, A→B→C→D без промежуточных окон, timeout не выдаётся за успех |
| O6FIX65-04 | BUG-810-30 — Hide/Show HWND | **Исправлено:** generation, managed_hwnd, PID, время создания процесса, класс и документ проверяются до ShowWindow; чужой HWND не затрагивается |
| O6FIX65-05 | BUG-810-31 — значение опции | **Исправлено:** `operator_show_material` сессионная, не сериализуется, новый Controller стартует с выключенной опцией; `operator_local_muted` сохраняется |
| O6FIX65-06 | Большое статическое превью | **Удалено из Controller:** центральный preview viewport, large Current/Next, связанные состояния и большие текстуры; Classic сохраняет свой render-путь |
| O6FIX65-07 | Вертикальная лента миниатюр | **Выполнено:** узкая колонка, виртуализация по видимой области, выделение текущего слайда, автопрокрутка только при смене слайда, независимая ручная прокрутка |
| O6FIX65-08 | Preview и Raster | **Выполнено в коде:** Controller thumbnail-only; Raster-ключи, офлайн-экспорт/импорт и качество операторских окон не уменьшены |
| O6FIX65-09 | Визуальная приёмка GUI | **SKIP:** реальная компоновка, прокрутка, длинные презентации, 24 Agent, DPI 125/150 %, несколько мониторов и физические Agent — ручная проверка; расчётная компоновка не выдаётся за реальный GUI PASS |
| O6FIX65-10 | HWND/late Pos/release на физическом PowerPoint | **SKIP:** проверены детерминированные модели; реальные PPTPID/HWND, Busy/Unknown, скрытое окно и переименование файла требуют ручной приёмки |
| O6FIX65-11 | Целевые проверки и Release | **847 PASS, 24 ignored, 0 FAIL** без полного прогона; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 219 072 байт**, SHA-256 `24902AB5CD594E58FCAFB264D6B46B2ABB79C1CC94C3403F40327E472183D5A8`, 2026-12-06 17:14:23 |

## FIX №6.5.1 — временные превью, медиа-миниатюры и самостоятельный оператор

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX651-01 | BUG-810-32 — `.preview` рядом с материалом | **Исправлено:** снимки перенесены в `%LOCALAPPDATA%\Presentator\temp\preview\session-<pid>-<nonce>\`; сессионный mutex, очистка при выходе, stale-очистка при следующем запуске. Старые `.presentator-preview-*` у пользовательских файлов автоматически не удаляются — нужна ручная проверка/очистка |
| O6FIX651-02 | Миниатюры изображений и видео | **Выполнено:** изображение — одна ячейка существующего декодера; видео — первый кадр Media Foundation Source Reader, один невидимый беззвучный bounded worker, идентичность path+size+mtime, поздние результаты отбрасываются |
| O6FIX651-03 | Самостоятельный показ без Agent | **Выполнено в коде:** при отсутствии выбранных Agent и включённой опции открывается существующий `operator_runtime` без Fleet-сервера, ActiveShow, фиктивного Participant и `LOCAL_TARGET`; локальная позиция, навигация, Hide/Show, Close и Restore |
| O6FIX651-04 | BUG-810-29.1 — зависший PDF/video worker | **Исправлено:** явное восстановление не очищает closing, не теряет done-receiver и не открывает второй runtime; повторная остановка и ожидание подтверждения, timeout не считается успехом |
| O6FIX651-05 | BUG-810-33 — ClickCount при смене слайда | **Исправлено:** `animation_slide`, сброс click/click_count на Pos, отбрасывание позднего Click предыдущего слайда, ручной переход к следующему слайду до Pos |
| O6FIX651-06 | BUG-810-27.1 — направленный прогресс | **Исправлено:** расстояние до цели и лучшая достигнутая позиция, движение назад/колебание не считаются прогрессом; 3 повтора без прогресса и общий бюджет 12 коррекций / 12 с, timeout 4 с |
| O6FIX651-07 | BUG-810-34 — очередь оператора | **Исправлено:** предел 32, переполнение диагностируется и не превращается в абсолютный переход |
| O6FIX651-08 | BUG-810-30.1 — Hide/Show HWND | **Выполнено:** проверка актуального поколения, COM SlideShowWindow, managed HWND, PID, времени создания процесса и класса внутри COM worker непосредственно перед ShowWindow; результат подтверждается событием |
| O6FIX651-09 | Визуальная/физическая приёмка | **SKIP:** реальные окна PowerPoint/PDF/video/image, DPI, мониторы, физические Agent, первый кадр и ориентация видео, старые `.presentator-preview` — ручная проверка |
| O6FIX651-10 | Целевые проверки и Release | **865 PASS, 24 ignored, 0 FAIL** без полного прогона; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 551 360 байт**, SHA-256 `AFB3FB9936A7FC3B9C3515AE2AEED7A083C81B0F32C448B76F944A853F2FC12F`, 2026-12-06 18:14:51 |

## FIX №6.5.2 — стабильная компоновка и навигация Controller

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX652-01 | BUG-810-35 — технические сообщения в GUI | **Исправлено в 6.5.2:** длинные COM/навигационные ошибки убраны из рабочего интерфейса; остаются в журнале и лабораторной диагностике. В нижней строке оставались короткие «Окно оператора недоступно», «Переход не выполнен», «Завершение не подтверждено». Историческое состояние; сообщение о недоступном окне удалено в 6.5.3 (O6FIX653-01) |
| O6FIX652-02 | BUG-810-36 — основные кнопки снизу | **Исправлено:** Controller получил две фиксированные верхние строки; «Фон», «Часы», «Таймер» и остальные основные действия перенесены вверх. Нижняя область — статусная строка; Classic сохраняет прежнюю панель |
| O6FIX652-03 | BUG-810-37 — подвижные кнопки | **Исправлено:** постоянные слоты/ширины/высоты, фиксированный таймер, стабильный ID динамической кнопки, фиксированный счётчик навигации; изменяющиеся тексты перенесены вниз |
| O6FIX652-04 | BUG-810-38 — стрелки не работают | **Причина:** standalone PPTX/PDF отключал стрелки при `total == 0`; кроме того, `-2` никогда не подтверждался достижением ClickCount, а suppress/Failed блокировал новую команду. **Исправлено:** навигация по типу материала, подтверждение `-2` через ClickCount, явное нажатие снимает suppress и начинает новую операцию; фокус кнопок сбрасывается |
| O6FIX652-05 | Быстрые последовательные Next | **Исправлено:** `standalone_intent` и `operator_ppt_queue_target` сохраняют принятые шаги; пять Next дают 0→1→2→3→4→следующий слайд |
| O6FIX652-06 | Неизвестный ClickCount | **Исправлено:** ограниченное ожидание подтверждения без перехода на следующий слайд; None не равно нулю |
| O6FIX652-07 | Устаревшие Click/Pos | **Исправлено:** внутренняя `PptEvent::Telemetry(seq)`; порядок определяется seq, а не номером слайда, поэтому переход 10→3 допустим, поздний Click 10 отбрасывается |
| O6FIX652-08 | Визуальная/физическая приёмка | **SKIP:** реальные клики/клавиши, PowerPoint, DPI, мониторы, физические Agent и длительная нагрузка — ручная проверка |
| O6FIX652-09 | Целевые проверки и Release | **877 PASS, 24 ignored, 0 FAIL** без полного прогона; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 527 808 байт**, SHA-256 `D90A9812B830534FA546D12994F91B1A8EA80DE619539D5A262206321348261F`, 2026-12-06 18:57:09 |

## FIX №6.5.3 — ложная потеря окна, Hidden, последовательные намерения и телеметрия

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX653-01 | BUG-810-39 — ложное «Окно оператора недоступно» | **Исправлено в коде:** COM-идентичность едина для Open/Ready/Visibility/WindowChanged/Pos/Restore/Close/Recover; `PPTFrameClass` от COM принимается без обязательного заголовка, title нужен только Win32-fallback. Ошибка Visibility больше не переводит рабочий runtime в Failed. Точная физическая причина не подтверждена — проверяется журналом следующего воспроизведения |
| O6FIX653-02 | BUG-810-40 — PowerPoint снова появляется после Hide | **Исправлено в коде:** Hidden — авторитетная политика; ограниченная сверка читает `IsWindowVisible` и вызывает Hide только при фактическом появлении окна, без ShowWindow каждый кадр и без глобального TopMost. Смена материала сохраняет Hidden; рабочая подпись успеха меняется только после `VisibilityConfirmed`. Физический GUI-smoke — SKIP |
| O6FIX653-03 | BUG-810-30.2 — небезопасный managed_hwnd fallback | **Исправлено:** сохранённый HWND не используется как доказательство при неудачном COM-запросе; fallback требует уникальное post-Run окно и, для оконного показа, имя документа. Неподтверждённая операция не воздействует на окно |
| O6FIX653-04 | Удаление сообщения из рабочего GUI | **Исправлено:** «Окно оператора недоступно» не выводится; внутренняя ошибка, журнал, диагностика и кнопка «Восстановить» сохранены. Новых панелей и модальных окон нет |
| O6FIX653-05 | BUG-810-41…43 — быстрые Next/Previous | **Исправлено:** `standalone_pending` (до 32), общий непродлеваемый timeout неизвестного ClickCount, сохранение шестого/седьмого нажатия, отсутствие дедупликации по позиции, сохранение timed-out `in_flight`, изоляция поздней ошибки. Последовательность вызовов проверена тестовым backend |
| O6FIX653-06 | BUG-810-44 — упорядочивание Pos/Click | **Исправлено:** `PptEvent::Telemetry` — атомарный снимок `{seq, slide, total, click_index, click_count}`; старые Pos/Click, дубликаты и события другого generation не меняют состояние. Protocol 4 не изменён |
| O6FIX653-07 | BUG-810-45 — нижняя панель Controller | **Исправлено:** `controller_status` используется во всех состояниях вкладки «Презентации»; старые `bottom_bar`/`preview_bar` в Controller не возвращаются, высота 36 и координаты кнопок сохранены |
| O6FIX653-08 | BUG-810-46 — очистка временных превью после shutdown | **Исправлено:** очистка только после подтверждённой остановки PreviewWorker и COM-освобождения; timeout и повторный `on_exit` не обходят отложенное решение; смена режима очищает только после Completed |
| O6FIX653-09 | BUG-810-47 — reparse points | **Исправлено:** проверяется `FILE_ATTRIBUTE_REPARSE_POINT` для сессионного каталога, принадлежащих приложению родителей и каждого элемента; junction/mount point/symlink не пересекаются, при подозрении очистка откладывается |
| O6FIX653-10 | BUG-810-48 — отмена видеоминиатюры | **Ограничение:** синхронный MF `ReadSample` не прерывается из другого потока. Один worker, latest intent, таймаут между вызовами, placeholder, учёт в ShutdownBarrier и отсутствие устаревшего результата реализованы; физическое зависание ОС остаётся ограничением |
| O6FIX653-11 | Целевые проверки и Release | **915 PASS, 25 ignored, 0 FAIL** по перечисленным модулям без полного прогона; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 543 680 байт**, SHA-256 `407CD44AB6490BC0389C44AFB141077C95D3A60FE296F41C06DCBBEEF2FB21F3`, 2026-12-06 19:42:38. Физическая приёмка FIX №6.1–6.5.2 и новых Hide/Show/лог-событий — SKIP |

### Оставшиеся задачи после FIX №6.5.3

Только они действительно остаются; FIX №6.5.3 их не реализует:

1. **FIX №6.6 (объём требует отдельного задания):** итоговая стабилизация
   `ShutdownBarrier` и синхронного/асинхронного выхода, включая поведение при
   подтверждённом timeout, без изменения текущей архитектуры в 6.5.3.
2. **FIX №6.6 или отдельный GUI-этап:** сохранение геометрии операторских окон
   и многомониторная приёмка; реальная визуальная проверка Hide/Show,
   DPI 125/150 %, длинных русских заголовков и документов только для чтения.
3. **Отдельный медиа-этап:** временная синхронизация видео и слайдов, seek для
   выравнивания, новые механизмы управления встроенными медиа PowerPoint;
   текущие абсолютные команды и ограничения сохраняются.
4. **Отдельный этап 6.8:** PPTX Merger; в 6.5.3 не начинался.
5. **Выполнено в Architecture v2, пакете №3:** доказанные старые preview-дубли
   в fixtures и невызываемый сетевой GUI удалены. Оставшийся legacy/test cleanup
   передан пакету №4; автоматически вне служебной области ничего не удаляется.
6. **Перспективно:** async Source Reader или иной безопасно отменяемый путь
   извлечения видеокадра, если физическая приёмка подтвердит необходимость;
   текущее ограничение честно зафиксировано.
7. **Физическая приёмка:** FIX №6.1–6.5.2 и новые сценарии 6.5.3 на реальных
   Agent, PowerPoint и планшетах; только после неё можно менять статус SKIP.

## FIX №6.5.4 — физически подтверждённые дефекты операторского показа

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX654-01 | BUG-810-39.1 — COM HWND недоступен | **Подтверждено журналом:** `HWND` через IDispatch возвращает «Член группы не найден», а прежний fallback не находил окно. Добавлена ограниченная инвентаризация окон процесса PowerPoint, сравнение pre-Run/post-Run, расширенная диагностика и выбор управляемого окна; COM-свойство больше не обязательно. Физическое подтверждение HWND — за владельцем |
| O6FIX654-02 | Резервный поиск и переиспользованный HWND | **Исправлено в коде:** `PPTFrameClass` с заголовком показа принимается и при существовавшем до Run HWND, если состояние изменилось; новый/изменившийся top-level `screenClass` — только резервный кандидат; preexisting неизменившийся/дочерний `screenClass`, чужой PID и равные кандидаты не принимаются |
| O6FIX654-03 | BUG-810-40.1 — Hide/Show | **Исправлено в коде:** подпись «Скрыть/Показать» только по подтверждённому фактическому состоянию; ошибка Hide не выдаёт окно за скрытое; pending-операция блокирует кнопку на время подтверждения; координаты/ширина не меняются |
| O6FIX654-04 | BUG-810-49 — повторные попытки | **Исправлено:** timeout незавершённой Visibility, backoff 400 мс…8 с, максимум 6 попыток, затем состояние неопределённости до явного действия/WindowChanged/Ready/нового поколения; runtime, позиция и очередь сохраняются, журнал не повторяет одинаковые ошибки бесконечно |
| O6FIX654-05 | BUG-810-50 — подложка оператора | **Исправлено в коде:** принадлежащие запущенному нами PowerPoint top-level `PPTFrameClass` скрываются после подтверждённого открытия/закрытия, кроме show HWND и его родителей. Чужой PowerPoint и `screenClass` не затрагиваются; Agent-сцена и Classic сохранены. Физическая визуальная проверка — SKIP |
| O6FIX654-06 | BUG-810-51 — Left/Right в PDF | **Исправлено в коде:** клавиши обрабатываются в активном дочернем PDF viewport через общий маршрут, обновляют страницу/счётчик/миниатюру/групповую цель; текстовый ввод и autorepeat не перехватываются. Реальный GUI-smoke — SKIP |
| O6FIX654-07 | BUG-810-52 — standalone видео | **Исправлено в коде:** локальный маршрут Start/Pause/Resume/Stop/Restart без Fleet, фиктивной группы и Participant; Start в Preparing сохраняется до Ready. Group-маршрут Agent и локальный runtime сохранён |
| O6FIX654-08 | BUG-810-53 — Space в видео | **Исправлено в коде:** WM_KEYDOWN Space из активного operator-видео окна передаётся в общий видеомаршрут; Ready→Start, Playing→Pause, Paused→Resume, Preparing→pending Start; autorepeat/up игнорируются, глобальных hooks нет. Физическая клавиатурная приёмка — SKIP |
| O6FIX654-09 | BUG-810-54 — сообщения standalone | **Исправлено:** закрытие standalone PDF/изображения/видео сообщает о завершении самостоятельного показа; фраза о продолжении группы остаётся только при реальной группе |
| O6FIX654-10 | Журналы тестов | **Исправлено локально:** unit-тесты пишут в `%TEMP%\presentator-tests`, рабочий журнал не смешивается; формат/ротация/путь приложения не изменены |
| O6FIX654-11 | Целевые проверки и Release | **923 PASS, 25 ignored, 0 FAIL** по перечисленным модулям; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 577 984 байт**, SHA-256 `FAC68DC3A72D8BD9764BCAA3D13D6C5C5B45038F6EE1FEB246C814653F62CFC6`, 2026-12-06 20:24:12. Физическая приёмка — SKIP |

### Оставшиеся задачи после FIX №6.5.4

1. Физическая приёмка новых сценариев: реальный HWND PowerPoint, Hide/Show,
   подложка, PDF-клавиши, standalone-видео и Space, Agent/группа.
2. FIX №6.6 (объём требует отдельного задания): итоговая стабилизация
   `ShutdownBarrier` и синхронного/асинхронного выхода.
3. Геометрия операторских окон и многомониторная приёмка.
4. Временная синхронизация видео/слайдов, seek и новые механизмы встроенных
   медиа PowerPoint.
5. PPTX Merger (этап 6.8) и пакет №11 — отдельные задачи.

## FIX №6.5.5 — HWND, перемотка видео и предварительная карта анимаций

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX655-01 | BUG-810-39.2 — class_len/title_len | **Исправлено:** отдельные длины UTF-16 буферов, проверка API, отсутствие NUL в классе/заголовке; тест с фактическим заголовком владельца и вложенным `[Нередактируемый]` |
| O6FIX655-02 | BUG-810-40.2 — подпись Hide/Show | **Исправлено:** подтверждённое фактическое состояние отделено от желаемого; ошибка автоматического Show не выдаёт видимое окно за скрытое, ошибка явного Hide оставляет «Скрыть»; timeout/backoff сохранены |
| O6FIX655-03 | BUG-810-55 — выбор по площади | **Исправлено:** площадь не используется; при нескольких кандидатах допустим только единственный видимый, иначе неопределённость и диагностика |
| O6FIX655-04 | BUG-810-50.1 — чужие окна | **Исправлено:** скрытие разрешено только через `open_operator`, только для пустых/служебных `PPTFrameClass`, не для документов, Agent, Classic и чужого PowerPoint |
| O6FIX655-05 | BUG-810-56 — Left/Right видео | **Исправлено в коде:** standalone ±10 с через существующий Video::seek, Controller и активное окно, Playing/Paused сохраняются; group Seek не добавлялся |
| O6FIX655-06 | BUG-810-58 — заимствование предпросмотра | **Исправлено:** только совпадающий проверенный путь/документ; другой материал и одинаковое имя из другого каталога отклоняются. Кэш предпросмотра v2 инвалидирует подозрительные записи, Raster/SharedCache/исходники сохранены |
| O6FIX655-07 | Карта анимаций при добавлении | **Выполнено в коде:** существующий XML-анализатор строит `slide_animations`, различает эффекты/шаги/триггеры/automatic, запускается при добавлении/изменении/загрузке, SHA вычисляется worker'ом при необходимости |
| O6FIX655-08 | Кэш карты анимаций | **Выполнено:** SHA-256 + версия схемы, память 64 и диск 64 в `cache\pptx-animations`, атомарная публикация; COM/HWND не хранятся; старые/изменённые файлы не переиспользуются |
| O6FIX655-09 | Предзагрузка ±3 | **Выполнено в коде:** XML-карта N−3…N+3, приоритет текущего/нового слайда, без GotoSlide и без открытия соседних документов; соседние COM-сведения не выдумываются |
| O6FIX655-10 | Преждевременный Next | **Исправлено в коде:** временный ClickCount=0 при ожидаемых XML-шагах сохраняет намерение и ждёт до 900 мс/новой телеметрии, затем фиксирует конфликт; без бесконечного ожидания и без абсолютного Goto вместо Next |
| O6FIX655-11 | Проверки/Release | **970 PASS, 26 ignored, 0 FAIL** по целевым модулям; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 550 848 байт**, SHA-256 `5A3C624038FA1D24D6BA938EB339E9D034CCC721D9DA4FF8A18F00D4AC4CC952`, 2026-12-06 22:01:57. Физическая приёмка — SKIP |

### Оставшиеся задачи после FIX №6.5.5

1. Физическая приёмка HWND/Hide/Show, подложки, видеоперемотки, PDF-клавиш,
   реальной карты анимаций и конфликтов XML/COM.
2. FIX №6.6 (объём требует отдельного задания): итоговая стабилизация
   `ShutdownBarrier` и синхронного/асинхронного выхода.
3. Геометрия операторских окон и многомониторная приёмка.
4. Временная синхронизация видео/слайдов, сетевой Seek, новые механизмы
   встроенных медиа PowerPoint.
5. PPTX Merger (этап 6.8) и пакет №11.

## FIX №6.5.6 — миниатюры при запуске, идентичность, курсор и COM-уточнение анимаций

Физическая приёмка FIX №6.5.5 владельцем: **11 PASS, 0 FAIL** в самостоятельном
операторском режиме (Hide/Show без мигания и подложки, Seek видео с сохранением
паузы, быстрые анимационные Next, обычные слайды, разные презентации, PDF).
Физическая приёмка Agent не проводилась.

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX656-01 | BUG-810-59 — миниатюры после запуска PPTX | **Исправлено в коде:** повторный `preview_select_item` сохраняет проверенный снимок/материал/текстуры; `rebind_document_for_active_show` меняет только поколение физического документа, а после закрытия показа возвращает собственный документ. Временная занятость COM не очищает готовые изображения |
| O6FIX656-02 | BUG-810-58.1 — единая идентичность | **Исправлено в коде:** заимствование активного COM-документа только по подтверждённому SHA-256, путь оригинала/снимка может различаться; без SHA отказ. SHA передаётся в `open/open_operator` и `PreviewOpen`; `doc_sha256` очищается вместе с документом. `analysis_for_path` сверяет fingerprint |
| O6FIX656-03 | GUI Hide/Show | **Исправлено:** фиолетовый `#7956B5` в обоих состояниях, фиксированные размер/координаты/ID; при недоступности — приглушённая кнопка без сдвига соседей |
| O6FIX656-04 | BUG-810-60 — курсор | **Исправлено в коде:** операторский PowerPoint `PointerType=4`, общая настройка скрытия его не меняет; Agent/Classic сохраняют свою политику; операторское видео уже использует отдельную ветку видимого курсора, PDF/изображения — egui без глобального ShowCursor |
| O6FIX656-05 | BUG-810-61 — паника HWND | **Исправлено:** `then_some(visible[0])` заменён безопасной проверкой среза; пустой список и несколько видимых окон не индексируются. Win32 fallback `PPTFrameClass` и защита чужих окон сохранены |
| O6FIX656-06 | BUG-810-57.1 — timeout анимаций | **Исправлено:** timeout конфликта больше не переходит на следующий слайд и не выдаёт ожидание за успех; текущий слайд сохраняется, автоматическое повторение прекращается, фиксируются `PPT_ANIMATION_METADATA_CONFLICT`/`PPT_NAV_CONFLICT_TIMEOUT` |
| O6FIX656-07 | Независимое COM-уточнение ±3 | **Выполнено в коде:** новый низкоприоритетный `AnimationMetadata` в существующем COM worker читает `MainSequence.Count`, `InteractiveSequences.Count`, `Timing.TriggerType/Duration`; без GotoSlide, второго worker и изменения позиции. XML/COM/runtime источники разделены |
| O6FIX656-08 | Native Agent | **Выполнено в коде:** карта по собственному проверенному SHA, фоновый XML-анализ без задержки передачи, COM-уточнение и диагностические конфликты; Raster COM-анализ не запускает. Физическая приёмка — SKIP |
| O6FIX656-09 | ShowCoordinator | **Выполнено в коде:** XML-оценка активного материала применяется только при неизвестном фактическом ClickCount и позволяет ровно следующий шаг; ChairmanAuthority, Native/Raster, reconnect/Restore и Protocol 4 не менялись |
| O6FIX656-10 | Проверки/Release | **824 PASS, 1 ignored, 0 FAIL** по целевым уникальным прогонам; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **81 959 424 байта**, SHA-256 `F0AB3644565F6B1936BC0E7D9F99852E5C30BD34B23A00458C495704DB8EAA25`, 2026-12-06 23:04:31. Полный `cargo test`, Clippy, audit, Vinteo и Fleet Lab не запускались; физическая приёмка миниатюр/курсора/HWND/COM — за владельцем |

### Оставшиеся задачи после FIX №6.5.6

1. Физическая проверка миниатюр до/после запуска, Hide/Show, курсора всех
   окон, HWND и реального COM-уточнения анимаций.
2. Физическая приёмка Native Agent, группы, председателя, reconnect/Restore,
   DPI и нескольких мониторов.
3. FIX №6.6 (объём требует отдельного задания): итоговая стабилизация
   `ShutdownBarrier` и синхронного/асинхронного выхода.
4. Геометрия операторских окон; временная синхронизация слайдов/видео;
   сетевой Seek; PPTX Merger.
5. Пакет №11 — только после отдельного согласования и инвентаризации.

## FIX №6.5.7 — предварительная подготовка материалов и стабильность операторского показа

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX657-01 | BUG-810-63 — SHA-256 содержимого | **Исправлено в коде:** удалён metadata-hash `local_material_identity`; `MaterialIdentityBook` использует асинхронный hash содержимого и fingerprint-проверку неизменности. Операторские runtime, preview, анализ PPTX и manifest используют единый SHA-256 |
| O6FIX657-02 | Предварительная подготовка | **Выполнено в коде:** очередь `ThumbnailPrep` готовит все слайды PPTX, страницы PDF, первый кадр видео и миниатюру изображения; один активный COM-документ, приоритет показа, пауза/отмена |
| O6FIX657-03 | Постоянный кэш | **Выполнено:** изображения в `preview-cache/v2`, manifest в `cache/thumbnails/v1/<sha>`, проверка полного набора файлов, продолжение частичной подготовки |
| O6FIX657-04 | Жизненный цикл | **Выполнено в коде:** удаление комплекта после последней ссылки, защита дубликатов/активного показа/workers, startup-reconcile только после успешного восстановления списка, профильная изоляция |
| O6FIX657-05 | Отсутствие дискового вытеснения | **Выполнено:** Controller использует `PreviewCache::open_unbounded`; RAM/GPU-лимиты сохранены, SharedCache/Raster не затронуты |
| O6FIX657-06 | Миниатюры без COM | **Выполнено:** `cache_only`/`select_material_with_total`; A→B→A и быстрое листание читают диск без PreviewOpen |
| O6FIX657-07 | BUG-810-62 — foreground | **Выполнено в коде:** подтверждение фактического foreground, minimized/visible/Z-order, одна ограниченная повторная попытка, отказ Windows не скрывает окно; Hide/Show сохранён |
| O6FIX657-08 | BUG-810-65 — маршрутизация AnimationMetadata | **Исправлено:** событие доставляется в `operator_runtime_on_animation_metadata` ровно один раз и планирует следующий слайд окна ±3; быстрая навигация не менялась |
| O6FIX657-09 | Индикация подготовки | **Выполнено:** компактный прогресс `12/19`/состояние в существующей строке материала, без изменения высоты и координат кнопок |
| O6FIX657-10 | Проверки/Release | **844 PASS, 1 ignored, 0 FAIL** по целевым уникальным прогонам; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **82 342 400 байт**, SHA-256 `D0C953145E5054CE9373EC422A0CCAAD1D6D60A65B4CA0E8EAADA8863FEA065E`, 2026-12-07 00:11:51. Полный `cargo test`, Clippy, audit, Vinteo и Fleet Lab не запускались; физическая приёмка — SKIP |
| O6FIX657-11 | Физическая приёмка владельца 07.12.2026 | **PASS:** подготовка видео/изображений, повторный запуск без лишнего экспорта, foreground PowerPoint, Hide/Show без мигания, анимации, сохранение миниатюр после закрытия, сохранение комплекта при дубликате. **FAIL:** миниатюры PPTX/PDF, после запуска PPTX, A→B→A, быстрое листание, подтверждение удаления. **SKIP:** остальные сценарии очистки и COM-предзагрузки; Agent не проверялся |

### Оставшиеся задачи после FIX №6.5.7

1. Повторно проверить после FIX №6.5.8 отображение готовых миниатюр PPTX/PDF,
   после запуска PPTX, A→B→A, быстрое листание и удаление комплектов.
2. Физическая проверка полной подготовки PPTX/PDF/видео/изображений,
   foreground, восстановления списка и нескольких экземпляров.
3. Проверка реального Office на очень больших презентациях, PDF 181 страницы,
   недостатка места и недоступного источника.
4. Физическая приёмка Native Agent, многомониторности и DPI.
5. FIX №6.6 — итоговая стабилизация `ShutdownBarrier` и выхода.

## FIX №6.5.8 — готовые cache-only миниатюры и надёжная очистка кэша

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX658-01 | BUG-810-66 — `document_not_open` | **Исправлено:** `on_decode`/`on_raster_verified` не требуют `PreviewDocument::Open` в `cache_only`; generation, request_id, ключ, SHA-256, слайд и `is_wanted` сохранены. Сквозные тесты PPTX/PDF доводят JPEG → Decode → GPU → `Ready` |
| O6FIX658-02 | BUG-810-67 — циклическое Decode | **Исправлено:** `Ready` не декодируется повторно; повреждённый JPEG удаляется, ключ остаётся `Queued`, существующая подготовка получает repair-запрос; лимиты 40 текстур/96 МиБ не менялись |
| O6FIX658-03 | BUG-810-68 — удаление комплекта | **Исправлено:** JPEG → проверка остатка → manifest/карта; частичное удаление сохраняет manifest и повторяется ограниченно; `REMOVED` означает завершённую очистку |
| O6FIX658-04 | BUG-810-69 — JPEG без manifest | **Исправлено:** startup-очистка после успешного восстановления списка, строгий разбор имени, защита активных/неизвестных SHA, reparse points и профилей; в тестах используется временный кэш |
| O6FIX658-05 | BUG-810-70 — карты анимаций | **Исправлено:** дисковый лимит 64 удалён; карта живёт по владельцу материала, RAM-лимит `MAX_CACHED_ANALYSES=64` сохранён; XML/COM/анимации не менялись |
| O6FIX658-06 | Standalone и workers | **Исправлено:** владельцами считаются группа, операторский runtime, pending open, список/дубликаты и подготовка; поздний PPTX-экспорт отменённого поколения удаляется, изображение публикует только активный tick |
| O6FIX658-07 | Проверки/Release | **511 PASS, 0 FAIL, 0 ignored** по целевым уникальным прогонам; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **82 387 456 байт**, SHA-256 `6A79595F4D0B6F1098B22B7A40EDD2E4279367415D48E9AE8CDE4B79DB87623D`, 2026-12-07 00:50:55. Полный `cargo test`, Clippy, audit, Vinteo и Fleet Lab не запускались |
| O6FIX658-08 | Физическая приёмка | **PENDING:** отображение PPTX/PDF, после запуска PPTX, A→B→A, быстрое листание, удаление/повторная очистка, реальные блокировки Office/антивирусом и Agent требуют проверки владельцем |
| O6FIX658-09 | Физические результаты 07.12.2026 | **PASS:** миниатюры PPTX/PDF, отображение, автопрокрутка, отсутствие цикла Decode и `document_not_open`. **FAIL:** зелёная рамка на первом слайде, периодический пропуск анимаций, после перезапуска та же презентация корректна |

## FIX №6.5.9 — стабилизация анализа анимаций и синхронизации позиции

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX659-01 | Ложное `animation_settled` | **Исправлено:** время/новая телеметрия больше не подтверждают состояние; нужны известные метаданные и COM-ноль либо фактический `ClickCount/ClickIndex > 0`; поздняя XML-карта сбрасывает подтверждение |
| O6FIX659-02 | Холодный кэш/неизвестные метаданные | **Исправлено:** `animation_metadata_known`; пока ни XML, ни COM не ответили, отсутствие шагов не угадывается; ограниченное ожидание и безопасный generation-checked `SlideShowView.Next` |
| O6FIX659-03 | Приоритет источников | **Исправлено:** кэшированная COM-карта приоритетнее XML при повторном входе; смена SHA очищает карту, prefetch и ожидания; поздние generation/request/slide отбрасываются |
| O6FIX659-04 | Очередь навигации | **Исправлено:** ожидание прекращает текущий проход, та же команда не извлекается повторно; закрытие очищает pending/wait/intent; fallback потребляет одно нажатие |
| O6FIX659-05 | Рамка и выбранный материал | **Исправлено:** цель ленты обновляется из фактической позиции только демонстрируемого SHA; B во время показа A не наследует слайд A; UI различает group/standalone/preview |
| O6FIX659-06 | Изоляция кэша | **Проверено:** тестовый путь `%TEMP%\presentator-tests\preview-cache`; отдельный тест; startup-очистка не трогает рабочий профиль |
| O6FIX659-07 | Проверки/Release | **1216 PASS, 18 ignored, 0 FAIL**; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **82 195 968 байт**, SHA-256 `0E9147FB6382B8B0652B3AD1566733C6986DB4030F6348175ECE026D43D09201`, 2026-12-07 01:34:16. Один первый прогон `fleet::` дал невоспроизводимый FAIL; повторный полный прогон 303 PASS/2 ignored |
| O6FIX659-08 | Физическая приёмка | **PENDING:** 10 холодных/10 тёплых запусков, циклы открытия/закрытия, быстрые Next/Previous, автоматические/пошаговые/триггерные анимации, реальный COM `NextChecked`, закрытие с ожидающей командой, PPTX/PDF-рамка, Agent/DPI/сеть |

## FIX №6.5.10 — критические риски последовательной навигации

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX6510-01 | NextChecked: канал ≠ выполнение | **Исправлено:** `Req::NextChecked` несёт request_id/expected_steps; COM worker присылает `NextCompleted`; нажатие снимается только по нему; ошибка/таймаут/поздний ответ не повторяют команду |
| O6FIX6510-02 | Последний слайд и временный ноль | **Исправлено кодом:** `next_step_decision` разрешает шаг при известных ожидаемых анимациях и временном 0/0, но удерживает Next при завершённых/неизвестных данных; защита от закрытия сохранена |
| O6FIX6510-03 | Частичный COM-анализ | **Исправлено:** `effects_read/total/unread/classification_complete`; частичный результат не подтверждает ноль, не перезаписывает полный COM/XML; отрицательный Count не превращается в 0 |
| O6FIX6510-04 | Приоритет источников | **Проверено:** полный COM → XML → runtime; частичный COM сохраняется только для диагностики; одна ограниченная попытка без цикла |
| O6FIX6510-05 | Очередь и телеметрия | **Исправлено:** новые нажатия сохраняются при ожидании, порядок соблюдается, после COM-ответа одно нажатие снимается; отсутствие прогресса останавливает серию; GUI не блокируется |
| O6FIX6510-06 | Тесты/Release | **1644 PASS, 47 ignored, 0 FAIL** полного `cargo test`; `slide_goto_and_actual_position_use_current_session` 20/20 PASS; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS. Release **82 212 352 байт**, SHA-256 `B2884A75103415D8DFB2770A87C0766FB77EFB2BD88AC0310B500DDD1E5C6F95`, 2026-12-07 08:24:29 |
| O6FIX6510-07 | Физическая приёмка | **PENDING:** анимации последнего слайда, быстрые Next/Previous, отсутствие случайного закрытия, реальный COM `NextCompleted`, PPTX/PDF, Agent/DPI/сеть; hook-тесты не заменяют PowerPoint |

## FIX №6.6 — итоговая комплексная стабилизация

Решение владельца: отдельный FIX №6.5.11 не выполняется; его замечания включены
сюда.

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX66-01 | Выполненный/заблокированный Next | **Исправлено:** `NextCompleted.executed`; hold не считается выполнением, не ждёт прогресса, не создаёт ложную ошибку, очищает зависшие Next; Previous/GoTo/Restore/Close сохраняются |
| O6FIX66-02 | ShutdownBarrier | **Аудит:** запрос/сигнал/ожидание/факт/timeout разделены, канал без ack не успех, позднее подтверждение учитывается, повторный shutdown идемпотентен; новых дефектов нет |
| O6FIX66-03 | Жизненный цикл материалов | **Аудит + регрессии:** закрытие в Preparing/Ready/Shown, ожидание NextCompleted, поздние события, generation/request_id, fallback очищается при закрытии |
| O6FIX66-04 | Геометрия окна оператора | **Реализовано:** `Config::operator_window`, outer-позиция + inner-размер, fallback при отсутствии монитора, отрицательные координаты, DPI-приближение, защита от окна за экраном |
| O6FIX66-05 | HWND/Hide/Show | **Аудит:** PID/класс/заголовок/уникальность/UTF-16/чужие окна/Visibility подтверждены; новых дефектов нет |
| O6FIX66-06 | Кэш и очистка | **Аудит:** manifest/владельцы/SHA/дубликаты/изоляция тестов сохранены; причина повторной подготовки не доказана, добавлен `MATERIAL_PREPARATION_QUEUED` |
| O6FIX66-07 | Видеоминиатюры | **Ограничение подтверждено:** синхронный MF `ReadSample` не отменяется; один worker/latest intent/placeholder/ShutdownBarrier сохранены |
| O6FIX66-08 | Recovery/Restore | **Аудит:** второй механизм не создавался; SHA/generation/session/group/slide/click/display mode/Fullscreen/monitor/TopMost проверяются |
| O6FIX66-09 | Controller/Agent | **Аудит:** Native/Raster/Chairman/группа/Reconnect/Restore/Close/Force Finish; локальный runtime не участник Fleet |
| O6FIX66-10 | Тесты/Release | **1647 PASS, 47 ignored, 0 FAIL**; `slide_goto_and_actual_position_use_current_session` 20/20 PASS; `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS; Clippy 123 существующих warning, 0 error; cargo-audit недоступен. Release **82 296 832 байт**, SHA-256 `9FE2956470AB8FAA7FB12CCC11AC83A8F15F39DBC5B144D5535520C8672AD64D`, 2026-12-08 08:35:05 |
| O6FIX66-11 | Физическая приёмка A–D | **PENDING:** единый сценарий `docs/testing/STAGE8_11_FIX6_ACCEPTANCE.md`; реальный PowerPoint, окна/DPI, длительная нагрузка и физические Agent не автоматизировались |

### Перенесено в backlog после FIX №6.6

1. Геометрия окна материала PDF/изображения и окон видео/PPTX — отдельная
   физическая проверка; в FIX №6.6 сохраняется только окно оператора.
2. Причина повторной подготовки всех миниатюр после запуска не доказана;
   требуется физический журнал `MATERIAL_PREPARATION_QUEUED`/`THUMBNAIL_*`.
3. Синхронный Media Foundation `ReadSample` остаётся неотменяемым; асинхронный
   Source Reader или управляемый процесс — только после подтверждённой
   физической проблемы.
4. Эффекты PowerPoint без изменения ClickIndex могут приостанавливать
   автоматическую серию после одного шага — ограничение безопасности.
5. Физическая приёмка групп A–D и реальные Agent.

## FIX №6.6.1 — групповой операторский режим и перемотка видео

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX661-01 | Миниатюры другого материала | **Исправлено:** выбор строки обновляет `preview_selected` при активной группе; manifest.total используется в `select_material_with_total`/cache_only; клик по B не отправляет слайд A |
| O6FIX661-02 | Фоновая подготовка | **Исправлено:** PPTX COM блокируется только активным локальным/операторским PowerPoint; PDF/video/image/manifest/XML/hash разрешены; задача ожидает `ppt_com_busy` и возобновляется |
| O6FIX661-03 | Групповая навигация | **Исправлено:** tick перепроверяет стабильное намерение через 600 мс без нового Pos; существующие SHA/generation/group/chairman/recipient проверки сохранены |
| O6FIX661-04 | Анимации/телеметрия | **Исправлено:** прогресс NextCompleted — только смена слайда/ClickIndex; новый seq/ClickCount не подтверждает эффект; XML/COM/последний слайд сохранены |
| O6FIX661-05 | Очередь Next/Previous | **Исправлено:** удаляются только leading Next до Previous; Next после Previous сохраняются; max 32 и executed/held сохранены |
| O6FIX661-06 | Журнал CACHE_HIT | **Исправлено:** повторный GUI update с тем же Arc/SHA не логируется |
| O6FIX661-07 | Групповая перемотка видео | **Реализовано:** `VideoControl::Seek(f64)`, capability `video_seek`, absolute target, проверка всех онлайн-участников, ползунок, сохранение Play/Pause/Mute; старый Agent получает отказ |
| O6FIX661-08 | Совместимость/тесты | **1656 PASS, 47 ignored, 0 FAIL**; unstable test 20/20; check/diff/scan PASS; Release **82 409 984 байт**, SHA-256 `71EB50EC654E512FBC076073911B4E1C2D8AF8CDEA01AA021D6218EF0A7B5B55`, 2026-12-08 12:22:35 |
| O6FIX661-09 | Физическая приёмка | **PENDING:** Controller + два Agent, активный операторский PowerPoint, A→B→C→A, два/несколько Agent, реальный Seek и точность ключевых кадров; журналы в рабочем окружении отсутствовали |

## FIX №6.6.2 — COM-подготовка и готовность группового Seek

| ID | Тема | Статус/ограничение |
|---|---|---|
| O6FIX662-01 | COM busy | **Исправлено:** `ppt_com_busy` учитывает ppt/material/pending_open/незавершённое closing и локальный session.show; standalone-позиция больше не критерий |
| O6FIX662-02 | Фоновая очередь | **Исправлено:** первая доступная задача обходит заблокированный PPTX; PDF/video/image выполняются; очередь не растёт, DEFERRED не повторяется |
| O6FIX662-03 | Приоритет основного показа | **Исправлено:** активная PPTX-подготовка сохраняет partial manifest и ставится в очередь перед Open |
| O6FIX662-04 | Готовность группы Seek | **Исправлено:** все выбранные онлайн-участники должны иметь capability, готовую фазу и совпадающий материал; иначе весь план отклоняется |
| O6FIX662-05 | Ползунок/подтверждение | **Исправлено:** pending target удерживается до позиционного подтверждения/4-с timeout; старая телеметрия не откатывает; отказ группы не двигает локальный плеер |
| O6FIX662-06 | Совместимость | Protocol 4, optional `video_seek`, старый Agent не получает Seek; Play/Pause/Mute сохраняются |
| O6FIX662-07 | Тесты/Release | **1659 PASS, 47 ignored, 0 FAIL** (первый прогон: flaky PDFium 1 FAIL, изолированно 5/5 и повторный полный PASS); unstable test 20/20; check/diff/scan PASS; Release **82 418 176 байт**, SHA-256 `B17D9D62E17AE492811803ED8D63627D9C84960E9E42B980E6FBC10902AD5E4B`, 2026-12-08 12:51:45 |
| O6FIX662-08 | Физическая приёмка | **PENDING:** Controller + два Agent, групповой PowerPoint + фоновая очередь, Seek при Preparing/ошибке/частичном выполнении, ползунок и ключевые кадры |

### Перенесено в backlog после FIX №6.6.2

1. Позиционное подтверждение Seek не является драйверным событием завершения;
   точность зависит от ключевых кадров.
2. Частичное сетевое выполнение после рассылки отражается статусами/журналами,
   но не откатывается распределённой транзакцией.
3. Физические журналы отсутствовали; сопоставление по show/operation/session.

### Перенесено в backlog после FIX №6.6.1

1. Точность сетевого Seek после ключевых кадров и поведение разных видеодвижков —
   физическая проверка.
2. Локальное видео оператора, если оно не открыто в момент группового Seek,
   получает позицию только при следующем открытии/существующем follow; отдельная
   постоянная синхронизация не добавлялась.
3. Физические журналы `operator.txt`, `agent1.txt`, `agent2.txt` отсутствовали в
   рабочем окружении; сопоставление по show/operation/session остаётся ручным.
4. Геометрия окна материала и Media Foundation ограничения — см. FIX №6.6.

### Оставшиеся задачи после FIX №6.5.10

1. Выполнить физическую приёмку последнего слайда и быстрых серий на реальном
   PowerPoint, включая эффекты без изменения ClickIndex.
2. Проверить реальный COM `NextCompleted`/`NextChecked` и закрытие с ожидающей
   командой; подтвердить отсутствие повторного Next.
3. Проверить частичный COM-анализ на презентации с недоступными эффектами.
4. FIX №6.6 выполнен как итоговая стабилизация; см. раздел выше.

### Оставшиеся задачи после FIX №6.5.9

1. Выполнить физический сценарий из отчёта на реальном PowerPoint; сравнить
   FIX №6.5.7/6.5.8/6.5.9 на одной презентации.
2. Проверить причину повторной подготовки материалов после запуска с журналом
   `THUMBNAIL_*`; код 6.5.8 политику manifest/владельцев не менял.
3. Проверить Fleet Native/Raster/Chairman/Restore на физических Agent.
4. FIX №6.6 — отдельным заданием.

## Пакет №11 — рефакторинг, архитектурное разделение и оптимизация Presentator

Согласованный предварительный объём (не выполнять в рамках FIX №6.5.6):

11.1. Инвентаризация исходников, файлов и зависимостей.

11.2. Очистка ненужных служебных файлов.

11.3. Удаление подтверждённого мёртвого кода.

11.4. Устранение дублирования кода.

11.5. Реорганизация документации.

11.6. Архитектурное разделение проекта.

11.7. Исследование альтернативных GUI-фреймворков.

11.8. Прототипирование нового интерфейса.

11.9. Миграция GUI только после отдельного одобрения владельца.

11.10. Профилирование CPU, RAM, GPU и сети.

11.11. Оптимизация выявленных узких мест.

11.12. Оптимизация размера Release EXE.

11.13. Проверка отсутствия регрессий.

### Перспективная архитектура

- общее кроссплатформенное ядро на Rust;
- независимые платформенные адаптеры;
- отделение GUI от прикладной логики;
- единая модель команд, событий и состояний;
- постепенный переход к Cargo Workspace только при обосновании аудитом.

Предполагаемые общие компоненты: Fleet Protocol, сеть, авторизация, передача
файлов, кэш, офлайн-пакеты, состояния, навигация, анализ PPTX,
Recovery/Restore, будущая временная синхронизация и диагностика.

Windows-специфические: PowerPoint COM, Win32, HWND, DPAPI, MFPlay, системные
окна/фокус, платформенные адаптеры медиадвижков.

Сохранить возможность Android Agent на Rust-ядре через UniFFI/JNI (GUI —
Kotlin/Jetpack Compose) и будущий Presentator Slide Engine на Rust с
исследованием wgpu. Не менять язык всего проекта и не переписывать архитектуру
одномоментно; единый Windows EXE с Classic/Controller/Agent должен остаться.

### Исследование GUI

Сравнить egui, Slint, Tauri, Qt/QML, Iced, WPF для Windows Controller и другие
обоснованные варианты по: удобству оператора, неподвижности основных кнопок,
компактности, списку 24 Agent, объёму материалов, вертикальным миниатюрам,
прокрутке/виртуализации, разделителям, DPI, нескольким мониторам, отдельным
окнам, RAM/CPU/GPU, размеру сборки, интеграции с Rust, лицензированию и
сопровождению. Подготовить сопоставимые прототипы; без существенного
преимущества сохранить egui. Миграция — только после выбора владельца.

Сохранить существующие перспективные записи: PSE, Android Agent, установщик,
самообновление, временную синхронизацию слайдов/видео, сетевую перемотку и
PPTX Merger. Пакет №11 не начинать в рамках FIX №6.5.6.

## Перспективное направление — Presentator Slide Engine (PSE)

Начало разработки — только после стабильного релиза Presentator и завершения
пакета №12. Не создавать модули, зависимости, экспериментальный код и новый
формат пакета в рамках текущих подэтапов.

Цель — собственная подсистема воспроизведения PPTX без обязательной установки
Microsoft Office на демонстрационных устройствах. Редактирование и создание
презентаций не требуются.

Предполагаемые возможности: слайды, текст и графика, появление/исчезновение,
перемещение/вращение/масштабирование, последовательности и задержки, переходы,
встроенные видео/аудио, гиперссылки, интерактивные триггеры, определение
времени эффектов, синхронизация между устройствами, локальное воспроизведение
из кэша, предварительная проверка совместимости.

Предпочтительная архитектура:

`PPTX → Presentator Compiler → подготовленный пакет → PSE Player`.

На этапе первоначальной компиляции допускается использование Microsoft
PowerPoint для точной подготовки графических слоёв. На устройствах
воспроизведения Office и COM не должны быть обязательными; в перспективе —
независимый компилятор PPTX. Пакет может содержать фон, графические слои,
временные последовательности, встроенные медиафайлы, интерактивные области и
сценарии переходов. Использовать существующий опыт анализа PPTX XML через
`quick-xml`.

Платформы: Windows, Android, перспективно Linux. PSE — третий опциональный
режим наряду с Native и Raster. Не удалять Native/Raster до достижения
необходимой совместимости и не выполнять молчаливую подмену неподдерживаемых
эффектов.

Предварительное исследование: 20–30 реальных конференционных презентаций и
сравнение визуального соответствия оригинальному PowerPoint. Разработку вести
в отдельном экспериментальном проекте или ветке. Предварительная сложность:
гибридный движок — 6/10; большинство практических презентаций — 8/10; полное
соответствие PowerPoint — 10/10.

### Перспективная политика выбора PSE (не реализуется сейчас)

- Рассмотреть нативное встраивание собственного движка в интерфейс
  Presentator с единым окном оператора и без обязательного COM.
- Выполнять предварительный анализ совместимости всей презентации до запуска,
  а не только отдельных слайдов.
- Автоматически выбирать PSE только при подтверждённой совместимости
  использованных возможностей.
- При несовместимости или неопределённости сохранять Native PowerPoint как
  безопасный путь; не выдавать частичную совместимость за полную.
- Не переключать движок автоматически посреди показа: смена PSE/Native
  допускается только явным решением до запуска или после завершения показа.
- Учитывать возможности целевых устройств: наличие Office/COM, производительность
  GPU/CPU, доступную память, кодеки встроенных медиа и ограничения ОС.
- На Android при несовместимости PSE предлагать Raster только после явного
  согласия владельца; молчаливая подмена эффектов запрещена.
- Сохранить существующие Native/Raster до подтверждения достаточной
  совместимости PSE и не менять формат `.presentatorpack` до отдельного
  согласования.

## Предложение для пакета №10 — установщик Presentator

Зафиксировать как предложение, не начинать разработку сейчас. Предпочтительный
инструмент — Inno Setup либо другой обоснованный установщик. Предполагаемые
возможности:

- выбор Controller/Agent/Classic при установке;
- создание ярлыков;
- проверка Visual C++ Redistributable;
- проверка доступности PowerPoint COM;
- размещение необходимых библиотек;
- настройка автозапуска по выбору пользователя;
- ограниченные правила брандмауэра только с согласия пользователя;
- сохранение настроек и кэша при обновлении/удалении;
- штатное удаление;
- совместимость с будущим самообновлением Agent;
- сохранение Portable-версии.

Отдельно учесть права доступа к установленному EXE при последующем
самообновлении Agent: обновление не должно требовать неожиданного повышения
прав и не должно ломать выбранный профиль/кэш.

Статус аппаратной приёмки: **PENDING**; 24 пункта — в
`testing/FLEET_STAGE4.md`.

Ручная приёмка этапа 3: 16 PASS, 0 FAIL, 9 SKIP. Пропущенные сценарии (обрыв и
повтор передачи, контролируемая ошибка/выборочный повтор, удаление большого
файла во время передачи, диагностические команды, закрытие Controller и смена
режима во время передачи) перенесены на физические устройства. SKIP не
считаются пройденными. Ранее зафиксированный долг по фокусу, TopMost, морганию
PowerPoint и многомониторным испытаниям сохраняется.

## 1. Настройки сети: сервер и клиент раздельно

**Проблема:** одно поле `port` используется и для подключения к чужому серверу,
и для собственного сервера. Когда компьютер работает сервером, непонятно, на
каком порту он слушает и какой у него IP; поле выглядит как «порт подключения».

**Что сделать:**

- Разделить настройки:
  - `Config::port` — порт **подключения к серверу** (клиент).
  - `Config::server_port` — порт, на котором **запускается свой сервер**.
  - Старый файл настроек: если `server_port` нет, взять `port` (миграция без
    потери привычного порта); списки `list_<порт>.json` и `audio_<порт>.json`
    читать по `server_port`.
- Вкладка «Сеть» — два явных блока:
  1. **«Этот компьютер — сервер»**: поле порта, «Запустить/Остановить сервер»,
     состояние и адрес вида `192.168.1.10:14999` (плюс `127.0.0.1`), число
     клиентов. Пока сервер запущен, порт менять нельзя — только после остановки.
  2. **«Подключение к серверу»**: сохранённые серверы, IP, порт, пароль,
     «Подключиться» — как сейчас, но без общего поля порта.
- Показывать **локальный IP**: основной адрес LAN (через UDP-сокет или
  `GetAdaptersAddresses`) и `127.0.0.1`; если несколько адаптеров — перечислить
  или показать основной с подсказкой. Порт — фактический, на котором запущен
  сервер; при ошибке занятости показать причину.
- Проверить: запуск на нестандартном порту, перезапуск, список `list_<порт>.json`,
  подключение второго компьютера по показанному IP:порту, поведение при занятом
  портом, миграцию старого `presentator_settings.json`.
- Тесты: `Config` с новым полем, путь списка от `server_port`, валидация
  1–65535, миграция старого файла, отображение адреса.

## 2. Глобальные правки (после пункта выше)

- TLS и/или challenge-response вместо пароля открытым текстом.
- Лимит размера загрузки, число соединений, задержка/лимит попыток входа.
- Проверка v3-сервера с клиентом 2.5.4 и переключения на резервный сервер.
- Дальнейшее разбиение `App`/модулей интерфейса по мере роста.

## Из ревизии 16.11.2026 (закрыто в 3.0.2)

- **Зомби-соединение клиента** — сделано в 3.0.2: молчание ответов > 10 с
  (после первого `Pong`) и зависшая отправка > 5 с разрывают соединение —
  `client_task`, тест `client_task_breaks_silent_connection_after_pongs_stop`.
- **Настройки писать атомарно** — сделано в 3.0.2: `save_cfg` пишет через
  `config::write_atomic` (временный файл + переименование, как у `save_list`),
  сбой посреди записи оставляет прежний файл целым; тест
  `config_write_atomic_replaces_file_and_keeps_old_one_on_failure`.

## Из ревизии 17.11.2026

- **Зомби-соединение на стороне сервера** — сделано в 3.0.3: `serve_client`
  закрывает соединение, молчащее дольше `SERVER_SILENCE` (30 с, включается
  после первого Ping — старые клиенты и загрузочные соединения не задеты);
  тест `loopback_server_breaks_silent_client_connection`.
- **Столкновение двух копий на одном tmp настроек** — сделано в 3.0.3:
  `config::tmp_path` добавляет в имя временного файла номер процесса.
- **PDFium распаковывать лениво** (кандидат): сейчас `Renderer::new` стартует
  pdfium-поток при запуске любой копии, включая клиентские окна, которым DLL не
  нужна (превью приходят JPEG с сервера). Ленивый старт при первом заказе
  PDF-страницы уберёт лишнюю распаковку/хеширование 6,9 МБ и лишний антивирусный
  повод. Переделка умеренная (готовность уже асинхронная) — делать после живой
  проверки, не перед мероприятием.
- **Rate-limit на `Hello`** (кандидат, рядом с п. 2): неверный пароль сейчас
  позволяет долбить сервер без задержки; пауза между попытками (например,
  нарастающая до 5 с на соединение) закрывает самое дешёвое из сетевых
  ограничений.

## FIX №6.6.4 — прямые Native-действия

- Физическая приёмка досрочного завершения анимации и визуального совпадения действий Native Agent/локального PowerPoint остаётся PENDING.
- Прямое действие из окна PowerPoint ограничено физическими Left/Right при подтверждённом фокусе; Space/клики/гиперссылки/триггеры используют fallback и могут отставать при эффекте без изменения ClickIndex.
- Старый Agent без `native_action`, равно как Raster-only группа, сохраняет
  слайдовый маршрут; полная синхронизация действий не обещается.
- Исполнительный путь выбирает COM SlideShowView.Next/Previous; эквивалентность физической стрелке проверяется владельцем, а не mock-тестом.
- p50/p95 задержки на физической сети не измерялись; в журналах есть точки запроса/отправки/исполнения и локальные elapsed.

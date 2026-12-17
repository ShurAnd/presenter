# Presentator — актуальное описание проекта

## FIX №14.4.7 · 18 декабря 2026

[Show Lifecycle Stability & Emergency Recovery](docs/architecture-v2/55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md)
делает повторный Start идемпотентным на frontend/Runtime/Agent, изолирует старый PSE lifecycle
и ограничивает Close честным Unconfirmed вместо бесконечного Closing. `force_reset_show` и
`force_reset_agent_show` работают через Application API 1 и capability-gated Protocol 4 с
отдельной приоритетной очередью и фактическим ACK фона. Auto-return после индивидуального Reset
подавлен только для текущего ShowId; явный Restore создаёт новый ShowId.

PSE background остаётся под fullscreen player. PreviewHost не отправляет одинаковые
UpdateRasterReadiness; command diagnostics содержит точный subtype. Реальные same-host
PSE/PDF/Image/Native/Raster/Video, Chairman revocation, offline Agent и Release smoke PASS,
включая ForceReset на двух Agent, Video Start/Pause/Resume/Seek/Stop и внутренний hyperlink.
Application API — 44 Debug и 42 Release scenarios. Оригинальные материалы, физические Agent,
DPI/звук и fault-injection Image — OWNER PENDING/NOT TESTED. Protocol 4 и Application API 1
сохранены. Штатная Release PASS; EXE 109423616 bytes, SHA-256
`3dcfbc62a288cc016c750159e9cfe35ce9f3bdd724ac8488fbb42c541bbcacd0`.

## Пакет №14.4.6 · 17 декабря 2026

[Fleet Stability, PSE Optimization, Navigation & Media Fixes](docs/architecture-v2/54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md)
удаляет восстановление активного показа предыдущего экземпляра Operator. `fleet_active_show`
не загружается и не записывается; профили, материалы мероприятия, TLS/trust/enrollment и текущий
reconnect/Restore сохранены. Start/Stop Fleet использует фактическое завершение transport,
повторный Start не создаёт второй сервер. Fleet reconcile и ShowRuntime/ShowService публикуют
revision только при реальных изменениях; ошибки команд получили тип, CommandId, Runtime identity
и исходную причину.

PPTX/PDF получили прямой ввод цифры + Enter через существующий absolute GoTo. PSE Open ждёт Closed
прежнего lease, получил bounded stale-identity recovery и фон до фактически готового кадра.
PPTX читается/хешируется одним проходом; metadata cache и выбранная metadata-only preparation
ограничены, полный скрытый player не создаётся. Autosave без пути и повторный PPTX rebind после
video thumbnail ошибки устранены; negative result кешируется. Fleet разрешает файл до 10 ГиБ
включительно, PSE сохраняет отдельный лимит 256 МиБ.

Оригинальный MPEG отсутствует на стенде; libmpv preview fallback **BLOCKED** и не включён.
Физические Agent, звук, multi-monitor/DPI и реальные большие передачи — **PENDING/NOT TESTED**.
Protocol 4 и Application API 1 сохранены. Штатная Release и OOXML/API/Agent probes PASS;
EXE 109245440 bytes, SHA-256
`75850ecb41118c01431576ba7bfdb514f8b200b940631283cef485acf6c1450a`.

## Пакет №14.4.5 · 17 декабря 2026

[PSE Agent & Engine Selection](docs/architecture-v2/53_PSE_AGENT_ENGINE_SELECTION.md)
подключает общий с Operator PSE к Agent как третий PPTX-режим рядом с Native/Raster. Agent
исполняет исходный SHA-checked PPTX из локального кэша в fullscreen Tauri/WebView2 без
PowerPoint/COM, Operator controls и с hidden cursor. Общие viewer/navigation/interactions/media
компоненты сохранены; lifecycle bridge проверяет material/show/session/generation и не освобождает
resource до Closed.

Agent preference и Operator forced Native/PSE/Raster применяются к следующему показу. Фактический
режим виден per Agent; forced ошибки явные, локальный профиль не перезаписывается. PSE получает
semantic Next/Previous/absolute target, automatic groups, hyperlink/trigger/media typed operations,
media readback и recovery через прежний Runtime/Coordinator/Fleet Protocol 4. PSE Chairman
сохраняет движок и проходит authority ACK; keyboard input на физическом Agent остаётся PENDING.

Часы Agent используют `HH:mm`; offscreen compatible bitmap + BitBlt и overlay-only frame reuse
устраняют мерцание без пересоздания окна/исходного кадра. Timer сохраняет секунды, Scene ACK ждёт
фактически нарисованный кадр. Адресные Rust/frontend checks, API 40 scenarios и реальные Debug
PSE/mixed/lifecycle/interactive/scene сценарии PASS. Физические устройства, звук, soak и
multi-monitor/DPI — OWNER PENDING. Protocol 4 и Application API 1 сохранены.
Штатная Release и PSE smoke без Vite PASS; EXE 107551744 bytes, SHA-256
`154164ac288484d5c5a3bbbcc0a70e1e2ce31615c4f5a62cd23519c90cf7acc0`.

## HOTFIX №14.4.4 · 17 декабря 2026

[Native Animation Dispatch Regression](docs/architecture-v2/52_NATIVE_ANIMATION_DISPATCH.md)
устраняет отмену последовательных NativeAction при ещё не изученном semantic→Native mapping.
Один guarded Next/Previous с актуальными identity/baseline guards и ACK изучает соответствие;
доказанная цель использует существующий GotoClickAbsolute. Временный ClickCount=0/None сохраняет
intent в bounded ожидании; известные stale baseline, Native last-click, Previous=0 и повторная
blind correction остаются запрещены. AnimationCompleted с доказанным ростом ClickIndex также
сохраняет mapping, same-click completion остаётся VisualPhaseUnknown.

66 адресных coordinator regressions и workspace check PASS. Оригинальная PPTX `b9462878…c585`
прошла реальный same-host Native+Raster PowerPoint сценарий на слайдах 5–7: все первые и
последующие OnClick, automatic completion и Previous подтверждены readback и визуальными кадрами;
stale-withheld отсутствует, Close PASS. Физическая приёмка владельца PENDING. Protocol 4 и
Application API 1 сохранены; остальные исправления №14.4.3 не отменены.
Штатная Release и Native smoke без Vite PASS; EXE 108229120 bytes, SHA-256
`d6b2ff1faad5d9cba272807d365baf3910dec83a3a289a7ac3ce86b8023bedfb`.

## FIX №14.4.3 · 17 декабря 2026

[Playback Consistency & Runtime Recovery](docs/architecture-v2/51_PLAYBACK_CONSISTENCY.md)
объединяет PPTX navigation вокруг accepted OOXML цели и доказанного per-Agent semantic→Native
mapping: применяется absolute `GotoClickAbsolute`, а не лишний relative Next. Previous между
слайдами использует initial phase на PSE и Native; приоритетная final фаза не подтверждена
реальным `GotoClick(-2)` (COM OK, ClickIndex=0/4). Automatic intermediate phase — LIMITED/UNKNOWN,
Sync сохраняет Operator/Chairman и не приравнивает Raster slide-only к animation sync.

PDF после Video/Opening получает авторитетную страницу через существующий PlaybackRuntime и
bounded absolute LocalStep. Быстрые переходы coalesced, stale renders получают terminal Cancelled,
Operator/Agent и progressive LARGE preview подтверждаются отдельно. OOXML Close после фактического
detach завершает совпадающий lease; pending Stage operations получают terminal, повторный Close
после Unconfirmed ограничен. Audio worker подтверждает завершение; `material_save_failed` остаётся
отдельной задачей backlog.

Video Stop сохраняет prepared показ, сбрасывает позицию/звук и показывает существующий static
thumbnail без бесконечного Preparing. Start/Pause/Resume/Restart и Close различны. Tauri Drop
разводит аудио в существующий плеер и материалы в презентации по действующим форматам, без
autoplay и смены вкладки. Agent Clock/Timer снова используют SceneService/Fleet с registry и
`show_enabled`; Background/material priority/CloseScene/reconnect сохранены.

Адресные regressions, frontend checks, Application API 40 scenarios, probes и Debug на исходных
PPTX/MP4/494-page PDF с локальным Native+Raster стендом PASS. Физическая приёмка владельца,
слышимый звук, Explorer Drop и arbitrary auto-phase PENDING. Same-host PDF→PPTX получил FAIL из-за
двух одинаковых `screenClass` HWND у одного PID; это не считается PASS. Protocol 4 и API 1 сохранены.
Штатная Release-сборка и адресный Release smoke PASS; EXE 109752320 bytes, SHA-256
`c9bd01571a8ca6ecaae9e964a99c3700b4c8735bbbc54b586e17085b6fa5b268`.

## FIX №14.4.2 · 16 декабря 2026

[Fleet Setup GUI & Playback Polish](docs/architecture-v2/50_FLEET_SETUP_AND_PLAYBACK_POLISH.md)
исправляет гонки быстрых Next/Previous и восстановление animation phase. Relative NativeAction не
исполняется с устаревшим baseline во время absolute recovery; initial completion разрешён только
при Native ClickIndex=0 и OOXML step=1, последующие completion требуют подтверждённый mapping.
Кнопка «Синхронизировать» под центральным превью использует существующий Restore/ACK lifecycle,
per-Agent dedup и absolute ClickIndex только при доказанном OOXML mapping; Raster получает slide only.
Agent Win32 stage скрывает курсор по `WM_SETCURSOR`, включая Idle и возврат к фону; настройки и
смена роли сохраняют обычный интерактивный курсор. Static video thumbnail больше не переворачивается:
`MF_MT_DEFAULT_STRIDE` трактуется по Media Foundation (positive top-down, negative bottom-up).
Tauri Fleet Setup содержит server/bind/advertised, локальные IPv4, enrollment .fleet/native clipboard,
приглашения, pending/trust и TLS replacement с rollback. Snapshot и журналы не содержат токены,
приватные ключи или individual credentials. Protocol 4 и Application API 1 сохранены.
56 coordinator regressions, video orientation regression, workspace/frontend/probes и real
Native+Raster runtime/resync PASS. Штатная Release и адресный Release smoke также PASS; EXE SHA-256
`bee840fbe72741547101b4d34beb76778bc27d9cb584ac4bc85979eff3935492`.
Физический импорт/подключение Agent, arbitrary auto-phase,
multi-monitor/DPI и повторная приёмка владельца — PENDING.

## FIX №14.4.1 · 16 декабря 2026

[Runtime Stability](docs/architecture-v2/49_RUNTIME_STABILITY.md) исправляет переход PPTX → standalone
MP4 и зависание Close: video исключён из PowerPoint Preview routing, а совпадающий pending OOXML
Close завершается после фактического `engine.close()`/`detach`. Close Preparing/Error, stale callback
guards и повторный Open подтверждены на оригинальном MP4 и Native+Raster Agent.

Automatic completion использует один guarded Native Next при активной OOXML группе и совпадающем
baseline slide. Previous при Native ClickIndex=0/None не выполняется; baseline/фактическое слайд-
расхождение получает один absolute recovery через существующий ACK lifecycle. Бесконечных
относительных коррекций нет. Исходный PPTX владельца прошёл Debug auto-chain/Previous/rapid и 53
выбранных unit regressions PASS. Штатная Release и адресные сценарии на оригинальных материалах
также PASS; EXE SHA-256 `94c2a25f101340be26150d20177d56d3ec9e6544cfe90196a5adb1114b691b69`.
Произвольная auto-phase остаётся UNKNOWN, повторная физическая приёмка владельца PENDING.
Protocol 4 и Application API 1 сохранены.

## Пакет №14.4 · 16 декабря 2026

[Комплексная интерактивная приёмка](docs/architecture-v2/48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md)
на предоставленном 15-слайдовом fixture подтверждает Debug R0–R5 с Native+Raster и отдельный
standalone R3 с media color phases; штатный Release и smoke R0–R5 PASS.
Исправлены animation phase Unknown без компенсирующего Next,
OOXML attach/identity/Close lifecycle, LastViewed Auto suppression, Chairman revocation и
per-Agent Native/Raster rejoin. Реализован group/scoped embedded mute с OOXML/Native readback;
физический звук устройств остаётся PENDING. Сложные Native triggers LIMITED, typed Chairman
trigger/media Unsupported, Raster static only. Protocol 4 и Application API 1 сохранены.
Evidence, Release smoke, ограничения и handoff №14.5 находятся в отчёте.

## Пакет №14.3 · 15 декабря 2026

[Embedded PPTX Video & Audio](docs/architecture-v2/47_PPTX_EMBEDDED_MEDIA.md) добавляет
MediaIdentity, анализ embedded relationships/timing и управление Auto/Click media через единый
Runtime/Coordinator/FIFO. OOXML Operator воспроизводит video/audio внутри области слайда,
поддерживает Play/Pause/Resume/Stop/Restart и cleanup без лишнего Next. Native Agent выполняет
`SlideShowView.Player(Shape.Id)` с фактическим readback и scoped managed-click fallback.
Standalone, Debug/Release Native+Raster Labs и Release color phases PASS; Raster static only,
Native Chairman media input Unsupported. Физический звук и per-device embedded mute не
подтверждены; streaming, clock/drift/playhead sync не заявляются. Отчёт фиксирует все четыре
fixtures владельца, Debug/Release Clean Close PASS, PENDING и handoff №14.4.

## FIX №14.2.1 · 15 декабря 2026

[Обновлённый отчёт о PPTX triggers](docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md)
подтверждает scoped Native Agent executor и один Native+Raster Fleet trigger. Executor временно
включает и проверяет PowerPoint `PointerType=4`, локально разрешает TriggerIdentity/Shape.Id и
публикует `visual_change=true` только после GDI target observation. Поддерживаются начальные Appear
reveal/hide groups с полностью видимыми objects; unexpected Next и неизвестный outcome не повторяются.
`native_trigger=true`, Native Chairman trigger input остаётся Unsupported. Explicit Chairman
Next/Previous, anti-echo, Close/revoke PASS после общей foreground preparation. COM Events не дали
trigger identity. Полный Trigger Chairman route с main-sequence dummy остаётся документированным
ограничением; Raster static only. Один Release Explicit Close завершился `local_close` timeout и
неподтверждённым освобождением OOXML player; Debug Close PASS, OOXML Close/Player здесь не изменялись.
Предоставленные trigger/hyperlink fixtures сохранены без изменений.

## Пакет №14.2 · 15 декабря 2026

[PPTX Triggers и интерактивные анимации](docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md)
добавляют TriggerIdentity, анализ `interactiveSeq`, реальные OOXML clicks, trusted lifecycle и
capability-gated ActivateTrigger поверх Protocol 4. Проверены independent triggers, reveal/hide,
multi-effect/restart, обычная навигация и hidden/covered guards. Production Native executor не
доказан и имеет `native_trigger=false`; Native Chairman trigger Unsupported, Shared trigger Lab
не завершён, Raster остаётся статическим. Полная групповая trigger sync не заявляется. Проверки,
метрики, ограничения и handoff №14.3 находятся в отчёте.

## Пакет №14.1 · 15 декабря 2026

[PPTX Hyperlinks и Interactive Regions](docs/architecture-v2/45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md)
добавляют реальные OOXML clicks с устойчивой Material/Slide/Shape/action identity, trusted
guards и существующую absolute синхронизацию Native/Raster. Поддержаны specific/First/Last/
Next/Previous/LastViewed и воспроизводимый corpus; LastViewed не подменяется Previous, NextSlide
не запускает semantic animation Next. Chairman Native hyperlink работает через accepted
observation без explicit mouse capability. External HTTP/HTTPS требуют подтверждения, остальные
внешние routes блокируются. Исправлены scoped Windows hotkey guards; static preview и Debug
lifecycle PASS. Старые Agent по решению владельца не тестируются; физические ограничения,
метрики и handoff №14.2 находятся в отчёте.

## Пакет №14.0 · 14 декабря 2026

[Fleet Interactive Control Extension](docs/architecture-v2/44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md)
добавляет typed explicit Next/Previous/GoToSlide поверх Protocol 4 с двусторонними
capabilities. Operator/Chairman используют единый Runtime/Coordinator и Controller ordering;
IntentId dedup, bounded ACK/rate queues и observation fallback сохранены. Native Chairman
перехватывает только navigation keys текущего slideshow до PowerPoint action. Реальные
alternating/animation/burst/concurrent, mixed-version и Native recovery Labs PASS; сложные
animation phases, отдельные физические устройства и pixel sync остаются PENDING.

## FIX №13.4.1 · 14 декабря 2026

[Shared Chairman correctness](docs/architecture-v2/43_SHARED_CHAIRMAN_CORRECTNESS.md)
исключает OOXML operations из duplicate/stale/deferred/rejected observations: Runtime получает
typed accepted outcome текущего Fleet handling. Correction использует существующий FIFO и не
создаёт второй intent/feedback. Поддержаны поочерёдные slides и доказанные same-slide animation
steps; на момент FIX одновременный ввод/coalescing были ограничены Protocol 4 до №14.0. Добавлены реальные Tauri-only
alternating/animation/recovery Labs, исправлен React static preview source. Production Drag & Drop
принят владельцем; automated Explorer runner — неблокирующий P2. Capability matrix и PENDING — в отчёте.

## Пакет №13.4 · 14 декабря 2026

[Shared Chairman Control](docs/architecture-v2/42_SHARED_CHAIRMAN_CONTROL.md)
сохраняет постоянное право Operator на навигацию и добавляет один назначенный Native Chairman.
Действия обоих источников проходят единый Runtime/Coordinator; Operator не отзывает назначение,
Chairman observation синхронизирует OOXML absolute correction без повторного пользовательского intent.
Сохранены AuthorityEpoch/ACK, bounded queues, recovery и Close priority. Static PPTX preview
автоматически готовит выбранный LARGE resource без показа/Fleet; Controller получил безопасную
стартовую геометрию и native Drag & Drop только через панель материалов. Исправлен Offline Skipped
projection. Проверки, screenshots, Protocol limitations и физические PENDING — в отчёте.

## Пакет №13.3 · 13 декабря 2026

[Reconnect, Restore и рабочие процессы оператора](docs/architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md)
используют существующий per-Agent recovery lifecycle и актуальный absolute slide без replay старых
relative actions. OOXML→Native восстанавливает material/slide, а неизвестную animation phase публикует
как Unknown/RequiresReconciliation. Исправлены dispatch baseline, единый timeout, skipped participants
и stale terminal projection. Test profiles учитывают дочерний suffix, LARGE resource автоматически
заменяет thumbnail, Controller поддерживает native Drag & Drop через существующий AddMaterials.
189 Coordinator regressions, 16 OOXML Host, Debug probes и реальный Native restart/RestoreDevice PASS;
same-host перекрытый Raster paint, физический Drag & Drop, два Native Agent и pixel visual sync PENDING.
Chairman authority — №13.4.

## Пакет №13.2 · 13 декабря 2026

[Быстрые команды и multi-Agent synchronization](docs/architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md)
используют bounded local FIFO 32 и независимые Native queues по 4 с одним in-flight на Agent.
Подтверждения коррелируются по AgentId/operation/session/show/group/material/epoch; медленный
Agent не блокирует оператора и других Agent. Out-of-order semantic outcomes применяются только
в FIFO, stale ACK не откатывает target. SlideChanged отменяет unsent relative actions и даёт
absolute GoToSlide после старого in-flight. OOXML step не присваивается Native ClickIndex,
AnimationCompleted не вызывает blind Next, same-click correction ограничена одной операцией.
API публикует current/last navigation, bounded history и per-Agent progress/Unknown/
RequiresReconciliation. 184 Coordinator regressions, реальный Native+Raster WSS Lab и Debug/Release
probes PASS; два физических Native Agent и pixel visual sync PENDING. Reconnect/restore —
№13.3, Chairman — №13.4.

## Назначение

Presentator — переносимое Windows-приложение для подготовки и показа материалов
на компьютере оператора и на управляемых устройствах. Оно объединяет рабочее
место оператора со встроенным проигрывателем, защищённую доставку материалов,
управление группой Agent и интеграцию с ВКС Vinteo.

Текущая версия — **3.2.0**, рабочая ветка — `v3.2`.
Приложение распространяется как один `presentator.exe`; Python и Node.js на
компьютере пользователя не требуются.

## Поддерживаемые материалы

| Тип | Расширения | Локально | Удалённо на Agent |
|---|---|---|---|
| PowerPoint | `pptx`, `ppsx` | Встроенный OOXML Player в Tauri | Native PowerPoint или подготовленные PNG (Raster) |
| PowerPoint (старый бинарный формат) | `ppt`, `pps` | Microsoft PowerPoint через COM (diagnostic/legacy route) | Native PowerPoint или подготовленные PNG (Raster) |
| PDF | `pdf` | PDFium или Hayro | PDFium/Hayro runtime |
| Изображения | `png`, `jpg`, `jpeg`, `bmp`, `gif`, `webp` | Есть | Есть; анимированные форматы — первый кадр |
| Видео | `mp4`, `m4v`, `mov`, `wmv`, `avi`, `mkv`, `mpg`, `mpeg`, `ts`, `m2ts`, `webm`, `3gp` | libmpv/MFPlay | libmpv/MFPlay, групповые команды и Seek |
| Аудио | `mp3`, `wav`, `flac`, `ogg`, `oga`, `opus`, `m4a`, `aac`, `wma`, `aif`, `aiff`, `mka` | Локальный плеер | Удалённый runtime не реализован |

Классификация и нейтральная позиция находятся в `crates/presentator-core/`;
прежний path `src/core/material.rs` сохранён как re-export.
Для OOXML доступны отображение слайдов, Next/Previous/GoTo, ранее проверенные
animation semantics, поддерживаемые внутренние hyperlinks/action buttons из пакета №14.1 и
shape-click triggers из №14.2. Trigger identity включает Material/Slide/Shape и sequence/group;
подтверждены reveal/hide, independent/multi-effect/restart и hidden/covered guards. Previous step
и сложные animation phases имеют ограничения. Внешние HTTP/HTTPS открываются только после явного
подтверждения на Controller; local/network/unsupported routes блокируются.
Production Native trigger executor поддерживает только guarded начальные Appear groups с
подтверждённым target visual change из FIX №14.2.1; Native Chairman trigger input остаётся
Unsupported. Полная произвольная групповая trigger sync не заявляется.
Embedded video/audio из №14.3 имеют Material/Slide/Shape/relationship identity. OOXML Operator
поддерживает Auto/Click, Play/Pause/Resume/Stop/Restart и cleanup в области слайда; Native Agent
использует подтверждённый PowerPoint Player и scoped managed-click fallback. Native Chairman
media input Unsupported. В №14.4 group/per-device mute проверен через фактический OOXML/Native
readback с capability guard. Подтверждена decoder/Player telemetry; физический звук устройств
и акустическая проверка mute остаются PENDING. Точной групповой синхронизации playhead и streaming нет.
Native PowerPoint на Agent сохраняет шаги анимаций и поддерживаемые встроенные медиа.
Raster передаёт только номер слайда и не имитирует анимации, triggers или embedded media playback.

## Режимы работы

### Controller

Основной режим содержит пять вкладок: «Презентации», «Плеер», «ВКС», «Агенты»,
«Настройки». Controller владеет списками материалов и аудио, локальными движками,
настройками, Fleet Controller и единственным `ShowCoordinator` активной группы.

Возможности Controller:

- добавление через file picker и перетаскивание из Проводника, упорядочивание,
  сохранение и восстановление списков материалов;
- встроенный показ PPTX/PDF/video/image в центральной области; старые `.ppt/.pps`
  через Native PowerPoint diagnostic route и прежние окна в explicit Legacy;
- локальный аудиоплеер;
- встроенное рабочее место оператора и отдельное окно для второго монитора;
- миниатюры, предпросмотр, PPTX XML-анализ и подготовка Raster;
- выбор Agent, запуск и закрытие одной управляемой группы;
- Next/Previous/GoTo, фактические позиции, Selective Sync и Restore;
- Native/Raster по каждому участнику и управляемая смена режима;
- Shared Chairman, Force Finish, восстановление мероприятия после аварии;
- групповое управление видео, Seek и индивидуальный Mute;
- фон, таймер и часы сцены Agent;
- экспорт и импорт `.presentatorpack`;
- подключение и управление ВКС Vinteo.

Controller не является демонстрационным участником Fleet. Внутренний standalone playback
используется при отсутствии удалённой группы, но не является отдельным пользовательским
режимом и не входит в число Agent.

### Agent

Agent подключается к Controller по Fleet WSS/TLS, получает материалы в локальный
кэш, проверяет SHA-256 и выполняет команды активной авторизованной сессии.
Поддерживаются Native PowerPoint, Raster PNG, PDF, изображения и видео.
Agent сохраняет сцену, подтверждает фактическое состояние и поддерживает reconnect,
локальный выход и последующий управляемый возврат.

### Classic

Classic — прежняя локальная функциональность внутри Controller, а не третий
режим процесса. Alias `--mode classic` читается как Controller. Старые
`--server`, `--connect`, `--net` и запуск старого сетевого server/client не
используются; штатный удалённый транспорт — только Fleet.

## Технологический стек

- Rust 2021, Cargo Workspace: корневой binary package и библиотеки
  `presentator-core`, `presentator-pptx`, `presentator-storage`,
  `presentator-diagnostics`, `presentator-vinteo`, `presentator-platform-windows`,
  `presentator-fleet`, `presentator-recovery`, `presentator-engine-api`,
  `presentator-materials`, `presentator-engines`, `presentator-application`,
  `presentator-api`; версия задана в `Cargo.toml`. Application API имеет
  самостоятельную frontend contract version 1.
- Tauri 2 + WebView2 — production Controller и Agent, встроенный frontend без
  Node/Vite в Release; eframe/egui — Legacy Controller/Agent и Classic по явному
  `--ui legacy`. Физическая сцена Agent использует Win32/GDI, PowerPoint COM и libmpv.
- Microsoft PowerPoint COM и Win32 — Native PowerPoint, HWND, фокус, мониторы.
- PDFium 7881 через `pdfium-render`; Hayro — альтернативный PDF renderer.
- libmpv и MFPlay — видео; Media Foundation — подготовка первого кадра.
- `image` — декодирование изображений; `zip` и `quick-xml` — PPTX/pack.
- Tokio, Tungstenite, rustls, HMAC/SHA-256 — Fleet и передача материалов.
- reqwest с native-tls/Schannel и DPAPI — Vinteo и защищённые настройки.
- Windows resources, встроенные PDFium/libmpv — одно-EXE развертывание.

PDFium и Hayro пересекаются намеренно. Fleet TLS и Vinteo native-tls обслуживают
разные требования доверия и не являются дублирующимися протоколами.

## Основная архитектура

### Процесс и жизненный цикл

`src/main.rs` — composition root и `App`; `src/bootstrap.rs` — CLI/инициализация,
`src/ui/shell.rs` — Legacy `AppShell`, смена Controller/Agent и `ShutdownBarrier`. В Legacy
режимы могут переключаться без повторного запуска EXE после подтверждённого
освобождения конфликтующих ресурсов. Tauri использует единый managed `ShellState`:
старая роль останавливается и подтверждает release, режим сохраняется, новая роль
запускается только затем и становится Running после React readiness. При Unconfirmed
новая роль не создаётся.
Timeout не считается подтверждением завершения worker или COM-документа.

В текущем legacy GUI часть прикладных событий применяется во время eframe update.
Это известное ограничение, а не целевой дизайн. Architecture v2 требует
независимый Application Runtime: GUI отправляет commands и получает snapshots/
events, но не владеет Fleet, COM, файлами или координатором.

`presentator-api` реализует стабильный Application API v1 поверх единственного
Runtime: пользовательские и trusted команды разделены, идентификаторы u64 передаются
строками, подписки имеют EventSeq/EventGap и bounded queues, snapshots/resources
не содержат секретов и platform handles. Диагностический вход —
`presentator.exe --application-api-probe`. Handoff:
`docs/architecture-v2/31_APPLICATION_API.md`.

Production Tauri 2 Controller (`--mode controller`) использует Application API и
единственный Controller Runtime; Agent (`--mode agent`) создаёт только независимый
Agent Runtime/API 1. Legacy Controller/Agent остаются доступны через `--ui legacy`.
Роль передаётся frontend из Rust; Controller components не загружаются в Agent.
Настройки обеих ролей используют Role Switch API 1: frontend передаёт только target role,
frontend session и RuntimeInstanceId. Старые subscriptions очищаются, неактивная роль
возвращает стабильную ошибку. Повторный обычный запуск открывает последнюю успешно
выбранную роль, явные CLI overrides сохранены.
Автоматическое участие Agent принадлежит Application Runtime: все online
authorized Agent с `show_enabled` входят в Start plan, ручное отключение точечно
исключает устройство и сохраняется в рабочей сессии. Windows execution host
(`StageHost`, `PreviewHost`) подключён к Controller composition: встроенный PDF/image/video
player, OOXML PPTX bridge, preview/thumbnails нового PPTX, image/video миниатюры и
RasterPreparation исполняются реальными existing components. StartShow без Agent
использует internal standalone playback, а не пустую группу или отдельный GUI mode. Agent PDF/Raster/Image выводятся
существующими worker через Win32/GDI `WM_PAINT`, PowerPoint и video сохраняют COM/
libmpv. Документы: `docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md`,
`32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`, `34_TAURI_AGENT_GUI.md` и
`35_TAURI_ROLE_SWITCH.md`.

### Показ и навигация

`ShowCoordinator` (`crates/presentator-application/src/show_coordinator.rs`) владеет:

- выбранными устройствами, активной группой и прежними `retired` runtime;
- желаемой целью и фактическими позициями участников;
- Native/Raster и переходами режима;
- председателем и его полномочиями;
- видеооперациями и подтверждениями;
- reconnect, recovery, Restore, Sync, Force Finish.

Навигация различает слайд и шаг анимации. Команды и события проверяются по
сессии, `show_id`, поколению и operation id; запоздалый ответ не меняет новую
цель. Новый runtime не заменяет старый до готовности материала и подтверждённого
освобождения конфликтующих ресурсов.

### PowerPoint и предпросмотр

`src/engines/powerpoint/mod.rs` содержит как действующий Native Agent/Classic, так и старый
операторский PowerPoint, общий COM/IDispatch, Win32-окна и headless-экспорт.
Эти части нельзя удалять одним блоком. Обычный production `.pptx/.ppsx` StartShow идёт
через `src/ui/tauri/ooxml.rs` и `frontend/src/players/ooxml/`; operator COM SlideShow
для них не создаётся. COM export/thumbnails/Raster и Native Agent сохранены.

`src/materials/preview.rs`, `preview_app.rs`, `material_prep.rs` и
`thumbnails.rs` отвечают за идентичность по SHA-256, очереди, безопасные
снимки, дисковый кэш, миниатюры, GPU-текстуры и отмену. Preview снимки создаются
в служебной сессионной области; чужие файлы и reparse points не перезаписываются.

### Fleet и данные

Fleet Protocol 4 использует JSON-сообщения ограниченного размера и бинарные
блоки для файлов. Пакет №14.0 добавляет optional capability-gated explicit
intents без изменения существующих message semantics; старые Agent остаются на
observation fallback. Пакет №14.2 добавляет optional ActivateTrigger и отдельные
`interactive_trigger`/`native_trigger`; FIX №14.2.1 объявляет scoped `native_trigger=true`, а
Native Chairman `interactive_trigger=false`. Физические old/mixed-version Labs по решению владельца
не проводятся, capability guards сохраняются.
Production-реализация находится в `crates/presentator-fleet/`,
а durable ActiveShowStore — в `crates/presentator-recovery/`; desktop сохраняет
composition, legacy UI и Lab. Доверие включает сертификат Controller, pinning,
отдельный HMAC-секрет Agent и приглашения. Передачи привязаны к `session_id` и
`transfer_id`, поддерживают отмену, параллелизм, ограничение скорости и докачку.

Кэш Agent находится в `%APPDATA%\presenter\profiles\<profile>\cache\` для именованного
профиля и содержит `objects/`, `incoming/`, `index.json`. Без `--profile`
используются прежние пути `%APPDATA%\presenter\...`. Готовые объекты проверяются
по SHA-256; частичные `.part` не считаются готовыми.

Форматы совместимости:

- Fleet Protocol — **4**;
- `.fleet` — **2**;
- `.presentatorpack` — **1**;
- конфигурации и durable recovery читают существующие поля, включая legacy.

### Vinteo

`crates/presentator-vinteo/` реализует HTTP-протокол ГТ2-1080, вызовы,
завершение, модели и worker; настройки используют Storage, а DPAPI находится в
`presentator-platform-windows`. GUI-форма остаётся в `src/vinteo/`. Прикладным владельцем
является `presentator_application::vinteo::VinteoService` в Application Runtime; GUI
читает `VinteoSnapshot` и отправляет `AppCommand::Vinteo`. Рабочий worker не
должен менять показ или Fleet state. Не выполнять команды на действующей
конференции без явного согласия владельца.

### Сцены показа

`presentator_application::scene::SceneService` владеет Background/Clock/Timer,
desired/confirmed `SceneState`, зафиксированным scope Agent, pending,
подтверждениями, reconnect и локальным таймером. GUI читает
`ApplicationSnapshot.scene`, отправляет `AppCommand::Scene`, а
`StageState.screen/timer` использует как adapter для существующего окна сцены.
Платформенные Win32/egui/GPU ресурсы и фоновая графика остаются вне SceneService.

## CLI, профили и лабораторный режим

Основные варианты:

```text
presentator.exe
presentator.exe --mode controller
presentator.exe --mode agent
presentator.exe --mode classic
presentator.exe --add <файл>
presentator.exe --profile <имя>
presentator.exe --lab [--lab-agents N] [--lab-port PORT] [--auto-connect]
presentator.exe --application-probe
presentator.exe --application-api-probe
presentator.exe --agent-production-probe
presentator.exe --agent-lifecycle-probe
presentator.exe --agent-stage-probe
presentator.exe --role-switch-probe
```

`--profile` изолирует настройки, Fleet, Vinteo, журнал и кэш. `--lab` явно
разрешает лабораторные функции; он не заменяет испытания физической сети.
Полный разбор аргументов: `src/bootstrap.rs` и `src/storage/profile.rs`.

## Сборка

Основная Release-сборка выполняется из полного репозитория Windows x64:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Результат — `target\release\presentator.exe`. Скрипт готовит PDFium и встраивает
его и libmpv. Подробности: `docs/design/SINGLE_EXE_BUILD.md`.
Сборка Release, полный тестовый прогон, Clippy и audit выполняются только на
согласованной контрольной точке, а не после каждого изменения.

## Architecture v2

### Текущий статус

- Пакет №13.2 технически реализован в проверенном объёме: bounded FIFO быстрых команд,
  независимый per-Agent tracking/backpressure, ordered semantic outcomes, SlideChanged
  boundary и ограниченная correction. OOXML step не используется как Native ClickIndex;
  current/last navigation и per-Agent Unknown/RequiresReconciliation доступны в API.
  Реальный Tauri OOXML + Native+Raster WSS Lab PASS; два физических Native Agent и полная
  визуальная эквивалентность PENDING. Документ и handoff №13.3:
  `docs/architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md`.
- Пакет №13.1 технически реализован в проверенном объёме: neutral NavigationOutcome,
  local-first OOXML→Native/Raster synchronization, один intent OperationId/EffectId,
  честные synchronization statuses и bounded Close/cancel fixes. Последняя активная
  animation group не меняет слайд при completion в реальных OOXML и Microsoft PowerPoint
  сценариях; automatic groups и natural-completion reverse case проверены. Физическая
  смешанная группа и полная визуальная эквивалентность PENDING. Документ и handoff №13.2:
  `docs/architecture-v2/39_PPTX_NAVIGATION_SEMANTICS.md`.
- Пакет №12 технически реализован в проверенном объёме: production OOXML Player
  встроен в центральную область, использует trusted resource/observation contracts,
  поддерживает Open/Close/Cancel, Next/Previous/GoTo, сохранённые animation semantics,
  standalone/group handoff и Release diagnostics. Полная синхронизация анимаций с Agent
  не выполнялась и назначена на №13; физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md`.
- Пакет №1 завершён и принят: текущая архитектура, инвентарь, тесты,
  зависимости, целевой Workspace/Application API, платформа и Roadmap.
- Пакет №2 завершён с ограничениями: проверены ChristopherVR/ooxml,
  Tauri 2, React, WebView2, offline assets и совместная сборка с egui.
- Пакет №2.1 и FIX №2.1.1 завершены. Исправления Next/Previous и автоматических
  анимаций прошли физическую проверку владельца в проверенных сценариях.
- Пакет №3 выполнил доказанную очистку старого сетевого GUI, Base64 helper и
  документации. Код приложения проверен `cargo check --all-targets`; полный
  набор тестов и функциональная приёмка не запускались.
- Пакет №4 реорганизовал тесты по функциональным модулям, параметризовал
  доказанные повторы и сохранил уникальные/native-регрессии. Автоматические
  тесты не запускались; компиляция всех targets проверена.
- Пакеты №5.1–5.5 перевели в `src/application/` восстановление мероприятия,
  его сроки, authoritative Fleet ingress, `AgentRegistry`, ShowRuntime,
  материалы и application-owned playback authority; появились
  команды/события/snapshot, независимый scheduler и `--application-probe`.
  Vinteo, Preview, часть операторских transport-команд и Fleet sync handle
  оставались GUI/platform-маршрутами.
- Пакет №5.6.1 перенёс прикладной lifecycle локального движка в
  `PlaybackRuntime`: open/close/замена материала, generation, pending open,
  handoff и retired. GUI открывает и закрывает движок только через
  `AppCommand::Playback` и `LocalOpen`/`LocalClose` effects.
- Пакет №5.6.2 стабилизировал этот lifecycle (terminal Close/Open,
  CloseCurrent suppression, ReopenCurrent, backpressure, stale LocalOpen),
  перевёл standalone Step/VideoControl в `PlaybackRuntime`, перенёс Audio
  playlist/policy в `application::audio` и объединил desired set материалов и
  аудио. ShutdownReport содержит playback/audio outcomes.
- Пакет №5.6.3 закрыл Close для не созданного/уже освобождённого ресурса,
  разделил промежуточные и terminal engine observations, подключил terminal
  completion LocalStep/PDF/Image/VideoControl, ограничил ожидание
  недоставленных Open/Close и разделил confirmed/unconfirmed в ShutdownReport.
  Политика коррекции локального движка публикуется в
  `PlaybackSnapshot.correction`. Fleet Sync handle, desired set,
  generation-aware hash/identity, transfer policy/retry и per-Agent readiness
  перенесены в `application::sync::SyncService`; GUI получает sender
  существующего worker'а и читает `ApplicationSnapshot.sync`. Fleet Protocol 4
  не менялся.
- Пакет №5.6.4 перенёс прикладные решения Preview/Raster/Offline:
  `PreviewService` владеет активным target, выбором строки, приоритетом и
  thumbnail plan; `RasterService` — active need, prepare/cancel, recovery и
  Selective Sync targets; `OfflineExportService` — планом, warnings, progress
  и terminal; независимый `OfflineImportService` обслуживает Agent на
  существующем SharedCache. Платформенные PreviewEngine/COM/PDFium/image
  decoder, PNG/JPEG export, TextureHandle/viewport и ZIP worker сохранены.
  Vinteo и оставшиеся службы — №5.6.5; блокеры:
  `docs/architecture-v2/21_REMAINING_SERVICES_SEPARATION.md`. Физическая
  приёмка — №5.7.
- Пакет №5.6.5 исправил Offline Export Pending/Cancel и late terminal states,
  Preview EngineGeneration, Raster Selective Sync targets/Cancel и Sync Start
  после неподтверждённой остановки.
- Пакет №5.6.5A перенёс Vinteo lifecycle в
  `application::vinteo::VinteoService` внутри Application Runtime. Сервис
  владеет worker handle/rx, generation, requested/diagnostic, pending и
  origin-aware unresolved, reconnect, favorites, credentials и shutdown.
  GUI `VinteoState` содержит форму, визуальные drafts и read-only snapshot;
  production GUI отправляет `AppCommand::Vinteo`. Пароли не попадают в
  snapshot/Debug/журнал.
- Пакет №5.6.5B перенёс сцены показа в
  `application::scene::SceneService`: desired/confirmed state, scope Agent,
  pending/unresolved, reconnect, локальный экран и таймер принадлежат
  Application Runtime. GUI читает `ApplicationSnapshot.scene` и отправляет
  `AppCommand::Scene`; `StageState.screen/timer` — adapter-проекция.
  `FleetEvent::SceneStatus`, Close → Scene и `SceneMaterialStarted`
  обрабатываются в Runtime.
- Пакет №5.7 завершён и физически принят владельцем на Controller и двух Agent.
  Отставание визуальной фазы анимации при быстрых Next отложено до №13.
  Приёмка: `docs/architecture-v2/23_PACKAGE5_ACCEPTANCE.md`; handoff:
  `24_PACKAGE5_AUDIT_AND_HANDOFF.md`.
- Пакет №6 технически завершён: модули сгруппированы по подсистемам, тесты и
  ресурсы сохранены, `main.rs` уменьшен механическим выделением bootstrap/shell.
  Прикладные владельцы, Protocol 4, форматы, CLI и один EXE не изменены.
  Debug/Release checks и probes PASS; Cargo Workspace не создавался. Структура,
  метрики, риски и предлагаемые границы crates:
  `docs/architecture-v2/25_MODULE_REORGANIZATION.md`.
- Пакет №7 создал Cargo Workspace из корневого desktop package и двух реальных
  libraries: `presentator-core` (material/navigation, AppMode, Timer) и
  `presentator-pptx` (XML analysis). Production использует единственные реализации
  через совместимые re-exports; общий Cargo.lock и один EXE сохранены. Protocol 4,
  форматы, CLI и application contracts не изменены. Границы, проверки и план №8:
  `docs/architecture-v2/26_CARGO_WORKSPACE.md`.
- Пакет №8.1 выделил реально используемые Storage, Diagnostics и Vinteo crates,
  а также компактный Windows adapter для локального времени, FileLock и DPAPI.
  Устранены зависимости Diagnostics/Vinteo от UI и Fleet от Vinteo credentials;
  `VinteoService` остаётся прикладным владельцем. Форматы и поведение сохранены.
  Workspace checks, два Debug probe, Release build/probe PASS; не-Windows check
  PENDING. Границы, метрики и handoff №8.2:
  `docs/architecture-v2/27_PLATFORM_FOUNDATIONS.md`.
- Пакет №8.2 выделил реально используемые `presentator-fleet` и
  `presentator-recovery`: Workspace содержит 9 members и 8 libraries. Fleet transport,
  Protocol 4, config/trust, Transfer/Cache/Sync/Offline и durable ActiveShowStore
  отделены от GUI/App/desktop profile и конкретных Windows API. SecretProtector,
  Agent capabilities, profile paths и filesystem safety имеют явные границы;
  слабый не-Windows CSPRNG удалён. Application Runtime и прикладные владельцы
  сохранены. Checks, два Debug probe, Release build/probe PASS; не-Windows check
  PENDING. Границы, метрики и handoff №8.3:
  `docs/architecture-v2/28_FLEET_AND_RECOVERY_BOUNDARIES.md`.
- Пакет №8.3 выделил `presentator-engine-api`, `presentator-materials` и
  `presentator-engines`: Workspace содержит 12 members и 11 libraries. Neutral
  engine/image/media contracts, cache/decode/snapshot/thumbnail components и
  PDFium/Hayro renderer отделены от egui; registry/display/PDFium закреплены за
  Windows adapter. COM/media workers, единственные application owners, форматы и
  один EXE сохранены. Checks, два Debug probe, Release build/probe PASS; neutral
  Linux checks PASS, Fleet/Vinteo non-Windows PENDING. Границы и handoff №8.4:
  `docs/architecture-v2/29_MATERIALS_AND_ENGINE_BOUNDARIES.md`.
- Пакет №8.4 выделил реально используемую `presentator-application`: Workspace
  содержит 13 members и 12 libraries. Application Runtime и все прикладные владельцы
  работают без egui App; AudioPort/factory, Clock/secrets и нейтральные lock/file
  safety передаются composition. Legacy/probe desktop части отделены, queue/ledger
  едины. Checks, два Debug probe и Release build/probe PASS; девять neutral Linux
  checks PASS, Application/Fleet/Vinteo non-Windows PENDING. Итог №8 и handoff №9:
  `docs/architecture-v2/30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md`.
- Пакет №9 создал реально используемую `presentator-api`: Workspace содержит 14
  members и 13 libraries. Application API v1 предоставляет typed commands/secret
  inputs, runtime-planned Start, единую навигацию, JS-safe identities, bounded
  correlation/cancellation, EventSeq/subscriptions/EventGap, stable snapshots/
  readiness, preview resources и trusted platform/lifecycle contracts. Два Debug
  Application probe, API probe 29/29, Release build/probes PASS; non-Windows API
  check PENDING по OpenSSL. Полный handoff №10:
  `docs/architecture-v2/31_APPLICATION_API.md`.
- Пакет №10 технически завершён в проверенном объёме: production Tauri 2 Controller
  shell использует тот же Application API и единственный Application Runtime,
  Agent остаётся на egui, оба режима и legacy fallback запускаются из одного EXE.
  Исправлены P0 API (effect backpressure, confirmed/unconfirmed shutdown, request
  sequence, nonblocking submission). Введена авторитетная политика участия:
  online authorized Agent с `show_enabled` автоматически входят в Start plan;
  ручное отключение точечно исключает Agent, сохраняется при reconnect/смене
  материала/RestoreAll и восстанавливается существующим recovery route.
  Preview bytes идут raw Tauri resource response. В №10 оставался блокер: локальный
  stage Controller (COM/HWND/PDF/video) в Tauri не hosted и возвращал явный
  Failed/Cancelled; фиктивный локальный показ не создавался. Release probes,
  Tauri shell probe, WebView2 check и UI scan PASS; физическая приёмка PENDING.
  Документ №10: `docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md` (обновлён №10.1).
- Пакет №10.1 закрыл исполнительные блокеры №10: один Windows StageHost владеет
  локальными PPTX/PDF/image/video effects, PreviewHost использует существующие
  PreviewEngine/PreviewWorker/PdfPreview/ThumbnailStore, готовит новый PPTX без кэша
  и тикает RasterPreparation. EffectHost направляет platform effects в StageHost;
  OfflineHost исполняет offline export через существующий ZIP worker, включая
  WaitingForRaster. Terminal Close приходит только после фактического освобождения. StartShow без
  Fleet/Agent использует существующий standalone PlaybackRuntime. Snapshot участия
  различает desired/actual/pending/confirmed/unconfirmed; observed slide не
  подменяется target; participation state ограничен. Frontend foundation содержит
  полные TypeScript DTO, client и SnapshotStore. Debug executor probe проверил image/
  PDF/video/PPTX stage, PPTX preview/thumbnails и Raster; Debug API probe — 39,
  Release — 37 сценариев. Ограничения: windowed operator stage без отдельной
  fullscreen/monitor policy, видео rejoin без playhead, PDF thumbnails по source
  fallback. Checks, Release build/probes, auto-close, legacy и Agent PASS;
  физическая приёмка PENDING. Handoff:
  `docs/architecture-v2/32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.
- Пакет №10.1.1 стабилизировал execution host по внешнему ревью: PDF/Image
  Close фактически скрывает окно и очищает кадр; PPTX/PDF target slide
  выполняется и подтверждается observed state, не target; PPTX Ready отделён от
  VisibilityConfirmed. Видео события привязаны к generation, LocalVideoControl
  проходит identity, Seek/Stop/Mute подтверждаются фактической телеметрией;
  `PlaybackDto.video` передаёт position/duration/playing/stopped/muted/seek.
  Terminal results не дублируются, Ledger фиксирует release. SnapshotStore стал
  единым источником состояния, защищён от поздних snapshot/EventGap гонок,
  освобождает Blob URL; добавлен `npm run selftest:store`. Executor probes
  проверяют visibility, observed slide, target 5, video telemetry и offline.
  Debug API probe — 39, Release — 37; Checks и Release PASS; физическая приёмка
  PENDING. Отчёт:
  `docs/architecture-v2/32B_TAURI_EXECUTION_HOST_STABILIZATION.md`.
- Пакет №10.1.2 подготовил Tauri к разработке GUI: production Release запускается
  без Vite/Node благодаря feature `custom-protocol` и встроенному `frontend/dist`;
  `--tauri-production-probe` подтверждает фактический mount React, первый Snapshot
  и IPC через `frontend_ready` (версия API, RuntimeInstanceId, revision,
  lifecycle). Поздний видео `Closed` освобождает retired resource и не блокирует
  следующий показ; preview loading устойчив к повторным Snapshot и освобождает
  Blob URL; PowerPoint Close проверяется по фактическому HWND; SnapshotStore
  восстанавливает потерянную подписку. Debug/Release probes, frontend
  typecheck/selftests/build, Release без Vite, legacy Controller/Agent PASS;
  физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/32C_TAURI_PRODUCTION_READINESS.md`.

- Пакет №11.4 убрал пользовательский локальный режим Tauri Controller. Центральная
  область воспроизводит PDF/Image/Video без Agent и отдельных top-level media windows;
  libmpv/MFPlay работает на дочерней native surface, кадры не передаются через IPC.
  Standalone→group сохраняет decoder через LocalRebind. Временный Native PPTX сохранён
  до №12; Legacy и Agent сохранены. Проверки и handoff:
  `docs/architecture-v2/36_EMBEDDED_OPERATOR_PLAYER.md`.

Действующий Roadmap: `docs/architecture-v2/11_ROADMAP.md`.
Результаты очистки: `docs/architecture-v2/15_CLEANUP_RESULTS.md`.
Реорганизация тестов: `docs/architecture-v2/16_TEST_REORGANIZATION.md`.
Граница GUI/application: `docs/architecture-v2/17_APPLICATION_SEPARATION.md`.

### Стратегические решения

1. Целевой Controller — Cargo Workspace, независимый Rust Application API,
   Tauri 2, React + TypeScript и WebView2.
2. OOXML подключается как TypeScript engine adapter, а не как обязательная
   зависимость Rust core.
3. Решение по текущему OOXML — **C: контролируемый пилот**. Немедленная замена
   операторского PowerPoint — **NO-GO**.
4. Microsoft PowerPoint остаётся Native-движком Agent и локальной демонстрации.
   Общий COM, preview и Raster сохраняются после будущей замены operator runtime.
5. egui/eframe сохраняется для Agent и Classic на переходный период.
6. Fleet Protocol 4, `.fleet` 2, pack v1, существующие конфигурации, кэш,
   докачка, CLI/lab и полезная функциональность сохраняются.
7. Сначала независимая прикладная логика и тесты, затем перенос модулей,
   Workspace, Application API, Tauri и новый GUI.

### OOXML-прототип

`prototypes/ooxml-controller/` — изолированный spike, не подключённый к
production Presentator или Fleet. Закреплены upstream commit
`f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`, исходники, локальные патчи,
vendored dist, locale bundle, lock-файлы и лицензии.

Проверены рендеринг, forward-анимации, триггеры, медиа, offline, Tauri/WebView2,
базовый step-level Previous и исправления последней/автоматически запущенной
анимации. Одно-EXE доказано по варианту B — повторными запусками одного EXE;
переключение двух GUI внутри одного процесса не доказано.

Подробности и ограничения:

- `docs/architecture-v2/13_OOXML_FEASIBILITY.md`;
- `docs/architecture-v2/14_OOXML_PLAYER_CONTROL.md`;
- `prototypes/ooxml-controller/README.md`.

## Проверки и приёмка

Полный `cargo test` временно отключён владельцем. Исторические числа тестов и
Release SHA из старых документов не являются результатами Architecture v2.
Для текущего кода в пакетах №3–4 выполнен только разрешённый статический/сборочный
комплекс; тесты, Clippy, audit, Fleet Lab, Vinteo smoke и Release не запускались.

Физическая приёмка отдельно обязательна для Native Agent, окон, мониторов, DPI,
видео и групповых сценариев. `cargo check`, unit test или отсутствие panic в GUI
не доказывают визуальную и аппаратную корректность.

Известные физически подтверждённые результаты и исторические испытания кратко
перечислены в `CHANGELOG.md`; исходные матрицы остаются в `docs/testing/`.

## Существенные ограничения

- Несколько физических Agent/планшетов, DPI 125/150 %, несколько мониторов и
  длительная нагрузка не считаются пройденными без отдельной приёмки.
- Полноэкранный PPTX/PDF/видео сохраняет риски первоначального фокуса; TopMost
  не гарантирует клавиатурный ввод.
- Независимые одновременные группы показа не реализованы.
- Удалённое аудио не реализовано; временная синхронизация видео между Agent нет.
- Синхронный Media Foundation `ReadSample` может зависнуть и не прерывается
  принудительно; worker учитывается в ShutdownBarrier.
- PDF/image подтверждаются нарисованной текстурой сцены без аппаратной гарантии
  отсутствия перекрытий.
- Для анимированных GIF/APNG/WebP удалённо показывается только первый кадр.
- Preview сохраняет относительные ссылки PowerPoint, но не фиксирует внешние
  абсолютные ресурсы. Постоянного watcher исходников нет.
- OOXML пока не заменяет production operator runtime: нет официального upstream
  in-container/step API, внутренние `hlinksldjump` и сложный CSS-backtrack
  остаются ограничениями. Отложенные задачи сохранены в результатах пакета №3.
- Технический долг и подтверждённые/предполагаемые проблемы разделены в
  `docs/backlog.md`; архитектурный риск не выдаётся за подтверждённый дефект.

## Документация

- `README.md` — запуск, сборка и краткий вход для пользователя.
- `AGENTS.md` — обязательные правила разработки и проверки.
- `CHANGELOG.md` — компактная история версий, этапов и решений.
- `docs/README.md` — индекс всей документации.
- `docs/architecture-v2/` — аудит, целевая архитектура, OOXML и Roadmap.
- `docs/design/FLEET_INTEGRATION.md` — архитектура Fleet.
- `docs/design/FLEET_SECURITY.md` — доверие, TLS и безопасность передачи.
- `docs/design/STAGE6_PROGRESS.md` — Native/Raster, анимации и медиа.
- `docs/design/STAGE7_PROGRESS.md` — recovery, GUI и аварийная устойчивость.
- `docs/design/STAGE8_PROGRESS.md` — окна, фокус, Restore и ограничения.
- `docs/design/STAGE7_IMG_PROGRESS.md` — подготовка и показ Raster.
- `docs/design/STAGE7_CHAIR_PROGRESS.md` — режим председателя.
- `docs/design/STAGE6_9_OFFLINE_PACK.md` — формат офлайн-пакетов.
- `docs/design/VINTEO_INTEGRATION.md` — архитектура Vinteo.
- `docs/testing/` — чек-листы и фактические результаты испытаний.
- `docs/history/`, `docs/releases/` — исторические отчёты и релизы.
- `docs/backlog.md` — открытый технический долг.

Подробная история не дублируется здесь. При противоречии актуальные требования
определяются текущим кодом, `AGENTS.md`, этим документом и Roadmap; старые
отчёты сохраняют контекст решения, но не описывают автоматически текущее состояние.

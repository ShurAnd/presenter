# AGENTS.md — правила разработки Presentator

Сначала прочитать этот файл, затем только относящиеся к заданию разделы
`PROJECT.md` и специализированных документов. Не читать весь проект без
необходимости. Проверять вложенные `AGENTS.md` при работе в подкаталогах.

## FIX №14.4.7 · 18 декабря 2026

Show Lifecycle Stability & Emergency Recovery. Повторный Start текущего материала является
идемпотентным no-op на frontend, Runtime и Agent, включая Preparing; GroupId, per-Agent ShowId,
позиция и PSE lease сохраняются. StartSelected с другим составом участников отклоняется.
Старый PSE timeout больше не меняет новый Image. Close получил 45-секундный bounded lifecycle
с честным Unconfirmed вместо бесконечного Closing.

Application API 1 получил `force_reset_show` и `force_reset_agent_show`; Protocol 4 сохранён
и получил capability-gated `PresentationCommand::ForceReset` с отдельной bounded очередью.
Accepted не является завершением: Agent подтверждает освобождение player и фактически
нарисованный фон. Индивидуальный Reset подавляет auto-return только текущего ShowId,
явный Restore создаёт новый ShowId, следующий материал восстанавливает обычное участие.
Chairman корректно отзывается, Fleet Server/connections/cache/trust/show_enabled сохраняются.

PSE background остаётся под fullscreen player. PreviewHost отправляет UpdateRasterReadiness
только по фактическим изменениям; command diagnostics содержит точный subtype. Реальные same-host
PSE/PDF/Image/Native/Raster/Video, Chairman revocation, offline Agent, Release API 42 и
ForceReset/Video/hyperlink smoke PASS. Оригинальные материалы, физические Agent/DPI/звук,
fault-injection Image и долгий soak — OWNER PENDING/NOT TESTED. Причины, измерения и handoff:
[55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md](docs/architecture-v2/55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md).
Штатная Release PASS; EXE 109423616 bytes, SHA-256
`3dcfbc62a288cc016c750159e9cfe35ce9f3bdd724ac8488fbb42c541bbcacd0`.

## Пакет №14.4.6 · 17 декабря 2026

Fleet Stability, PSE Optimization, Navigation & Media Fixes. Старый активный показ после
перезапуска Operator больше не загружается и не сохраняется; `fleet_active_show` не блокирует
Fleet и новый Runtime. Start/Stop Fleet проверяет фактический `finished` и не создаёт дубли
серверов. Dirty-only publication исправлены в Fleet reconcile и ShowRuntime/ShowService;
idle revision стабилен после начальной публикации. Command diagnostics содержит тип, CommandId,
Runtime identity и фактическую причину без секретов.

PPTX/PDF поддерживают цифры + Enter через существующий absolute GoTo. PSE Open ждёт Closed
прежнего lease, bounded stale recovery восстанавливает актуальный ShowId; фон виден до первого
готового кадра и возвращается при Close/Error. Resource читается и хешируется одним проходом,
metadata cache ограничен 8, выбранный PPTX получает только metadata prewarm без player.
Autosave без пути и post-video PPTX rebind циклы устранены, negative thumbnail cache ограничен.
Fleet MAX_FILE_BYTES = 10 ГиБ включительно; PSE остаётся ограничен 256 МиБ на PPTX.
Оригинальный MPEG и физические Agent OWNER PENDING; libmpv preview fallback BLOCKED,
поэтому он не включён. Protocol 4 и API 1 сохранены. Причины, проверки и handoff:
[54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md](docs/architecture-v2/54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md).
Штатная Release и OOXML/API/Agent probes PASS; EXE 109245440 bytes, SHA-256
`75850ecb41118c01431576ba7bfdb514f8b200b940631283cef485acf6c1450a`.

## Пакет №14.4.5 · 17 декабря 2026

PSE Agent & Engine Selection. Agent получил Native/PSE/Raster через общий с Operator OOXML
Player и pinned viewer, без второго renderer/Runtime/Coordinator. `PseBridge` связывает локальный
SHA-checked cache, bounded operations, typed navigation/trigger/media и semantic ACK. Agent
preference сохраняется; Operator forced mode имеет приоритет только для нового показа и не меняет
профиль Agent. Capability/readiness errors явные, скрытого fallback нет. Protocol 4 и API 1 сохранены.

Адресные regressions, API/probes и реальные Debug PSE/mixed/lifecycle/hyperlink/trigger/media
scenes PASS; Close/reopen, PPTX→PDF→Video→PPTX и recovery проверены. Часы Agent используют HH:mm,
offscreen WM_PAINT устраняет мерцание, Timer сохраняет секунды. Физические планшеты/звук и
PSE Chairman keyboard input — OWNER PENDING; same-host результаты не являются физической приёмкой.
Причины, ресурсы и evidence: [53_PSE_AGENT_ENGINE_SELECTION.md](docs/architecture-v2/53_PSE_AGENT_ENGINE_SELECTION.md).
Штатная Release и PSE smoke без Vite PASS; EXE 107551744 bytes, SHA-256
`154164ac288484d5c5a3bbbcc0a70e1e2ce31615c4f5a62cd23519c90cf7acc0`.

## HOTFIX №14.4.4 · 17 декабря 2026

Native Animation Dispatch Regression. Unknown semantic mapping больше не отменяет обычный
NativeAction: один guarded Next/Previous при актуальных identity/slide/baseline и existing
per-Agent pending/inflight изучает mapping через AnimationStepObserved/remember_semantic_click.
Доказанный target использует существующий GotoClickAbsolute. Временный ClickCount=0/None
сохраняет intent в bounded ожидании; известный stale baseline, Native last-click, Previous=0,
лишний completion Next и повторная blind correction запрещены. Диагностика различает
before/expected click и причины отказа. Initial-phase Previous между слайдами сохранён.

66 адресных coordinator regressions и workspace checks PASS. Оригинальная PPTX
`b9462878…c585` прошла реальный same-host Native+Raster PowerPoint на слайдах 5–7:
первый/последующие OnClick, automatic completion, Previous и визуальные кадры PASS;
физическая приёмка владельца PENDING. PDF/Video/Audio/Scene/Fleet Setup/TLS/cursor не
изменены. Protocol 4 и API 1 сохранены. Причина, evidence и handoff:
[52_NATIVE_ANIMATION_DISPATCH.md](docs/architecture-v2/52_NATIVE_ANIMATION_DISPATCH.md).
Штатная Release-сборка и тот же Native animation smoke без Vite PASS; EXE 108229120 bytes,
SHA-256 `d6b2ff1faad5d9cba272807d365baf3910dec83a3a289a7ac3ce86b8023bedfb`.

## FIX №14.4.3 · 17 декабря 2026

Playback Consistency & Runtime Recovery. PPTX Next/Previous используют целевое accepted OOXML
состояние: доказанный per-Agent semantic→Native ClickIndex mapping исполняется через существующий
absolute `GotoClickAbsolute`; `AnimationCompleted` без соответствующей цели не запускает следующий
Native effect. Межслайдовый Previous открывает initial phase на обоих движках: реальный
`GotoClick(-2)` дал COM OK, но `ClickIndex=0/4`, поэтому выбран согласованный резервный вариант.
Неизвестная automatic phase остаётся LIMITED/UNKNOWN с ручной Sync, без blind correction.

PDF Opening→Active сохраняет авторитетную цель через один identity-bound absolute LocalStep;
быстрые переходы coalesced по `want_page`, stale renders отменяются. OOXML Close учитывает
фактический viewer.detach в обоих порядках; Stage terminal-отменяет pending operations, явный
повторный Close ограниченно повторяет Unconfirmed той же generation. Audio worker подтверждает
освобождение. Video Stop сохраняет prepared показ и переключает Operator на статический первый
кадр с правильной ориентацией. Tauri Drop разделяет audio/material через существующие AudioService
и MaterialService без autoplay/дублей; Agent Clock/Timer используют существующий SceneService,
registry и participation policy.

Адресные Rust/frontend regressions, Application API 40 сценариев, Stage/executor и реальные
Native+Raster исходные PPTX/MP4/494-page PDF Debug PASS. Физические Agent, звук, Explorer Drop,
произвольная auto-phase — PENDING; same-host два одинаковых `screenClass` HWND дали отдельный
FAIL по identity, который не выдаётся за PASS. Отдельный Chairman media assertion сохранён в
backlog. Protocol 4 и API 1 сохранены. Первопричины, проверки, ресурсы и handoff:
[51_PLAYBACK_CONSISTENCY.md](docs/architecture-v2/51_PLAYBACK_CONSISTENCY.md).
Штатная Release-сборка и адресный Release smoke PASS; EXE 109752320 bytes, SHA-256
`c9bd01571a8ca6ecaae9e964a99c3700b4c8735bbbc54b586e17085b6fa5b268`.

## FIX №14.4.2 · 16 декабря 2026

Fleet Setup GUI & Playback Polish. Быстрые Next/Previous больше не исполняют relative NativeAction
с устаревшим baseline во время absolute recovery. Подтверждённые OOXML semantic step → Native
ClickIndex mappings используются для absolute phase recovery; initial completion допускается только
при Native ClickIndex=0 и OOXML step=1. Кнопка «Синхронизировать» под центральным превью использует
тот же Restore/ACK lifecycle, per-Agent dedup и честные Restored/AlreadyHealthy/LIMITED/UNKNOWN.
Agent Win32 stage скрывает курсор по `WM_SETCURSOR` во всех неинтерактивных состояниях без
ShowCursor/global counter. Static video thumbnail исправлен по фактическому `MF_MT_DEFAULT_STRIDE`.
Tauri Fleet Setup поддерживает server/bind/advertised, enrollment file/native clipboard, invitations,
pending/trust и безопасную замену сертификата без секретов в snapshots. Protocol 4 и API 1 сохранены.
56 coordinator regressions, video orientation regression, probes и real Native+Raster runtime/resync
PASS; физический импорт/подключение Agent, pixel auto-phase и повторная приёмка владельца PENDING.
Первопричины, проверки, Release/evidence и handoff:
[50_FLEET_SETUP_AND_PLAYBACK_POLISH.md](docs/architecture-v2/50_FLEET_SETUP_AND_PLAYBACK_POLISH.md).
Штатная Release-сборка PASS; EXE 108033536 bytes, SHA-256
`bee840fbe72741547101b4d34beb76778bc27d9cb584ac4bc85979eff3935492`.

## FIX №14.4.1 · 16 декабря 2026

Standalone MP4 больше не направляется в PowerPoint PreviewOpen. OOXML `detach` после фактического
`engine.close()` завершает только совпадающий pending Close, сохраняя lease при обычном reload.
Close Preparing/Error, stale callback rejection и повторный Open проверены на оригинальном MP4 и
Native+Raster Agent. Automatic completion использует один guarded Native Next при активной OOXML
группе и совпадающем baseline slide; Previous при ClickIndex=0/None удерживается, а baseline/
фактическое расхождение получает один absolute recovery. Исходный PPTX прошёл Debug auto-chain/
Previous/rapid и 53 выбранных unit regressions PASS. Произвольная auto-phase остаётся UNKNOWN,
повторная физическая приёмка владельца PENDING. Первопричины, Release/evidence и handoff:
[49_RUNTIME_STABILITY.md](docs/architecture-v2/49_RUNTIME_STABILITY.md). Protocol 4 и API 1 сохранены.
Штатная Release-сборка и адресные video/auto-chain/Previous/rapid сценарии на оригинальных
материалах PASS; EXE 107784192 bytes, SHA-256
`94c2a25f101340be26150d20177d56d3ec9e6544cfe90196a5adb1114b691b69`.

## Пакет №14.4 · 16 декабря 2026

Единый комплект `review_packages/package144_input/` проверен на реальном PowerPoint и текущем
Debug Native+Raster: R0–R5 PASS, standalone R3 с красной/зелёной/синей фазами PASS;
штатный Release и сокращённый R0–R5 smoke также PASS.
Исправлены Unknown phase без корректирующего Next, trigger identity после scoped participation,
LastViewed Auto suppression, bounded OOXML attach, Chairman revocation/capture, сохранение
Native/Raster режима и terminal Close по authority выданной operation. Group/per-device embedded
mute использует `HTMLMediaElement.muted`/Native `MediaFormat.Muted` с readback и capability;
Windows endpoint не глушится. Raster static only, сложные Native triggers LIMITED, typed Chairman
trigger/media Unsupported. Физические устройства, multi-monitor/DPI, pixel sync, soak и звук —
PENDING №14.5. Раздельная матрица, исправления, evidence и handoff:
[48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md](docs/architecture-v2/48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md).
Оригиналы fixture и `reference/Clean Navigation` не изменять; координаты получать из JSON и
актуального DOM/slide transform с foreground/HWND/PID/DPI guards. Protocol 4 и API 1 сохранены.

## Пакет №14.3 · 15 декабря 2026

Embedded PPTX video/audio используют MediaIdentity (Material SHA-256, persistent slide id,
Shape.Id, relationship/action) и существующие Runtime/Coordinator/FIFO, trusted OOXML Host,
Protocol 4 MediaControl и capability `embedded_media`. OOXML Operator воспроизводит media в
области слайда с Auto/Click, Play/Pause/Resume/Stop/Restart и cleanup; click не вызывает Next.
Native Agent использует `SlideShowView.Player(Shape.Id)` со State/position readback и scoped
managed-click fallback с PointerType=4/readback/restore. Standalone OOXML и реальные Debug
Native+Raster Labs PASS, включая forced fallback; Release OOXML media/color phases,
Native+Raster Fleet и Clean Close также PASS. Raster static only, Native Chairman media input
Unsupported. Физический звук не подтверждён (только decoder/Player telemetry); per-device
embedded mute, streaming, clock/drift/playhead sync не заявляются. Адресные Debug/Release Close
на Clean fixture PASS; исходный единичный Release FAIL не воспроизвёлся, его первопричина
остаётся в техническом долге. Проверки, fixtures, capability matrix, PENDING и handoff №14.4:
[47_PPTX_EMBEDDED_MEDIA.md](docs/architecture-v2/47_PPTX_EMBEDDED_MEDIA.md).
Четыре постоянных комплекта находятся в `review_packages/package143_input/` (media/Clean) и
`review_packages/package1421_input/` (trigger, `hyperlinks/`); оригиналы не изменять.

## FIX №14.2.1 · 15 декабря 2026

Native Agent получил scoped trigger executor на существующем COM Host: локальная TriggerIdentity/
SHA resolution, managed HWND/PID/foreground/cursor guards и GDI target observation. До click
`PointerType=4` обязателен и читается обратно; скрытый `PointerType=3` подтверждён как причина
ordinary Next на корректном fixture. Поддерживаются только начальная группа Appear reveal/hide
с видимыми top-level objects и измеримым target change; `native_trigger=true`, Native Chairman
`interactive_trigger=false`. Rust standalone A/B и реальный Native+Raster Fleet PASS. Общая
foreground preparation исправила Explicit readiness; Next/Previous/anti-echo/Close/revoke PASS.
COM Events не дали Chairman trigger identity и остаются Unsupported. Полный Trigger Chairman
probe ограничен main-sequence dummy. Проверки, fixtures, PENDING и handoff №14.3:
[46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md](docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md).
Предоставленные trigger/hyperlink kits находятся в `review_packages/package1421_input/` и
`.../hyperlinks/`; оригиналы не изменять, координаты брать из JSON и актуальной slide geometry.

## Пакет №14.2 · 15 декабря 2026

OOXML Operator запускает поддерживаемые shape-click triggers реальным кликом через отдельную
TriggerIdentity (Material SHA-256, persistent slide id, Shape.Id, sequence/group), trusted Host,
единый Runtime/Coordinator/FIFO и фактический `TriggerStarted`. Подтверждены independent A/B,
reveal/hide, multi-effect/restart, Next/Previous/return, duplicate/conflict/stale и hidden/covered
guards. Protocol 4 получил capability-gated ActivateTrigger; production `native_trigger=false`,
поскольку проверенные программные PowerPoint routes выполняли ordinary Next. Native Chairman
trigger Unsupported, Shared trigger Lab не завершён, Raster static only. Полная групповая trigger
sync не заявляется. Проверки, Native evidence, метрики, PENDING и handoff №14.3:
[46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md](docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md).

## Пакет №14.1 · 15 декабря 2026

OOXML Operator активирует поддерживаемые PPTX hyperlinks реальным кликом через trusted Host,
единый Runtime/Coordinator/FIFO и absolute Native/Raster synchronization. Identity включает
Material SHA-256, persistent slide id, Shape.Id, action/relationship и text-run fragment;
координаты используются только для hit-test. Поддержаны specific/First/Last/Next/Previous/
LastViewed, current/hidden slides, text/image/transparent/group regions и external security
classification. Native Chairman explicit hyperlink capability не рекламируется; реальный Native
click использует accepted observation без повторной активации и без утверждения Shape identity.
Исправлены queued hotkey foreground/revoke/partial registration guards; текущий static PPTX
lifecycle PASS. По решению владельца старые Agent физически не тестируются; mixed-version EXE
PASS не заявляется. Проверки, capability matrix, метрики, PENDING и handoff №14.2:
[45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md](docs/architecture-v2/45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md).

## Пакет №14.0 · 14 декабря 2026

Fleet Protocol 4 расширен capability-gated `InteractiveIntent` для Next/Previous/GoToSlide.
Operator и Chairman Explicit используют единый Runtime/Coordinator/FIFO; IntentId, source
sequence, Controller sequence, target revision и OperationId разделены. Добавлены bounded
dedup/ACK/rate lifecycle, session/show/SHA/epoch guards и observation fallback. Native
Chairman использует scoped Right/Left/PageUp/PageDown hotkeys текущего slideshow до
самостоятельного PowerPoint action; Close/revoke снимают capture. Реальные alternating/
animation/burst/concurrent и mixed baseline/new EXE Labs PASS; Native restart/RestoreDevice
и новый Explicit Chairman после reconnect PASS. Сложные animation phases, два отдельных
физических Agent, pixel sync и same-host Raster RestoreAll остаются PENDING. Проверки,
метрики и handoff №14.1: [44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md](docs/architecture-v2/44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md).

## FIX №13.4.1 · 14 декабря 2026

Shared Chairman OOXML synchronization теперь использует typed accepted outcome текущего
Fleet handling вместо повторной интерпретации raw event. Duplicate/stale/deferred не
запускают operations; один bounded deferred slot повторно проверяет identity/intent.
Chairman corrections входят в существующий local FIFO без второго пользовательского
intent или feedback dispatch. Поддержан доказанный same-slide Native↔OOXML Next/Previous
mapping; на момент FIX coalescing/одновременный ввод оставались Protocol 4 ограничением,
для которого пакет №14.0 добавил explicit intent contract.
Добавлены Tauri-only Lab preparation, реальные alternating/animation/recovery traces и
исправление React static preview page. Production Drag & Drop — OWNER PASS; automated
Explorer runner остаётся неблокирующим P2. Проверки, capability matrix, PENDING и
handoff №14: [43_SHARED_CHAIRMAN_CORRECTNESS.md](docs/architecture-v2/43_SHARED_CHAIRMAN_CORRECTNESS.md).

## Пакет №13.4 · 14 декабря 2026

Shared Chairman сохраняет постоянное право Operator на навигацию и добавляет один назначенный
Native Chairman без обязательного перехвата. Единый Runtime/Coordinator, AuthorityEpoch/ACK,
bounded queues, recovery и Close priority сохранены. Chairman observation вызывает absolute OOXML
correction без второго пользовательского intent; Native ClickIndex не становится OOXML step.
Static PPTX preview использует явный material/slide target и фактически читаемый LARGE resource;
Controller сохраняет геометрию по work area/DPI, native Drag & Drop ограничен левой панелью.
Offline Skipped получает индивидуальный reconciliation. Проверки, метрики, Protocol limitations,
физические PENDING и handoff №14: [42_SHARED_CHAIRMAN_CONTROL.md](docs/architecture-v2/42_SHARED_CHAIRMAN_CONTROL.md).

## Пакет №13.3 · 13 декабря 2026

Reconnect/Restore используют существующий individual RecoveryState и актуальный material/absolute
slide без replay relative actions. OOXML→Native не присваивает semantic step в ClickIndex и публикует
`slide_observed_animation_unknown`. NativeAction baseline обновляется перед dispatch, оба timeout route
отменяют relative backlog, skipped participants входят в bounded synchronization state, stale terminal
не меняет новый projection. Test profiles имеют parent до 35 с SHA-256 suffix и child до 48; diagnostic
startup ошибки не открывают MessageBox. LARGE resource readiness меняет preview generation и заменяет
thumbnail. Native Tauri Drag & Drop использует существующий AddMaterials. 189 Coordinator и 16 OOXML
regressions, Debug probes и реальный Native restart/RestoreDevice PASS; перекрытый same-host Raster
paint, физический Drag & Drop, два Native Agent и pixel visual sync PENDING. Архитектура, traces,
метрики и handoff №13.4: [41_PPTX_RECOVERY_AND_RESTORE.md](docs/architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md).

## Пакет №13.2 · 13 декабря 2026

Быстрая OOXML navigation использует bounded FIFO 32 с применением semantic outcomes только
в авторитетном порядке. Каждый Native Agent имеет собственную operation/session/show/group/
material/epoch identity, bounded queue 4 и один in-flight; медленный Agent не блокирует
оператора и других Agent. SlideChanged отменяет unsent relative actions и выполняет absolute
GoToSlide после terminal старого in-flight. OOXML step не присваивается Native ClickIndex.
AnimationCompleted не вызывает Native Next; same-click correction ограничена одной операцией
актуального intent. API разделяет current/last navigation, bounded history и per-Agent
progress/Unknown/RequiresReconciliation. Реальный Native+Raster Lab PASS; два физических
Native Agent и pixel visual sync PENDING. Архитектура, traces, метрики и handoff №13.3:
[40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md](docs/architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md).

## Пакет №13.1 · 13 декабря 2026

OOXML group navigation использует local-first semantic outcome с одним intent OperationId
и EffectId: AnimationStarted вызывает один NativeAction, AnimationCompleted не вызывает
blind Native Next, SlideChanged обновляет Native/Raster абсолютно, Raster не получает
animation steps. Неизвестная визуальная фаза публикуется как Unknown, а не confirmed sync.
Close при полном outbound использует отдельный bounded intent и одну физическую операцию
для повторных Close; frontend отменяет уже выданные operations. Семантика, Native traces,
ограничения и handoff №13.2:
[39_PPTX_NAVIGATION_SEMANTICS.md](docs/architecture-v2/39_PPTX_NAVIGATION_SEMANTICS.md).

OOXML Close имеет приоритет над bounded navigation queue; outbound разделён на обычную
и критическую FIFO с общим лимитом 256 и резервом 34 для cancellation/Close. Lease и
Player освобождаются только по Close Completed + Closed с совпадающей operation/resource
identity. Проверки и ограничения диагностики:
[38_OOXML_CLOSE_PRIORITY.md](docs/architecture-v2/38_OOXML_CLOSE_PRIORITY.md).

Production Controller воспроизводит `.pptx/.ppsx` через pinned vendored OOXML Player в
центральной области Tauri, без отдельного operator PowerPoint SlideShow. Сохранены один
Application Runtime/PlaybackRuntime/ShowRuntime, единый StartShow и Application API
navigation. Trusted OOXML bridge исполняет LocalOpen/LocalStep/LocalClose/LocalRebind,
проверяет material/player/generation/operation identity и принимает только ограниченные
observations. PPTX bytes идут raw resource с SHA/ZIP limits. Agent Native/Raster, COM
export/thumbnails и старые `.ppt/.pps` сохранены; `.pptx` Native route остаётся только
явным diagnostic fallback. Быстрые серии и per-Agent progress — №13.2, reconnect/restore
и Chairman — №13.3–13.4, hyperlinks/triggers/media — №14, их не начинать. Архитектура,
проверки, физический PENDING и handoff:
[37_PRODUCTION_OOXML_PLAYER.md](docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md).
Предыдущий embedded player: [36_EMBEDDED_OPERATOR_PLAYER.md](docs/architecture-v2/36_EMBEDDED_OPERATOR_PLAYER.md).
Тестовые адаптеры operator_stdio и operator-browser не включать в production.

## Текущее состояние Architecture v2

- Ветка разработки — `v3.2`; приложение — **3.2.0**, Fleet Protocol — **4**,
  `.fleet` — **2**, `.presentatorpack` — **1**. Не менять эти версии и форматы
  без отдельного согласования.
- Пакет №1 (аудит) принят. Пакет №2 проверил OOXML, Tauri 2 и WebView2.
  Пакет №2.1 и FIX №2.1.1 завершены; исправления анимаций прошли физическую
  проверку владельца в проверенных сценариях.
- Пакет №3 удалил доказанно неиспользуемый старый сетевой GUI, сократил ручной
  Base64-кодек и актуализировал документацию. Результаты:
  `docs/architecture-v2/15_CLEANUP_RESULTS.md`.
- Пакет №4 реорганизовал тесты по функциональным модулям, сохранил уникальные и
  native-регрессии, сократил test-only wrappers. Результаты:
  `docs/architecture-v2/16_TEST_REORGANIZATION.md`.
- Пакеты №5.1–5.4 и FIX №5.4.1–5.4.2 приняты в проверенном объёме.
  Пакет №5.5 добавил application-owned playback contract и operator authority:
  desired/observed position, TargetOrigin, bound NativeAction sequence,
  `PlaybackSnapshot`, `LocalEngine` observation, preparation deadline/identity
  и coalescing результатов. `App` не вырос; единственный ShowCoordinator
  сохранён.
- Пакет №5.6.1 выполнен в проверенном объёме: `PlaybackRuntime` владеет
  open/close/заменой материала, generation, pending open, handoff и retired;
  производственные GUI-вызовы прямого open/close отсутствуют.
- Пакет №5.6.2 выполнен частично и стабилизирован: terminal Close/Open
  observations доставляются независимо от GUI tick; CloseCurrent suppression,
  ReopenCurrent, backpressure и stale LocalOpen исправлены; standalone
  Step/VideoControl идут через PlaybackRuntime; Audio playlist/policy перенесён
  в `application::audio`; desired set включает материалы и аудио.
  ShutdownReport содержит playback/audio outcomes.
- Пакет №5.6.3 закрыл остаток PlaybackRuntime (Close не созданного/уже
  освобождённого ресурса, terminal observation queue, LocalStep/PDF/Image/
  VideoControl completion, deadline недоставленных эффектов, разделённый
  ShutdownReport), перенёс политику коррекции в
  `PlaybackSnapshot.correction` и сделал `application::sync::SyncService`
  прикладным владельцем Fleet Sync (desired set, generation-aware identity,
  per-Agent readiness, retry/cancel, shutdown confirmation). GUI получает
  sender существующего worker'а и читает `ApplicationSnapshot.sync`.
- Пакет №5.6.4 перенёс прикладные решения Preview/Raster/Offline:
  `PreviewService` (target/selection/priority/thumbnail plan),
  `RasterService` (active need, prepare/cancel, recovery, Selective Sync),
  `OfflineExportService` (plan/warnings/progress/terminal) и независимый
  `OfflineImportService` Agent. Платформенные PreviewEngine/COM/PDFium/image
  decoder, PNG/JPEG export, TextureHandle/viewport и ZIP worker сохранены.
  `operator_runtime.rs` остаётся платформенным adapter'ом COM/HWND/PDF/video/
  image. Vinteo и оставшиеся службы — №5.6.5; точные блокеры:
  `docs/architecture-v2/21_REMAINING_SERVICES_SEPARATION.md`. Физическая
  приёмка — №5.7; пакет №6 и Workspace/Tauri/React не начинать. Roadmap:
  `docs/architecture-v2/11_ROADMAP.md`, границы:
  `docs/architecture-v2/17_APPLICATION_SEPARATION.md`,
  `docs/architecture-v2/18_FLEET_SHOW_SEPARATION.md`,
  `docs/architecture-v2/20_ENGINE_OPERATOR_SEPARATION.md`,
- Пакет №5.6.5 исправил Offline Pending/Cancel, late Started/Progress/
  Finished, Preview EngineGeneration и Raster Selective Sync targets/Cancel,
  Sync Start после неподтверждённой остановки. Пакет №5.6.5A перенёс Vinteo
  в `application::vinteo::VinteoService`: worker lifecycle, generation,
  requested/diagnostic, pending/unresolved, reconnect, favorites, credentials
  и shutdown принадлежат Application Runtime; GUI `VinteoState` — форма,
  визуальные drafts и read-only snapshot; production GUI отправляет
  `AppCommand::Vinteo`. `poll_vinteo`/`vinteo_sync` больше не вызываются из
  production egui update.
- Пакет №5.6.5B перенёс сцены показа в
  `application::scene::SceneService`: desired/confirmed state, scope Agent,
  pending/unresolved, reconnect, локальный экран и таймер принадлежат
  Application Runtime. GUI читает `ApplicationSnapshot.scene`, отправляет
  `AppCommand::Scene`; `StageState.screen/timer` — adapter-проекция.
  `FleetEvent::SceneStatus`, Close → Scene и `SceneMaterialStarted`
  обрабатываются в Runtime.
- Пакет №5.7 завершён и физически принят владельцем на Controller и двух Agent.
  Известное отставание визуальной фазы анимации при быстрых Next отложено до №13.
  Приёмка: `docs/architecture-v2/23_PACKAGE5_ACCEPTANCE.md`; handoff:
  `24_PACKAGE5_AUDIT_AND_HANDOFF.md`.
- Пакет №6 технически завершён: исходники сгруппированы в `core`, `materials`,
  `engines`, `platform/windows`, `storage`, `diagnostics`, `network` и `ui`;
  `src/application/`, `src/fleet/`, `src/vinteo/` и единственные прикладные
  владельцы сохранены. `main.rs` содержит App/composition данных, bootstrap и
  AppShell выделены механически. Debug/Release checks и probes PASS; тесты не
  запускались. Структура, метрики и карта Workspace:
  `docs/architecture-v2/25_MODULE_REORGANIZATION.md`. Cargo Workspace, Tauri/React
  и production OOXML не начинать до отдельного задания №7.
  Roadmap: `docs/architecture-v2/11_ROADMAP.md`.
- Пакет №7 технически завершён и преобразовал проект в Cargo Workspace с тремя
  members: корневой binary package `presentator` и независимые `presentator-core`/`presentator-pptx`.
  Material/navigation, AppMode, Timer/TimerInfo и PPTX analysis имеют единственную
  реализацию в libraries; старые module paths сохранены re-export'ами. Один EXE,
  CLI, Protocol 4 и форматы сохранены. Границы, метрики, проверки и план №8:
  `docs/architecture-v2/26_CARGO_WORKSPACE.md`. Workspace checks, два Debug probe,
  Release build/probe и UI scan PASS; тесты не запускались. На момент завершения
  №7 пакет №8 не начинался.
- Пакет №8.1 технически завершён: Workspace содержит 7 members и 6 libraries.
  `presentator-storage` владеет Config/ProfilePaths/atomic writes,
  `presentator-diagnostics` — единственным журналом с injected path/Clock/version,
  `presentator-vinteo` — transport/models/worker, а компактный
  `presentator-platform-windows` — GetLocalTime, named/config locks и единственной
  DPAPI-реализацией. `VinteoService` и Application Runtime не перемещены; Fleet не
  зависит от Vinteo credentials. Checks, два Debug probe, Release build/probe PASS;
  тесты не запускались; не-Windows check PENDING. Границы, метрики и handoff №8.2:
  `docs/architecture-v2/27_PLATFORM_FOUNDATIONS.md`.
- Пакет №8.2 технически завершён: Workspace содержит 9 members и 8 libraries.
  `presentator-fleet` — единственная production-реализация Protocol 4, WSS/TLS,
  trust/config, Transfer/Cache/Sync/Offline; `presentator-recovery` — единственный
  durable ActiveShowStore. Profile paths, SecretProtector и Agent capabilities
  передаются через явные границы; слабый не-Windows CSPRNG удалён. Application
  Runtime и прикладные владельцы не перемещены. Checks, два Debug probe, Release
  build/probe PASS; тесты не запускались; не-Windows check PENDING. Границы,
  метрики и handoff №8.3: `docs/architecture-v2/28_FLEET_AND_RECOVERY_BOUNDARIES.md`.
- Пакет №8.3 технически завершён: Workspace содержит 12 members и 11 libraries.
  `presentator-engine-api` владеет neutral engine/image/media contracts,
  `presentator-materials` — cache/decode/snapshot/thumbnail components,
  `presentator-engines` — PDFium/Hayro renderer без egui. Registry/display/PDFium
  перенесены в Windows adapter; COM/media workers и прикладные владельцы сохранены.
  Checks, два Debug probe, Release build/probe PASS; neutral Linux checks PASS,
  Fleet/Vinteo non-Windows PENDING по OpenSSL/ring toolchain. Handoff №8.4:
  `docs/architecture-v2/29_MATERIALS_AND_ENGINE_BOUNDARIES.md`.
- Пакет №8.4 технически завершён: Workspace содержит 13 members и 12 libraries.
  `presentator-application` — единственный production Application Runtime и все
  прикладные владельцы из №5. AudioPort/factory, Clock/SecretProtector и нейтральные
  FileLock/ConfigFileLock/FileSafety передаются composition. Legacy/probe desktop
  части отделены, queue/ledger едины в Engine API. Checks, два Debug probe и
  Release build/probe PASS; девять neutral Linux checks PASS, Application/Fleet/
  Vinteo non-Windows PENDING. Итоговый статус №8, метрики и handoff №9:
  `docs/architecture-v2/30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md`.
- Пакет №9 технически завершён: Workspace содержит 14 members и 13 libraries.
  `presentator-api` предоставляет Application API v1 поверх единственного Runtime:
  типизированные UserCommand/secret inputs, runtime-planned Start, JS-safe string
  identities, bounded correlation/cancellation, EventSeq/subscriptions/EventGap,
  stable snapshots/readiness, preview resources, trusted effect/lifecycle contracts.
  Debug API probe — 29 сценариев, Release — 28; два Application Debug probe и
  Release probes PASS. Application API Linux check PENDING по прежнему OpenSSL
  sysroot. Границы, JSON contract и handoff №10:
  `docs/architecture-v2/31_APPLICATION_API.md`. На момент №9 пакет №10 не начинался.
- Пакет №10 технически завершён в проверенном объёме: Tauri 2 Controller shell
  (`--mode controller --ui tauri`) использует единственный Application Runtime/API,
  Agent остаётся на egui, legacy Controller (`--ui legacy`, default) и оба режима
  запускаются из одного EXE. Добавлены P0-исправления API (effect backpressure,
  confirmed/unconfirmed shutdown, monotonic request sequence, nonblocking submission).
  Авторитетная политика участия Agent: online authorized Agent с `show_enabled`
  автоматически входят в Start plan; ручное `SetAgentShowEnabled` точечно исключает
  Agent через scoped Close/retired и возвращает через существующий recovery; решение
  сохраняется при reconnect, смене материала и RestoreAll в рабочей сессии.
  Snapshot `participation` разделяет connection/authorization/readiness/show_enabled/
  participation/showing/pending. Preview/thumbnail bytes идут raw Tauri resources.
  Известный блокер №10: локальный stage Controller (COM/HWND/PDF/video) в Tauri
  не был hosted, эффекты явно возвращали Failed/Cancelled; фиктивный локальный
  показ не создавался (закрыт в №10.1 ниже).
  Release probes, Tauri shell probe, WebView2 check и UI scan PASS; физическая приёмка
  PENDING. Документ и handoff №11:
  `docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md`.
- Пакет №10.1 технически завершён: Windows execution host подключён к Tauri
  composition. `StageHost` владеет локальными PPTX/PDF/image/video effects,
  `PreviewHost` — существующими PreviewEngine/PreviewWorker/PdfPreview/
  ThumbnailStore, COM export нового PPTX, image/video миниатюрами и
  RasterPreparation; `EffectHost` направляет platform effects в StageHost;
  `OfflineHost` исполняет offline export через существующий ZIP worker и
  WaitingForRaster через тот же Raster pipeline.
  `PlaybackRuntime` включён: StartShow без Fleet/Agent/при всех отключённых Agent
  использует standalone playback, пустая группа не создаётся. Recovery проверяет
  фактическую готовность Raster PNG до Open. Snapshot участия разделяет
  `close_pending/close_confirmed/close_unconfirmed/actual_state_known`, observed
  slide не подменяется target. Participation state ограничен по памяти, неизвестный
  AgentId отклоняется. Frontend получил полные TypeScript DTO, единый client и
  `SnapshotStore`; финальный GUI не реализован. Debug executor probe проверил image/
  PDF/video/PPTX local stage, PPTX cache-miss preview и Raster; Debug API probe —
  39 сценариев, Release — 37. Checks, Release build/probes, auto-close, legacy
  Controller и Agent PASS. Ограничения: windowed operator stage без отдельной
  fullscreen/monitor policy, видео rejoin без восстановления playhead, PDF
  thumbnails по source fallback. Физическая приёмка PENDING. Handoff:
  `docs/architecture-v2/32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.
- Пакет №10.1.1 стабилизировал execution host: PDF/Image Close фактически
  скрывает окно и очищает кадр; PPTX/PDF target slide выполняется через
  существующие `goto_checked`/`goto_click_checked` и не публикуется как observed;
  PPTX visibility подтверждается `VisibilityConfirmed`; видео события привязаны
  к generation, LocalVideoControl проходит identity, Seek подтверждается с
  допуском 1.0 с, SetMuted/Stop — по фактическим событиям backend. Terminal
  results не дублируются, Ledger фиксирует release. `PlaybackDto` получил
  фактическую `video` телеметрию (250 мс throttle). `SnapshotStore` стал единым
  источником для диагностического App: идемпотентные start/stop, защита от
  поздних snapshot, EventGap retry/backoff, Blob URL cleanup, `npm run
  selftest:store`. Debug API probe — 39, Release — 37; executor probes проверяют
  visibility/observed slide/target 5/video telemetry/offline. Checks и Release
  PASS; физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/32B_TAURI_EXECUTION_HOST_STABILIZATION.md`.
- Пакет №11.4 убрал пользовательский локальный режим Tauri Controller. Центральная
  область воспроизводит PDF/Image/Video без Agent; native child surface сохраняет
  libmpv/MFPlay и единый VideoControl. Standalone остаётся внутренним Rust contract,
  `LocalRebind` сохраняет playback resource при появлении группы. Native PPTX — временное
  исключение до №12. Проверки и handoff:
  `docs/architecture-v2/36_EMBEDDED_OPERATOR_PLAYER.md`.
- Пакет №12 интегрировал production OOXML Player в центральную область Tauri. Trusted
  resource/observation bridge исполняет LocalOpen/LocalStep/LocalClose/LocalRebind,
  сохраняет player/generation и блокирует внешние ссылки. Agent Native/Raster, COM
  export/thumbnails и diagnostic Native fallback сохранены. Handoff №13:
  `docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md`.
- Пакет №12.1 дал LocalClose приоритет над навигацией, ограничил суммарный outbound 256
  с критическим резервом 34 и запретил освобождение Lease/Player по Closed без
  подтверждённого Close Completed и совпадающей identity. Отчёт:
  `docs/architecture-v2/38_OOXML_CLOSE_PRIORITY.md`.
- Пакет №13.1 ввёл semantic NavigationOutcome с before/after state и local-first
  синхронизацию OOXML→Native/Raster. AnimationCompleted не порождает blind Native Next;
  последняя animation group не меняет слайд преждевременно в проверенных OOXML и реальных
  PowerPoint сценариях. Полный outbound Close и повторный Close объединены bounded intent;
  stale Playing и claimed frontend navigation после Close отклоняются. Реальные Native COM
  diagnostics PASS; физическая смешанная группа, быстрые серии и reconnect/Chairman —
  последующие подпакеты/PENDING. Отчёт и handoff №13.2:
  `docs/architecture-v2/39_PPTX_NAVIGATION_SEMANTICS.md`.
- Пакет №13.2 ввёл bounded local FIFO и per-Agent Native tracking/backpressure. Медленный
  Agent не блокирует OOXML и быстрых Agent, stale outcomes не откатывают target, SlideChanged
  отменяет unsent relative actions. OOXML semantic step отделён от Native ClickIndex; Native
  SlideChanged использует GoToSlide, Raster — только slide. Same-click correction ограничена
  одной операцией, AnimationCompleted по-прежнему не вызывает Next. API публикует current/last
  navigation и per-Agent progress. 184 Coordinator regressions, реальный Native+Raster Lab и
  Debug/Release probes PASS; два физических Native Agent/pixel visual sync PENDING. Отчёт и handoff
  №13.3: `docs/architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md`.
- Пакет №13.3 стабилизировал reconnect/Restore и operator workflows. Recovery использует актуальный
  absolute target, не replay relative actions и различает slide/Unknown animation. Исправлены
  NativeAction baseline/timeout/skipped/stale projection. Test profiles не превышают 48 вместе с
  child suffix и не блокируют automation диалогом; LARGE preview автоматически заменяет thumbnail;
  native Drag & Drop использует AddMaterials. 189 Coordinator regressions и реальный Native restart
  PASS; перекрытый same-host Raster paint и физический Drag & Drop PENDING. Отчёт и handoff №13.4:
  `docs/architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md`.
- Пакет №10.1.2 сделал production Tauri автономным: feature
  `custom-protocol = ["tauri/custom-protocol"]` включается Release-сборкой,
  `build_release.ps1` собирает `frontend/dist` и встраивает его в EXE; Vite/Node
  больше не нужны для эксплуатации. `--tauri-production-probe` подтверждает
  фактический mount React, первый Snapshot и IPC через `frontend_ready`
  (API version, RuntimeInstanceId, revision, lifecycle). Поздний
  `VideoEvent::Closed` после Close deadline освобождает `RetiredVideo` по
  generation/group/SHA, обновляет Ledger и не создаёт второй terminal result;
  новый Open блокируется только до подтверждения release. Preview lifecycle
  вынесен в `PreviewUrlManager`/`usePreviewResource` по стабильной identity
  ресурса, с bounded retry и освобождением Blob URL. PowerPoint Close probe
  проверяет фактический HWND закрываемого показа (`None` при недоступной
  identity, `Some(false)` только при скрытом/уничтоженном окне). SnapshotStore
  выполняет resync и создаёт новую подписку после `unknown_subscription`.
  Debug/Release probes, frontend typecheck/selftests/build, Release без Vite,
  legacy Controller/Agent PASS; физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/32C_TAURI_PRODUCTION_READINESS.md`.
- Решение по OOXML — **C: контролируемый пилот**. Замена операторского
  PowerPoint сейчас NO-GO; production Presentator прототип не использует.
- Изолированный прототип находится в `prototypes/ooxml-controller/`.
  Сторонние исходники, патчи, dist, locale bundle, lock-файлы и лицензии нужны
  для воспроизводимой сборки и не являются собственным production-кодом.

## Продукт и неизменяемые возможности

Presentator — Windows-приложение для показа PowerPoint, PDF, изображений,
видео и локального аудио. Controller объединяет встроенный проигрыватель, рабочее место
оператора, Vinteo и Fleet. Agent — управляемое устройство с проверенным кэшем.
Classic — локальная функциональность Controller, а не отдельный Fleet runtime.

Сохранять:

- Classic, Controller, Agent, CLI и лабораторный режим;
- Native PowerPoint на Agent и операторский PowerPoint до доказанной замены;
- Native/Raster, PDFium/Hayro, видео, изображения и локальный аудиоплеер;
- Vinteo, мероприятия, профили и существующие конфигурации;
- Restore, Chairman Lock, Force Finish, Selective Sync;
- автономный кэш, SHA-256, докачку и офлайн-пакеты;
- фон, таймер, часы, мониторы, клавиатурное управление и ShutdownBarrier.

Независимые одновременные группы показа не реализованы. Не выдавать желаемую
архитектуру за уже работающую.

## Действующая архитектура

- Cargo Workspace содержит корневой binary package `presentator` и libraries
  `presentator-core`/`presentator-pptx`/`presentator-storage`/
  `presentator-diagnostics`/`presentator-vinteo`/`presentator-platform-windows`/
  `presentator-fleet`/`presentator-recovery`/`presentator-engine-api`/
  `presentator-materials`/`presentator-engines`/`presentator-application`/
  `presentator-api`; приложение по-прежнему собирается в один `presentator.exe`.
  Application API frontend contract — **1**. Общий `Cargo.lock`
  находится в корне.
- Controller и Agent выбираются через `--mode controller|agent`; `--mode classic`
  остаётся совместимым alias Controller. Внутрипроцессное переключение сохранено в
  Legacy и реализовано в Tauri через единый `ShellState`: подтверждённый shutdown,
  сохранение режима, запуск новой роли и frontend readiness.
- Production GUI обеих ролей — Tauri 2, React + TypeScript и WebView2; Legacy egui
  запускается только явным `--ui legacy`. Стабильный Controller API —
  `presentator-api` v1, отдельный Agent API — v1; внутренние AppCommand, observations
  и Fleet handles не открывать frontend.
- OOXML будет TypeScript-адаптером, а не обязательной зависимостью Rust core.
- `ShowCoordinator` — единственный владелец активной группы, цели, участников,
  Native/Raster, председателя, recovery и Restore. Второй координатор не создавать.
- Списки материалов и аудио Controller — единственный источник истины. Кэш Agent
  не становится вторым списком материалов.
- Fleet — единственный штатный удалённый транспорт: WSS/TLS, pinning сертификата
  Controller и индивидуальный HMAC-секрет Agent.
- Не возвращать вкладку «Сеть», старый server/client как штатный транспорт,
  общий пароль или резервный сервер. Старые DTO и поля конфигурации пока нужны
  совместимости и тестам; их разбор отложен к пакетам №4–8.

## Карта исходников

| Область | Основные файлы |
|---|---|
| Composition root, App, CLI, режимы, ShutdownBarrier | `src/main.rs`, `src/bootstrap.rs`, `src/ui/shell.rs`, `src/storage/profile.rs` |
| Classic, список материалов, команды | `src/ui/classic/` |
| Рабочее место и окно оператора | `src/ui/controller/operator.rs`, `src/ui/controller/runtime.rs` |
| Controller Fleet UI | `src/ui/controller/fleet.rs` |
| Группа, навигация, председатель, Restore | `crates/presentator-application/src/show_coordinator.rs` |
| Native PowerPoint, COM, HWND, экспорт | `src/engines/powerpoint/` |
| Agent application, Runtime/API, PSE bridge и нативная сцена | `src/ui/agent/mod.rs`, `runtime.rs`, `show.rs`, `pse.rs`, `native_stage.rs` |
| PDF renderer | `crates/presentator-engines/src/pdf.rs`, desktop adapter `src/engines/pdf/render.rs` |
| Neutral engine/image/media contracts | `crates/presentator-engine-api/` |
| Изображения и Raster runtime | `src/engines/image/`, `src/materials/raster.rs` |
| Видео и аудио | `src/engines/video/`, `src/engines/audio/` |
| Preview cache/decode, thumbnails, preparation DTO | `crates/presentator-materials/`, adapters `src/materials/` |
| Core material DTO, FileMeta, LOCAL_TARGET, AppMode, Timer, safe_name | `crates/presentator-core/`, совместимые re-exports в `src/core/`, `src/fleet/`, `crates/presentator-application/src/show_coordinator.rs`, `src/network/net.rs`, `src/ui/common/screen.rs` |
| PPTX XML-анализ | `crates/presentator-pptx/`, `src/materials/pptx_analysis_app.rs` |
| Fleet Controller/Agent | `crates/presentator-fleet/src/controller.rs`, `crates/presentator-fleet/src/agent.rs` |
| Fleet Protocol 4 | `crates/presentator-fleet/src/protocol.rs` |
| Передача, кэш, докачка | `crates/presentator-fleet/src/sync.rs`, `crates/presentator-fleet/src/transfer.rs` |
| Доверие, TLS, приглашения | `crates/presentator-fleet/src/trust.rs`, `crates/presentator-fleet/src/tls.rs`, `crates/presentator-fleet/src/enrollment.rs` |
| Офлайн-пакеты | `crates/presentator-fleet/src/offline.rs` |
| Восстановление после аварии | `crates/presentator-application/src/recovery.rs`, `crates/presentator-recovery/` |
| Vinteo application/GUI | `src/vinteo/`, `crates/presentator-application/src/vinteo.rs`, `src/ui/common/vinteo.rs` |
| Профили и конфигурация | `crates/presentator-storage/`, `src/storage/`, `crates/presentator-fleet/src/config.rs` |
| Журнал и диагностика | `crates/presentator-diagnostics/`, `src/diagnostics/` |
| Vinteo transport/models/worker | `crates/presentator-vinteo/` |
| Local time, FileLock, ConfigFileLock, DPAPI, file safety, display, registry, PDFium bundle | `crates/presentator-platform-windows/` |
| Прикладной runtime, команды, snapshot, recovery | `crates/presentator-application/`, compatibility re-export `src/application/mod.rs` |
| Стабильный Application API v1, frontend DTO, subscriptions, resources, trusted adapters | `crates/presentator-api/`, handoff `docs/architecture-v2/31_APPLICATION_API.md` |
| Tauri 2 Controller/Agent shells, единый ShellState/Role Switch API 1, IPC/events/resources, StageHost/PreviewHost/OfflineHost, AgentState, production custom protocol и frontend readiness | `src/ui/tauri/`, `src/ui/tauri/ooxml.rs`, `frontend/src/players/ooxml/`, `tauri.conf.json`, `capabilities/`, `frontend/`, Agent `AgentApp.tsx`/`agentApi.ts`, handoff `docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md`, `32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`, `32B_TAURI_EXECUTION_HOST_STABILIZATION.md`, `32C_TAURI_PRODUCTION_READINESS.md`, `34_TAURI_AGENT_GUI.md`, `35_TAURI_ROLE_SWITCH.md`, `36_EMBEDDED_OPERATOR_PLAYER.md`, `37_PRODUCTION_OOXML_PLAYER.md` |
| Авторитетная политика участия Agent (show_enabled, scoped disable/enable) | `crates/presentator-application/src/participation.rs`, `show_coordinator.rs`, `show_runtime.rs` |
| Legacy App adapter и desktop application probe | `src/ui/legacy.rs`, `src/diagnostics/application.rs` |
| Общие GUI-компоненты | `src/ui/common/` |
| Платформа Windows | `src/platform/windows/`, `src/engines/video/mpv.rs` |
| Диагностика и test support | `src/diagnostics/`, `crates/presentator-application/src/probe.rs`, `src/test_support/` |

Полная карта и границы будущего переноса:
`docs/architecture-v2/01_CURRENT_ARCHITECTURE.md` и
`docs/architecture-v2/07_MODULE_MIGRATION_MAP.md`.

## Правила изменения кода

1. Сначала найти существующую реализацию и точки вызова; не создавать параллельный
   механизм ради небольшого изменения.
2. Действия показа использовать через существующие `Cmd` → `App::act/apply` и
   `ShowCoordinator`. Не обходить проверки поколения, сессии, `show_id` и operation id.
3. Не выполнять масштабные перемещения модулей, Workspace, замену GUI или переписывание
   работающих движков вне соответствующего пакета Roadmap.
4. Не смешивать функциональное изменение с массовым форматированием. Не добавлять
   `allow(dead_code)` для сокрытия последствий очистки.
5. Сохранять комментарии о COM lifecycle, потоках, владении ресурсами, сетевой
   безопасности, файловой атомарности и ранее найденных регрессиях. Удалять
   исторические комментарии, если они противоречат текущему коду.
6. Не удалять код только по отсутствию текстовых ссылок: проверить тесты, режимы,
   `cfg`, serde, callbacks, COM/FFI, CLI, скрипты и совместимость данных.
7. Не объединять похожие helpers с разными требованиями к ошибкам, атомарности,
   лимитам, путям, отмене или владению ресурсами.
8. После изменения обновить затронутые комментарии и документы. Если изменено
   содержимое, описанное в `AGENTS.md`, синхронизировать его.

## Fleet, файлы и секреты

- Работать только внутри авторизованной WSS-сессии. Agent не загружает файлы на
  Controller.
- Новые сообщения и поля допустимы только с обратной совместимостью и capability;
  Protocol 4 это не разрешает менять самовольно.
- Соблюдать лимит сообщения 64 КиБ; содержимое передавать ограниченными блоками.
- Привязывать передачи к `session_id` и `transfer_id`; не терять `FileCancel` при
  заполненных каналах.
- Публиковать объект кэша только после проверки полного SHA-256. Не смешивать
  `.part` докачки с офлайн-импортом и не заменять pinned-объекты.
- Не удалять автоматически пользовательские исходники, готовый кэш или чужие
  `.presentator-preview-*`.
- Не помещать пароли, HMAC, токены, cookies, приватные ключи, DPAPI-blob и
  пользовательские материалы в Git, журналы или review-архивы.
- Не сводить preview hard-link publish и обычный atomic rename к одной функции:
  у них разные правила безопасности.

## COM, окна и завершение

- Не возвращать `SetParent`, `PptHost` или Mixed DPI hosting и не делать Controller
  демонстрационным участником Fleet.
- Не ломать PptLaunch, COM-активацию, TopMost/focus, PDFium/Hayro и Vinteo без
  прямой необходимости.
- Timeout не является подтверждением Close, Closed или освобождения COM. Новый
  runtime не создавать при незавершённых конфликтующих ресурсах.
- Поздние события старого COM bridge не должны менять новое поколение. Заимствование
  документа разрешено только по подтверждённой идентичности.
- Фоновые workers, хеширование, файловые операции и кэш должны иметь ограниченный
  жизненный цикл и входить в ShutdownBarrier.
- Не завершать чужие процессы PowerPoint или физические Agent при закрытии Controller.

## Проверки и сборка

Полный `cargo test` временно запрещён решением владельца. Не запускать его,
Clippy, cargo audit, Fleet Lab, Vinteo smoke или Release без явного разрешения
задания. Не выдавать старые результаты или наличие тестов за текущий прогон.

Постоянные правила тестирования, начиная с №14.2:

- Не тестировать совместимость со старыми Controller/Agent, не запускать baseline EXE и
  mixed-version Labs; существующие capability/security guards сохранять.
- До UI-тестирования создавать компактные специализированные PPTX fixtures желательно на 2–5
  слайдов с крупными контрастными объектами и однозначными подписями. Сложные случаи разделять
  на отдельные небольшие fixtures.
- Использовать диагностический DOM rect → physical screen coordinates; получать актуальный rect
  текущего слайда/этапа, а не первую запись в историческом stdout. До click проверять foreground,
  DPI, видимую область и доступность объекта.
- После неудачного click сначала диагностировать причину; не повторять слепой подбор координат.
- Основную матрицу границ проверять unit/integration tests. Debug — основное тестирование;
  Release — только ключевые сквозные сценарии. Не повторять незатронутые подсистемы без причины.

Обычный минимум при изменении рабочего кода, если задание не сузило проверки:

```powershell
cargo check --locked --workspace --all-targets
git diff --check
python scripts/scan_ui_symbols.py  # после изменения egui GUI
```

Для Tauri/Application API дополнительно: frontend `npm ci` + `npm run typecheck` +
`npm run selftest:store` + `npm run selftest:preview` + `npm run selftest:ooxml` + `npm run build`,
`--application-api-probe`, `--tauri-shell-probe`, `--tauri-executor-probe`,
`--webview2-check`; для Agent также `--agent-production-probe`,
`--agent-lifecycle-probe` и `--agent-stage-probe`; после изменения смены роли также
`--role-switch-probe` и `scripts/test_role_switch.ps1` (см.
`docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md`,
`32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`, `34_TAURI_AGENT_GUI.md` и
`35_TAURI_ROLE_SWITCH.md`). Для встроенного проигрывателя также
`--embedded-player-probe` с явным `PRESENTATOR_PROBE_FILE` и
`scripts/test_embedded_player.ps1` (реальные WebView/native surface и screenshots).
Для production OOXML дополнительно `scripts/test_ooxml_player.ps1` и animation/
group/reload/role-switch modes `--embedded-player-probe`.
`--wipe`/destructive git
команды и удаление пользовательских артефактов запрещены.

Автоматические тесты — только если задание явно разрешает; запускать целевые
проверки изменённой логики, не пересекающиеся группы. Runtime/жизненный цикл
требует короткого реального smoke, когда он разрешён и возможен. Физическая
приёмка не заменяется `cargo check` или no-panic тестом GUI.

Release собирается из полного репозитория:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Результат — `target\release\presentator.exe`. Скрипт готовит встроенные PDFium и
libmpv. Подробности: `docs/design/SINGLE_EXE_BUILD.md`.

Для OOXML-прототипа использовать его `README.md`; повторная сборка не нужна,
если frontend, патчи и зависимости не менялись. Не редактировать `node_modules`.

## Git и локальные артефакты

- Работать в `v3.2`, не менять `origin/v3.0`.
- Не выполнять commit, push, merge или tag без явной команды пользователя.
- Перед коммитом проверить status/diff, секреты, пользовательские материалы,
  временные файлы и артефакты сборки.
- Не использовать `git reset --hard`, `git clean -fdx` и другие команды, способные
  уничтожить пользовательские изменения или резервные копии.
- Не удалять `target`, `node_modules`, локальные Release EXE, review-архивы и
  неотслеживаемые fixtures без отдельного согласования.
- Внешний review-пакет должен содержать только нужные исходники/документы/diff,
  без `target`, `node_modules`, секретов и неизменённого vendored OOXML.

## Известные ограничения

- Многомониторные сценарии, DPI 125/150 %, несколько физических Agent и длительная
  нагрузка требуют отдельной приёмки; старые SKIP/PENDING не считаются PASS.
- Полноэкранный показ имеет известные риски первоначального фокуса; TopMost не
  гарантирует клавиатурный ввод.
- Синхронный Media Foundation `ReadSample` может зависнуть; принудительное
  прерывание не реализовано.
- Для анимированных GIF/APNG/WebP удалённо показывается первый кадр. PDF/image
  подтверждаются нарисованной текстурой, без аппаратной гарантии отсутствия перекрытий.
- OOXML не имеет официального upstream in-container/step API. Внутренние
  гиперссылки и сложный Previous остаются ограничениями; остальные отложенные
  задачи перечислены в `docs/architecture-v2/15_CLEANUP_RESULTS.md`.
- Подробный технический долг: `docs/backlog.md`. История не является списком
  текущих требований; актуальный статус находится в `PROJECT.md` и Roadmap.

## Документация и экономия контекста

- `PROJECT.md` — актуальные возможности, архитектура и ограничения.
- `CHANGELOG.md` — краткая история; подробные отчёты остаются в `docs/`.
- `docs/README.md` — индекс специализированных и исторических документов.
- `docs/architecture-v2/` — действующий аудит, целевая архитектура и Roadmap.
- `docs/design/`, `docs/testing/`, `docs/history/` — специализированные и
  исторические сведения; проверять дату и статус перед использованием.
- Сначала искать символы и читать нужные диапазоны. Не читать `target/`,
  бинарники, журналы и тестовые медиа без необходимости.
- В отчёте указывать только реально выполненные проверки и честные SKIP/FAIL.

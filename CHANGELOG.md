# История Presentator

Это компактный указатель значимых изменений. Подробные причины, проверки, SHA
релизов и матрицы не копируются сюда: они сохранены в связанных документах и Git.
Исторические результаты не являются повторной проверкой текущего HEAD.

## FIX №14.4.7 · 18 декабря 2026

- Повторный Start активного материала стал идемпотентным на frontend/Runtime/Agent; старый PSE
  timeout изолирован от нового Image, Close получил bounded Unconfirmed. Добавлены аварийные
  `force_reset_show` и `force_reset_agent_show` с приоритетной очередью и фактическим ACK фона.
- Индивидуальный Reset подавляет auto-return только текущего ShowId; явный Restore создаёт новый
  ShowId. Chairman отзывается, Fleet Server, connections, материалы, cache/trust и show_enabled
  сохраняются. PSE background остаётся под fullscreen player.
- UpdateRasterReadiness отправляется только по фактическим изменениям, command diagnostics
  содержит точный subtype. Реальные same-host PSE/PDF/Image/Native/Raster/Video, Chairman,
  offline Agent, ForceReset на двух Agent и внутренний hyperlink PASS.
- Application API — 44 Debug и 42 Release scenarios. Оригинальные материалы, физические Agent,
  DPI/звук и fault-injection Image — OWNER PENDING/NOT TESTED. Подробности:
  `docs/architecture-v2/55_SHOW_LIFECYCLE_STABILITY_EMERGENCY_RECOVERY.md`.
- Штатная Release PASS; EXE 109423616 bytes, SHA-256
  `3dcfbc62a288cc016c750159e9cfe35ce9f3bdd724ac8488fbb42c541bbcacd0`.

## Пакет №14.4.6 · 17 декабря 2026

- Восстановление активного показа предыдущего Operator удалено; старый `fleet_active_show` больше
  не блокирует Fleet. Start/Stop использует фактическое завершение transport, повторный сервер не
  создаётся. Dirty-only revision устранён в Fleet и ShowRuntime, ошибки команд содержат исходную причину.
- PPTX/PDF поддерживают цифры + Enter через существующий absolute GoTo. PSE Open ждёт Closed
  прежнего lease, stale identity получил bounded recovery, фон остаётся до первого готового кадра.
  Resource читается/хешируется одним проходом, metadata cache и preparation ограничены.
- Autosave без пути и post-video PPTX rebind циклы устранены; negative thumbnail result кешируется.
  Fleet допускает файл 10 ГиБ включительно; PSE сохраняет отдельный предел 256 МиБ.
- Оригинальный MPEG и физические Agent PENDING; безопасный libmpv preview fallback BLOCKED и не
  включён. Большие передачи NOT TESTED по решению владельца. Подробности:
  `docs/architecture-v2/54_FLEET_STABILITY_PSE_OPTIMIZATION_MEDIA_FIXES.md`.
- Штатная Release и OOXML/API/Agent probes PASS; EXE 109245440 bytes, SHA-256
  `75850ecb41118c01431576ba7bfdb514f8b200b940631283cef485acf6c1450a`.

## Пакет №14.4.5 · 17 декабря 2026

- Agent получил PSE рядом с Native/Raster через общий OOXML Player, локальный SHA-checked cache,
  fullscreen WebView2 и identity-bound lifecycle без PowerPoint/COM. Добавлены сохраняемый Agent
  preference, Operator forced mode, per-Agent фактический движок и явные capability/readiness errors.
- PSE использует semantic ACK/absolute targets, typed navigation/trigger/media, media telemetry,
  reconnect/Restore и существующий Coordinator/Fleet без COM mapping. Смешанная группа, forced→Auto,
  reopen, material switch и адресные interactive сценарии прошли Debug runtime.
- Часы Agent переведены на `HH:mm`; offscreen WM_PAINT и reuse исходного кадра устраняют мерцание.
  Timer сохраняет секунды; Scene ACK подтверждает фактически нарисованный кадр.
- Адресные regressions/selftests и Application API 40 scenarios PASS. Физические устройства, звук,
  soak/multi-monitor и PSE Chairman keyboard input остаются PENDING. Подробности и ресурсы:
  `docs/architecture-v2/53_PSE_AGENT_ENGINE_SELECTION.md`.

## HOTFIX №14.4.4 · 17 декабря 2026

- Исправлена циклическая зависимость Native dispatch от ещё не изученного semantic mapping:
  один guarded Next/Previous и фактический ACK изучают соответствие; доказанные цели используют
  существующий GotoClickAbsolute.
- Временный ClickCount=0/None сохраняет intent в bounded ожидании свежей telemetry. Известный
  stale baseline, последний Native шаг, Previous при нуле и повторная blind correction запрещены;
  диагностика before/expected click исправлена.
- 66 адресных coordinator regressions, workspace check и реальный same-host Native PowerPoint
  на слайдах 5–7 исходной PPTX PASS, включая видимые OnClick и Previous. Физическая приёмка
  владельца PENDING. Отчёт: `docs/architecture-v2/52_NATIVE_ANIMATION_DISPATCH.md`.
- Штатная Release и Native smoke без Vite PASS; EXE 108229120 bytes, SHA-256
  `d6b2ff1faad5d9cba272807d365baf3910dec83a3a289a7ac3ce86b8023bedfb`.

## FIX №14.4.3 · 17 декабря 2026

- Быстрые PPTX Next/Previous переведены на accepted semantic target и доказанный per-Agent
  absolute ClickIndex; AnimationCompleted без целевого mapping не запускает следующий Native effect.
- Previous между слайдами открывает начальную фазу на PSE и Native: реальный `GotoClick(-2)`
  не подтвердил финальную фазу (ClickIndex=0/4). Auto/unknown phases честно LIMITED/UNKNOWN;
  ручная Sync использует существующий Restore/ACK и не двигает Operator.
- PDF при Opening сохраняет авторитетную цель до Active через bounded absolute LocalStep;
  быстрые страницы coalesced, stale renders получают terminal Cancelled. Проверен исходный
  494-страничный PDF и переходы от Video/Image/PPTX.
- OOXML Close после detach, Stage pending operations, явный повторный Close и Audio shutdown
  получили identity-bound terminal lifecycle. Stop standalone video сохраняет prepared ресурс,
  показывает static первый кадр и позволяет повторный Start; Close освобождает ресурсы.
- Tauri Drag & Drop разводит аудио/материалы через существующие сервисы без дублей и autoplay;
  Agent Clock/Timer используют существующий SceneService и participation policy.
- Выбранные Rust/frontend regressions, API/probes и исходные PPTX/MP4/PDF Debug PASS. Физические
  Agent/звук/Explorer Drop PENDING; same-host ambiguous HWND и отдельный Chairman media assertion
  зафиксированы. Отчёт: `docs/architecture-v2/51_PLAYBACK_CONSISTENCY.md`.
- Штатная Release и адресный smoke PASS; EXE 109752320 bytes, SHA-256
  `c9bd01571a8ca6ecaae9e964a99c3700b4c8735bbbc54b586e17085b6fa5b268`.

## FIX №14.4.2 · 16 декабря 2026

- Быстрые Next/Previous защищены от relative NativeAction с устаревшим baseline во время absolute
  recovery. Initial automatic completion допускается только при Native ClickIndex=0 и OOXML step=1;
  последующие completion требуют доказанный semantic mapping. Absolute recovery восстанавливает
  начальную и изученную animation phase вместо безусловного ClickIndex=0.
- Добавлена кнопка «Синхронизировать» с refresh-cw под центральным превью: accepted OOXML snapshot,
  per-Agent dedup, absolute ClickIndex по подтверждённому mapping, slide-only Raster и компактные
  Restored/AlreadyHealthy/LIMITED/UNKNOWN без blind Next или повторных recovery.
- Agent stage скрывает курсор по `WM_SETCURSOR` на Idle/PDF/Image/Video/Raster/чёрном экране и при
  возврате к фону; настройки/Operator/Native PowerPoint managed clicks сохраняют интерактивность.
- Static video thumbnail исправлен по `MF_MT_DEFAULT_STRIDE`: positive top-down, negative bottom-up.
  Live libmpv и сетевой playback не изменены; asymmetric TOP/BOTTOM regression PASS.
- Новый Tauri Fleet Setup переносит server/bind/advertised и локальные IPv4, enrollment .fleet/native
  clipboard, приглашения, pending/trust и TLS replacement с backup/rollback. Secrets не попадают в
  snapshot/logs. Protocol 4 и Application API 1 сохранены.
- 56 coordinator regressions, video orientation regression, workspace/frontend checks, probes и
  real Native+Raster runtime/resync PASS. Штатная Release и адресный Release smoke PASS; EXE SHA-256
  `bee840fbe72741547101b4d34beb76778bc27d9cb584ac4bc85979eff3935492`.
  Физический импорт/подключение Agent и повторная приёмка владельца PENDING. Первопричины, evidence и handoff:
  `docs/architecture-v2/50_FLEET_SETUP_AND_PLAYBACK_POLISH.md`.

## FIX №14.4.1 · 16 декабря 2026

- Исправлены standalone MP4 lifecycle и смена PPTX → Video: video больше не попадает в PowerPoint
  PreviewOpen, а `detach` после фактического закрытия WebView завершает совпадающий pending
  OOXML Close. Close Preparing/Error, stale callback rejection и повторный Open проверены на
  оригинальном MP4 владельца и Native+Raster Agent.
- Автоматическая анимация получила guarded Native completion: один Next только при активной
  OOXML группе и совпадающем baseline slide. Previous при Native ClickIndex=0/None не уходит
  на другой слайд; baseline/фактическое расхождение получает один absolute recovery.
- Проверки на исходных PPTX/MP4: 53 выбранных unit regressions, standalone video transitions,
  Debug Native+Raster auto-chain/Previous/rapid navigation и workspace/frontend checks PASS.
  Штатная Release и адресные сценарии на оригинальных материалах также PASS; EXE SHA-256
  `94c2a25f101340be26150d20177d56d3ec9e6544cfe90196a5adb1114b691b69`.
  Произвольная auto-phase остаётся UNKNOWN при отсутствии readback; физическая повторная приёмка
  владельца PENDING. Первопричины, Release/evidence и ограничения:
  `docs/architecture-v2/49_RUNTIME_STABILITY.md`.

## Пакет №14.4 · 16 декабря 2026

- Единый предоставленный PPTX прошёл Debug R0–R5 с текущими Native+Raster и standalone media
  color phases; штатный Release и smoke R0–R5 PASS. Reference PowerPoint, LastViewed Auto
  suppression, stale callbacks и lifecycle
  подтверждены реальными observations/screenshots.
- Исправлены Unknown animation phase без корректирующего Next, bounded OOXML attach, interaction
  lease после scoped participation, сохранение Native/Raster режима и terminal Close после revoke.
- Chairman revocation теперь доставляется Agent и снимает capture; foreground registration и
  slow COM terminal обработаны без позднего восстановления authority.
- Group/per-device embedded mute использует OOXML `muted` и Native `MediaFormat.Muted` readback
  с capability guards; физический звук, complex Native triggers и typed Chairman media/trigger
  остаются PENDING/LIMITED/UNSUPPORTED. Protocol 4 и API 1 сохранены.
- Матрица, исправления, проверки, evidence и handoff №14.5:
  `docs/architecture-v2/48_INTEGRATED_INTERACTIVE_ACCEPTANCE.md`.

## Пакет №14.3 · 15 декабря 2026

- Добавлены MediaIdentity, PPTX embedded media relationships/timing analysis и trusted
  Play/Pause/Resume/Stop/Restart поверх существующего Runtime/Coordinator/FIFO.
- OOXML воспроизводит video/audio в области слайда с Auto/Click и cleanup; media click не Next.
- Native Agent использует COM `SlideShowView.Player(Shape.Id)` со State/position readback и
  guarded managed-click fallback; Debug Native+Raster Fleet PASS, Raster остаётся static.
- Native Chairman media input Unsupported. Audible output не подтверждён; per-device embedded
  mute, streaming, drift correction и точный playhead sync не заявляются.
- Clean Chairman/revoke/Operator/Close Debug и Release PASS (`close_ms=172/121`). Release
  standalone color phases и Native+Raster Fleet PASS; прежний единичный Close FAIL не
  воспроизвёлся, его первопричина сохранена в техническом долге.
- Fixtures, проверки, ограничения и handoff №14.4:
  `docs/architecture-v2/47_PPTX_EMBEDDED_MEDIA.md`.

## FIX №14.2.1 · 15 декабря 2026

- Исправлен Native trigger input: скрытый PowerPoint `PointerType=3` воспроизводил ordinary Next;
  executor включает/проверяет arrow `PointerType=4` и восстанавливает настройку после попытки.
- Native Agent локально разрешает TriggerIdentity и выполняет guarded mouse route по managed HWND;
  typed visual confirmation использует before/after target regions. Scoped `native_trigger=true`,
  standalone A/B и реальный Native+Raster Fleet `trigger_observed` PASS.
- Общая Explicit Chairman foreground preparation устраняет hotkey registration timeout в проверенных
  сценариях; Next/Previous, anti-echo, Close/revoke PASS. Trigger precheck получил Explicit READY,
  но полный dummy route не заявлен PASS. COM Events не предоставили Chairman trigger identity.
  Один Release Explicit Close получил `local_close` timeout/unconfirmed OOXML release; Debug Close PASS.
- Ограничения, проверки, fixtures и handoff №14.3:
  `docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md`.

## Пакет №14.2 · 15 декабря 2026

- Добавлены TriggerIdentity (Material/Slide/Shape + sequence/group), PPTX `interactiveSeq`
  analysis, reveal/hide/effect metadata и четыре компактных fixture с генератором.
- OOXML выполняет поддерживаемые triggers реальным click через trusted Host и существующий
  Runtime/Coordinator/FIFO; semantic `TriggerStarted`, duplicate/conflict/stale и visibility/
  Z-order guards подтверждены на independent/multi-effect/restart/navigation scenarios.
- Protocol 4 получил capability-gated ActivateTrigger и typed Native observation. Production
  `native_trigger=false`: проверенные программные PowerPoint routes давали ordinary Next;
  Native Chairman trigger Unsupported, Shared Lab не завершён, Raster static only.
- Полная групповая trigger sync не заявляется. Проверки, Native evidence, метрики, PENDING и
  handoff №14.3: `docs/architecture-v2/46_PPTX_TRIGGERS_AND_INTERACTIVE_ANIMATIONS.md`.

## Пакет №14.1 · 15 декабря 2026

- OOXML Player поддерживает реальные clicks по внутренним hyperlink/action regions, включая
  specific/First/Last/Next/Previous/LastViewed, text-run/image/transparent/group cases.
- Shape identity связывает Material SHA-256, persistent slide id, Shape.Id и action/text fragment;
  trusted Host проверяет show/generation/epoch/source slide и bounded activation dedup.
- Внутренний результат синхронизирует Native/Raster абсолютно; Native Chairman hyperlink идёт
  через accepted observation без обратной активации. Explicit Native mouse не рекламируется.
- HTTP/HTTPS требуют подтверждения; local/network/external presentation/unsupported routes не
  исполняются. Старые Agent по решению владельца не тестируются; Protocol 4 gates сохранены.
- Исправлены queued hotkey foreground/revoke/partial registration guards; static PPTX lifecycle
  и Debug/Release результаты перечислены в
  `docs/architecture-v2/45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md` вместе с handoff №14.2.

## Пакет №14.0 · 14 декабря 2026

- Fleet Protocol 4 расширен через двусторонние capabilities: typed `InteractiveIntent`
  для Next/Previous/GoToSlide, отдельные wire/input/action flags и typed admission ACK.
- Operator и Chairman Explicit используют единый Runtime/Coordinator/FIFO с раздельными
  IntentId, source sequence, Controller sequence, target revision и OperationId; bounded
  dedup/rate/ACK lifecycle и observation fallback сохранены.
- Native Chairman получил scoped Right/Left/PageUp/PageDown route до самостоятельного
  PowerPoint action. Реальные alternating/animation/burst/concurrent Labs и mixed
  baseline/new EXE observation fallback PASS; Native recovery и новый authority PASS.
- Cross-slide Unknown animation phase обновляет OOXML absolute slide без выдумывания
  step. Проверки, метрики, PENDING и handoff №14.1:
  `docs/architecture-v2/44_FLEET_INTERACTIVE_CONTROL_EXTENSION.md`.

## FIX №13.4.1 · 14 декабря 2026

- OOXML Chairman sync использует accepted outcome текущего Fleet handling; duplicate/stale/
  deferred/rejected не создают operations. Deferred slot повторно проверяет актуальность.
- Chairman corrections входят в local FIFO без второго intent/feedback; добавлен доказанный
  same-slide animation mapping и честный Unknown для неподдерживаемых/coalesced фаз.
- Реальные Tauri-only Labs проверяют перемежающиеся Next/Previous, три Appear и Native recovery;
  React static preview больше не возвращает старый `browse` после внешнего SelectSlide.
- Production Drag & Drop — OWNER PASS; прежний automated Explorer FAIL остаётся P2 без изменения
  production implementation. Проверки, метрики, PENDING и handoff №14:
  `docs/architecture-v2/43_SHARED_CHAIRMAN_CORRECTNESS.md`.

## Пакет №13.4 · 14 декабря 2026

- Operator и один назначенный Native Chairman могут поочерёдно управлять PPTX без перехвата;
  Operator actions сохраняют назначение и распространяются на всю группу. Chairman observation
  синхронизирует OOXML и остальных Agent без обратного эха; AuthorityEpoch привязан к operations.
- Static PPTX preview получает явный material/slide target и автоматически заменяет thumbnail
  читаемым LARGE cache resource; после Close сохраняется подтверждённый текущий слайд.
- Controller восстанавливает/корректирует геометрию по work area и DPI; native Drag & Drop принимает
  файлы только через левую панель «Материалы» по фактическим координатам target.
- Исправлен Offline Skipped reconciliation и подключён ранее неисполнявшийся Chairman test suite.
- Проверки, реальные traces/screenshots, ограничения Protocol 4 и PENDING:
  `docs/architecture-v2/42_SHARED_CHAIRMAN_CONTROL.md`.

## Пакет №13.3 · 13 декабря 2026

- Reconnect/Restore используют актуальный absolute target и индивидуальный lifecycle Agent; старые
  relative actions не replay, OOXML semantic step не подменяет Native ClickIndex. Native recovery
  публикует отдельный слайд и неизвестную animation phase.
- NativeAction baseline обновляется перед dispatch; timeout маршруты едины, skipped participants
  учитываются, stale terminal не переписывает новый per-Agent projection.
- Автоматические test profiles укладываются в лимит 48 вместе с дочерним suffix; diagnostic startup
  завершает ошибку без модального OK. LARGE preview readiness автоматически заменяет thumbnail.
- Controller получил native Tauri Drag & Drop через существующий AddMaterials, без новых filesystem
  capabilities и отдельного MaterialService.
- 189 Coordinator regressions, 16 OOXML Host, Debug probes и реальный Native restart/RestoreDevice
  PASS. Same-host перекрытый Raster paint, физический Drag & Drop и два Native Agent PENDING.
  Подробности: `docs/architecture-v2/41_PPTX_RECOVERY_AND_RESTORE.md`.

## Пакет №13.2 · 13 декабря 2026

- Локальные navigation intents образуют bounded FIFO 32; out-of-order outcomes буферизуются
  внутри очереди и применяются в авторитетном порядке. Current/last navigation и terminal
  history разделены.
- Каждый Native Agent получил собственную operation identity, queue 4 и один in-flight.
  Медленный/offline Agent не блокирует OOXML и быстрых Agent; transport rejection, timeout,
  Agent OFF и stale ACK дают явный terminal без повторного неопределённого Next.
- SlideChanged отменяет unsent relative actions и выполняет absolute GoToSlide после sent
  terminal. OOXML semantic step больше не присваивается Native ClickIndex; Raster получает
  только актуальный slide. AnimationCompleted по-прежнему не вызывает blind Next.
- Подтверждённое same-click отставание получает не более одной correction актуального intent;
  остальные неизвестные фазы публикуются как Unknown/RequiresReconciliation. API и существующий
  список устройств показывают per-Agent queue/progress/ACK/correction.
- 184 Coordinator regressions, 16 OOXML Host regressions, реальные Native COM diagnostics,
  Debug/Release probes и смешанный Tauri OOXML + Native+Raster WSS Lab PASS. Два физических Native
  Agent, pixel visual sync, reconnect/restore и Chairman остаются PENDING/№13.3–13.4.
  Подробности и метрики: `docs/architecture-v2/40_PPTX_MULTI_AGENT_SYNCHRONIZATION.md`.

## Пакет №13.1 · 13 декабря 2026

- Введены нейтральные NavigationOutcome и before/after observations с одним intent
  OperationId/EffectId. OOXML group navigation сначала получает фактический local outcome,
  затем выбирает Native/Raster действие через существующий ShowCoordinator.
- AnimationStarted вызывает один NativeAction, AnimationCompleted не вызывает blind Native
  Next, SlideChanged выполняет absolute target, Raster получает только slide. Unknown visual
  phase не выдаётся за confirmed synchronization; Fleet Protocol 4 сохранён.
- Реальные WebView2 long/automatic traces и Microsoft PowerPoint COM diagnostics подтвердили
  completion последней группы без смены слайда, отдельный Next после неё и переход blind
  Next после естественного завершения. Последний случай исключён отсутствием действия на
  AnimationCompleted.
- Close принимается при полном normal+critical outbound через bounded intent; повторный
  Close использует одну физическую операцию и завершает все EffectId. Claimed frontend
  navigation отменяется, stale Playing не реактивирует Closed generation.
- Проверки Debug/Release и ограничения: `docs/architecture-v2/39_PPTX_NAVIGATION_SEMANTICS.md`.
  Быстрые серии — №13.2, reconnect/Chairman — №13.3–13.4, физическая смешанная группа и
  попиксельная приёмка PENDING.

## Пакет №12 · 13 декабря 2026

- `.pptx/.ppsx` воспроизводятся pinned vendored OOXML Player непосредственно в центральной
  области production Tauri. Обычный StartShow больше не создаёт operator PowerPoint
  SlideShow; сохранены диагностический Native route, старые `.ppt/.pps`, Agent Native/Raster
  и COM export/thumbnails.
- Добавлены trusted OOXML resource/observation contracts и bounded bridge для
  LocalOpen/LocalStep/LocalClose/LocalRebind. Проверяются RuntimeInstanceId, MaterialId/SHA,
  group/generation/authority, player instance и EffectId; произвольный EffectResult из JS
  отсутствует. PPTX передаётся raw bytes с SHA/ZIP limits, без Base64/HTTP server.
- Next/Previous/GoTo идут через Application API. Сохранены завершение активной/последней
  animation group, автоматические группы, быстрые Next, standalone→group без пересоздания
  player, reload и подтверждённый Role Switch. Исправлена групповая локальная навигация
  через существующий PlaybackCommand::Step.
- Реальные WebView2 probes: 22-fixture corpus, long/automatic animations, A→B→A,
  PPTX↔PDF, close during Open, invalid/late identity, blocked external hyperlink,
  diagnostic group handoff и Controller→Agent PASS. Application API 40/40 Debug;
  физические Agent и попиксельная приёмка PowerPoint остаются PENDING. Полный отчёт:
  `docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md`.

## Пакет №11.4 · 12 декабря 2026

- В production Controller один встроенный проигрыватель PDF/Image/Video заменяет
  пользовательский локальный режим и отдельные media windows. StartShow работает без
  Agent/Fleet, готовые Agent участвуют автоматически и могут отключаться без остановки
  операторского decoder.
- PDF/Image идут через PreviewService/resource identity и подтверждение `img.onload`;
  standalone PDF поддерживает GoTo. Видео сохраняет libmpv/MFPlay на дочернем HWND Tauri,
  без JSON/Base64 frames и второго HTML player.
- Standalone→group использует LocalRebind с сохранением generation. Исправлены групповой
  VideoControl engine identity, Starting→Running race и host/video join confirmation.
- Application API probe 40/40 Debug, реальные PDF/Image/MP4/WebM GUI probes и screenshots;
  Release/физическая матрица перечислены в отчёте. PPTX сохранён до №12.
  Подробности: `docs/architecture-v2/36_EMBEDDED_OPERATOR_PLAYER.md`.

## Пакет №11.3 · 12 декабря 2026

- Controller и Agent переключаются из настроек Tauri в одном процессе/EXE. Единый
  `ShellState` владеет ролью и lifecycle; новая роль создаётся только после подтверждённого
  release и сохранения режима, Running публикуется после React readiness.
- Agent shutdown использует атомарный intent вне bounded queue; queued commands получают
  terminal cancelled. Повторные request_id проверяются при исполнении, frontend sequence
  защищает от повтора после eviction.
- Role Switch API 1 проверяет frontend session/RuntimeInstanceId, очищает subscriptions,
  сохраняет профиль/настройки/AgentId и блокирует запуск поверх Unconfirmed. Controller
  material workers и startup cleanup получили фактическое завершение.
- GDI frame confirmation учитывает результат StretchDIBits и принадлежность HWND/frame.
- Release build/probes, пять переходов, GUI Controller→Agent→Controller и close/reload PASS;
  физические форматы и индуцированные startup/Unconfirmed faults PENDING. Подробности:
  `docs/architecture-v2/35_TAURI_ROLE_SWITCH.md`.

## Пакет №11.2 · 12 декабря 2026

- Tauri стал GUI обеих ролей по умолчанию; Legacy требует `--ui legacy`, автоматического
  fallback на egui нет. React получает фактическую роль из Rust.
- Agent получил фоновый Runtime и компактный API 1: Fleet/cache/offline/show/scene/
  Chairman/Restore работают без egui Context и не создают Controller Runtime.
- PDF/Raster/Image переведены на RGBA frames и Win32/GDI сцену с подтверждением
  `WM_PAINT`; PowerPoint COM, libmpv, Protocol 4 и форматы данных сохранены.
- Добавлены compact light/dark React GUI, production/lifecycle/stage probes, реальные
  screenshots и измерения 1/2/5/10 Agent. Release build/probes и локальные Lab PASS;
  физическая приёмка форматов и Chairman/Restore PENDING. Подробности и baseline FAIL:
  `docs/architecture-v2/34_TAURI_AGENT_GUI.md`.

Пакеты №11/11.1 реализовали операторский React GUI на ApplicationClient и
SnapshotStore: `docs/architecture-v2/33_REACT_OPERATOR_GUI.md`.

## Architecture v2 — 2026-12

### Пакет №10.1.2 — Tauri Production Readiness

- Production Tauri автономен: feature `custom-protocol` включает встраивание
  `frontend/dist`; Release EXE не требует Node, npm, Vite или localhost.
  `build_release.ps1` собирает frontend и проверяет production feature.
- Добавлены `frontend_boot`, `frontend_ready` и `--tauri-production-probe`:
  подтверждается фактический mount React, первый Snapshot и IPC
  (API version, RuntimeInstanceId, revision, lifecycle), а не только окно/exit 0.
- Поздний `VideoEvent::Closed` после Close deadline освобождает `RetiredVideo`
  по generation/group/SHA, обновляет EngineResourceLedger и не дублирует
  terminal result. Новый Open блокируется до подтверждённого release либо
  позднего Closed.
- Preview loading привязан к стабильной identity ресурса
  (`PreviewUrlManager`/`usePreviewResource`): повторные Snapshot не отменяют
  актуальный fetch, поздние результаты отклоняются, Blob URL освобождаются,
  retry ограничен.
- PowerPoint Close probe проверяет фактический HWND закрываемого окна; пустой
  HWND не считается доказательством Close. SnapshotStore после
  `unknown_subscription` выполняет resync и создаёт новую подписку с backoff.
- Debug/Release executor matrix, API probes (39/37), frontend
  typecheck/selftests/build, Release без Vite, legacy Controller и Agent PASS;
  физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/32C_TAURI_PRODUCTION_READINESS.md`.

### Пакет №10.1.1 — стабилизация Tauri Execution Host

- PDF/Image Close фактически скрывает окно и очищает кадр; повторный Close
  классифицируется через EngineResourceLedger. PPTX/PDF target slide выполняется
  существующими COM/PDF механизмами, observed state не подменяется target.
  PPTX Ready отделён от VisibilityConfirmed.
- Видео события привязаны к generation ресурса; LocalVideoControl проходит
  identity. Seek подтверждается наблюдаемой позицией с допуском 1.0 с,
  Pause/Play/Stop/SetMuted — фактическими событиями backend. Добавлена
  `PlaybackDto.video` телеметрия с throttle 250 мс.
- Terminal results Open/Close очищают pending state и не дублируются по deadline;
  подтверждённое освобождение фиксируется в Ledger.
- SnapshotStore стал единым источником для диагностического App: идемпотентные
  start/stop, защита от поздних snapshot, EventGap retry/backoff, освобождение
  Blob URL. Добавлен `npm run selftest:store`.
- Debug/Release executor probes проверяют видимость PDF/Image/PowerPoint,
  observed slide и target 5, повторный Close/reopen, видеотелеметрию и
  offline export. Debug API probe — 39, Release — 37; Release build/probes,
  legacy Controller и Agent PASS. Физическая приёмка PENDING. Отчёт:
  `docs/architecture-v2/32B_TAURI_EXECUTION_HOST_STABILIZATION.md`.

### Пакет №10.1 — Windows execution host, preview/Raster и handoff №11

- Tauri Controller получил реальный Windows execution host: `StageHost` исполняет
  локальные PPTX/PDF/image/video effects, `PreviewHost` использует существующие
  PreviewEngine/PreviewWorker/PdfPreview/ThumbnailStore, готовит новый PPTX без кэша,
  image/video миниатюры и RasterPreparation. `EffectHost` направляет platform
  effects в StageHost; `OfflineHost` исполняет offline export через существующий ZIP
  worker, включая WaitingForRaster. Close подтверждается фактическим освобождением
  ресурса.
- `PlaybackRuntime` включён: StartShow без Fleet/Agent или при всех отключённых
  Agent использует существующий standalone playback, пустая группа не создаётся.
  Recovery проверяет готовность Raster PNG до Open.
- Snapshot участия различает `close_pending`, `close_confirmed`,
  `close_unconfirmed`, `actual_state_known`; observed slide не подменяется target.
  Participation state ограничен, неизвестный AgentId отклоняется.
- Frontend foundation: полные TypeScript DTO, единый client и `SnapshotStore`;
  окончательный React GUI не реализован.
- Debug executor probe проверил image/PDF/video/PPTX local stage, PPTX cache-miss
  preview/thumbnails и Raster. Debug API probe — 39 сценариев, Release — 37;
  Workspace checks, Release build/probes, auto-close, legacy Controller и Agent PASS.
  Физическая приёмка PENDING. Handoff:
  `docs/architecture-v2/32A_TAURI_EXECUTION_HOST_AND_GUI_HANDOFF.md`.

### Пакет №10 — Tauri 2 Controller shell и автоматическое участие Agent

- Production Tauri 2 Controller использует единственный Application Runtime/API;
  Agent остаётся на egui. Один EXE поддерживает `--ui tauri`, `--ui legacy` (default),
  `--mode agent` и legacy fallback при отсутствии WebView2.
- Application API P0: effects не теряются при Busy, shutdown разделяет thread stopped/
  resources confirmed/Unconfirmed, request sequence защищает от replay после eviction,
  submission не удерживает request-history mutex.
- Все online authorized Agent с `show_enabled` автоматически входят в Start plan.
  `SetAgentShowEnabled` точечно исключает/возвращает Agent через scoped Close и
  существующий recovery; ручное решение сохраняется при reconnect/смене материала/
  RestoreAll и не затрагивает sync/heartbeat.
- Snapshot `participation` разделяет connection/authorization/readiness/show_enabled/
  participation/showing/pending/error. Preview/thumbnail bytes идут raw Tauri resources.
- На момент №10 оставался блокер: локальный stage Controller (COM/HWND/PDF/video) в
  Tauri не hosted; эффекты возвращали явный Failed/Cancelled. Физическая приёмка PENDING.
  Документ: `docs/architecture-v2/32_TAURI_PRODUCTION_SHELL.md`.

### Пакет №9 — стабильный Application API

- Workspace расширен до 14 members и 13 libraries: `presentator-api` предоставляет
  Application API v1 поверх существующего Runtime, не создавая вторых владельцев.
  Добавлены typed UserCommand/secret inputs, runtime-planned Start, единая навигация,
  JS-safe identities, bounded correlation/cancellation и nonblocking submission.
- EventSeq/subscriptions/EventGap, stable snapshots/readiness, preview resources,
  trusted effect/lifecycle contracts и `--application-api-probe` реально используются.
  Frontend не получает ParticipantSeed, internal observations, transport handles или
  debug commands. Fleet Protocol 4, форматы, CLI, egui и один EXE сохранены.
- Workspace checks, два Debug Application probe, API probe 29/29, Release build и
  Release probes PASS; Release API diagnostics — 28 сценариев. Non-Windows API check
  PENDING по прежнему OpenSSL sysroot. Тесты, Clippy, audit, Fleet Lab и Vinteo smoke
  не запускались. Полный handoff №10: `docs/architecture-v2/31_APPLICATION_API.md`;
  машинный contract: `31_APPLICATION_API_CONTRACT.json`. Пакет №10 не начат.

### Пакет №8.4 — Application Runtime и завершение platform boundaries

- Workspace расширен до 13 members и 12 libraries: существующий Application Runtime
  и все владельцы выделены в реально используемую `presentator-application`.
  AudioPort/factory создаётся в runtime thread; Clock/secrets/config и нейтральные
  FileLock/ConfigFileLock/FileSafety передаются composition. Legacy и desktop probe
  отделены, queue/ledger и ImageBuffer invariants закреплены в Engine API.
- Normal dependencies Application/Fleet/Recovery/Vinteo не требуют Windows adapter;
  Recovery mutex захватывается и освобождается в writer-потоке. Protocol 4, форматы,
  CLI, один EXE и embedded payload сохранены.
- Workspace/`--locked` checks, feature/all-target checks, два Debug probe, Release
  build/probe и UI scan PASS. Девять neutral Linux checks PASS; Application/Fleet/
  Vinteo non-Windows PENDING по OpenSSL/ring toolchain. Итоговый аудит №8 и handoff
  №9: `docs/architecture-v2/30_APPLICATION_CRATE_AND_PLATFORM_BOUNDARIES.md`.
  Тесты, Clippy, audit, Fleet Lab и Vinteo smoke не запускались; пакет №9 не начат.

### Пакет №8.3 — Materials, Engine contracts и Windows adapters

- Workspace расширен до 12 members и 11 libraries: добавлены реально используемые
  `presentator-engine-api`, `presentator-materials` и `presentator-engines`.
  PDFium/Hayro renderer, neutral image buffers, preview/thumbnail caches и
  PowerPoint/Video/Audio contracts отделены от GUI без переписывания движков.
- Registry/display/PDFium перенесены в Windows adapter; Application освобождён от
  desktop Raster/Scene imports. COM workers, application owners, Protocol 4,
  форматы, один EXE и embedded payload сохранены.
- Workspace/`--locked` checks, отдельные crate checks, два Debug probe, Release
  build/probe и UI scan PASS. Neutral Linux checks PASS; Fleet/Vinteo non-Windows
  PENDING по OpenSSL/ring toolchain. Подробности, метрики и handoff №8.4:
  `docs/architecture-v2/29_MATERIALS_AND_ENGINE_BOUNDARIES.md`. Тесты, Clippy,
  audit, Fleet Lab и Vinteo smoke не запускались; пакет №8.4 не начат.

### Пакет №8.2 — Fleet и Recovery boundaries

- Workspace расширен до 9 members и 8 libraries: добавлены реально используемые
  `presentator-fleet` и `presentator-recovery`; прежние application owners и один EXE
  сохранены. Protocol 4, `.fleet` 2, pack 1 и recovery format v1 не изменены.
- Fleet отделён от GUI/App/desktop profile/Windows capabilities и classic network;
  SecretProtector и platform information передаются явно, слабый не-Windows CSPRNG
  удалён. Durable recovery сохраняет ordering, atomic write, locks, debounce и flush.
- Workspace/`--locked` checks, отдельные crate checks, два Debug probe, Release
  build/probe, UI scan и `git diff --check` PASS. Не-Windows check PENDING; физическая
  приёмка не повторялась. Подробности, метрики и handoff №8.3:
  `docs/architecture-v2/28_FLEET_AND_RECOVERY_BOUNDARIES.md`. Тесты, Clippy, audit,
  Fleet Lab и Vinteo smoke не запускались; пакет №8.3 не начат.

### Пакет №8.1 — платформенные основания

- Workspace расширен до 7 members: добавлены реально используемые
  `presentator-storage`, `presentator-diagnostics`, `presentator-vinteo` и
  `presentator-platform-windows`; прежние core/PPTX и один EXE сохранены.
- LocalTime/Clock и SecretProtector вынесены в neutral contracts; GetLocalTime,
  Windows named/config locks и единственная DPAPI-реализация локализованы в adapter.
- Storage не знает Fleet/UI, Diagnostics получает path/Clock/version из composition,
  Vinteo models освобождены от egui, Fleet больше не использует Vinteo credentials.
  `VinteoService` и Application Runtime не перемещены; форматы и worker policy сохранены.
- Workspace/`--locked` checks, отдельные crate checks, два Debug probe, Release
  build/probe, UI scan и `git diff --check` PASS. Не-Windows check PENDING.
  Подробности, метрики и handoff №8.2:
  `docs/architecture-v2/27_PLATFORM_FOUNDATIONS.md`. Тесты, Clippy, audit, Fleet Lab
  и Vinteo smoke не запускались; пакет №8.2 не начат.

### Пакет №7 — Cargo Workspace и независимые libraries

- Создан Workspace с общим Cargo.lock: корневой binary package `presentator`,
  `presentator-core` и `presentator-pptx`; default root commands и один EXE сохранены.
- Material/navigation, AppMode, Instant-based Timer/TimerInfo и PPTX XML analysis
  перенесены в реальные независимые crates без GUI/Windows dependencies.
- Production использует единственные реализации через совместимые re-exports;
  Protocol 4, форматы, CLI, application contracts и тестовые сценарии сохранены.
- Coverage/verify/export/UI-scan scripts охватывают `crates/`; конкретная карта
  устранения оставшихся циклов и handoff №8 подготовлены.
- Workspace/`--locked` checks, feature driver, package checks, два Debug probe,
  Release build/probe, UI scan и `git diff --check` PASS. Подробности, метрики и
  фактические проверки: `docs/architecture-v2/26_CARGO_WORKSPACE.md`. Тесты, Clippy,
  audit, Fleet Lab и Vinteo smoke не запускались; пакет №8 не начат.

### Пакет №6 — структурная реорганизация модулей

- Созданы логические группы `core`, `materials`, `engines`, `platform/windows`,
  `storage`, `diagnostics`, `network` и `ui/{controller,agent,classic,common}`;
  Application/Fleet/Vinteo owners и Protocol 4 сохранены.
- Перенесены 117 файлов, тестовые suites сохранены рядом с модулями или в
  `test_support`; обновлены crate/include paths и рекурсивный UI symbol scan.
- `main.rs` уменьшен с 2514 до 1806 строк механическим выделением `bootstrap.rs`
  и `ui/shell.rs`; App и порядок lifecycle не переписывались.
- `cargo check`, all-targets, feature, Debug/Release probes, Release build,
  UI scan и `git diff --check` PASS. Тесты, Clippy, audit, Fleet Lab и Vinteo
  smoke не запускались. Cargo Workspace/Tauri/React/OOXML не начинались.
- Подробности: `docs/architecture-v2/25_MODULE_REORGANIZATION.md`.

### Пакет №5.7 — итоговый аудит и Release

- SceneService: closing-группа не считается новым материалом; поздний Close не
  перекрывает новое намерение; per-target сцены и scope других Agent
  сохраняются; Timer обновляет только Timer-target; SceneStatus проверяет
  registry session/operation, duplicate Accepted и bounded Applied deadline.
- Vinteo: Rejected validation вместо Accepted, Controller-only guard,
  begin/finish shutdown после остальных результатов, stale-generation probe.
- Offline: generation-aware Cancel, нормализация destination, Raster
  WaitingForRaster/ReadyToExport в сервисе, bounded retry terminal Finished.
- Debug и Release application probe выполнены; Release EXE собран.
- Физическая приёмка принята владельцем на Controller и двух Agent:
  `docs/architecture-v2/23_PACKAGE5_ACCEPTANCE.md`; отставание фазы анимации при
  быстрых Next отложено до №13; handoff №6: `24_PACKAGE5_AUDIT_AND_HANDOFF.md`.
- Тесты, Clippy, audit, Fleet Lab, Vinteo smoke не запускались.

### Пакет №5.6.5B — Scene application ownership

- `application::scene::SceneService` владеет desired/confirmed сценой,
  зафиксированным scope Agent, pending/unresolved, revision/operation/session,
  reconnect reconciliation, локальным экраном и таймером. `App.remote_scene`
  удалён; GUI читает `ApplicationSnapshot.scene` и отправляет
  `AppCommand::Scene`.
- Close → Scene, обработка `FleetEvent::SceneStatus`, `SceneMaterialStarted` и
  reconnect выполняются в Runtime. GUI больше не вызывает `send_scene` и не
  владеет `apply_scene_status`/`scene_reconcile_*`.
- `ScheduledTask::SceneTick` обслуживает сцены без egui repaint;
  `StageState.screen/timer` — adapter-проекция. Таймер сохраняет countdown/
  stopwatch, pause/resume/reset и reconnect elapsed.
- Shutdown сохраняет pending-намерение, не выдаёт отправку за применение и не
  отправляет дополнительные сцены.
- Probe: 24 сценария проверены, `13_pending_close` и `14_rejected_close` —
  PENDING. `cargo check`, all-targets, feature, probe, `scan_ui_symbols.py`,
  `git diff --check` PASS. Тесты, Clippy, audit, Fleet Lab, Vinteo smoke и
  Release не запускались.

### Пакет №5.6.5A — Vinteo application ownership

- `application::vinteo::VinteoService` владеет cfg/cfg_path, сессионным
  секретом, generation, requested/diagnostic, worker handle/rx, availability/
  auth/call, freshness, pending и origin-aware unresolved, reconnect,
  favorites, credentials, status/error и shutdown lifecycle.
- GUI `VinteoState` оставлен как форма, визуальные drafts и read-only
  projection; production GUI отправляет `AppCommand::Vinteo`. Пароли не
  попадают в snapshot, Debug, журнал или события.
- `ScheduledTask::VinteoTick` обслуживает события и сроки независимо от egui
  repaint; `poll_vinteo`/`vinteo_sync` больше не вызываются из production
  update.
- Сохранены отсутствие автоподключения, отсутствие HangUp при Disconnect и
  shutdown, отсутствие автоматического повтора неоднозначных команд,
  разовая диагностика и generation/operation identity.
- Probe: 19 сценариев через production service + MockApi; stale generation —
  PENDING; физическая совместимость Vinteo — PENDING.
- `cargo check`, all-targets, feature `stage761-test-driver`, probe,
  `scan_ui_symbols.py`, `git diff --check` PASS. Тесты, Clippy, audit, Fleet
  Lab, Vinteo smoke и Release не запускались.

### Пакет №5.6.5 — исправления Offline, Preview, Raster, Sync

- Offline Export Pending сохраняет CommandId и точное намерение; Rejected/
  Cancelled не запускают ZIP. Cancel адресован generation; поздние Started/
  Progress не возвращают Cancelled в Running, duplicate Finished не
  переписывает terminal outcome; второй Export не перезаписывает lifecycle.
- Preview ObserveLocalSlide привязан к MaterialId/SHA/EngineGeneration;
  Busy/Rejected не считается доставкой.
- Raster Cancel вызывается при удалении материала/отмене offline export;
  `all_agents` отличает фоновую подготовку для всех от адресного набора.
- Sync Start запрещён после StopPending/Unconfirmed.
- Vinteo перенесён в №5.6.5A; Background/Timer/Clock/BlackScreen не
  перенесены, блокеры — в
  `docs/architecture-v2/21_REMAINING_SERVICES_SEPARATION.md`.
- `cargo check`, all-targets, feature `stage761-test-driver`, probe,
  `scan_ui_symbols.py`, `git diff --check` PASS. Тесты, Clippy, audit, Fleet
  Lab, Vinteo smoke и Release не запускались.

### Пакет №5.6.4 — Preview, Raster и Offline ownership

- `PreviewService` владеет активным target, выбором строки, generation,
  desired slide, приоритетом и thumbnail plan; активный показ имеет приоритет
  над выбранной строкой, standalone учитывается, видео не получает слайдовую
  семантику.
- `RasterService` владеет active need, explicit prepare/cancel, recovery target
  и Selective Sync targets; платформенный RasterPreparation исполняет PNG
  export. Sync worker получает адресные `targets`.
- `OfflineExportService` владеет Controller export request/plan/warnings/
  progress/terminal; существующий ZIP worker запускается adapter'ом.
  `OfflineImportService` — независимый Agent import на существующем
  SharedCache.
- Исправлены замечания №5.6.3: свежий sync worker привязывается к новому
  Controller без остановки, terminal overflow хранит адресные Unconfirmed,
  shutdown различает NeverStarted/Running/StopPending/ConfirmedStopped/
  Unconfirmed.
- `cargo check`, all-targets, feature `stage761-test-driver`, probe,
  `scan_ui_symbols.py`, `git diff --check` PASS. Тесты, Clippy, audit, Fleet
  Lab, Vinteo smoke и Release не запускались.

### Пакет №5.6.3 — PlaybackRuntime closure и Fleet Sync owner

- Close для отменённого/уже освобождённого поколения получает адресный terminal
  через `EngineResourceLedger`; неизвестное состояние остаётся `Unconfirmed`.
- Terminal engine observations отделены от промежуточных, не вытесняются ими и
  при переполнении превращаются в адресный Unconfirmed.
- LocalStep подтверждается COM `NativeActionCompleted` по request_id, PDF —
  фактической отрисовкой, Image — terminal outcome, VideoControl — Pos/Stopped
  или Unconfirmed. Deadline недоставленных Open/Close не продлевается вечно.
- `PlaybackSnapshot.correction` переносит policy коррекции в Application Runtime;
  adapter исполняет адресное решение, сохраняя Chairman/Restore.
- `application::sync::SyncService` владеет Fleet sync worker, desired set,
  generation-aware asset identity, transfer policy/retry, per-Agent readiness и
  shutdown confirmation. GUI получает sender существующего worker'а и читает
  `ApplicationSnapshot.sync`; Fleet Protocol 4 не менялся.
- `ShutdownReport` разделяет confirmed/unconfirmed playback release и содержит
  sync outcome. Audio `release_confirmed` всегда отделён от `stop_posted`.
- `cargo check`, `cargo check --all-targets`, feature `stage761-test-driver`,
  probe, `scan_ui_symbols.py` и `git diff --check` PASS. Тесты, Clippy, audit,
  Fleet Lab, Vinteo smoke и Release не запускались.

### Пакет №5.6.2 — playback stabilization, Audio и общий Fleet set

- PlaybackRuntime: terminal Close/Open observations доставляются адресно
  независимо от ветки GUI tick, добавлены bounded redelivery, CloseCurrent
  suppression, ReopenCurrent standalone, retry при backpressure и отмена
  устаревшего LocalOpen до adapter execution.
- Standalone Step/VideoControl переведены на `AppCommand::Playback` и
  `PlatformEffect::LocalStep/LocalVideoControl`; прямые GUI-вызовы adapter'а
  больше не являются production-маршрутом.
- Audio playlist/policy перенесён в `application::audio`; `audio::Audio`/libmpv
  остаётся платформенным движком. GUI читает `ApplicationSnapshot.audio`.
- Fleet material publication объединена в один `SyncMaterials` с материалами
  `i:` и аудио `a:`, generation и `RepublishSync`.
- `ShutdownReport` содержит playback/audio outcomes. PreviewEngine queue,
  Vinteo lifecycle и Offline jobs не перенесены; точные блокеры:
  `docs/architecture-v2/21_REMAINING_SERVICES_SEPARATION.md`.
- `cargo check`, `cargo check --all-targets`, feature `stage761-test-driver`,
  probe, `scan_ui_symbols.py` и `git diff --check` PASS. Тесты, Clippy,
  audit, Fleet Lab, Vinteo smoke и Release не запускались.

### Пакет №5.6.1 — application-owned playback lifecycle

- `PlaybackRuntime` перенёс из egui App решения об открытии, закрытии и замене
  локального движка: generation, pending open, Close A → Open B, failed/
  unconfirmed, retired, deadlines и shutdown. GUI использует
  `AppCommand::Playback`, `PlatformEffect::LocalOpen`/`LocalClose` и
  `PlaybackLifecycleSnapshot`; production-вызовы прямого open/close из GUI
  отсутствуют.
- Закрыты замечания FIX №5.5.1: индивидуальные deadline OperatorPpt/AgentShow
  NativeAction, terminal correlation `status.operation_id`, stale Offline,
  application-assigned generation, generation-aware material coalescing,
  резерв terminal results и публикация sync generation вместе с набором.
- `cargo check`, `cargo check --all-targets`, feature `stage761-test-driver`,
  application probe, `scan_ui_symbols.py` и `git diff --check` PASS. Тесты,
  Clippy, audit, Fleet Lab, Vinteo smoke и Release не запускались; физическая
  приёмка отложена до №5.7. Подробности:
  `docs/architecture-v2/20_ENGINE_OPERATOR_SEPARATION.md`.

### Пакет №5 — отделение прикладной логики (частично)

- **5.3:** `FleetService` стал единственным потребителем authoritative
  `Receiver<FleetEvent>` и владельцем `AgentRegistry`; GUI читает
  `FleetSnapshot` и bounded `FleetForward`. `ShowCoordinator` пока остаётся в
  GUI: нужны effect ports и ShowSnapshot. Это частичный результат 5.3.
- P0: timeout команды больше не выдаётся за отказ
  (`Pending`/`CommandId`/`command_result`), shutdown использует stop flag без
  блокировки GUI и публикует `ShutdownReport`, OperationRegistry имеет жёсткие
  лимиты active/history.
- Добавлен `src/application/`: bounded command/event queues, snapshot с
  revision, OperationRegistry, независимый deadline scheduler и runtime-поток.
- `ActiveShowStore`, prompt восстановления, load/flush/discard, 250-мс
  observation и finish poll перенесены из GUI в runtime; `App` уменьшился с
  57 до 48 полей. Fleet, ShowCoordinator, материалы, Vinteo и движки пока
  остаются в legacy-адаптере egui.
- Runtime подтверждает остановку отдельным флагом ShutdownBarrier; timeout не
  считается завершением. Добавлен headless `--application-probe`.
- `cargo check`, `cargo check --all-targets`, feature `stage761-test-driver` и
  probe PASS; тесты, Clippy, audit и полный Release не запускались. Границы и
  метрики: `docs/architecture-v2/17_APPLICATION_SEPARATION.md`.

### Пакет №4 — реорганизация тестов

- Крупные suites разнесены по функциональным модулям; добавлены только небольшие
  общие App/temp builders. Перемещены 1084 функции, 316 получили функциональные имена.
- Доказанные повторы Host Open, pinned alias, Esc и Shutdown объединены без
  ослабления assertions; уникальные и 47 ignored/native-сценарии сохранены.
- Test-only wrappers переведены на `cfg(test)` или удалены при доказанной
  невызываемости; `dead_code` сокращён с 74 до 46.
- `cargo check --all-targets` PASS; тесты, native, Clippy, audit и Release не
  запускались. Реестр и метрики: `docs/architecture-v2/16_TEST_REORGANIZATION.md`.

### Пакет №3 — очистка проекта

- Удалён невызываемый `src/ui_net.rs` и старые сетевые окна/баннера из `ui.rs`.
- Удалены только тесты этих исчезнувших элементов; старый транспорт, DTO и
  совместимость конфигураций сохранены для разбора в пакете №4.
- Ручной Base64 в Vinteo заменён уже существующей зависимостью `base64`.
- 32 локальных снимка `.presentator-preview-*` удалены после подтверждения
  побайтового совпадения с исходной fixture; уникальные fixtures сохранены.
- `AGENTS.md`, `PROJECT.md` и `docs/README.md` сокращены до действующих правил,
  состояния и ссылок. Исторические документы не потеряны.
- Прямые зависимости и сторонний OOXML не удалялись: неиспользованность не
  доказана. Проведён `cargo check --all-targets`, тесты не запускались.
- Метрики, доказательства и оставшиеся кандидаты:
  `docs/architecture-v2/15_CLEANUP_RESULTS.md`.

### Пакеты №2, №2.1 и FIX №2.1.1 — OOXML/Tauri/WebView2

- Создан изолированный `prototypes/ooxml-controller/`; production Presentator
  и Fleet не изменялись.
- Закреплён ChristopherVR/ooxml commit
  `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`, сохранены исходники, патчи,
  vendored dist, locales, lock-файлы, LICENSE/NOTICE и third-party notices.
- Подтверждены локальный рендеринг, forward-анимации, триггеры, встроенные
  медиа, offline assets, Tauri 2 + WebView2 и вариант B одного EXE.
- Локальная source-сборка добавила правдивое step state, ограниченную очередь,
  поколения/отмену, lifecycle и ленивые миниатюры.
- Исправлены Next на последней анимации, базовый Previous и Next во время
  автоматически запущенной группы. FIX №2.1.1 прошёл физическую проверку
  владельца в проверенных сценариях.
- Решение — **C: контролируемый пилот**; немедленная замена операторского
  PowerPoint — NO-GO. Внутренние гиперссылки и сложный backtrack остаются
  ограничениями.
- Документы: `docs/architecture-v2/13_OOXML_FEASIBILITY.md` и
  `docs/architecture-v2/14_OOXML_PLAYER_CONTROL.md`.

### Пакет №1 — архитектурный аудит

- Зафиксированы 30 подсистем, связанность GUI, границы операторского PowerPoint,
  инвентарь кода/тестов/зависимостей и безопасный план из 22 пакетов.
- Спроектированы целевой Cargo Workspace, Application API, engine adapters и
  изоляция Windows. Это проектные документы, а не уже выполненная миграция.
- Входная точка: `docs/architecture-v2/README.md`.

## 3.2.0 — Fleet, оператор и мультимедиа

Основные изменения ветки `v3.2`:

- Controller/Agent в одном EXE, изолированные профили, CLI и локальный Fleet Lab.
- Fleet Protocol 4: WSS/TLS, certificate pinning, индивидуальные HMAC-секреты,
  приглашения, heartbeat, reconnect и session-bound команды.
- Автоматическая синхронизация материалов, проверенный SHA-256 cache, pin,
  отмена, ограничение скорости/параллелизма и докачка с частичным checkpoint.
- `.fleet` версии 2 и `.presentatorpack` версии 1; безопасный офлайн-импорт не
  смешивается с сетевыми `.part` и pinned-объектами.
- Удалённый Native PowerPoint, затем PDF, изображения и видео; фактические
  позиции и подтверждаемое закрытие.
- Одна управляемая группа, абсолютные GoTo, ручная синхронизация, Force Finish,
  retired runtime, Restore и recovery после reconnect/аварии Controller.
- Встроенное и отдельное рабочее место оператора, миниатюры, предпросмотр,
  таймер, материалы и устройства.
- Native-анимации, встроенные медиа, Chairman Lock, групповой видеопульт и Seek.
- Raster PowerPoint как последовательность PNG с per-Agent режимом и восстановлением.
- Удержание окон, Z-order, фокус, фон/часы/таймер Agent и ShutdownBarrier.
- Серия FIX №6 устраняла подтверждённые дефекты HWND, COM lifecycle, навигации,
  быстрых Next/Previous, Hide/Show, миниатюр, recovery и видео. Межпроцессный
  SetParent/PptHost был экспериментом и удалён; Controller не участник показа.

Физическая приёмка этапа 3: **16 PASS, 0 FAIL, 9 SKIP**; пропущенные сценарии
перенесены на оборудование. Для многих последующих FIX физическая приёмка остаётся
PENDING/SKIP и не должна быть представлена как PASS.

Основные первичные документы:

- `docs/design/FLEET_INTEGRATION.md`, `docs/design/FLEET_SECURITY.md`;
- `docs/design/STAGE6_PROGRESS.md`, `docs/design/STAGE7_PROGRESS.md`;
- `docs/design/STAGE7_6_PROGRESS.md`, `docs/design/STAGE8_PROGRESS.md`;
- `docs/design/STAGE8_11_FIX6_PROGRESS.md`;
- `docs/design/STAGE7_IMG_PROGRESS.md`, `docs/design/STAGE7_CHAIR_PROGRESS.md`;
- `docs/design/STAGE6_9_OFFLINE_PACK.md`;
- `docs/testing/FLEET_LAB.md`, `docs/testing/STAGE8_11_FIX6_ACCEPTANCE.md`.

## 3.1.0 — Vinteo

- Добавлена интеграция Vinteo ГТ2-1080: подключение, вызовы, завершение участника,
  диагностика, восстановление связи и DPAPI-хранение пароля.
- Протокол физически проверен на ГТ2-1080 ПО 2.9.7.1; исторические ручные серии
  — 16/16 и 28/28. Это не повторная проверка текущего HEAD.
- Документы: `docs/design/VINTEO_INTEGRATION.md`,
  `docs/testing/VINTEO_TESTING.md`, `docs/releases/3.1.0.md`.

## 3.0.x — интерфейс и совместимость

- 3.0.0: обновлённый интерфейс, светлая/тёмная темы, разделение состояния App.
- 3.0.1: компактность шапки, списка и предпросмотра после проверки на двух ПК.
- 3.0.2: белый фон плеера в тёмной теме и сброс курсора при смене роли окна.
- 3.0.3: закрытие молчащих соединений и раздельные временные файлы настроек.
- Подробности: `docs/releases/`.

## Ранние этапы

- Локальный показ PowerPoint/PDF/видео/изображений, аудиоплеер, фон, таймер,
  часы, мониторы, фокус и одно-EXE packaging развивались в этапах 1–17.
- Исторические SetParent/HWND эксперименты не описывают текущую архитектуру;
  действующие ограничения приведены в `PROJECT.md`.
- Отчёты, патчи и исходные проверки сохранены в `docs/history/`,
  `docs/design/` и `docs/testing/`.
- Индекс: `docs/README.md`; открытые задачи: `docs/backlog.md`.

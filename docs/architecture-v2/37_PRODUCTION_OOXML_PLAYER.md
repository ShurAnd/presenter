# Пакет №12 — Production OOXML Player / Presentator Slide Engine

> Актуализация №14.1: поддерживаемые внутренние hyperlinks уже реализованы; HTTP/HTTPS
> требуют явного подтверждения, остальные внешние routes блокируются. Ниже сохранён baseline
> пакета №12. Текущая capability/security matrix:
> [45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md](45_PPTX_HYPERLINKS_AND_INTERACTIVE_REGIONS.md).

Дата: 13 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `896ea39ebb509dd07655398b30e21c74ee447b96`.
Стартовое дерево было чистым. Пакеты №13 и №14 не реализуются в этом документе.

Статус: **технически реализован в проверенном объёме; ожидается внешнее ревью**.
Физическая приёмка владельцем, попиксельная сверка с PowerPoint и несколько
физических Agent остаются PENDING.

## 1. Результат

`.pptx` и `.ppsx` открываются непосредственно в центральной области production
Tauri Controller. Обычный `StartShow` не создаёт отдельный Microsoft PowerPoint
SlideShow. Статическое preview остаётся для выделенного, но не запущенного PPTX.

Сохранены один Application Runtime, PlaybackRuntime, ShowRuntime и ShowCoordinator,
единый StartShow и единые Next/Previous/GoTo через Application API. Agent продолжает
использовать Native PowerPoint/Raster, Protocol 4, recovery, Chairman и Restore.
COM export, thumbnail preparation и Raster pipeline не заменены.

Старые `.ppt/.pps` идут прежним Native route. Для `.pptx` Native route сохранён в
`--tauri-executor-probe` как явный diagnostic fallback; ошибка OOXML не вызывает
скрытый Native fallback.

## 2. Upstream и vendored modifications

| Компонент | Версия/revision |
|---|---|
| ChristopherVR/ooxml | `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996` |
| `pptx-vanilla-viewer` | 4.10.1, local build `4.10.1-presentator.1` |
| `ooxml-core` | 2.14.1 |
| `ooxml-ui` | 2.13.1 |
| Vendored dist SHA-256 | `ab581947c1ea8bea1d0f8f37007dad1b86aed472abfafa025e12b3994fae2190` |
| npm lock | `frontend/package-lock.json` |

Production Vite направляет `pptx-vanilla-viewer` в существующий
`prototypes/ooxml-controller/vendor/pptx-vanilla-viewer/dist/index.js`; npm-пакет
4.10.1 используется для опубликованных типов. Произвольная последняя версия не
устанавливалась.

Сохранены изменения пакетов №2.1/2.1.1:

- tracked animation controller и базовый step-level Previous;
- in-container presentation API и фактическое presentation state;
- завершение последней активной animation group без одновременной смены слайда;
- единый proxy, регистрирующий ручные и автоматически запущенные группы;
- generation/cancellation semantics проверенного adapter;
- `advanceMainSequence` shim с исходным upstream seek path.

Patches 0001–0005 остаются в vendored prototype. `frontend/src/players/ooxml/vendor.ts`
содержит production shim. Редактор, AI/collaboration UI, mock FleetSimulator,
PresentationStore и OOXML thumbnail cache прототипа в production не перенесены.
Apache-2.0 LICENSE, NOTICE и third-party notices включены в `frontend/public/licenses/`
и попадают в embedded `dist`.

## 3. Production architecture

```text
React input → ApplicationClient UserCommand
            → Application Runtime / ShowRuntime / PlaybackRuntime
            → PlatformEffect LocalOpen/LocalStep/LocalClose/LocalRebind
            → EffectHost → OoxmlHost (bounded trusted execution bridge)
            → ooxml_player_attach/pending
            → lazy OoxmlPlayer → OoxmlAdapter → vendored viewer

viewer DOM/state → OoxmlPlayerObservation
                 → OoxmlHost identity/operation validation
                 → LocalEngineObservation + internal EffectResult
                 → PlaybackRuntime / ShowCoordinator → Snapshot
```

`src/ui/tauri/ooxml.rs` не владеет показом, материалом, Fleet или целевой позицией.
Это исполнительный registry с максимум 32 operations и 256 retained outbound commands.
Он не создаёт второй PresentationStore или Runtime. JavaScript не получает AppCommand
и не передаёт произвольный EffectResult.

`frontend/src/players/ooxml/` содержит:

- `OoxmlPlayer.tsx` — attach, resource load, serial effect executor, Close/Reload;
- `adapter.ts` — единственная граница vendored viewer;
- `navigation.ts` — одна operation за раз, без независимого бизнес-authority;
- `lifecycle.ts` — bounded observations и error mapping;
- `resources.ts` — opaque identity и raw bytes;
- `types.ts` — JS-safe DTO;
- `vendor.ts` — исправление `advanceMainSequence`.

Lazy chunk не загружается в Agent role и не входит в обычный startup Controller bundle.
Вторая навигационная панель, editor workflows и отдельное окно не создаются. Существующие
стрелки, поле страницы, thumbnails и keyboard handler остаются общими.

## 4. Resource loading и security

`OoxmlResourceRef` связывает RuntimeInstanceId, MaterialId, SHA-256,
EngineGeneration, GroupId и opaque resource id. Дополнительно проверяются player
instance, MaterialKind и актуальный PlaybackLifecycle. Frontend path не передаётся.

Trusted `WorkflowAdapter` читает только зарегистрированный источник. Проверки:

- размер 1 байт…256 МиБ и сигнатура `PK\x03\x04`;
- повторный SHA-256 прочитанных bytes;
- `.pptx/.ppsx`, наличие `ppt/presentation.xml`;
- не более 8192 ZIP entries;
- не более 512 МиБ на entry, 1 ГиБ суммарно и коэффициент декомпрессии до 300
  для entries больше 1 МиБ.

Bytes идут через Tauri `ipc::Response`, без Base64 JSON и production HTTP server.
Viewer требует полный ArrayBuffer: Rust Vec, IPC ArrayBuffer и внутренние ZIP/media
копии могут coexist во время Open. Это ограничение памяти; 256 МиБ является верхним
пределом контейнера, а не обещанием небольшого RAM. Streaming parser не реализован.

PPTX считается недоверенным документом. Используются `readOnly`, `editable:false`,
`showToolbar:false`, `allowExternalContent:false`, `googleFonts:false`. Macros и
PowerPoint automation не исполняются. Filesystem/shell capabilities не добавлены;
CSP разрешает только self/blob media и Tauri IPC. Внешние hyperlinks отклоняются,
`onHyperlinkClick` возвращает false; внешняя навигация не разрешена. Внутренние
`ppaction://hlinksldjump` остаются unsupported из-за ограничения parser.

Close инвалидирует adapter generation, отменяет pending load, уничтожает viewer,
останавливает state timers/listeners и Blob URLs внутри viewer, очищает DOM и отзывает
player resource access. React unmount сам по себе terminal Close не подтверждает.
Поздние observations отклоняются по player/material/group/generation/authority/EffectId.

## 5. Open/Close/Cancel и Reload

Open подтверждается после bytes, `onLoad`, in-container presentation, восстановления
целевого слайда и двух animation frames с непустым видимым `.pptxv-stage`. Получение
bytes или React mount успехом не считается. Load ограничен 60 секундами; Runtime Open
имеет прежний deadline. Ошибка возвращает Failed, а не бесконечный Loading.

Close во время загрузки отменяет viewer promise и поздний callback. После №12.1
LocalClose обрабатывается до обычных admission-проверок, отменяет навигацию того же
EngineGeneration и использует критический outbound reserve. Подтверждение Closed
возвращается после фактического `viewer.destroy()` и очистки host. A→B ждёт Close A
через существующий PlaybackRuntime.

Reload не создаёт Runtime. Новый player instance привязывается к прежней engine
generation и получает последнюю наблюдаемую slide/click позицию. Точная CSS-фаза
активной анимации не восстанавливается и не выдумывается; `stepIndex` появляется
только из фактического viewer state после повторного Open.

Controller→Agent сначала выполняет OOXML Close, пока owner ещё ControllerRunning,
затем подтверждает release и только потом меняет роль. При неудаче новая роль не
создаётся. Это исправляет промежуточный FAIL, когда owner становился Switching до
frontend observation. Window shutdown использует тот же ранний Close.

## 6. Observations и identity

`OoxmlPlayerObservation` включает API/Runtime identity, player instance,
MaterialId/SHA, EngineGeneration, GroupId, AuthorityEpoch, optional EffectId,
operation outcome, Loading/Ready/Playing/Closing/Closed/Failed, observed slide,
total slides, observed step/count, animationRunning и bounded error.

Все u64 — канонические decimal strings. Номер слайда не является operation identity.
Open Completed требует фактический слайд. Navigation Completed требует фактическую
позицию. Close Completed требует Closed и совпадающий EffectId ожидающей операции Close;
Closed без EffectId отклоняется и не освобождает Lease/Player. Terminal effect удаляется
перед доставкой, поэтому повторный callback не создаёт второй terminal result. Observation
не порождает новый пользовательский Next и не подтверждает удалённых Agent.

`PlaybackLifecycleSnapshot.engine` различает `ooxml-powerpoint` и
`native-powerpoint`. Standalone NavigationDto публикует Next/Previous/GoTo и
`total_slides` из зарегистрированного материала. Observed position не подменяется
requested target.

## 7. Навигация и animation semantics

Один пользовательский input вызывает один Application API intent. В пакете №12 Group Next/
Previous/GoTo сначала исполнял существующий ShowRuntime, затем один LocalStep при фактически
Active local engine. В №13.1 для OOXML порядок уточнён: сначала один LocalStep и фактический
semantic outcome, затем сопоставленное Native/Raster действие через тот же ShowCoordinator.
Для других engines прежний маршрут сохранён. При отсутствии локального engine Fleet команда
сохраняет прежний Accepted без ошибки. Feedback telemetry в Next не превращается.

Очередь backend FIFO ограничена 32. Operations бывают unclaimed/claimed (queued/
executing), затем Completed/Failed/Cancelled/Busy; Runtime deadline обозначает
Unconfirmed. Начало анимации не выдаётся за завершение всей анимации. Навигация не
объединяется в абсолютный переход и не повторяется автоматически после неизвестного
результата.

Подтверждено:

- Next запускает следующий step;
- Next во время активной группы завершает её и остаётся на слайде;
- следующий отдельный Next меняет слайд;
- автоматические with/after previous группы учитываются тем же proxy;
- быстрые Next сохраняют порядок и bounded queue;
- последний слайд не закрывает показ произвольно;
- Previous использует vendored tracked retreat и имеет заявленные ниже ограничения.

Previous step — **Partial**: базовые Appear/Disappear/Fade/Fly/Wipe/Zoom/Spin/Wheel/
Motion Path проверены прототипом по state/visibility. Сложные накопленные
transform/opacity/fill/mask, media state и triggers не гарантируются. Универсальный
animation engine и синхронизация фазы с Agent в №12 не реализованы.

## 8. Standalone/group handoff и Agent

PPTX открывается без Fleet, Agent и готовых участников. Пустая сетевая группа и
фиктивный controller-local participant не создаются. При появлении группы
`LocalRebind` сохраняет EngineGeneration и `player_instance`; повторный Open и сброс
слайда не выполняются. Preview больше не remount при смене GroupId.

Диагностический group seed подтвердил standalone→group и базовую групповую навигацию.
Debug policy probe с registry подтвердил disable all и повторное enable без пересоздания
player. Это не физическая приёмка Agent. Native/Raster Agent, per-Agent readiness,
Chairman, Restore и Protocol 4 не изменены. Полная animation-step synchronization
остаётся №13.

## 9. Capabilities

| Capability | Статус |
|---|---|
| Render | Supported на проверенном corpus; не попиксельная гарантия PowerPoint |
| Open/Close/Cancel | Supported |
| Basic slide navigation | Supported |
| Animation playback | Supported для проверенных групп |
| Animation step completion | Supported для проверенных групп |
| Previous step | Partial |
| GoToSlide | Supported |
| Embedded media | Not verified в production; engine-internal поддержка не заявляется |
| Internal hyperlinks | Unsupported |
| External hyperlinks | Blocked |
| Triggers | Not verified в production; engine-internal, полная работа — №14 |
| Animation sync с Native Agent | Не реализована до №13 |

## 10. Фактический corpus

Каждый fixture открывался через настоящий Release/Debug Tauri frontend, получал
observed Next и, когда применимо, Previous/GoTo, затем Close без отдельного SlideShow.
Это проверки execution/lifecycle, а не доказательство визуальной точности каждого
объекта. 22/22 сценариев PASS:

| Fixture | Результат |
|---|---|
| auto-chain, auto-text-last | PASS; automatic groups/last slide |
| many-slides, many-slides-105 | PASS; 35/105 slides |
| internal-link, hyperlink-action | PASS render/lifecycle; internal target unsupported |
| long-animation, long-animation-last | PASS last active group |
| trigger-click | PASS render/lifecycle; trigger capability не расширена |
| effects-corpus | PASS basic effect navigation |
| wheel-transparent-table | PASS render/navigation |
| slide-size-centering | PASS fitting/navigation |
| media-start-modes, audio-embed | PASS render/lifecycle; media state Not verified |
| master-layout-inheritance-fills | PASS render/navigation |
| smartart-chart-table-mix | PASS render/navigation; не pixel comparison |
| transitions-animations, morph-shape-swap | PASS execution; visual fidelity PARTIAL |
| fidelity-showcase | PASS execution; detailed visual review PENDING |
| animation-after-effect, animation-builds-color | PASS execution |
| canvas-interaction | PASS execution |

Отдельно: `long-animation` подтвердил start → complete на том же слайде → slide 2;
`auto-text` подтвердил automatic completion → slide 2. Три быстрых Next на последнем
слайде не закрыли показ. Повреждённый `slide1.xml` отклонён на preparation за
конечное время. Invalid resource id и late observation отклонены. Внешняя ссылка
`https://example.com/hyperlink-fixture` заблокирована в реальном WebView.

A→B→A и PPTX→PDF→PPTX прошли. Close во время Open 105-slide deck прошёл. Reload и
Controller→Agent во время PPTX прошли. COM thumbnails продолжают использоваться в
существующей виртуализированной strip.

Попиксельное сравнение с PowerPoint reference export не выполнялось и остаётся
физической приёмкой. Отсутствие JavaScript exceptions не считается visual PASS.

## 11. Diagnostics

```powershell
# Compile/frontend
cargo metadata --no-deps --format-version 1
cargo check --locked
cargo check --locked --workspace --all-targets
cargo check --locked --workspace --all-targets --features custom-protocol
cargo check --locked --workspace --all-targets --features stage761-test-driver
cd frontend; npm ci; npm run typecheck
npm run selftest:store; npm run selftest:preview; npm run selftest:ooxml; npm run build
python scripts/scan_ui_symbols.py
git diff --check

# Runtime/production
.\target\release\presentator.exe --application-probe
.\target\release\presentator.exe --application-api-probe
.\target\release\presentator.exe --tauri-production-probe
.\target\release\presentator.exe --agent-production-probe
.\target\release\presentator.exe --agent-lifecycle-probe
.\target\release\presentator.exe --agent-stage-probe
.\target\release\presentator.exe --role-switch-probe
.\target\release\presentator.exe --webview2-check

# Реальный OOXML renderer
$env:PRESENTATOR_PROBE_FILE = 'D:\rust_projects\presenter\prototypes\ooxml-controller\fixtures\long-animation.pptx'
$env:PRESENTATOR_PROBE_ANIMATION = 'long'
.\target\release\presentator.exe --mode controller --profile ooxml-manual --embedded-player-probe

# Screenshots, process-tree RAM/CPU и visible top-level windows
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test_ooxml_player.ps1 `
  -File 'D:\rust_projects\presenter\prototypes\ooxml-controller\fixtures\long-animation.pptx' `
  -Prefix ooxml-release-long -Animation long
```

`PRESENTATOR_PROBE_GROUP=1` проверяет scoped group seed/LocalRebind.
`PRESENTATOR_PROBE_GROUP_POLICY=1` дополнительно проверяет disable/re-enable там,
где существует registry. `PRESENTATOR_PROBE_SECOND_FILE` проверяет A→B→A.
`PRESENTATOR_PROBE_CLOSE_DURING_OPEN=1`, `PRESENTATOR_PROBE_RELOAD=1`,
`PRESENTATOR_PROBE_ROLE_SWITCH=1`, `PRESENTATOR_PROBE_EXTERNAL_LINK=1` включают
соответствующие сценарии. `PRESENTATOR_PROBE_EXPECT_OPEN_FAILURE=1` принимает только
ожидаемый terminal rejection.

Полный `cargo test`, Clippy, audit, Fleet Lab и Vinteo smoke не запускались.

## 12. Промежуточные FAIL и исправления

- Первая role-switch попытка: owner стал Switching до Close, IPC был inactive;
  переход заблокирован. Исправлен ранний OOXML Close, повтор PASS.
- Первая Release сборка: Debug-only TestAgentUpsert в group probe; исправлено на
  существующий ParticipantSeed, повторная сборка PASS.
- API probe после добавления group LocalStep: Next без local engine был Rejected;
  LocalStep ограничен Active, API снова 40/40 Debug и 38/38 Release.
- Первые group probes не имели authorized registry; Rebind вынесен в scoped seed,
  policy отделён от Release group probe.
- Probe automatic animation ошибочно ждал смену позиции при completion; добавлена
  проверка terminal observation и animationRunning=false, затем PASS.
- Однослайдовый Previous ошибочно ждал изменение; правильный `held` учтён.
- Screenshot показал `[object Object]` при Tauri error; добавлен error mapping и
  фильтрация ожидаемых stale callbacks при Close, сценарий повторён.
- Начальный screenshot animation был снят после быстрой серии; добавлена пауза
  `PRESENTATOR_PROBE_STEP_HOLD_MS`, записан фактический видимый объект анимации.

Эти FAIL не выдаются за исходные PASS.

## 13. Metrics и artifacts

Baseline: Release EXE 98 915 328 байт, SHA-256
`b2b596fad9b95f0c38aa76ab9cb116579acd2929fdef800335dd89af58586fbd`;
frontend dist 321 825 байт. Baseline probes: cargo check, frontend build,
Application, API 38/38, Tauri production и Role Switch PASS.

Финальный Release EXE: `target/release/presentator.exe`, **107 917 312 байт**,
SHA-256 `17eb652fcd303059d8998b92deb89f60f1b1619aeaa041df5c46ad2ba3192066`.
Frontend dist — **30 420 738 байт**; основной lazy chunk — около 18,48 МиБ
minified (≈5,35 МиБ gzip). Startup JS — 246,73 КиБ (76,89 КиБ gzip). Bundle
optimization не выполнялась и относится к №21. Полные значения:
`review_packages/Presentator_package12_evidence/metrics.txt`.

| Сценарий | RAM/CPU process tree | Время |
|---|---|---|
| Controller idle/startup | 358,3 МиБ; 31,25 % ядра; 8 процессов | 1 с sample |
| Long animation | 510,8 МиБ; 32,81 % ядра; 7 процессов | Open 1837 мс; Next 71/70/73 мс; Close 71 мс |
| Group handoff | 516,0 МиБ; 35,16 % ядра | Open 2400 мс; Next 70 мс; Close 172 мс |
| Auto-text + reload | 651,5 МиБ; 40,62 % ядра | Open 3157 мс; steps 70/70 мс; Close 70 мс |
| PPTX→PDF | 517,1 МиБ; 53,91 % ядра | PDF после PPTX подтверждён |
| Role Switch | 506,1 МиБ; 30,47 % ядра | OOXML release перед Agent подтверждён |

Debug screenshots не используются как Release evidence. Реальные Release screenshots:

- `docs/screenshots/ooxml-release-long.png` — первый слайд без Agent;
- `docs/screenshots/ooxml-release-long-animation.png` — видимый объект анимации;
- `docs/screenshots/ooxml-release-long-goto.png` — следующий слайд;
- `docs/screenshots/ooxml-release-group.png` — group seed с сохранением player;
- `docs/screenshots/ooxml-release-switch-second-active.png` — PDF после PPTX.

Видимые top-level окна проверяются runner; отдельный PowerPoint SlideShow отсутствует.
COM preview process может существовать для thumbnails и не считается SlideShow.

## 14. Known limitations

- Шрифтовый и графический результат зависит от WebView2 и не гарантирует PowerPoint
  pixel fidelity. Сложные SmartArt/3D/transition effects требуют визуальной приёмки.
- Previous complex accumulated CSS/media/trigger state ограничен.
- Internal hyperlinks unsupported; external/linked resources blocked. Полная обработка
  hyperlinks/triggers/media относится к №14.
- Embedded media production control/state не подтверждён и не заявлен.
- Полный ArrayBuffer и ZIP/media copies увеличивают память на больших PPTX.
- Длительный soak, 200+ slides, DPI 125/150%, несколько мониторов и физические Agent
  не проверены. Стабилизированный RAM после серии Open/Close в одном процессе отдельно
  не измерялся; активный process tree и время операций измерены.
- Точная animation phase после reload и точное соответствие Native PowerPoint не
  восстанавливаются.
- Старый operator Native route и Legacy не удалены; их окончательная очистка не входит
  в пакет.

## 15. Handoff №13 — карта синхронизации

1. OOXML сообщает observed slide и фактически запущенное число click groups
   (`observed_step`), `step_count` только если viewer предоставил точное значение.
2. `animationRunning` приходит из `getPresentationState`; completion последней группы
   отличается от смены слайда. Нельзя выводить фазу по одному requestAnimationFrame.
3. Каждый следующий action имеет EffectId и последовательно исполняется через bounded
   bridge. Observation содержит тот же EffectId; feedback не создаёт новый intent.
4. ShowCoordinator остаётся единственным владельцем desired target, TargetOrigin,
   AuthorityEpoch, NativeAction и per-Agent pending. OOXML не формирует Fleet messages.
5. Для Native Agent №13 должен сопоставить accepted local outcome
   (`animationStarted`, `animationCompleted`, `slideChanged`, `held`, `endOfShow`) с
   существующим NativeAction. Нельзя отправлять click для held/completed повторно.
6. Двойное применение исключается одним OperationId/EffectId, authority epoch и
   отсутствием telemetry→command feedback. Raster получает только slide, не animation.
7. Быстрые команды сохраняют FIFO и semantic outcome; нельзя коалесцировать серию Next
   в абсолютный click, если это пропускает completion автоматической группы.
8. Agent reconnect/restore использует существующий observed local target и recovery;
   OOXML observed step не считается подтверждением Agent. После Agent Open требуется
   отдельное Native observation.
9. Chairman продолжает проходить ShowCoordinator и меняет AuthorityEpoch; старые OOXML
   observations с прежней epoch отклоняются.
10. Точное соответствие ограничено разными моделями click groups, automatic chains,
    seeded Previous, transition timing и Native PowerPoint absolute click semantics.
    Эти расхождения нужно показывать, а не маскировать синхронным номером слайда.

Пакет №13.1 реализовал semantic local-first navigation и закрыл остаточные Close/cancel
сценарии. Действующая модель, реальные Native traces и handoff №13.2:
[39_PPTX_NAVIGATION_SEMANTICS.md](39_PPTX_NAVIGATION_SEMANTICS.md).

## 16. Физический checklist

1. Реальные PPTX пользователя: шрифты, SmartArt, таблицы, charts, portrait/4:3,
   Morph, длительные и буквенные анимации, сравнение с PowerPoint export.
2. 35/105/200+ slides, большие изображения/media, повторные Open/Close и память
   process tree, длительный soak.
3. Два физических Agent: Native/Raster, join/disable/re-enable, Chairman, Restore,
   reconnect и быстрые смешанные Next/Previous; зафиксировать animation phase mismatch.
4. Embedded audio/video, triggers, internal/external links и отсутствие внешних запросов.
5. Reload во время Open/animation, Controller→Agent→Controller, window close во время
   Open/Close, Unconfirmed faults и отсутствие второго Runtime.
6. DPI 125/150%, несколько мониторов, resize, keyboard focus в диалогах и настройках.
7. Offline Release без Node/Vite/интернета, PDF/Image/Video после PPTX и COM thumbnails/
   Raster export.


## 17. Пакет №12.1 — Close priority и bounded outbound

`LocalClose` обрабатывается до обычных проверок navigation/outbound backlog. Outbound
разделён на normal/critical FIFO с общим лимитом 256; normal занимает не более 222,
а 34 слота зарезервированы для 32 cancellation results, Closed observation и Close
terminal result. Runtime Busy сохраняет команду для повторной доставки.

Lease и Player освобождаются только по `Close Completed + Closed` с совпадающими
EffectId, PlayerInstance, EngineGeneration, GroupId, MaterialId, SHA-256 и AuthorityEpoch.
Closed без EffectId отклоняется. Двенадцать адресных регрессий и Debug/Release lifecycle
проверены; ограничения runner/test infrastructure зафиксированы в
[38_OOXML_CLOSE_PRIORITY.md](38_OOXML_CLOSE_PRIORITY.md).

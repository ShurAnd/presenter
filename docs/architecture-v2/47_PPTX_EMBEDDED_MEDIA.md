# Пакет №14.3 — Embedded PPTX Video & Audio

Дата: 15 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API **1**,
Fleet Protocol **4**, `.fleet` 2, `.presentatorpack` 1.
Baseline HEAD: `b5b423c68cdfff04aac0b3c0cf9d83036e6ce4d3`
(`fix(player): harden native trigger execution and chairman input readiness`).

Статус: **технически завершён в проверенном объёме; ожидается внешнее ревью**.
Подтверждены embedded video/audio в
OOXML Operator и управление соответствующими объектами Native Agent на fixture владельца.
Native Chairman media input Unsupported, Raster static only, физический аудиовыход PENDING.

## 1. Постоянные fixtures владельца

Все контрольные суммы `review_packages/package143_input/SHA256SUMS.txt` совпали до
интеграции. Исходные PPTX и reference media не изменялись. Runtime-копии, профили и
screenshots находятся вне исходного комплекта.

| Назначение | Постоянный путь | SHA-256 |
|---|---|---|
| Embedded video/audio | `review_packages/package143_input/Presentator_143_Embedded_Media_Test.pptx` | `4abc798448cb80509b0b139904c461015d43a316ae1f5715ab32e62e8c263193` |
| Clean Navigation / Close | `review_packages/package143_input/Presentator_143_Clean_Navigation_Test.pptx` | `e95db28baacac927da44f1b444cc07ce203a5f4ab4097e4f98d6a56d647001c2` |
| Triggers | `review_packages/package1421_input/Presentator_1421_Trigger_Test.pptx` | `86f6ac53ac2ccb4eaee16668d91ebe9215446ba614b15ecdafa004d12e5f7fd4` |
| Hyperlinks | `review_packages/package1421_input/hyperlinks/Presentator_141_Hyperlink_Test.pptx` | `840003b9d27d47232ede157d577559a2d563fd3c80dd3e8b3f30c4648f8ef556` |

Embedded fixture содержит четыре слайда 720×405 pt: video Auto, video Click, audio
Auto, audio Click. Persistent slide ids — 256/257/258/259. На каждом Shape.Id=6, поэтому
Shape.Id без material/slide context недопустим. MP4 H.264/AAC 640×360, 25 FPS, 12 с имеет
таймер, frame counter, движущийся объект и красную/зелёную/синюю фазы. WAV PCM 48 kHz,
16 bit mono содержит секундные импульсы. Геометрия берётся из
`Presentator_143_media_coordinates.json` и актуального rendered slide rect, а не из Full HD
констант при другом размере окна.

## 2. Первичная проверка Microsoft PowerPoint

`scripts/test_native_media_behavior.ps1` открыл runtime-копию fixture в PowerPoint 16.0,
build 14430 x64. Результат `NATIVE_MEDIA_BEHAVIOR OK`, evidence
`target/package143-evidence/native/native-media-behavior.json`:

- слайды 1/3 запускаются автоматически, `Player.State=Playing` и position растёт;
- слайды 2/4 остаются на position 0 до реального click; click запускает media, сохраняя
  текущий слайд и main `ClickIndex=0`;
- Pause удерживает одну position на повторных чтениях, Resume продолжает воспроизведение;
- уход со слайда останавливает прежнее media; возврат на Auto запускает его с начала,
  возврат на Click восстанавливает ожидание ручного запуска;
- Close выполнен во время воспроизведения.

Screenshot evidence подтверждает смену кадра/таймера на видео. Сам fixture корректен,
исправленная копия не потребовалась. WASAPI meter в этом окружении недоступен:
`audio_meter_available=false`, `audio_output_confirmed=false`. Поэтому фактически слышимый
звук не заявляется; подтверждены decoder/Player state и position.

## 3. Metadata и MediaIdentity

`crates/presentator-core/src/interactive.rs` вводит neutral contracts:

```text
MediaIdentity
  = presentation SHA-256
  + persistent slide_id
  + presentation-order slide_number
  + native Shape.Id
  + media relationship_id
  + optional timing action_id
```

`EmbeddedMedia` добавляет kind Video/Audio, start mode, conservative DOM shape index,
нормализованный ZIP target, optional дополнительный `p14:media` relationship и authored
volume. Material SHA-256 привязывается после PPTX analysis. Экранные координаты, player
handle, имя фигуры и локальный путь не входят в identity.

`crates/presentator-pptx/src/interactive.rs` использует существующие ограниченные ZIP/XML
parser и relationship table. Он связывает `videoFile`/`audioFile`, embedded `p14:media`,
Shape.Id и timing target; различает `delay=0` и `delay=indefinite`, а также media action.
Повторная ссылка `p14:media` на тот же ресурс не создаёт второй объект. External relationship
и неизвестный media kind не становятся локальным исполняемым ресурсом. Нормализация part
target и существующие ZIP/read limits сохранены; автоматической сетевой загрузки нет.
`PptxAnalysis.embedded_media` поставляет metadata существующим Controller и Agent.

`Sequence`/`Unknown` metadata не выдаются за поддержанный general timing engine. Объём
этого пакета — подтверждённые Auto и непосредственный click по media shape, а также
Play/Pause/Resume/Stop/Restart через trusted operation.

## 4. OOXML Operator executor

Реализация распределена по существующему adapter и Host:

- `frontend/src/players/ooxml/interactions.ts` сопоставляет DOM element с
  material/slide/Shape.Id/mediaPath. Видимость и topmost hit-test обязательны. Capture-phase
  media click останавливает обычный viewer action: одновременный ordinary Next не отправляется.
- `frontend/src/players/ooxml/adapter.ts` использует HTML media element самого pinned viewer
  внутри соответствующей slide DOM-области. Отдельный standalone video player и native video
  HWND для PPTX media не создаются. `allowExternalContent=false` сохранён.
- `ensureAutoplay` запускает Auto при входе на слайд. Click остаётся на poster до действия.
  Уход со слайда, close и unmount останавливают tracked elements, сбрасывают position и
  освобождают DOM. Повторный вход повторяет проверенную Auto/Click семантику PowerPoint.
- Play/Pause/Resume/Stop/Restart проверяют фактический `paused/ended`, connected element,
  adapter generation и возвращают position/duration/muted telemetry. Поздний callback старого
  generation не завершает новую операцию.
- Компактные controls в `OoxmlPlayer.tsx` отправляют тот же typed `ooxmlMediaControl`, что и
  click по shape. Frontend не формирует AppCommand/EffectStatus и не выбирает Native action.
- `src/ui/tauri/ooxml.rs` хранит metadata в resource lease. `activate_media` проверяет
  API/RuntimeInstance, PlayerInstance, material SHA, persistent slide/current slide,
  generation/group/show/authority и bounded activation dedup. Media выполняется как
  `LocalMediaControl` в существующем outbound/FIFO с Close priority и critical reserve.

Сетевой ACK или вызов `play()` без фактического media observation не считается подтверждением
воспроизведения. Для видео дополнительно используются видимые timer/frame changes; для аудио
в этой сессии доступна только decoder telemetry.

## 5. Application и Fleet lifecycle

`ShowCommand::ActivateMedia` проходит единственный Application Runtime → PlaybackRuntime →
trusted OOXML Host → local semantic outcome → ShowCoordinator. Только фактический
`MediaActionApplied` с совпадающей identity вызывает существующий
`ShowCoordinator::media_control_inner`. Проверяются material, slide, generation, group/show,
authority и operation ordering. Operator сохраняет управление и назначение Chairman.

Protocol 4 уже содержал `PresentationCommand::MediaControl`, `MediaControl` variants и
capability `embedded_media`. Добавлено optional `media: Option<MediaIdentity>` с
`serde(default, skip_serializing_if = "Option::is_none")`. Wire version и старые shape/slide
поля сохранены. Совместимость со старыми Agent и mixed-version Labs по правилу владельца не
тестировалась. Текущий Agent должен подтвердить локальный analysis и полную identity; legacy
shape-only route не получает scoped click fallback.

Controller отправляет команды только подходящим online Native PowerPoint participants с
подтверждённым media status/capability. Raster не получает media action и продолжает получать
только абсолютный номер слайда. Bounded operation lifecycle, session/show/SHA/epoch guards,
typed ACK/dedup и Close priority сохранены. Media operations не входят в reconnect/Restore
replay: восстанавливается material/absolute slide, а устаревшие Play/Pause/Trigger не
повторяются. Точный playhead после reconnect не выдумывается.

Реализованы локальные media actions и их распространение на поддерживаемых Native Agent.
Общей синхронизации часов, drift correction, сетевого streaming и подгонки playhead/кадров
между устройствами нет.

## 6. Native Agent executor

Agent разрешает `MediaIdentity` в собственном `animation_analysis.embedded_media` для SHA-256
текущего кэшированного PPTX. Проверка включает persistent slide id, Shape.Id, relationship и
action id. `resolve_native_media` привязывает analysis candidates к текущему material SHA;
недостающая/неоднозначная identity отклоняется до ввода.

`src/engines/powerpoint/mod.rs` использует реально подтверждённый COM
`SlideShowView.Player(Shape.Id)`: Play/Pause/Stop и Stop+Play для Restart, затем ограниченный
readback ожидаемого `Player.State`. Executor работает в существующем COM Host с
session/generation/current slide guards. `MEDIA_STATUS` и `MediaObjectStatus` публикуют
фактические state/position/duration; успешная отправка Fleet команды сама по себе PASS не даёт.

Если Play/Resume/Restart не получил ожидаемый state, выполняется один scoped альтернативный
маршрут `native_trigger::execute_media`:

- локальная Material/Slide/Shape identity и geometry текущего слайда;
- managed slideshow HWND/PID, foreground readback, cursor и `WindowFromPoint`;
- при скрытом PointerType=3 временный PointerType=4 с COM readback и восстановлением;
- один bounded click по центру shape, без повторного подбора координат;
- запрет изменения slide и main ClickIndex, последующие State=Playing и CurrentPosition≥1000 ms.

Forced-API-fail diagnostic включается только `debug_assertions` и переменной
`PRESENTATOR_MEDIA_FORCE_API_FAIL`; Release эту ветку не компилирует как активный test hook.
Обычный Next не используется как замена media action. Native Chairman media identification не
получен: новый COM Events research не проводился, explicit media input не рекламируется.

`STAGE_READY_TIMEOUT` в `src/main.rs` увеличен с 2 до 5 с после trace задержанного первого
WM_PAINT при одновременных WebView/COM workers (`window_ready=true`, `bg_shown=false` через
2366 ms). Подтверждение фактического кадра сохранено; Close timeout не увеличивался.

## 7. Звук

Production media route не устанавливает mute; в проверенном OOXML trace `muted=false`.
PowerPoint сохраняет собственное playback state. Parser предоставляет authored volume metadata,
а adapter публикует фактические volume/muted media element; отдельная проверка соответствия
authored volume разным устройствам не выполнялась. Per-device Mute для PPTX embedded media в
этом пакете нет. Групповое/индивидуальное управление standalone video не выдаётся за
embedded-media mute; глобальное отключение звука Windows не используется.

**PENDING:** независимое подтверждение физического аудиовыхода/loopback и адресный mute для
embedded media. `playing=true`, nonzero position и Network ACK доказывают decoder/Player
lifecycle, но не слышимый звук.

## 8. Capability matrix

| Возможность | OOXML Operator | Native Agent | Native Chairman | Raster |
|---|---|---|---|---|
| Embedded video в slide region | Supported на проверенном MP4 | Supported через PowerPoint | Только обычный PowerPoint playback; typed media input Unsupported | Static poster/slide |
| Embedded audio | Supported на проверенном WAV, telemetry only | Supported через PowerPoint, telemetry only | Typed media input Unsupported | Нет media playback |
| Auto / on-click | Supported | Supported собственным PowerPoint | Input identity не получена | Нет |
| Operator Play/Pause/Resume | Supported | Supported с State/position observation | Не применимо | Нет |
| Stop/Restart | Реализованы через trusted route | Реализованы через COM; Restart не прошёл отдельный end-to-end сценарий | Unsupported | Нет |
| Operator media при назначенном Chairman | Сохраняет права/назначение | Получает typed action | Назначение сохраняется | Static only |
| Точный playhead sync | Не реализован | Не реализован | Не реализован | Не применимо |
| Audible output verification | PENDING | PENDING | PENDING | Не применимо |
| Per-device embedded mute | Не реализован | Не реализован | Не реализован | Не применимо |

External media, сложные main-sequence media timing, arbitrary codecs и универсальная
PowerPoint fidelity не заявляются. Подтверждённый scope относится к предоставленному fixture
и перечисленным guards, а не к произвольному PPTX corpus.

## 9. Проверки и evidence

### Выполненные Debug и адресные проверки

| Проверка | Результат |
|---|---|
| `scripts/test_native_media_behavior.ps1` | PASS, реальные PowerPoint Auto/Click/Pause/Resume/re-entry/Close; audible output не подтверждён |
| Standalone OOXML, profile `media143-112411-16236` | PASS: four media, click guards, Pause/Resume, no extra Next, Close `close_ms=71`, `closed=true` |
| Debug Native+Raster Fleet, profile `media143-121626-19112` | PASS: Native video/audio position, Pause/Resume, Raster static, confirmed Close |
| Forced managed-click Debug Fleet, profile `media143-122624-11148` | PASS: scoped click actually attempted, Native positions advance, no ordinary Next, Close `close_ms=229`, `closed=true` |
| `presentator-pptx media_tests` | 2 PASS: embedded relationship/timing/dedup/external guards |
| Fleet `media_identity_tests` | 1 PASS: optional identity roundtrip и default compatibility |
| Coordinator `operator_media_dispatches_identity_once_and_preserves_chairman` | PASS: один identity-bound dispatch, Chairman сохранён |
| OOXML Host `media_completion_requires_identity_semantics_and_actual_playing_state` | PASS |
| Agent `show::tests::navigation` | 27 PASS |
| Agent `native_media_resolution_binds_analysis_to_current_material` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS, существующие warnings |
| `cargo check --locked --features custom-protocol` | PASS |
| `cargo check --locked --features stage761-test-driver` | PASS |
| `git diff --check` и PowerShell parser трёх diagnostics | PASS |
| Frontend `npm ci`, typecheck, `selftest:store`, `selftest:preview`, `selftest:ooxml`, build | PASS; `SNAPSHOT_STORE_SELFTEST OK`, `PREVIEW_RESOURCE_SELFTEST OK`, `OOXML_SELFTEST OK` |
| Полный `cargo test`, Clippy, audit, полный Fleet Lab, Vinteo smoke, Trigger/Hyperlink Labs, старые/mixed Agent | Не запускались по ограничениям задания |

Основные traces/screenshots: `target/package143-evidence/ooxml-standalone-final4/`,
`fleet-debug-click-fallback/`, `fleet-debug-forced-fallback-final2/` и `native/`.
Они содержат реальные DOM rect → physical screen clicks с foreground/HWND/DPI checks.
Повторные эксперименты использовались только после новой технической гипотезы.
На screenshot смешанной группы notice о пропущенном участнике относится к статическому Raster;
фактический Native dispatch подтверждён отдельными `MEDIA_ACCEPTED`/`MEDIA_STATUS` traces.

### Release сборка и production probes

`powershell -NoProfile -ExecutionPolicy Bypass -File ./scripts/build_release.ps1 -SkipTests`:
PASS, включая повторные `npm ci`, frontend typecheck/build до EXE и оба cargo checks.
Release EXE: `C:\rust\presenter-v3\target\release\presentator.exe`,
**107 480 576 bytes**, SHA-256
`2fe4153bb7065b5f606eb984c4d1d14ab7e350c01a7a26896c139c27332761fe`.

| Probe | Фактический результат |
|---|---|
| `--application-probe` | PASS, `DESKTOP_APPLICATION_PROBE OK` |
| `--application-api-probe` | PASS, **38 scenarios**, API 1, JSON/event gap/secret redaction/confirmed shutdown |
| `--tauri-shell-probe` | PASS, subscription/lifecycle/confirmed shutdown |
| `--tauri-executor-probe` | PASS, local open/close и остановленный Runtime |
| `--webview2-check` | PASS, WebView2 `158.0.4370.61` |
| `--tauri-production-probe` | PASS, `role=controller api=1 lifecycle=running`, embedded frontend без Vite |
| `--agent-production-probe` | PASS, `role=agent api=1 lifecycle=running` |
| `--agent-lifecycle-probe` | PASS, bounded queue/dedup/reload/workers/shutdown |
| `--agent-stage-probe` | PASS, `win32_gdi`, подтверждённые WM_PAINT и HWND release |
| Release standalone OOXML, profile `media143-125151-19804` | PASS, four media/click/Pause/Resume, Close `close_ms=121`, `closed=true` |
| Release full media с фазами, profile `media143-125735-8436` | PASS, green screenshot при `position_ms=4863`, blue при `position_ms=8256`; 38 telemetry records, click guards, Close `close_ms=70`, `closed=true` |
| Release Native+Raster Fleet, profile `media143-130436-17972` | PASS: Native video `CurrentPosition=1020 ms`, audio `1007 ms`, Playing/Pause/Resume; Raster без media dispatch; Close `close_ms=122`, `closed=true` |
| Release Clean Chairman/Close, profile `shared1341-130525-13096` | PASS: два explicit intents, Next/Previous, revoke, Operator Next, Close `close_ms=121`, `closed=true` |

Первый production-shell запуск без `--mode` открыл сохранённую Agent profile и был остановлен
как неверно сконфигурированный diagnostic, до начала Controller probe. Повтор с явными ролями и
отдельными test profiles прошёл. В phase runner сначала была отключена probe telemetry, затем
порог 8500 ms оказался за фактическим уходом со слайда на 8420 ms; полный media probe и корректный
порог 8100 ms внутри синей фазы дали PASS. Два чтения journal в media runner заменены одним
consistent snapshot: marker и предшествующий ему актуальный DOM rect. Это diagnostic FAIL до
исправления runner, а не production media FAIL; production timeouts не увеличивались.
WebView2 stderr содержит после успешных probes platform teardown warning `Error=1412`;
процессы завершились с кодом 0 и подтверждённым shutdown. Итоговый HEAD и git status фиксируются
в review MANIFEST.

## 10. Close из FIX №14.2.1

На Clean Navigation fixture выполнен отдельный сценарий: групповой показ → назначение Native
Chairman → Next → Previous → revoke → Operator Next → Close. Debug profile
`shared1341-100405-3232`: `EMBEDDED_PLAYER_PROBE CLOSE close_ms=172`, `closed=true`.
Release profile `shared1341-130525-13096` повторил ту же последовательность:
`EMBEDDED_PLAYER_PROBE CLOSE close_ms=121`, `closed=true`. Shutdown обоих diagnostic profiles
содержит известный `material_save_failed`, но не unconfirmed OOXML Close.
`local_close: queued` при `pending_operations=0` не воспроизвёлся.

Исследованы Close dispatch, frontend Close/unmount, player/generation identity и terminal
resource release. Подтверждённого нового дефекта для исправления нет; production Close timeout
не менялся. Первопричина исходного единичного Release FAIL не установлена и сохранена в
техническом долге; текущий Debug/Release результат не выдаётся за доказанное исправление того
старого сбоя. Повторные UI Labs выполнялись только с новой diagnostic гипотезой.

## 11. FAIL, PENDING и handoff №14.4

- Физический звук/loopback и embedded per-device mute требуют отдельной проверки/реализации.
- Native Chairman typed media action Unsupported; COM Events не исследовать повторно.
- Точная групповая media synchronization, streaming, drift correction и reconnect playhead
  recovery не реализованы. Нужны отдельные требования, если они понадобятся.
- External media остаётся blocked; сложные timing sequences, arbitrary corpus/codecs и полная
  PowerPoint fidelity не подтверждены.
- Stop/Restart доступны в общем trusted route; отдельные конечные end-to-end assertions для
  Restart и матрица material-change/reconnect при активном media остаются PENDING.
- Два физических Native Agent, multi-monitor/DPI 125–150 %, длительная нагрузка и pixel sync
  сохраняют прежний PENDING. Same-host Lab не заменяет такую приёмку.
- Два известных standalone video FAIL не исследовались: подтверждённой связи с этим PPTX
  embedded media lifecycle нет, standalone video runtime не подменялся.
- Единичный Release Close FAIL из №14.2.1 не воспроизведён в адресных Debug/Release сценариях;
  первопричина остаётся открытым техническим долгом, а не подтверждённым исправлением.

Следующий пакет №14.4 не начат. Для него сохранить единый Runtime/Coordinator/FIFO,
identity-bound media lifecycle и честные capability gates; сначала принять внешнее ревью
этого пакета. Не начинать OOXML Agent, Android/Linux, Merger, удаление Legacy или комплексную
оптимизацию в рамках handoff.

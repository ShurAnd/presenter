# Пакет №14.4 — комплексная интерактивная приёмка

Дата: 16 декабря 2026. Ветка `v3.2`, приложение **3.2.0**, Application API **1**,
Fleet Protocol **4**, `.fleet` **2**, `.presentatorpack` **1**.
Baseline HEAD: `fb6ec182b6b22406b351db1da769005e6a4de356`.

Статус: **технически завершён в проверенном Debug/Release объёме; ожидается внешнее ревью**.
Единые Application Runtime, `ShowCoordinator`, local/per-Agent FIFO, `PlaybackRuntime`,
trusted OOXML Host и capability guards сохранены. Второй Runtime/Coordinator не создавался.

## 1. Комплект и PowerPoint reference

Основной материал:
`review_packages/package144_input/Presentator_144_Integrated_Test.pptx`,
SHA-256 `a704331a270980a31f57d77d274bdc2408aaccea0d332d833c270b047bf9d78c`.
Reference Clean:
`review_packages/package144_input/reference/Presentator_143_Clean_Navigation_Test.pptx`,
SHA-256 `e95db28baacac927da44f1b444cc07ce203a5f4ab4097e4f98d6a56d647001c2`.

Все 18 записей `SHA256SUMS.txt` совпали. Оригиналы PPTX/JSON/media не менялись,
новые презентации не создавались. PowerPoint работал с runtime-копией. Runners повторно
проверяют SHA исходников после выполнения.

`target/package144-evidence/native/native-integrated-reference.json` содержит 100 записей
реального PowerPoint 16.0 build 20326: обычный 1↔2, три Appear на 3, автостарт и
промежуточные цвета Fade на 4, exit во время эффекта без позднего возврата, LastViewed,
independent A/B, group Appear A + Fade B → Hide A → Appear A, hidden/covered guards,
media Auto/Click и Stop/Restart, ссылки/скрытый 14/история/самоссылка.

Два reference-ограничения не скрыты:

- `LastViewed 15→8` в PowerPoint оставляет Auto video `Stopped/0` на 0,7/1,7/3,2 с;
- два физических Native click `S10_EXIT` дали 10→11 вместо 15, хотя Shape.Id=17 и
  relationship `rId5 → slide15` корректны. Это не выдаётся за PASS Native hyperlink.

Физический звук в этом reference не инструментировался. Отдельный
`target/package144-evidence/native-mute/native-mute.json` подтверждает
`MediaFormat.Muted False→True→False` и Volume≈0,8 без изменения Windows endpoint.
Его поздний Player оказался Stopped/EOF около 12010 ms; playback continuity этим
отдельным probe не доказывается.

## 2. Подтверждённые исправления

### Анимации и triggers

- `Next + AnimationCompleted` с активным before и неизменёнными slide/step публикует
  `VisualPhaseUnknown` и per-Agent `requires_reconciliation=true`. Новый NativeAction для
  скрытой коррекции не создаётся. Реальный concurrent R1 имеет два независимых intent,
  `coalesced=false`, `visual_phase_unknown=true`.
- Pinned OOXML viewer пропускает доказанные zero-alpha no-op группы без текста/команды/
  звука. Main-sequence dummy на 5 тестируется отдельным Next 5→6, а не через Chairman.
- Interaction map обновляется после semantic/runtime changes. Поддержан guarded fallback
  для nested DOM по зарегистрированным trigger bounds; visibility/topmost обязательны.
  Rejected trigger блокирует внутренний handler viewer. Hidden/covered targets не меняют
  состояние и остаются белыми на screenshots.
- Group trigger подтверждён тремя состояниями. Сложные Native groups остаются LIMITED:
  unsupported cases завершаются `NATIVE_TRIGGER_UNCONFIRMED` без попытки managed click.

### LastViewed и media

- Внутренний `PlaybackNavAction::GoToLastViewed` сохраняет provenance до Host. Trusted
  operation получил backward-compatible `suppress_auto_media`, адаптер подавляет Auto
  только на синхронном LastViewed-переходе с `try/finally`. Обычные Open/GoTo сохраняют Auto.
- Реальный marker подтверждает `LastViewed slide=8 playing=false position_ms=0`, что
  совпадает с PowerPoint reference. На 8–11 проверены Auto/Click, Pause/Resume,
  `Stop=Stopped/0`, Restart с ростом position, уход со слайда и отсутствие лишнего Next.
- Отдельный standalone R3 дополнительно захватил реальные фазы видео:
  красная `PHASE 1/3`, frame 33; зелёная `2/3`, frame 124; синяя `3/3`, frame 223.
  Probe positions: 872/4643/8605 ms. Скриншоты находятся в
  `target/package144-evidence/debug-media-phases/`.

### Embedded group/scoped mute

- Добавлены `MediaControl::Mute/Unmute`, optional `muted` telemetry и
  `embedded_media_mute` capability с default. Это не меняет номера Protocol 4 или API 1.
- OOXML меняет фактический `HTMLMediaElement.muted`. Native Agent записывает
  `Shape.MediaFormat.Muted` через boolean VARIANT и читает значение обратно. Для mute не
  вызываются Player Play/Stop и managed-click fallback.
- `EmbeddedMediaControl` получил optional AgentId. Scoped route разрешён только для
  Mute/Unmute и проверяет участие, актуальный Native режим и capability.
- Звук по умолчанию включён; Windows endpoint целиком не глушится. Group и отдельный
  Native Agent переключаются независимо от локального OOXML (`muted=false` сохранён).
  Raster не получает интерактивные media actions.

### Chairman, participation и lifecycle

- Revoke Chairman теперь реально доставляется существующим FleetCommandSink; один
  pending `(AgentId, SessionId)` не переносится в новую сессию и снимается при offline.
  Agent немедленно снимает navigation capture при `authority=None`; stale latch удалён.
- Глобальные hotkeys не регистрируются, пока Controller активен. Registration timeout
  начинается после foreground текущего Native show. Temporary in-flight COM warning не
  отзывает права; фактический Failed отзывает их без позднего восстановления.
- OOXML interaction привязан к исходному lease. Актуальный participant `show_id` проверяется
  Coordinator; Host больше не принимает замену первого Agent за новую OOXML сессию.
  Trigger после отключения Native принят без NativeAction и без смены slide.
- Start сохраняет выбранные Native/Raster режимы, а snapshot не теряет их после удаления
  retired participant. Rejoin восстанавливает режим именно этого Agent; added probe guard
  проверяет фактический режим перед restart.
- React мог вызвать `attach` до создания lease. Attach теперь повторяет только
  stale/cancelled/runtime-stopped с общим пределом 60 с и backoff 25→100 ms; cleanup
  прекращает retry, а успешный поздний player отзывается существующим detach.
- Воспроизведённый FAIL `Closed/Completed` отклонялся по authority до resource release.
  Терминальный Close теперь принимается по epoch именно claimed operation, если revoke
  произошёл после dispatch. Generation/group/material/player/EffectId/claim и pending Close
  остаются обязательными. Другие observations требуют текущей authority; неверный epoch
  Close отклоняется без освобождения. Timeout не увеличивался.

## 3. Раздельная матрица R0–R5

| Route | OOXML Operator | Native Agent | Native Chairman | Raster | Ключевое evidence |
|---|---|---|---|---|---|
| R0 clean/preview/Close | **PASS** 1↔2, Close/Reopen, static preview | **PASS** current slide | **PASS** explicit Next/Previous/revoke, capture released | **PASS** static | `INTEGRATED144_ROUTE R0 pass`; `debug-final-complete/result.json` |
| R1 sequence/Fade/concurrent | **PASS** три Appear, Auto Fade, stale callback rejected | **PASS** click readback; Unknown при неоднозначной фазе | **PASS** два независимых intent | **PASS** static | `INTEGRATED144_CONCURRENT accepted=2 coalesced=false visual_phase_unknown=true` |
| R2 independent A/B/dummy | **PASS** A/B/reentry/no extra Next | **PASS** guarded visual observations | Назначение сохранено; typed trigger **UNSUPPORTED** | **PASS** static, без trigger dispatch | `NATIVE_TRIGGER_EXECUTED ... visual_change=true`; dummy Next отдельно |
| R2 complex/visibility | **PASS** три group states и negative guards | **LIMITED** complex/late visibility не поддержаны | **UNSUPPORTED** typed identity | **PASS** static | `NATIVE_TRIGGER_UNCONFIRMED` без повторного input |
| R3 embedded video/audio | **PASS** Auto/Click/Pause/Resume/Stop/Restart/cleanup | **PASS** Player state/position/readback | Назначение сохранено; typed media **UNSUPPORTED** | **PASS** static | `INTEGRATED144_MEDIA slide=8..11`; `MEDIA_STATUS` |
| R3 LastViewed/mute/phases | **PASS** reference Auto suppression и actual mute | **PASS** `MediaFormat.Muted` true/false, scoped route | Назначение сохранено | **PASS** без media dispatch | `debug-media-phases/`; `INTEGRATED144_SCOPED_MUTE` |
| R4 links/regions/history/security | **PASS** text/image/group/transparent, hidden 14, First/Last/Next/Previous/LastViewed/self, HTTPS Cancel | **LIMITED** один Native `MENU_ANIM` подтверждён; `S10_EXIT` reference 10→11 задокументирован | **PASS** accepted observation, без replay на origin | **PASS** absolute static slide | `INTEGRATED144_EXTERNAL security=cancel shell_open=false broadcast=false` |
| R5 participation/reconnect/Close | **PASS** локальный player/lease/generation сохранены | **PASS** Native off/on, restart, RestoreDevice/All, режим сохранён | Покрытие прав — R0/R2/R3/R4 | **PASS** scoped off/on, static current slide | `INTEGRATED144_RECOVERY ... stale_replay=false playhead=unknown` |

PASS относится к показанному same-host Debug Lab и предоставленному fixture. Physical
audio и pixel equality не входят в это значение.

## 4. Фактические проверки и метрики

Основной Debug: `target/package144-evidence/debug-final-complete/result.json` —
**PASS**, profile `integrated144-041138-8416`, routes `R0,R1,R2,R3,R4,R5`, generation 7.
Три R5 Close: `123/121/171` ms для clean/interactive/финального Close во время media;
все проверенные Close дают `leases=0 players=0 operations=0 stale_rejected=true`.
Материал A→Clean→A закрыт, static preview slide 2 представлен. Native restart не
увеличивает счётчики media/trigger: устаревшие интерактивные действия не повторяются.

Адресные повторы после исправлений:

- `debug-r5-participation-projection-fixed/result.json` — **PASS**, R5;
- `debug-close-epoch-fixed/result.json` — **PASS**, R0+R2;
- `debug-media-phases/result.json` — **PASS**, standalone R3 + три фазы;
- `debug-r1-concurrent-final/result.json` — **PASS**, independent concurrent intents.

Адресные Rust regressions охватывают Unknown без Next, scoped mute/capability, замену
участника interaction identity, сохранение режима после удаления retired, Close epoch и
неверный Close epoch, Chairman revoke/offline/slow terminal, bounded input/revoke и
media/trigger observation validation. Запускались только выбранные тесты, не полный
`cargo test`.

Текущие проверки кода:

- `cargo check --locked --workspace --all-targets` — PASS;
- `cargo check --locked --features custom-protocol` — PASS;
- `cargo check --locked --features stage761-test-driver` — PASS;
- frontend typecheck, `selftest:store`, `selftest:preview`, `selftest:ooxml`, production
  build — PASS; `OOXML_SELFTEST` включает LastViewed и bounded attach/abort/deadline;
- `git diff --check`, `python scripts/scan_ui_symbols.py`, PowerShell parser трёх новых
  runners — PASS. Существующие compiler/Vite warnings не относятся к пакету.

`integrated_probe.rs` и `test_integrated_144.ps1` используют текущий DOM rect и JSON,
foreground/HWND/PID/DPI guards, актуальный slide marker и screenshots. Runner читает
`presentator.old.log` + `presentator.log`; ранняя ротация журнала не выдаётся за FAIL
маршрута. При ошибке сохраняется конкретное сообщение до длинного snapshot/shutdown tail.
Native Chairman hyperlink проверяет абсолютный слайд и отсутствие replay, но не присваивает
ожидаемый ClickIndex при неизвестной фазе (`phase_inferred=false`). Отдельный Debug R4 после
этой коррекции probe — PASS (`debug-r4-phase-observation/`).

## 5. Release

Штатная команда:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build_release.ps1 -SkipTests
```

Штатная сборка `build_release.ps1 -SkipTests` — **PASS**; log:
`target/package144-evidence/release-build-final.log`.

Release EXE: `D:\rust_projects\presenter\target\release\presentator.exe`,
**109323776 bytes**, SHA-256
`4d690b58b6a3d5cdec0982c71f1f6a29b09203f227098ea35a4ecc20d94dfe11`.

`target/package144-evidence/release-smoke-final/result.json` — **PASS**, profile
`integrated144-044345-12324`, `Smoke=true`, routes R0–R5, generation 2. Встроенный
frontend работает без Vite. Подтверждены triggers/media, scoped Native mute, Chairman
observation без replay (`native_click=Some(3)`, фаза не выдумывается), restart/Restore,
static preview и A→Clean→A. R5 clean Close `121 ms`, финальный media Close `172 ms`,
`leases=0 players=0 operations=0`. Полная Debug-матрица в Release не дублировалась.
Физические ограничения перечислены ниже и не превращены в PASS.

## 6. LIMITATIONS / PENDING / handoff №14.5

- Физические Controller/Agent, два отдельных Native Agent, multi-monitor/DPI 125–150 %,
  pixel synchronization и длительный soak — **PENDING №14.5**.
- Физический звук каждого устройства и независимая слышимость scoped mute — **PENDING**.
  Подтверждены фактические media properties/readback, а не акустический выход.
- Native complex trigger/group effects и typed Chairman trigger/media — **LIMITED/
  UNSUPPORTED**. COM Events повторно не исследовать. Raster остаётся статическим.
- External media blocked; streaming, clock/drift/playhead synchronization и восстановление
  playhead после reconnect не заявляются. Recovery не replay старые действия.
- Полная PowerPoint fidelity, arbitrary codecs/corpus и сложные media timing не подтверждены.
- Два старых short standalone video FAIL в этом пакете не перерабатывались. Последующая
  физическая проверка владельца дала воспроизводимый PPTX → standalone MP4 сценарий;
  первопричины Preview routing и OOXML detach/Close исправлены в FIX №14.4.1, см.
  `49_RUNTIME_STABILITY.md`.
- Полный `cargo test`, Clippy, audit, полный Fleet Lab, Vinteo smoke, старые Agent и
  mixed-version EXE не запускались по ограничениям задания.

Следующий пакет №14.5 начинается с внешнего ревью и физической матрицы. Для него сохранить
`review_packages/package144_input/` неизменным, текущий runner, Native+Raster Debug/Release
traces и ограничения выше. Не начинать OOXML Agent, Android/Linux, Merger, удаление Legacy,
streaming/drift correction или общий рефакторинг в рамках этого handoff.

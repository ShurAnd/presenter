# 20. Отделение движков и управляющий контур оператора

Статус: **№5.6.1 выполнен; №5.6.2 выполнен в проверенном объёме и не
заявляется полным.** Прикладной жизненный цикл локального движка, standalone
Step/VideoControl, audio playlist/policy и единый Fleet desired set принадлежат
Application Runtime. PreviewEngine остаётся платформенным исполнителем, а
Vinteo/Offline lifecycle всё ещё имеет GUI-владельца; точные маршруты и
блокеры перечислены в
[21_REMAINING_SERVICES_SEPARATION.md](21_REMAINING_SERVICES_SEPARATION.md).

Платформенный adapter по-прежнему владеет COM/HWND, PDFium/Hayro, mpv/MFPlay,
GPU-текстурами и фактическим созданием/освобождением ресурсов. Физическая
приёмка COM/WSS/GPU/PPTX отложена до №5.7.

Ветка: `v3.2`.

- Исходный HEAD №5.6.1: `2a13112c115578c982beec79f094e8a99d858fe1`.
- HEAD кода №5.6.1: `8889562`.
- Исходный HEAD №5.6.2: `dfe4de00a7979eaaa5cfc11b61cf36be6accf772`.
- HEAD кода №5.6.2: `bb5d578dbee5e10817dc1aa443c8719f32bb7e17`.
- Release не собирался по условию задания.

## 1. Что изменено по существу

Добавлен `src/application/playback_runtime.rs`. Это не слой DTO: GUI больше не
принимает решений об открытии, закрытии и замене локального движка.
`PlaybackRuntime` реально владеет:

- активным playback (`current`) и его identity (`group_id`, SHA-256, kind,
  путь, `EngineGeneration`);
- pending open и назначенным для него application generation;
- opening/preparing/active/closing/failed/unconfirmed;
- handoff: Close A не отменяет Open B;
- retired-поколениями и счётчиком подтверждённо освобождённых ресурсов;
- tracked platform effects и их deadline;
- cancellation: `CloseCurrent`, `SetEnabled(false)`, смена материала;
- shutdown-состоянием без подмены факта освобождения отправкой Close.

GUI передаёт только намерение через `AppCommand::Playback(PlaybackCommand)` и
отображает `PlaybackLifecycleSnapshot`. Платформенный adapter исполняет
`PlatformEffect::LocalOpen`/`LocalClose` и подтверждает выданную generation.

## 2. Владельцы состояния

| Состояние | Прикладной владелец | Платформенный владелец | Cancellation / release |
|---|---|---|---|
| Активный материал, порядок, SHA-256 | `MaterialService` / `MaterialRuntime` | adapter получает проверенную identity | Remove/Retry/Close |
| Цель показа `DesiredPosition` | `ShowCoordinator` | не имеет права менять | authority, Close, Restore |
| Локальный playback lifecycle | `PlaybackRuntime` | `OperatorRuntime` исполняет эффект | generation, deadline, Close |
| EngineGeneration | `PlaybackRuntime` назначает | adapter подтверждает | stale completion игнорируется |
| Pending open | `PlaybackRuntime` | adapter откладывает только исполнение | Close/SetEnabled/shutdown |
| Closing и retired | `PlaybackRuntime` | adapter освобождает ресурс | Idle observation либо Unconfirmed |
| COM/HWND/PDF/video/image/GPU | нет | `operator_runtime.rs`, `ppt.rs`, `render.rs`, `video.rs` | adapter/ShutdownBarrier |
| Preview textures/viewport/zoom | GUI | `PreviewEngine` + workers | GUI/platform |
| Fleet transport, sync handle, audio | Fleet adapter / `App` | WSS, sync workers, audio engine | №5.6.2 |

`PlaybackLifecycleSnapshot` публикуется в `ShowSnapshot` и содержит phase,
generation, group/SHA/kind, standalone, pending open/generation, closing,
retired, error и последний статус effect. HWND, COM, текстуры и видеобуферы в
snapshot не передаются.

## 3. Production-маршруты до и после

| Намерение | Было | Стало |
|---|---|---|
| Открыть самостоятельный показ | GUI `operator_runtime_open_standalone` → adapter выбирал материал | `PlaybackCommand::OpenStandalone` → `PlaybackRuntime` → `LocalOpen` |
| Включить/выключить опцию показа | GUI `operator_runtime_set_option` → прямой open/close | `PlaybackCommand::SetEnabled` → runtime open/close |
| Старт группы | `confirm_start_local` → прямой `open_current` | runtime tick видит авторитетный `ShowSnapshot` → `LocalOpen` |
| Смена материала группы | GUI/`operator_runtime_tick` → `group_changed`/`no_active_group` | runtime tick → `LocalClose` A → pending B → `LocalOpen` B |
| Закрытие группы | `operator_runtime_tick` → `close_material` | runtime tick видит `active.closing` → `LocalClose` |
| Закрытие standalone | GUI `close_material("standalone_close")` | `PlaybackCommand::CloseCurrent` |
| Classic open | `commands.rs` → прямой `close_material("classic_open")` | `PlaybackCommand::CloseCurrent` |
| Reopen после Failed/Idle | GUI `open_current` | `PlaybackCommand::ReopenCurrent` |
| Generation движка | adapter `next_generation()` при открытии | runtime назначает, adapter подтверждает |
| LocalEngine observation | GUI → Runtime | без изменений: observation только фиксирует факт |
| Next/Previous активной группы | `ShowRuntime` → effect | без изменений: `ShowRuntime`/`ShowCoordinator` |
| Next/Previous standalone PPT | GUI → `operator_runtime_native_action` | **остаётся adapter-маршрутом** (см. §9) |
| Видео группы | `ShowRuntime` → `VideoControl` effect | без изменений |
| Видео standalone | GUI → `operator_runtime_video_control` | **остаётся adapter-маршрутом** (см. §9) |
| Preview | GUI `preview_tick`/`PreviewEngine` | **остаётся GUI/platform** (см. §9) |

GUI-вызовы `operator_runtime_open_current` и `operator_runtime_close_material`
в production равны 0. Обе функции сохранены только как `#[cfg(test)]`
обёртки для существующих тестов; решение об open/close принимает runtime.

## 4. Поведение PlaybackRuntime

1. `OpenStandalone` проверяет режим Controller, отсутствие активной группы,
   готовность материала и проверенную SHA-256 identity.
2. `OpenCurrent`/активная группа разрешается в identity из `MaterialSnapshot`;
   исходный файл должен существовать.
3. При смене материала, если движок A ещё открыт, сначала отправляется
   `LocalClose` A. B остаётся в pending с уже назначенной generation; Close A
   не отменяет B.
4. Повторный Close идемпотентен: при отсутствии current/closing эффект не
   создаётся.
5. `EffectResult` коррелируется по глобальному effect id и generation.
   Поздний completion удалённого/старейшего эффекта игнорируется.
6. `LocalEngine(Active)` подтверждает открытие; `LocalEngine(Idle)` —
   освобождение. Таймаут переводит в `Unconfirmed` и не выдаётся за release.
7. Устаревшее `Active` наблюдение закрытого поколения не открывает движок
   повторно; `Idle` старого поколения не уничтожает новый current.
8. `SetEnabled(false)` и `agent_mode` закрывают локальный движок; включение
   опции разрешает открыть текущий авторитетный материал.
9. Shutdown отменяет pending effects, помечает active/closing как retired и
   unconfirmed; фактическое освобождение остаётся за ShutdownBarrier/adapter.
10. `PlaybackTick` входит в существующий Scheduler и публикует snapshot без
    GUI repaint.

## 5. Исправления замечаний FIX №5.5.1

### 5.1. Deadlines NativeAction

- `OperatorPpt.native_action_inflight` хранит `request_id`, `action` и
  индивидуальный deadline 5 с. Просроченная запись освобождается с явным
  `NATIVE_NAV_ACTION_UNCONFIRMED`, без слепого повторного Next/Previous.
- `AgentShow.native_action_inflight` хранит `request_id`, `operation_id` и
  deadline 5 с. Просроченная запись освобождается с `Unconfirmed`.
- Очереди остаются bounded (32). Освобождение tracking slot не считается
  доказательством отмены уже исполняемого COM-вызова.

### 5.2. Корреляция NativeAction completion

`AgentShow.status.operation_id` больше не назначается в момент отправки
запроса в COM. Он публикуется только terminal completion конкретного
`request_id` (успех, ошибка или deadline). Поэтому промежуточная позиция
предыдущего действия не может подтвердить новое намерение. Fleet Protocol 4
не менялся.

Ограничение: если terminal completion потерян, Agent публикует `Unconfirmed`
по deadline. Точного отдельного completion-сообщения в Protocol 4 нет;
автоматический повтор действия запрещён.

### 5.3. Идентичность наблюдений

Актуальность определяется generation/operation identity, а монотонное время
используется для latency и deadline. `LocalEngine` несёт
`group_id + SHA-256 + EngineGeneration + authority_epoch`; stale generation
не применяется. Часть проверок `target_changed_at`/`operator_observed_at`
остаётся для измерения задержки и не выдаётся за причинную корреляцию.

### 5.4. Offline устаревшей сессии

`ShowCoordinator::on_offline` отменяет NativeAction только если `session_id`
совпадает с активным participant либо с текущей authorized-сессией. Поздний
Offline старой сессии не отменяет операции нового подключения.

### 5.5. Generation локального движка

Поколение назначает `PlaybackRuntime` при постановке открытия в pending.
`PendingOpen.generation` передаётся adapter'у; adapter выставляет выданное
поколение и публикует observation. Adapter больше не выбирает актуальность
прикладного поколения самостоятельно.

### 5.6. Надёжная доставка material results

- Legacy coalescing учитывает `MaterialId + вид + generation`: результат
  старого поколения не заменяет новый.
- Terminal results (preparation/identity) имеют резерв 32 записи и не
  вытесняются progress/transfer-обновлениями.
- При исчерпании hard cap terminal result фиксируется явной ошибкой доставки
  с id/видом/generation в журнале; очередь остаётся bounded.
- Fallback-канал Application Runtime на 128 записей сохранён. Worker повторно
  из-за задержки доставки не запускается.

### 5.7. IdentityObserved и Fleet sync

`MaterialEffect::SyncMaterials` теперь публикует generation вместе с набором
и обновляет `sync_material_generations` тем же effect. GUI заполняет только
отсутствующие ключи и не перезаписывает более точную публикацию runtime.
`sources` включает generation, поэтому Retry/замена файла публикует новый
набор и старый sync-результат отвергается. Окончательное объединение
публикации материалов, audio и sync handle остаётся в №5.6.2.

## 6. Preparation, Raster и Recovery

- `MaterialRuntime` сохраняет deadline подготовки 120 с, generation
  `PreparationFinished`, identity generation и запрет повторного запуска
  worker из-за позднего результата.
- Активный материал получает слот подготовки раньше фоновой FIFO-очереди.
- Raster export, readiness confirmation и transfer workers остаются
  платформенными; runtime получает readiness как observation. Перенос
  sync-handle и строки Agent в application — №5.6.2.
- Recovery source/pages берутся из `MaterialSnapshot`; GUI-зависимый
  `operator_runtime_material_key` в production больше не используется.
  Диалоги подтверждения остаются GUI.
- Формат recovery, `.fleet` v2, `.presentatorpack` v1, кэш и Protocol 4 не
  менялись.

## 7. Сохранение видео, PDF, изображений и authority

Групповые команды видео (`Start/Pause/Resume/Seek/Stop/Mute/Absolute seek`)
по-прежнему идут через `ShowRuntime`/`ShowCoordinator` и проверяют generation,
group/SHA и фактический локальный движок. Видео не получает `total_slides`.
PDF/image navigation и Agent Raster не переписывались. Operator authority,
Chairman, CaptureControl, Restore, Synchronize и Previous сохранены.

Локальный standalone-видеоплеер (стрелки, ползунок, mute) остаётся adapter-
маршрутом GUI → `OperatorRuntime` → libmpv/MFPlay. Это существующее физически
принятое поведение; перенос его transport-команд не входил в доказанную часть
№5.6.1 и не маскируется новым DTO.

## 8. OOXML readiness и Shutdown

Общий контракт (`EngineKind`, capabilities, generation, desired/observed,
bounded NativeAction, `PlaybackLifecycleSnapshot`) не требует HWND, COM,
GetClickIndex или отдельного окна. Семантическое действие и фактическая
позиция разделены: Next может завершить анимацию без смены slide/click.
Production OOXML не подключался, vendored прототип не изменялся.

Shutdown учитывает active/pending/closing effects, playback workers, material
preparation, preview workers и Fleet. Отправка Close не считается
освобождением; timeout даёт `Unconfirmed`. Бесконечный join не добавлен,
взаимные блокировки GUI/Runtime не вводились.

## 9. Оставшиеся GUI/platform-маршруты

Перечислены явно, а не перенесены молча в следующий пакет:

1. **Preview orchestration.** GUI `preview_tick` владеет `PreviewEngine`,
   TextureHandle, viewport, zoom/scroll/hover и визуальным selection. Runtime
   владеет active material, readiness и identity. Второй preview cache не
   создан. Перенос решений о слайде/диапазоне миниатюр — №5.6.2/№5.7.
2. **Standalone NativeAction.** Стрелки локального operator PowerPoint
   вызывают `operator_runtime_native_action` напрямую. Групповой NativeAction
   уже идёт через `ShowRuntime`/`ShowCoordinator`. Причина: локальный COM-
   adapter остаётся платформенным, а физическая приёмка анимаций отложена.
3. **Standalone video transport.** Локальные Seek/Pause/Resume/Mute идут в
   `OperatorRuntime` без application effect. Групповой video control отделён.
4. **Raster/sync readiness GUI.** Строка Agent и sync snapshot всё ещё
   публикуют readiness/transfer observations из GUI. Application принимает
   решения по generation, но полный перенос sync-handle — №5.6.2.
5. **Fleet material publication.** Два исторических маршрута (`MaterialEffect`
   и `fleet_publish_materials`) сохранены из-за audio tracks и sync handle.
   Оба сохраняют audio; объединение — №5.6.2.

Ни один из этих пунктов не даёт GUI права самостоятельно открыть, закрыть или
заменить локальный движок.

## 10. Application probe

Probe использует production `PlaybackRuntime`, `ShowRuntime`,
`MaterialRuntime` и те же `AppCommand`, что GUI; платформенные ресурсы
имитируются. Проверено:

- Open/Ready/Start/Close, ошибка открытия, самостоятельный показ без Fleet;
- pending open B при Closing A и application-assigned generation B;
- поздний completion A не активирует закрытый движок;
- generation и stale observation;
- NativeAction order, потерянный completion, освобождение по deadline;
- старый Offline после reconnect, устаревшая телеметрия Agent;
- Chairman, Restore, video seek, PDF navigation, image lifecycle;
- preparation result, identity generation, насыщение канала результатов;
- Native/Raster readiness, применение результатов без egui repaint;
- shutdown.

Итоговый вывод debug probe:

`APPLICATION_PROBE OK instance=117758241019133953 revision=220 commands=137 deadlines=234 snapshots=220 cancelled=256 state_removed=true`

Probe не заменяет физическую приёмку COM/WSS/GPU/PPTX.

## 11. Метрики относительно `2a13112`

| Метрика | Исходный HEAD | №5.6.1 |
|---|---:|---:|
| Rust-файлов в `src` | 183 | 184 |
| Строк Rust в `src` | 144 454 | 145 744 |
| Строк в test-only файлах | 20 291 | 20 293 |
| Файлов application | 20 | 21 |
| Строк application | 12 660 | 13 828 |
| Полей `App` | 62 | 62 |
| GUI production-вызовов `operator_runtime_open_current` | 5 | 0 |
| GUI production-вызовов `operator_runtime_close_material` | 8 | 0 |
| GUI-вызовов `operator_runtime_tick` | 1 | 1 (platform pump) |
| GUI-dependent lifecycle decision routes | 9 | 0 |
| GUI-dependent readiness observations | 2 | 2 |
| GUI-dependent recovery lookups | 2 | 0 |
| Прямых standalone NativeAction-маршрутов | 4 | 4 |
| Прямых standalone video seek-маршрутов | 4 | 4 |
| Production-маршрутов, переведённых на новый контракт | 0 | 9 |
| Новых production-владельцев lifecycle | 0 | 1 (`PlaybackRuntime`) |

Число `App`-полей не увеличивалось. Метрика измеряет смену владельца
production-решений, а не количество новых файлов.

## 12. Проверки и ограничения

Выполнены:

- `cargo check`;
- `cargo check --all-targets`;
- `cargo check --all-targets --features stage761-test-driver`;
- debug `--application-probe`;
- `python scripts/scan_ui_symbols.py`;
- `git diff --check`.

Не запускались `cargo test`, `cargo test --list`, Clippy, `cargo audit`,
Fleet Lab, Vinteo smoke и Release. Физическая приёмка быстрых PPTX-кликов,
анимаций, COM, WSS/TLS, GPU и multi-Agent остаётся **PENDING** до №5.7.

Ограничения, которые нельзя выдавать за завершённые: полная Preview-
оркестрация, standalone NativeAction/video transport, Raster/sync readiness
из GUI, объединение Fleet material publication и audio/sync handle в №5.6.2,
а также отсутствие физического подтверждения освобождения ресурса по
deadline.

## 13. Пакет №5.6.2 — stabilization, audio и общий desired set

№5.6.2 частично завершён: terminal Close/Open observations доставляются
адресно независимо от ветки GUI tick, ReopenCurrent/CloseCurrent/backpressure/
stale LocalOpen исправлены, standalone Step/VideoControl идут через
PlaybackRuntime. Audio playlist/policy перенесён в `application::audio`, а
Fleet desired set стал единым material+audio effect с generation и явным
RepublishSync. ShutdownReport содержит playback/audio outcomes.

PreviewEngine queue/priority, Vinteo lifecycle и Offline import/export
lifecycle не перенесены; точные маршруты, блокеры и метрики — в
[21_REMAINING_SERVICES_SEPARATION.md](21_REMAINING_SERVICES_SEPARATION.md).
Источник №5.6.2: `dfe4de0`; HEAD кода: `bb5d578`.

## 14. Пакет №5.6.3 — terminal outcomes и correction boundary

Закрыты оставшиеся production-маршруты PlaybackRuntime:

- Close для поколения, которое adapter отменил до создания или уже освободил,
  получает адресный terminal через `EngineResourceLedger`; неизвестное
  состояние возвращает `Unconfirmed`, а не освобождение;
- отменённый `LocalOpen` снимает lease, а terminal observations разделены на
  промежуточные (bounded/coalesced по identity+position+authority) и terminal
  (не вытесняются; при переполнении старейший превращается в адресный
  Unconfirmed);
- LocalStep подтверждается `NativeActionCompleted` по request_id, PDF —
  фактической отрисовкой, Image — своим terminal, VideoControl — Pos/Stopped
  видеодвижка или Unconfirmed;
- собственный deadline недоставленного Open/Close не продлевается каждым tick;
- ShutdownReport разделяет `confirmed_retired`, `unconfirmed_retired` и
  `unknown_sent_operations`; AudioShutdownReport больше не выдаёт stop posted
  за освобождение libmpv.

Политика коррекции локального движка теперь приходит из Application Runtime в
`PlaybackSnapshot.correction` (`apply/target/reason/intent_seq`). Adapter
исполняет решение и проверяет только собственную очередь команд. Chairman,
Restore и Synchronization сохраняют авторитетную коррекцию; запоздалая
телеметрия Agent не откатывает оператора. Авторитетное состояние группового
видео также выбирает `ShowCoordinator` (`PlaybackSnapshot.video`), а adapter
лишь применяет изменение.

COM/HWND/PDF/video остаются в `operator_runtime`; второй контур группового
управления не создавался.

## 15. Пакет №5.6.4 — Preview/Raster/Offline boundary

`PreviewService` владеет активным target и выбором строки; `RasterService`
владеет Raster request/priority/Selective Sync targets; `OfflineExportService`
и `OfflineImportService` владеют offline lifecycle. `operator_runtime` и
`preview_app` остаются платформенными adapter'ами: COM/HWND/PDFium/Hayro/image
decoder, TextureHandle, viewport и фактические ZIP/PNG workers не перенесены.

Подробности: [22_PREVIEW_RASTER_OFFLINE_SEPARATION.md](22_PREVIEW_RASTER_OFFLINE_SEPARATION.md).


## Стейт №5.7 (итоговый аудит)

Пакет №5 технически завершён: прикладные владельцы RuntimeState, ShowRuntime,
PlaybackRuntime, AudioService, SyncService, PreviewService, RasterService,
OfflineExportService, VinteoService и SceneService проверены по production
routes. GUI использует commands и read-only snapshots; SceneService исправлен
для closing-групп, per-target сцен, точной session/operation correlation и
bounded Applied deadline; Vinteo получил command validation, mode guard,
stale-generation probe и разделённый shutdown. Offline получил generation-aware
cancel, нормализацию destination и Raster orchestration state; terminal
Finished повторяется bounded. Физическая приёмка и Release probe описаны в
`23_PACKAGE5_ACCEPTANCE.md`; карта владельцев и handoff №6 — в
`24_PACKAGE5_AUDIT_AND_HANDOFF.md`. Физические окна, сеть, COM/GPU и Vinteo
остаются PENDING до проверки владельцем.
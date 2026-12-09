# 20. Отделение движков и управляющий контур оператора

Статус: **пакет №5.5 выполнен в границах текущего этапа.** Прикладной
управляющий контур владеет authority, desired/observed position и
последовательностью NativeAction. Платформенные адаптеры по-прежнему владеют
HWND, COM, PDFium/Hayro, mpv/MFPlay, GPU-текстурами и фактическим
open/close окон. Полное отделение платформенного жизненного цикла OperatorRuntime
не заявляется: эта часть остаётся adapter'ом egui и переносится в пакете №5.6.

Ветка: `v3.2`.

- Исходный HEAD: `3ad25666d969009e304620b45f8ca33878beb7eb`.
- HEAD кода: `e321afd`.
- Release EXE: `target/release/presentator.exe`, **83 159 552 байта**,
  SHA-256 `900D55C2FD6A4E00710EFA2163EEF5BA6A7D6EE70ED030DD2100850E708742D9`.
- Debug probe: `revision=127 commands=105 deadlines=37 snapshots=127
  cancelled=256 state_removed=true`.
- Release probe: `revision=118 commands=101 deadlines=20 snapshots=118
  cancelled=0 state_removed=true`.

## 1. Владельцы состояния

| Состояние | Прикладной владелец | Платформенный владелец | Поток / источник | Cancellation / release |
|---|---|---|---|---|
| Активный материал и SHA-256 | `MaterialService` / `ShowRuntime` | адаптер получает `FileMeta` из snapshot | Application Runtime | Start/Close/retire |
| Цель показа `DesiredPosition` | `ShowCoordinator` | не имеет права менять | команды Operator/Chairman/Recovery | смена authority, Close |
| `OperatorPosition` | `PlaybackSnapshot.operator_observed` | OperatorRuntime COM/PDF/video adapter | observation command | `LocalEngine(Idle/Closing)` |
| `AgentObservedPosition` | `Participant.current_position` | Fleet WSS | PresentationStatus | session/show/material identity |
| NativeAction pending | `ActiveShow.native_actions` | Fleet CommandSink | Application Runtime | operation id / deadline / Start |
| Локальный engine identity | `PlaybackSnapshot` | `OperatorRuntime.generation` | `LocalEngine` observation | generation / SHA / group |
| HWND, COM, PDFium, mpv, texture | нет | platform adapter | UI thread / worker | adapter |
| Preview/thumbnail оркестрация | `MaterialService` для active/readiness | legacy `PreviewEngine`/workers | GUI thread и workers | generation / cache |
| Shutdown | `ShutdownBarrier` + runtime | адаптеры освобождают ресурсы | coordinator threads | bounded barrier |

`EngineCommand`/`EngineObservation` не содержат HWND, COM, текстур или
видеобуферов. В ApplicationSnapshot передаются только identity, позиция,
generation, capabilities, phase и bounded operation metadata.

## 2. Контракт движков

`src/application/playback.rs` содержит:

- `EngineKind`: NativePowerPoint, PDF, Image, Video, Audio, Raster;
- `EngineCapabilities`: navigation, animation_step, video_playback, seek,
  mute, embedded_media, raster;
- `EngineGeneration` и `PlaybackPhase`;
- `PlaybackPosition` (`slide`, `click`, `click_count`, без синтетического
  слайда для Video);
- `PlaybackAuthority`: Operator, Chairman(agent), Recovery;
- `TargetOrigin`: OperatorCommand, LocalObservation, Chairman, Recovery,
  Synchronization, AgentTelemetry;
- `PendingPlaybackOperation` и `PlaybackSnapshot`.

`PlaybackSnapshot` добавлен в `ShowSnapshot` внутри `ApplicationSnapshot`.
Он не копирует изображения, текстуры, COM или видеобуферы. Snapshot
обновляется при изменении позиции/identity и не требует GUI repaint.

Будущий OOXML adapter подключается к тому же `PlaybackSnapshot` и
`ApplicationCommand`, предоставляя собственные `EngineCapabilities` и
наблюдения. Microsoft PowerPoint-специфические поля (ClickIndex, COM HWND,
GetAsyncKeyState) не входят в общий playback contract.

## 3. Operator authority

Владелец позиции при управлении с оператора — **оператор**, пока управление
явно не передано Chairman или Recovery.

Правила:

1. `LocalNativeObservation` и `LocalOperatorClick` обновляют
   `operator_observed` и `desired` только как факт уже выполненного локального
   действия.
2. Запоздалое подтверждение Agent с устаревшим `intent_seq` удаляет только
   свою pending operation и не меняет `desired`.
3. Если локальный движок активен, telemetry Agent не перезаписывает
   `target_origin = LocalObservation/OperatorCommand`.
4. `operator_runtime_follow_group` не применяет старый target к локальному
   PowerPoint, пока pending NativeAction/LocalOperatorClick, `suppress_until`
   или очередь движка не завершены.
5. Явные `GoToSlide`, Chairman, Restore и Synchronize остаются законными
   внешними коррекциями и доходят до локального движка.
6. Previous остаётся полноценной командой: authority — это последовательность
   намерений, а не монотонный номер слайда.

## 4. NativeAction sequencing

`ActiveShow.native_actions` — ограниченная FIFO (`MAX_NATIVE_ACTIONS = 32`).
Каждое действие имеет `operation_id` и `intent_seq`. Подтверждение ищется по
authority agent + operation id, а не по порядку поступления. Старое
подтверждение не завершает новое действие и не двигает Raster назад.
Повторное completion игнорируется. При переполнении команда отклоняется с
явной ошибкой, очередь не растёт бесконечно.

`OPERATOR_LOCAL_INTENT_STABLE` (600 мс) не уменьшался. Он используется только
для fallback наблюдения и не задерживает прямой NativeAction.

## 5. Chairman и Restore

Chairman authority проходит через существующий transfer/ack protocol.
Проверены: активация, законная команда, возврат через CaptureControl и
игнорирование запоздалого ChairmanNavigation старого epoch. Restore по-прежнему
использует явную сохранённую цель и не берёт случайную позицию отстающего Agent
как новую цель всего показа. `TargetOrigin::Recovery` отделяет recovery
коррекцию от локального наблюдения.

## 6. Preparation, identity и Preview

`MaterialRuntime`:

- active preparation slot имеет deadline 120 с; при потере terminal result
  слот освобождается, материал получает явный статус ошибки;
- `IdentityObserved` содержит `hash_generation`; наблюдение старого поколения
  после Retry/замены файла отвергается;
- legacy material result queue ограничена 64; результаты одного
  `MaterialId + вида` коалесцируются, при переполнении самый старый результат
  заменяется с явным журналом, worker повторно не запускается;
- autosave и подготовка не зависят от перерисовки строки GUI.

Preview/thumbnail workers остаются платформенными: GUI владеет декодированием,
texture, viewport, zoom/scroll/hover и отображением. Application владеет
active material, readiness и identity. Второй preview cache не создан.
Полная оркестрация preview остаётся ограничением пакета №5.6.

Fleet material publication имеет два исторических маршрута (`MaterialEffect` и
`fleet_publish_materials`); объединение отложено, потому что audio tracks
принадлежат отдельному PlayerState, а не MaterialService. Оба маршрута
сохраняют audio; transport не изменялся.

## 7. Shutdown и OOXML readiness

ShutdownBarrier сохранён. `LocalEngine` observation является best-effort и не
блокирует закрытие. Platform adapters освобождают HWND/COM/PDF/video/GPU
ресурсы адресно; отправка Close не считается освобождением.

Для OOXML готовы: authority, desired/observed, capabilities, generation,
bounded pending operations и ApplicationSnapshot. Сам OOXML production не
подключался; vendored исходники и прототип не изменялись.

## 8. Метрики относительно `3ad2566`

| Метрика | Исходный HEAD | Пакет №5.5 |
|---|---:|---:|
| Rust-файлов в `src` | 182 | 183 |
| Строк Rust в `src` | 142 474 | 143 882 |
| Строк application-модуля | 11 321 | 12 340 |
| Строк в test-only файлах (`src/**/tests`, `src/test_support`) | 20 291 | 20 291 |
| Полей `App` | 62 | 62 |
| GUI-вызовов `operator_runtime_tick` | 1 | 1 |
| GUI-вызовов `operator_runtime_open_current` | 1 | 1 |
| GUI-вызовов `operator_runtime_close_material` | 3 | 3 |
| GUI-вызовов `operator_runtime_native_action` | 4 | 4 |
| GUI-вызовов `show_native_action` | 3 | 3 |
| GUI-вызовов `operator_video_seek_intent` | 4 | 4 |
| `fleet_publish_materials` | 3 | 3 |
| GUI-dependent recovery lookups в `operator_runtime_material_key` | 3 | 3 |

Число GUI-вызовов намеренно не «улучшено» объединением состояния в одну
структуру. Изменён реальный владелец authority/desired/observed и
NativeAction-последовательности: эти решения теперь живут в
`ShowCoordinator`/`PlaybackSnapshot`, а не в egui update. `App` не вырос.

Оставшиеся платформенные адаптеры: PowerPoint COM/HWND, PDFium/Hayro,
mpv/MFPlay, image/video surfaces, Raster export, preview/thumbnail workers,
Vinteo, Fleet transport.

## 9. Проверки и ограничения

Выполнены `cargo check`, `cargo check --all-targets`,
`cargo check --all-targets --features stage761-test-driver`, debug и Release
Application probe, `git diff --check`, `scan_ui_symbols.py`. Не запускались
`cargo test`, `cargo test --list`, Clippy, `cargo audit`, Fleet Lab и Vinteo
smoke.

Физическая приёмка быстрых PPTX-кликов, анимаций, NativeAction на реальном
PowerPoint, Seek/MFPlay и multi-Agent остаётся **PENDING**. Headless probe
проверяет authority, stale/duplicate confirmation, очередь NativeAction,
Chairman handshake, video seek contract и preparation identity, но не заменяет
COM/WSS/GPU приёмку.


## 10. FIX №5.5.1

Стабилизированы NativeAction deadlines, operator/Agent execution FIFO,
identity локальных наблюдений (GroupId/SHA/engine generation/authority epoch),
защита оператора после завершения очереди, Close/ForceFinish во время Pending
Start, generation корреляции IdentityObserved и резервная доставка terminal
results материалов. HEAD кода: `1a72387`. Физическая приёмка остаётся PENDING;
Release в FIX не собирался по условию задания.

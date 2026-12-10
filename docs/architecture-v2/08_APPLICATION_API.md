# 08. Независимый Application API

> **Статус документа.** Это целевой контракт. Реализация пакета №5 вводит
> только предварительный внутренний слой; полная стабилизация — пакет №9.
>
> **Фактически реализовано:** `AppCommand::Recovery(RecoveryCommand)`,
> `AppCommand::Fleet(...)`, `AppCommand::Show(...)`,
> `AppCommand::Material(MaterialCommand)` и `AppCommand::Event(EventCommand)`.
> `CommandReply` (`Accepted`/`ShowAccepted`/`Pending`/`Cancelled`/`Rejected`/
> `Prompt`/`Saved`/`Discarded`), `ApplicationEvent`, `ApplicationSnapshot` с
> `FleetSnapshot`/`ShowSnapshot`/`MaterialSnapshot`/`EventSnapshot`,
> `OperationRegistry`, `Scheduler`, `ApplicationHandle` и headless
> `--application-probe`. `MaterialService`/`EventService` уже авторитетны;
> Vinteo, Classic и платформенные движки ещё не проходят через этот API полностью.
> Точные границы — [17_APPLICATION_SEPARATION.md](17_APPLICATION_SEPARATION.md),
> §4, [18_FLEET_SHOW_SEPARATION.md](18_FLEET_SHOW_SEPARATION.md) и
> [19_MATERIAL_EVENT_SEPARATION.md](19_MATERIAL_EVENT_SEPARATION.md).

## 1. Граница ответственности

GUI отображает `AppSnapshot`, отправляет `AppCommand`, подписывается на `AppEvent`
и хранит только визуальное состояние. Он не получает `ControllerHandle`, `AgentHandle`,
`ppt::Host`, COM/HWND, `Cache`, `ShowCoordinator` или файловые jobs как изменяемые
объекты.

API не содержит `egui`, Tauri, React, WebView2, `TextureHandle`, `Instant` или
platform handles. Время передаётся как миллисекунды Duration/Unix timestamp;
изображения — как идентификаторы ресурсов, а не GPU objects.

## 2. Идентификаторы и результаты

```rust
// Контракт, не реализация текущего пакета.
struct OperationId { instance_id: u64, sequence: u64 }
struct CommandId(u64);
struct SnapshotRevision(u64);
struct EventSeq(u64);

struct CommandEnvelope {
    command_id: CommandId,
    command: AppCommand,
}

struct CommandAccepted {
    command_id: CommandId,
    operation_id: Option<OperationId>,
}

struct CommandRejected {
    command_id: CommandId,
    error: AppError,
}

enum CommandResult {
    Accepted(CommandAccepted),
    Rejected(CommandRejected),
}

struct OperationResult {
    operation_id: OperationId,
    outcome: OperationOutcome, // Completed, Cancelled, Failed, Partial
    error: Option<AppError>,
    affected: AffectedEntities,
}
```

`OperationId` API отделён от существующих сетевых `operation_id`, `show_id`,
`session_id`, `generation`, `transfer_id`: mapping хранится в application. Нельзя
заменить идентификаторы Protocol 4 на новый составной тип. `instance_id` защищает
GUI от поздних событий прошлого процесса, `sequence` монотонна внутри runtime.

Синхронный `Accepted` означает только валидацию и постановку в application queue.
Открытие PowerPoint, передача файла, Seek и Close завершаются отдельным событием;
отправка в канал не выдаётся за исполнение.

## 3. AppCommand

Предлагаемые группы вариантов:

```rust
enum AppCommand {
    Material(MaterialCommand),
    Event(EventCommand),
    Show(ShowCommand), // Start содержит MaterialId, runtime разрешает FileMeta/SHA/pages
    Recovery(RecoveryCommand),
    Fleet(FleetCommand),
}
```

Целевые группы вне текущего среза (Vinteo, offline, config, shut down) остаются
в Roadmap; фактические варианты перечислены в `src/application/commands.rs` и
`src/application/material_runtime.rs`.

`Navigate` использует `Next`, `Previous`, `GoToSlide`, `AnimationStep` только если
соответствующая capability доступна. Не следует заранее вычислять ClickIndex в GUI.
`StartShow` получает явный снимок целей, а не читает изменяемый React state позже.
`CloseShow` и `ForceFinish` сохраняют разные существующие семантики.

`SelectMaterial`, сортировка, hover, раскрытие details и положение ленты не обязаны
быть AppCommand. Если выбранный материал нужен после закрытия активного показа,
GUI отправляет `SetPreviewSelection` или хранит этот визуальный выбор локально;
он никогда не меняет ActiveShow.

## 4. AppSnapshot

```rust
struct AppSnapshot {
    revision: SnapshotRevision,
    instance_id: u64,
    mode: AppMode,
    materials: MaterialSnapshot,
    event: EventSnapshot,
    active_show: Option<ActiveShowView>,
    local_show: Option<LocalShowView>,
    preview: PreviewView,
    devices: Vec<DeviceView>,
    transfers: Vec<TransferView>,
    operations: Vec<OperationView>,
    recovery: RecoveryView,
    scene: SceneView,
    vinteo: VinteoView,
    config: PublicConfigView,
    diagnostics: PublicDiagnosticsView,
}
```

- `ActiveShowView` содержит material/group, target, participants и фактические
  позиции, но не изменяемые внутренние коллекции координатора.
- `PreviewView` содержит активный material/SHA, target slide, состояние Current/
  Thumbnail и `ResourceId`/версию изображения. Выбранная в списке строка B не
  переписывает preview активного A.
- `OperationView` содержит phase, progress bytes/slides, cancellable, retryable,
  время и структурированную ошибку.
- `PublicConfigView` не содержит plaintext/DPAPI секреты, HMAC, enrollment tokens,
  приватные ключи и сертификатные закрытые данные.
- Snapshot иммутабелен для GUI и полностью заменяется по revision; мелкие diff
  можно добавить позже, но не как второй источник истины.

## 5. AppEvent

```rust
enum AppEvent {
    SnapshotReady { revision: SnapshotRevision },
    StateChanged { revision: SnapshotRevision, areas: StateAreas },
    OperationStarted { id: OperationId, kind: OperationKind },
    OperationProgress { id: OperationId, progress: Progress },
    OperationFinished { result: OperationResult },
    EngineObservation { engine: EngineId, observation: EngineObservation },
    ConnectionChanged { agent: AgentId, state: PublicConnectionState },
    RecoveryPrompt { revision: SnapshotRevision },
    ResourceReady { id: ResourceId, revision: u64 },
    Diagnostic { level: LogLevel, code: String, context: PublicContext },
    EventGap { expected: EventSeq, actual: EventSeq },
}
```

`EngineObservation` — факт/telemetry, а не разрешение GUI отправить обратную команду.
`StateChanged` является уведомлением; читаемый snapshot остаётся авторитетным.
`EventGap` требует полного `get_snapshot`, а не попытки восстановить состояние по
потерянным событиям.

## 6. ApplicationHandle и доставка

```rust
trait ApplicationClient {
    fn submit(&self, envelope: CommandEnvelope) -> CommandResult;
    fn snapshot(&self) -> AppSnapshot;
    fn subscribe(&self) -> EventSubscription;
    fn cancel(&self, id: OperationId) -> CommandResult;
}
```

Рекомендуемая реализация в следующих пакетах:

- один владелец `Application` последовательно изменяет критическое состояние;
- GUI command отправляется в bounded channel и получает CommandId;
- фоновые engine/network/storage events поступают в тот же loop через нейтральные
  сообщения, а не через `egui::Context`;
- собственный Tokio interval/select вызывает expire/tick/recovery независимо от UI;
- snapshot публикуется через watch/RwLock с монотонной revision;
- broadcast поддерживает события с EventSeq и явный lag/gap;
- Tauri adapter транслирует это в invoke/events; egui adapter запрашивает repaint
  только после получения события, но не выполняет бизнес-tick;
- большие изображения не сериализуются в JSON на каждый кадр: ResourceCache имеет
  версии, локальные дескрипторы и ограничения памяти.

Bounded channels не должны молча терять терминальные OperationResult/FileCancel.
Как и в текущем Fleet, критические подтверждения требуют отдельного гарантированного
пути или обратного давления, а не общего переполняемого GUI channel.

## 7. Длительные операции, отмена и ошибки

Фазы: `Accepted → Running → Succeeded | Failed | Cancelled | Partial`.
`Cancelling` является отдельным состоянием до подтверждения остановки.

- Отмена cooperative и зависит от capability: hash/decode/export/import/transfer
  проверяют cancellation на безопасных границах.
- Уже выполненный COM Next не откатывается и не повторяется как «отменённый».
- Незавершённый синхронный Media Foundation `ReadSample` нельзя объявлять закрытым
  по timeout; worker остаётся в ShutdownBarrier.
- Timeout не равен успеху. Для неизвестного результата используется `Unconfirmed`,
  а не Completed.
- `AppError { code, message, operation_id, entity, retryable, cause_class }`;
  технические details идут в diagnostics, пользовательский текст короткий.
- Partial содержит результаты по конкретным Agent; успех одного не скрывает Offline
  или Failed другого.

## 8. Подключение, перезапуск и восстановление GUI

1. GUI вызывает `snapshot()` и запоминает revision/instance.
2. Затем подписывается на события; race закрывается повторным snapshot, если
   revision изменился между действиями.
3. При reconnect новый instance_id требует полного snapshot; старые pending UI
   operations не переиспользуются.
4. При EventGap GUI блокирует только устаревшие локальные optimistic controls и
   загружает полный snapshot; сетевой runtime продолжает работу.
5. После Controller recovery GUI показывает RecoveryPrompt и не выдаёт сохранённое
   состояние за фактический Shown до согласования Agent.

Optimistic UI допустим для визуального drag, но не для Shown, Closed, Cached,
Chairman active или Seek confirmed.

## 9. Отображение текущих маршрутов

| Текущее | Новый маршрут |
|---|---|
| `ui_fleet::fleet_start_presentation` | Validate `StartShow` → ShowCoordinator plan → Fleet adapter → events |
| `App::act` | UI `submit(Navigate)`; application выбирает local/group, GUI не выбирает транспорт |
| `fleet_poll` | TransportEvent в application loop → snapshot revision |
| `preview_tick` | Application scheduler + PreviewEngine events; GUI только ResourceReady |
| `operator_runtime_tick` | LocalShow state machine tick в application; viewport отдельно |
| `AgentApp::poll` | AgentApplication loop → AgentShow → AgentHandle status |
| `poll_vinteo/vinteo_sync` | Vinteo worker events в application |
| `offline_export_tick` | ExportJob events/progress; cancellation по OperationId |
| `save_cfg` из панели | UpdateConfig → ConfigStore → ConfigChanged/revision |

## 10. Проверка контракта в будущем

- Headless test отправляет Next и получает Completed без создания egui/Tauri.
- Отсутствие repaint не останавливает heartbeat, recovery, transfer и timeout.
- Старый EngineObservation не меняет новый group/show/generation.
- Повторный click не порождает две одинаковые операции из-за повторной telemetry.
- Отмена не публикует частичный объект как проверенный и не закрывает чужой PPTX.
- Snapshot после reconnect равен состоянию после серии событий, без скрытых полей GUI.
- Agent и Classic работают через тот же API без Tauri и WebView2.


## 5.5. PlaybackSnapshot

`ApplicationSnapshot.show.playback` содержит engine kind/capabilities,
engine generation/phase, authority, target origin, desired position,
operator-observed position, bounded pending NativeAction и revision. Это
read-only контракт для локального adapter'а и будущего OOXML; HWND, COM,
textures и video buffers в snapshot не входят. Команда
`ShowCommand::LocalEngine` передаёт только identity/phase/position наблюдения.


## 5.6.1. PlaybackCommand и LocalOpen/LocalClose

Application API получил application-owned lifecycle локального движка:

```text
AppCommand::Playback(PlaybackCommand)
  OpenStandalone { item_id }
  CloseCurrent { reason }
  ReopenCurrent
  SetEnabled(bool)
```

`PlaybackCommand` проверяет авторитетный `ShowSnapshot`/`MaterialSnapshot` и
возвращает `Accepted` либо `Rejected`. GUI не открывает движок самостоятельно
после `Rejected`.

Платформенные эффекты:

```text
PlatformEffect::LocalOpen {
  id, generation, group_id, material_id, material_sha256,
  source, kind, total_hint, standalone, target_slide, target_click,
  expires_at
}
PlatformEffect::LocalClose {
  id, generation, group_id, material_sha256, kind, reason, expires_at
}
```

`PlaybackLifecycleSnapshot` публикуется в `ApplicationSnapshot.show.
playback_lifecycle`: generation, phase (`Preparing/Opening/Active/Closing/
Failed/Unconfirmed`), группа/SHA/kind, standalone, pending open/generation,
closing, retired, error и последний effect status. Adapter подтверждает
выданную generation; completion коррелируется по глобальному effect id.

Standalone video/NativeAction transport и PreviewEngine остаются
GUI/platform-маршрутами и перечислены в документе 20.


## 5.6.2. Audio и standalone control contract

Добавлены:

```text
AppCommand::Audio(AudioCommand)
  Add/AddMany/Remove/Move/Clear/Play/Insert/EndInsert/Toggle/Stop/
  Next/Prev/Seek/SetMode/SetVolume/Initialize

AppCommand::Playback(PlaybackCommand)
  Step { Next | Previous }
  VideoControl { VideoControl }
```

`ApplicationSnapshot.audio` содержит revision, `AudioInfo`, полный список
AudioTrackView (id/name/src), removal revision/paths и сообщение ошибки.
`ApplicationSnapshot.show.playback_lifecycle.suppressed` показывает явно
удержанный CloseCurrent. `PlatformEffect::LocalStep`/`LocalVideoControl`
исполняются OperatorRuntime adapter'ом; GUI не дублирует действие.

`ShutdownReport` содержит `playback` и `audio` terminal outcomes.

PreviewEngine queue/priority и Vinteo/Offline lifecycle пока не входят в
Application API; см. документ 21.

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
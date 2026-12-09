# 09. Архитектура движков воспроизведения

## 1. Независимые адаптеры

Движок получает нейтральную команду от application и возвращает события с
идентичностью исполнения. GUI не вызывает движок напрямую. Общий минимальный
интерфейс не требует от изображения поддерживать Seek, а от Raster — анимации.

```rust
struct EngineId { instance_id: u64, generation: u64 }
struct EngineOperationId(u64);

trait Engine {
    fn kind(&self) -> EngineKind;
    fn capabilities(&self) -> EngineCapabilities;
    fn execute(&mut self, command: EngineCommand) -> Result<(), EngineError>;
    fn state(&self) -> EngineState;
}

trait SlideNavigation: Engine {
    fn navigate(&mut self, action: SlideAction, op: EngineOperationId)
        -> Result<(), EngineError>;
}

trait VideoPlayback: Engine { /* только заявленные media operations */ }
trait EmbeddedMediaControl: Engine { /* shape id и фактические команды */ }
```

`EngineCapabilities` — явный набор `Open`, `Close`, `Next`, `Previous`, `GoToSlide`,
`AnimationStep`, `Trigger`, `Hyperlink`, `Play`, `Pause`, `Stop`, `Seek`, `Restore`,
`State`, `Acknowledgement`, `Cancellation`, но не обязательный boolean для всего
подряд. Дополнительно хранятся ограничения: только абсолютный GoTo, только первый
кадр, наличие подтверждения фактического показа и поддержка embedded Shape.Id.

`EngineError::Unsupported` является нормальным результатом отсутствующей возможности,
а не поводом эмулировать её ложной позицией.

## 2. Команды и наблюдения

```rust
enum EngineCommand {
    Open { material: MaterialRef, op: EngineOperationId },
    Close { op: EngineOperationId },
    Navigate { action: NavigationAction, op: EngineOperationId },
    AnimationStep { target: AnimationTarget, op: EngineOperationId },
    Trigger { id: TriggerId, op: EngineOperationId },
    Hyperlink { id: HyperlinkId, op: EngineOperationId },
    Play { op: EngineOperationId },
    Pause { op: EngineOperationId },
    Stop { op: EngineOperationId },
    Seek { seconds: f64, op: EngineOperationId },
    Restore { op: EngineOperationId },
    Cancel { op: EngineOperationId },
}

enum EngineObservation {
    Opening, Ready { total: Option<u32> },
    Position { slide: Option<u32>, click: Option<i32>, click_count: Option<i32> },
    Playback { phase: PlaybackPhase, position: Option<f64>, muted: Option<bool> },
    EmbeddedMedia { slide: u32, objects: Vec<MediaObjectView> },
    OperationCompleted { op: EngineOperationId },
    OperationFailed { op: EngineOperationId, error: EngineError },
    Closed { confirmed: bool },
    Failed { error: EngineError },
}
```

Каждое событие также несёт `EngineId`, material SHA-256, show/session identity на
application границе и монотонный seq движка. `Accepted` (команда попала в worker) и
`OperationCompleted` различаются. `Closed.confirmed=false` не разрешает создать
конфликтующий runtime.

## 3. Матрица движков

| Движок | Сохраняемые операции | Ограничения |
|---|---|---|
| Native PowerPoint Agent/Classic | Open/Close, Next/Previous, GoToSlide/Click, NativeAction, media Play/Pause/Resume/Stop/Restart, Restore, actual slide/click, focus/z-order | Требует Windows + PowerPoint; визуальный эффект GotoClick не доказан без telemetry |
| OOXML Controller | Open/Close, slide navigation/state; остальные capabilities определяются prototype | TypeScript/WebView; анимации, triggers, hyperlinks, media и fidelity не подтверждены |
| Raster Agent | Open/Close, Next/Previous, GoToSlide, Restore, actual PNG shown | Нет Native animation steps/embedded media; PNG profile/version/SHA обязательны |
| PDF | Open/Close, Next/Previous, GoTo page, Restore, render status | Нет PPT animations/media; PDFium/Hayro выбор сохраняется |
| Video | Open/Close, Play/Pause/Resume/Stop/Restart, absolute Seek, Mute, state, Restore to Ready | Точная временная синхронизация группы не гарантируется; Seek в конец использует Stop |
| Image | Open/Close, actual decoded/shown, Restore | `ShowPosition::Single`; animated formats показывают первый кадр в image runtime |
| OOXML adapter lifecycle | Open bytes/document, close web component, cancel pending load, event/state mapping | Не получает Rust `Host`, HWND или Fleet handles |

## 4. OOXML как TypeScript adapter

OOXML не добавляется в `crates/core`, `fleet` или `engines` как npm-зависимость.
Размещение:

```text
apps/controller-ui/src/engines/ooxml/
├── adapter.ts          # EngineCommand → вызовы viewer
├── capabilities.ts     # фактические, проверенные операции
├── observations.ts     # viewer callbacks → нейтральные observations
└── resources.ts        # локальные документы/отмена/версии
```

- React wrapper владеет только component lifecycle; командная маршрутизация остаётся
  в Rust Application. Пользовательский click в OOXML превращается в явное намерение
  с новым OperationId и отправляется через тот же Application API.
- Tauri desktop adapter переводит нейтральные EngineCommand/Observation в IPC. Ни
  React state, ни DOM events не изменяют ShowCoordinator напрямую.
- Документ передаётся через проверенный локальный resource channel, а не через
  обязательный HTTP server. Большой base64/JSON поток не используется как постоянный
  механизм видео/изображений.
- Adapter сообщает `Unknown`/`Unconfirmed`, если viewer не даёт фактической позиции;
  нельзя считать вызов `next()` доказательством показа.
- Версии всех `ooxml-*` пакетов фиксируются совместно, offline bundle включает
  licenses/NOTICE. Node/Bun нужны только для сборки.
- До проверки OOXML capabilities остаются неизвестными. Отсутствие операции в
  библиотеке показывается как недоступность, а не молча переключается на Raster.

## 5. Предотвращение обратных управляющих циклов

Единый маршрут пользовательского действия:

```text
UI input
  → CommandId + AppCommand
  → Application intent / ShowCoordinator target
  → OperationId
  → local Engine adapter или Fleet PresentationCommand
  → Agent/local Engine executes
  → EngineObservation / PresentationStatus
  → Application actual state + AppSnapshot revision
  → UI render
```

Правила:

1. Telemetry только подтверждает/изменяет фактическое состояние. Она не вызывает
   `next()` автоматически и не создаёт CommandId.
2. Если recovery необходим, его запускает отдельный явно ограниченный reconciler
   application по desired state. Он записывает причину, operation id, generation и
   бюджет попыток; это не GUI echo correction.
3. Источник интерактивного Native/OOXML действия не получает обратную команду для
   той же позиции. Остальные участники получают одну групповую цель.
4. Ответ с другим show/session/generation/operation/material SHA отбрасывается как
   устаревший; он не отменяет новую команду.
5. Повтор одинаковой Pos/Telemetry не означает новый пользовательский шаг. Progress
   определяется фактической позицией и операцией, а не только увеличением seq.
6. Таймаут не запускает потенциально выполненный Next повторно. Restore и ручная
   синхронизация имеют явную абсолютную семантику.
7. Raster получает только номер слайда после подтверждённой смены Native/OOXML;
   ClickIndex ему не транслируется.
8. Один источник ввода — один маршрут. Физические Left/Right, кнопки и горячие
   клавиши не должны независимо вызывать engine и Fleet.

Старые `operator_runtime` suppression/catch-up/600–1200-мс правила являются
временной защитой текущего PowerPoint. Их не нужно копировать в новый движок:
вместо этого используются причинность, capabilities и явные состояния операций.

## 6. Подтверждение и восстановление

- `Ready` означает готовность движка, `Shown` — подтверждённую отрисовку/показ,
  `Closed` — подтверждённое освобождение. Это разные состояния.
- Для PDF/Raster/image сохраняется подтверждение нарисованной текстуры, но без
  ложного утверждения об аппаратном отсутствии перекрытий.
- Native PowerPoint проверяет HWND/PID/класс/документ там, где это нужно Agent или
  Classic; operator-only версия этих механизмов не переносится.
- Восстановление здорового runtime не вызывает повторный Open. Отличающаяся позиция
  получает абсолютный GoTo; отсутствующий runtime — bounded Recovery Open.
- Close старого runtime должен завершиться до конфликтующего Open; latest material
  сохраняется как единственное ожидающее намерение.
- Отмена Open возможна только до/на документированной безопасной границе; после
  выполненного Native action сообщается фактическая позиция, а не фиктивный Cancelled.

## 7. Проверки перед удалением старого PPT operator

1. Одинаковый corpus PPTX сравнивается в PowerPoint и OOXML: тексты, shapes,
   пропорции, шрифты, charts/SmartArt, linked/embedded media.
2. Next/Previous/GoTo, быстрые серии, первый/последний слайд и animations проверяются
   через Application API с двумя Agent и локальным OOXML.
3. Hyperlinks/triggers/media получают отдельные capability tests и visual acceptance.
4. Отсутствие repaint не останавливает групповые команды/recovery.
5. A→B→A, source replacement, late observation, close during open и shutdown не
   показывают чужой слайд и не оставляют workers.
6. Только после PASS этих контрактов код категории A и его специфические тесты
   удаляются; Native Agent/Classic и COM preview остаются.


## 8. Реализация пакета 5.5

Введён минимальный общий playback contract и application-owned authority.
`ShowCoordinator` хранит desired target, target origin, operator observation,
bounded native-action queue и engine generation/phase. Старые Agent
confirmations не меняют более новую цель; локальный оператор не откатывается
старой телеметрией. Будущий OOXML adapter использует тот же snapshot/commands,
не получая COM-специфических типов. Platform lifecycle (open/close/retire)
пока остаётся в OperatorRuntime adapter'е; это ограничение пакета №5.6.

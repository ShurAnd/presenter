# Runtime и жизненный цикл показа

## Владение

Application Runtime исполняет команды в отдельном прикладном потоке. GUI не ожидает
COM/filesystem/network вызовы напрямую. `PlaybackRuntime` владеет локальным open/close,
generation и handoff; `ShowRuntime` делегирует группу единственному `ShowCoordinator`.

Координатор хранит desired target, observed participant state, selected/active/retired,
Native/PSE/Raster режимы, Chairman, operation progress и recovery. Независимых
одновременных групп нет. Controller не является участником Fleet.

## PlayerSlot и evidence

`PlayerSlot` (`presentator-engine-api`) владеет решениями Start/Close/Reset и bounded retired
records. `PlaybackRuntime` является production adapter для Controller Stage/PSE, `AgentShow` —
для Native/PSE/Raster/PDF/Image/Video Agent. Специализированные handles, COM launch phase,
текстуры и release receivers остаются у соответствующих adapters, а не дублируют lifecycle.

Phase, operation и resource разделены. `CommandAccepted` переводит Open в Opening, но не означает
Opened или FirstFrame. Shown не доказывает видимость на физическом мониторе. Closed не означает
ResourceReleased; Timeout/Failed/panic сохраняют Unknown ownership. BackgroundPainted и
BackgroundVisible учитываются независимо. Запись удаляется только при доказанном release либо
подтверждённом NotCreated; terminal storage ограничен и при исчерпании возвращает явный отказ.

Start проверяет runtime/session/group/show/generation/player/operation/material/engine identity;
SHA-256 не является identity экземпляра. Повтор активного Start сохраняет generation и lease.
Новая operation во время Closing остаётся queued, а не исчезает как duplicate. События retiring A
могут завершить только его release и не меняют B. Production сохраняет консервативный запрет
несовместимого overlap до Player Supervisor; тестовая concurrent policy проверяет A→B→C→D.

AgentShow сохраняет исходную physical identity ресурса до release; reconnect меняет только
authority для новых команд и не перепривязывает существующий player. `PlayerSlot.queued` является
единственным владельцем выбора queued Start, а `AgentShow.queued_open` хранит platform-контекст
строго с совпадающей identity/operation/generation/engine/SHA. Несогласованный контекст завершается
диагностируемой ошибкой и не продвигается. Каждый принятый pin имеет одного владельца и один unpin;
ранние `Existing/Conflict/Rejected/Saturated`, ошибка preparation/runtime, отмена и штатный Close
не оставляют pin отклонённой операции. Timeout и operation results проверяют operation identity,
а адресный Closed/ResourceReleased допускается для своего physical player независимо от завершения
старой команды.

## Unified Player API и capabilities

`presentator-engine-api` содержит typed `PlayerRequest`/`PlayerCommand`, `PlayerAdapter`,
`PlayerRegistry` и `PlayerSubmission`. Adapter получает полную `PlayerIdentity`, проверяет
capability и возвращает только результат постановки ограниченного задания. Accepted/Dispatched
не означают Completed или физическое воспроизведение; completion, observations и release
приходят отдельными событиями. Unsupported/Busy/Rejected/Cancelled/Failed/Unconfirmed являются
явными результатами, тихого fallback нет. COM, HWND, XML/ZIP, чтение файлов и тяжёлое
декодирование остаются в существующих workers, а не исполняются в общем Runtime.

Registry явно регистрирует adapters и создаёт их лениво, но не владеет mutable player state.
`PlayerSlot` остаётся единственным источником lifecycle transitions. Production подключены
Image, PDF, Raster, Video, Native PowerPoint, PSE Agent и PSE Controller. Controller effects
проходят через Tauri adapters, Agent format execution — через `src/ui/agent/players/`.
Capabilities различают свойства engine, backend/material readiness и scoped operations:
например, `embedded_media_mute` не совпадает с mute видеофайла. Fleet negotiation и
Operator/Chairman authority остаются отдельными проверками.

Engine resolution строгая:

| MaterialKind | Native | PSE | Raster |
|---|---|---|---|
| PowerPoint | NativePowerPoint | OoxmlPowerPoint | Raster |
| PDF | Pdf | ошибка | ошибка |
| Image | Image | ошибка | ошибка |
| Video | Video | ошибка | ошибка |
| Audio | Audio | ошибка | ошибка |
| отсутствует | None | ошибка | ошибка |

`EngineKind::Html` существует только как внутренняя точка расширения contract tests;
MockHtmlPlayer не регистрируется в production и не добавляет MaterialKind, GUI или Fleet capability.

## Identity и ordering

Каждый эффект привязан к применимым session/group/show/material/generation/operation
identity. Запоздалый Shown, ACK, Failed, Closed или timeout старого lifecycle не меняет
новый current. Native baseline обновляется до dispatch; semantic PSE step не присваивается
Native ClickIndex без доказанного mapping.

Локальные навигационные намерения имеют bounded FIFO. Каждый Agent имеет собственную
bounded queue и один in-flight; медленный участник не блокирует остальных. SlideChanged
или absolute recovery отменяет неприменимый relative backlog. AnimationCompleted без
соответствующей цели не создаёт blind Next.

Повторный Start активного не-closing материала и того же состава — no-op, включая Preparing.
Start во время Close является новым intent и использует retirement прежней группы вместо
ошибочного duplicate no-op. StartSelected с другим составом отклоняется или обрабатывается как явно новый intent
по действующему контракту, но не принимается как эквивалентный повтор.

## Неблокирующие workers и bounded queues

| Компонент | Ёмкость и overflow policy |
|---|---|
| Application input / emergency / material results | 256 / 16 / 128; emergency идёт первым, Full возвращает Busy |
| Journal normal / critical | 1024 / 128; отдельный consumer, batch до 64, потери и ошибки считаются |
| PSE preparation jobs / results / cache | 16 / 32 / 8; generation-aware cancel и stale discard |
| Agent commands / ForceReset | 16 / 16; последовательные команды сохраняют порядок |
| Presentation latest / releases / outbound | 1 / 64 / 128; latest coalescing, terminal overflow → Unconfirmed |
| CacheJob / CacheResult | 32 / 32; backpressure вне управляющих потоков |
| AgentShow observations / completions / terminal generations | 128 / 64 / 4; observations latest-wins, completions отдельно, terminal per generation; overflow → Failed/Unconfirmed без ложного release |
| AgentShow Esc / Chairman | 4 / 32; Esc до telemetry, переполнение Esc сворачивается в один one-bit сигнал без replay |
| Sync ordinary / critical / cancel / reset / hash / file data | 256 / 256 / 64 / 1 / 32 / 8; Progress не конкурирует с terminal, cancel сохраняется до отправки |
| PowerPoint normal / priority | 64 / 32; FIFO, Full даёт ошибку или Unconfirmed |

Journal не выполняет filesystem write или flush в Runtime/UI. PSE analysis не выполняется
в Application/Agent Runtime или общем EffectHost. `EffectHost::stop` и preparation shutdown
ограничены по времени и при неподтверждённом worker возвращают Unconfirmed. Preview readiness
и ошибка Preview не участвуют в допуске remote Start: требуются исходник, Agent cache readiness
и обязательная подготовка выбранного движка, но успешный Show публикуется только по observations.

Sync не выполняет неограниченный `join` в управляющем потоке. Отменённые transfer workers
переходят в bounded retirement и продолжают занимать worker budget до фактического exit;
результаты проверяются по agent/session/transfer identity. Исчерпание budget явно останавливает
только запуск новых передач, остальные Agent продолжают работу в доступных slots. Shutdown ACK
отдельного stop-thread приходит после завершения transfer/hash workers; timeout остаётся
Unconfirmed, а не release.

## Open, Close и handoff

Новый runtime не заменяет старый до готовности материала и подтверждённого освобождения
конфликтующих ресурсов. Standalone→group использует LocalRebind существующего resource,
а не второй пользовательский Start.

Close имеет приоритет и bounded lifecycle. Pending effects отменяются терминально;
retained participants могут получить Unconfirmed. Accepted, network dispatch и timeout
не означают Closed. Lease/player освобождаются по подтверждённому terminal outcome с
совпадающей identity. Повторный Close не продлевает deadline бесконечно.

PSE background остаётся под fullscreen player. Ошибка старого PSE Close не меняет фазу
нового Image/PDF/PPTX. PDF/Image release подтверждается фактическим кадром/window state;
COM release — соответствующим наблюдением, а не исчезновением одного handle.

## ForceReset и восстановление

`force_reset_show` инвалидирует текущую группу и pending effects, отзывает Chairman,
закрывает локальный показ и отправляет capability-gated ForceReset участникам.
`force_reset_agent_show` применяет scoped retired lifecycle только к выбранному Agent.
Fleet Server, trust, кэш, engine preferences и `show_enabled` сохраняются.

Agent использует отдельную bounded priority queue. Подтверждение требует фактического
release и native background; недоступные/частичные результаты публикуются честно.
Индивидуальный Reset подавляет auto-return только старого ShowId. Явный Restore создаёт
новый ShowId; следующий материал восстанавливает обычную политику участия.

Reset boundary отменяет только старые пользовательские намерения соответствующего scope.
`LocalEngine`, `LocalNavigationOutcome`, `EffectResult` и `RecoveryCleanup` не отбрасываются
по меньшему CommandId: их применимость определяется runtime/session/group/show/generation/
operation guards. Поздний terminal может завершить старый retirement, но не меняет новый показ.
Старый Reset не понижает новый floor; per-Agent таблица ограничена 256 записями, очищается при
удалении/reset устройств, а при переполнении используется консервативный global boundary.

Reconnect/Restore использует актуальный material и absolute target, не replay старых
relative actions. Неизвестная animation phase остаётся Unknown, Restore завершается `Unconfirmed`
и не называется Restored. Chairman `RequiresReconciliation` допускает только абсолютную OOXML
correction; один accepted outcome не создаёт повторное действие ни до, ни после terminal result.
Прежний Operator show после перезапуска не восстанавливается автоматически.

## Scene и завершение процесса

SceneService владеет desired/confirmed Background/Clock/Timer и scope Agent. Смена роли
и выход используют ShutdownBarrier: request, worker acknowledgement и фактическое release
разделены. Чужие PowerPoint и физические Agent не завершаются.

Открытые отказы и физическая приёмка перечислены в `../backlog.md`.

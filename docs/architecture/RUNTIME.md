# Runtime и жизненный цикл показа

## Владение

Application Runtime исполняет команды в отдельном прикладном потоке. GUI не ожидает
COM/filesystem/network вызовы напрямую. `PlaybackRuntime` владеет локальным open/close,
generation и handoff; `ShowRuntime` делегирует группу единственному `ShowCoordinator`.

Координатор хранит desired target, observed participant state, selected/active/retired,
Native/PSE/Raster режимы, Chairman, operation progress и recovery. Независимых
одновременных групп нет. Controller не является участником Fleet.

## Identity и ordering

Каждый эффект привязан к применимым session/group/show/material/generation/operation
identity. Запоздалый Shown, ACK, Failed, Closed или timeout старого lifecycle не меняет
новый current. Native baseline обновляется до dispatch; semantic PSE step не присваивается
Native ClickIndex без доказанного mapping.

Локальные навигационные намерения имеют bounded FIFO. Каждый Agent имеет собственную
bounded queue и один in-flight; медленный участник не блокирует остальных. SlideChanged
или absolute recovery отменяет неприменимый relative backlog. AnimationCompleted без
соответствующей цели не создаёт blind Next.

Повторный Start активного материала и того же состава — no-op, включая Preparing.
StartSelected с другим составом отклоняется или обрабатывается как явно новый intent
по действующему контракту, но не принимается как эквивалентный повтор.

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

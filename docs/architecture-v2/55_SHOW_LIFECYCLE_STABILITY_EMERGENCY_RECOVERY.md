# №14.4.7 — Show Lifecycle Stability & Emergency Recovery

Дата: 17 декабря 2026. Ветка `v3.2`; базовый HEAD
`284a2151ef83a2fe3746f382d5b88a5a478073fd`.

**Статус: ПРОМЕЖУТОЧНЫЙ КОММИТ, пакет не завершён и не готов к физической приёмке.**
Application API 1 и Fleet Protocol 4 сохранены. Этот документ фиксирует фактически
реализованное на момент остановки работы и явно перечисляет невыполненное.

## 1. Установленные причины дефектов

### Повторный Start и ShowId

`AgentShow::open_decision_mode` считал Open того же материала и режима уже существующим
без учёта нового ShowId. Затем `ack_existing` присваивал живому player новые
`operation_id` и `show_id`, сохраняя прежний PSE lease/generation. Это объясняет
рассогласование команд навигации и PSE identity после повторного Start.

### PSE → Image

При параллельном завершении старого PSE и открытии нового материала timeout старого
PSE Close записывал `Failed` в общий `PresentationStatus`, то есть мог относить ошибку
старого lifecycle к новому Image. Исправлена изоляция `current` и `finishing`.

Переданный владельцем файл `test (2).txt` в доступном рабочем дереве не найден.
Поэтому указанная цепочка событий подтверждена анализом кода, а не повторным разбором
полного журнала Agent и не реальным воспроизведением оригинальных материалов.

### Бесконечный Closing

Обычный Close ждал одновременно очистки всех активных участников и всех `retired`.
Timeout Close активного участника обрабатывался только как ошибка повторной отправки
`retired`, а не как terminal Unconfirmed. Недоступное устройство могло удерживать группу.

### Material-команды

`src/ui/tauri/preview_host.rs` отправлял `UpdateRasterReadiness` на каждой итерации
PreviewHost каждые 30 мс, даже при неизменившихся `(item_id, sha256, ready, slides)`.
`MaterialService::update_raster` уже не менял revision для идентичного значения, но IPC,
Runtime command и журнал продолжали создаваться.

## 2. Реализованные изменения

### Повторный Start

- Application Runtime до планирования новой группы распознаёт повторный Start текущего
  материала по размеру и SHA-256 и возвращает безопасный no-op.
- Проверка применяется к `StartAuto`, `StartSelected` и внутреннему `Start`, включая
  Preparing/Starting и standalone.
- Frontend не отправляет Start повторно для текущего активного материала.
- Agent различает `(operation_id, show_id, material, display_mode)`.
- Повтор с тем же ShowId не создаёт player и не меняет lifecycle generation.
- Open того же материала с другим ShowId не переназначает живой player, а отклоняется
  как конфликт identity. Проверки identity сохранены.
- Добавлено диагностическое событие `DUPLICATE_START_IGNORED`.
- В application probe добавлен сценарий неизменности GroupId, per-Agent ShowId и позиции
  после повторного внутреннего Start и StartAuto; сам probe ещё не запускался.

### Agent lifecycle и Close

- PSE timeout прежнего `finishing` сохраняется в `finishing.failure` и не меняет фазу
  нового `current` материала. Ошибка прежнего PSE публикуется в общий status только если
  нового current нет.
- Close получил 45-секундный deadline на уровне ShowCoordinator. Существующий timeout
  ShowRuntime не увеличивался.
- По deadline или terminal ошибке неподтверждённый участник переносится в `retired`
  с реальной ошибкой, а активная группа больше не удерживается им бесконечно.
- Корректные overlapping A/B-переходы сохранены: подтверждение B не завершает группу,
  пока A штатно закрывается. Выход из ожидания происходит по подтверждению либо по
  bounded Unconfirmed, без ложного ACK.
- Повторный Close остаётся безопасным и не продлевает первоначальный deadline бесконечно.

### Аварийный сброс

- В Protocol 4 добавлен capability-gated `PresentationCommand::ForceReset` с
  `operation_id/show_id`; версия протокола не изменена.
- Agent capabilities получили optional `emergency_reset` с default `false`; текущий
  Windows Agent объявляет `true`.
- ForceReset отправляется через отдельную bounded-очередь Agent и обрабатывается до
  обычных navigation/Open-команд. Команды старше reset boundary игнорируются с
  `STALE_SHOW_EVENT_IGNORED`.
- PSE lease может быть инвалидирован только для совпадающего ShowId; player identity и
  operations старого lease отзываются. Уже отсутствующий старый ShowId подтверждается
  отдельно, без воздействия на новый current.
- Для остальных движков используются существующие close/release-пути. ACK фонового
  восстановления ждёт освобождение ресурса и фактически нарисованный native background.
- При неподтверждённом освобождении или фоне формируется Failed/Unconfirmed, а не ложный
  полный успех.
- Application Runtime получил `ForceResetShow` и `ForceResetAgentShow`.
- Групповой сброс снимает active group, отменяет pending presentations/effects и
  позволяет следующий Start без остановки Fleet Server.
- Индивидуальный сброс использует существующий scoped `retired` lifecycle и не меняет
  `show_enabled`, материалы, кэш, trust или настройки движка.
- `RestoreDevice` после индивидуального сброса явно включает Agent с новым ShowId и
  актуальным режимом/позицией текущей группы. Автоматический Restore до этого подавлен.
- Application API DTO получил bounded `emergency` projection с состояниями
  `running/confirmed/partial/unconfirmed/unavailable/failed` и per-Agent targets.
- React получил действие «Принудительно завершить показ» с подтверждением и действие
  «Сбросить показ и вернуться к фону» в карточке Agent. Статус берётся из emergency DTO,
  а не из первичного API accepted.

### PSE window transition

- Native background больше не скрывается при PSE `Shown` и остаётся под fullscreen PSE
  до последующего безопасного перехода. Это устраняет кодовый промежуток, в котором фон
  скрывался до фактического reveal WebView2.
- Произвольный Sleep или новый fade не добавлялись, metadata prewarm сохранён.
- Визуальное отсутствие рабочего стола/белой вспышки на мониторе ещё не подтверждено.

### Material readiness и диагностика

- PreviewHost хранит последнее отправленное `(item_id, sha256, ready, slides)` и не
  отправляет идентичное `UpdateRasterReadiness` повторно.
- Реальные изменения readiness по-прежнему отправляются, no-op revision-логика
  MaterialService сохранена.
- `COMMAND_RESULT` получил `subtype` с конкретным Material/Show-вариантом.
- Добавлены force-reset lifecycle events и elapsed time для terminal reset states.

## 3. Фактически выполненные проверки

| Проверка | Результат |
|---|---|
| `cargo check --locked --workspace --all-targets` | PASS |
| `git diff --check` | PASS на выполненных итерациях; повторяется перед коммитом |
| Frontend `npm run typecheck` | PASS |
| `npm run selftest:store` | PASS |
| `npm run selftest:preview` | PASS |
| `npm run selftest:ooxml` | PASS |
| Frontend production `npm run build` | PASS |
| Agent lifecycle: `cargo test -p presentator --bin presentator ui::agent::show::tests::lifecycle` | **42 passed** |
| Agent PSE bridge: `cargo test -p presentator --bin presentator ui::agent::pse::tests` | **4 passed** |
| Fleet presentation wire roundtrip | **1 passed** |
| Coordinator participants после изменений | **29 passed, 3 FAILED на исходных несоответствиях** |

Три оставшихся coordinator FAIL:
`agent_reporting_wrong_mode_fails_without_reopen_loop`,
`mixed_start_preserves_modes_for_scoped_rejoin`,
`native_status_cannot_claim_raster_participant_is_synchronized`.

Они были отдельно воспроизведены на чистом архиве базового HEAD: там те же три теста
FAILED с теми же ошибками (28 passed), тогда как A/B Close-тесты на базовом HEAD
проходили. Эти исходные несоответствия не исправлялись в текущем diff. Полный
`cargo test`, Clippy, audit, полный Fleet Lab и mixed-version Labs не запускались.

## 4. Не выполнено и не проверено

- Application probe с новым duplicate-Start-сценарием **NOT TESTED**.
- Application API probe, Tauri shell/executor, Agent production/lifecycle/stage и
  WebView2 checks **NOT TESTED**.
- Реальные PSE → Image и PDF → PPTX → Image на Agent **NOT TESTED**.
- Оригинальные PPTX/PDF/JPG владельца и SHA `3ddd7a2e…c2ea` **NOT TESTED**: файлы и
  журнал в рабочем дереве отсутствуют; эквивалентные материалы не создавались.
- Групповой ForceReset с двумя актуальными Agent, недоступным Agent, зависшей операцией
  и последующим новым Start **NOT TESTED**.
- Индивидуальный Reset второго Agent, явный Restore и Reset назначенного Chairman
  **NOT TESTED** end-to-end.
- Fault injection Open/Close, отсутствующий lease, запоздалые Failed/Idle/Shown
  **NOT TESTED** как реальные сценарии GUI.
- Холодный/повторный/подготовленный PSE Start и кадровая проверка рабочего стола,
  панели задач, белых вспышек **NOT TESTED**.
- Native PPTX с действительно зависшим COM **NOT TESTED**. При невозможности безопасного
  release реализация сообщает Unconfirmed; она не завершает чужой PowerPoint.
- Сравнение Material-команд/CPU/IPC за 30 секунд до и после **NOT TESTED**.
- Release-сборка и Release smoke **NOT TESTED / NOT RUN**.
- Финальные обновления AGENTS.md, PROJECT.md, CHANGELOG, ROADMAP, protocol docs и backlog
  **NOT DONE**; пакет не объявляется завершённым.
- Review-архив, EXE SHA-256 и финальный owner checklist **NOT CREATED**.

## 5. Ограничения текущего состояния

Это рабочий промежуточный код с прошедшими compile checks и адресными unit-regressions.
Он не доказывает фактический показ Image, отсутствие визуального мерцания или возврат
всех Agent к фону. Физическая приёмка владельца обязательна после выполнения оставшихся
Runtime/GUI/Release проверок. Дальнейшая работа остановлена по команде владельца.

# Application API v1

Машинный каталог команд и DTO находится в `APPLICATION_API_CONTRACT.json`.
Реализация — `crates/presentator-api/`; исполнение — единственный Runtime в
`presentator-application`. Документ описывает инварианты, которые нельзя менять
как обычный внутренний рефакторинг.

## Слои и идентичность

1. Frontend DTO: `UserCommand`, secret requests, snapshots, receipts и events.
2. Trusted Rust composition: workflow/effect dispatchers, platform/material executors,
   AudioPort, Clock, SecretProtector, locks и preview resources.
3. Internal Runtime: AppCommand, observations, ParticipantSeed, workers, raw recovery,
   ControllerHandle и concrete effects не сериализуются для JavaScript.

API version обязателен в каждом request/response. Неизвестная версия получает
`invalid_version`. `runtime_instance_id` связывает запрос с текущим процессом;
после restart старый identity получает `stale_identity`, а frontend сбрасывает
subscriptions, snapshots и pending requests.

Все потенциально большие `u64` — канонические десятичные JSON strings, включая
RuntimeInstanceId, CommandId, OperationId, EventSeq, SnapshotRevision, GroupId,
ShowId, MaterialId, EngineGeneration, AuthorityEpoch, SessionId и SubscriptionId.
JSON number/f64 для них не используется.

Совместимое расширение — новое optional поле. Frontend игнорирует неизвестные поля
snapshot/event; request DTO с `deny_unknown_fields` отклоняют опечатки. Новые enum
variants и изменение смысла существующих полей требуют новой версии API.

## Команды

Serde representation: `{"type":"snake_case_name","params":{...}}`; unit-команды
не имеют `params`. Основные группы:

- материалы: add/remove/rename/move/repeat, prepare/retry/cancel, preview и Raster;
- мероприятие: new/open/save/save_as/close;
- показ: start/close/force_finish, ForceReset группы/Agent, Next/Previous/GoTo,
  synchronize, restore, Chairman, forced display mode и recovery decision;
- standalone playback, video/embedded media controls;
- локальные audio playlist/player;
- Scene/Timer;
- Fleet/Sync/Offline;
- Vinteo и отдельные secret inputs для паролей.

`start_show` принимает material id и `{agent_id, display_mode?}`. Frontend не назначает
GroupId/ShowId/SessionId, ParticipantSeed, SHA или capabilities. Runtime планирует Start
по Material/Fleet/Sync snapshots, readiness, online/authorized state и lifecycle.

Повторный Start того же материала и состава — no-op. StartSelected с другим составом
не маскируется под повтор. ForceReset инвалидирует старый lifecycle; Accepted означает
только приём. Фактический результат доступен в `snapshot.emergency`.

Next/Previous — одна команда Runtime, который выбирает группу или standalone playback.
Frontend не отправляет пару local+Fleet действий и не выбирает алгоритм PowerPoint.

## Submission и correlation

Запрос содержит `api_version`, `runtime_instance_id`, уникальный `request_id` и command.
Неблокирующий `try_submit` возвращает receipt со статусом queued или типизированную
ошибку backpressure. CommandId назначает Runtime. Одинаковый request_id не создаёт
вторую пользовательскую операцию; конфликт payload отклоняется.

Длительная команда может иметь accepted/started/progress/completed/failed/cancelled
события. Accepted не является terminal outcome. Отмена адресует OperationId и проходит
через существующий владелец; она не гарантирует немедленное прерывание платформенного
вызова. Terminal results доставляются независимо от GUI tick и не дублируются.

## Events, snapshots и ресурсы

Подписка имеет bounded queue и монотонный EventSeq. При переполнении или потере
публикуется EventGap; клиент прекращает применять старые события и запрашивает snapshot.
`unknown_subscription` требует новой подписки. Поздний snapshot с меньшей revision или
другим RuntimeInstanceId отбрасывается.

Snapshots содержат readiness, desired/observed position, participation, per-Agent
progress и честные Unknown/Limited/Unconfirmed. Они не содержат пароли, HMAC, DPAPI,
приватные ключи, raw HWND/COM pointers и внутренние Fleet handles.

Preview/thumbnail bytes передаются как ресурсы по стабильной ResourceId, а не Base64
в событиях. Frontend управляет Blob URL по identity, ограничивает retry и освобождает
URL при замене/unmount. Raw resource доступ не даёт права выполнять trusted effect.

## Startup, shutdown и ошибки

Runtime readiness и lifecycle публикуются явно. Shutdown разделяет requested, confirmed
и unconfirmed; таймаут не превращается в release. Старые subscriptions закрываются,
новые команды после terminal state отклоняются стабильной ошибкой.

Ошибки содержат машинный code и безопасное сообщение без секретов. Нельзя добавлять
диагностический mock injection, DiagnosticHold или raw recovery в UserCommand.
Диагностический вход — `presentator.exe --application-api-probe`; он проверяет реальный
API/Runtime и не заменяет физическую приёмку.

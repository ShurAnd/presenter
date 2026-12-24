# Fleet Controller и Agent

## Транспорт и протокол

Fleet Protocol **4** — единственный удалённый транспорт. Соединение:
TCP → TLS 1.2/1.3 → WebSocket WSS → Hello → регистрация/HMAC authorization.
Незашифрованный WS и общий пароль не поддерживаются. Порт по умолчанию — 15900.

Controller имеет постоянный ControllerId и самоподписанный сертификат; приватный ключ
и секреты защищены DPAPI. Agent закрепляет DER/fingerprint из `.fleet` v2. Приглашение
содержит временный token; постоянная авторизация использует индивидуальный секрет Agent,
одноразовый challenge и HMAC-SHA256.

Control JSON message ≤ 64 КиБ. Содержимое файлов передаётся отдельными bounded blocks.
Полный handshake, writes, heartbeat и очереди ограничены. Подробные security limits,
trust lifecycle и threat model — `../design/FLEET_SECURITY.md`.

Новые сообщения/поля требуют обратной совместимости и capability negotiation.
InteractiveIntent, ActivateTrigger, embedded media и ForceReset имеют отдельные
capabilities; отсутствие capability не заменяется скрытым fallback.

## Соединения и участие

Controller вручную запускает Server. Agent registry различает connection, authorization,
readiness, `show_enabled`, participation, showing и pending. Online authorized Agent с
`show_enabled` автоматически входят в Start plan; ручное исключение сохраняется в рабочей
сессии и применяется через scoped Close/recovery.

Heartbeat и reconnect не меняют durable trust. Offline Agent не считается готовым.
Stale session/show/operation events отклоняются. Close и ForceReset имеют приоритет;
недоступный Agent получает unavailable/unconfirmed, а не ложный успех. ControllerReq имеет
отдельный bounded emergency вход; на Agent reset boundary ограничен монотонным handshake epoch,
поэтому повторно используемый числовой SessionId не продлевает действие старого floor. После
session/epoch проверки ForceReset дополнительно передаётся через trusted callback прямо в
Supervisor mailbox до обычного Agent Runtime poll. Callback использует существующую WSS-сессию
и release channel, не открывает порт и не меняет Protocol 4. Supervisor boundary устанавливается
до execution queue, поэтому AgentShow не может обработать managed Reset раньше его владельца.
Обычные очереди не блокируют постановку Reset при работающем Supervisor; уже выполняющийся
блокирующий player call не прерывается in-process и получает честный Unconfirmed при отсутствии
фактического release.

### Application AgentSession поверх Fleet session

Fleet registry остаётся авторитетным владельцем сетевого AgentRecord, authorization и текущей
transport SessionId. Application `AgentSession` хранит прикладную привязку этой SessionId к ShowId,
observed state и pending Open/Close; сетевые handles, HMAC, heartbeat и reconnect worker туда не
копируются. `AgentActivity` новой сессии проходит `authorize_session`, отзывает native/media и
network pending старой сессии только этого Agent и создаёт существующий recovery request по мере
необходимости. `AgentOffline` не является Closed/ResourceReleased.

PresentationState и PresentationRejected завершают ожидание только при совпадении AgentId,
SessionId, ShowId и OperationId. Поздний ACK старой сессии или старого ShowId не меняет новую
AgentSession. Open/Close отправляются адресно через неблокирующий ControllerHandle; отказ одного
получателя возвращается в его AgentSession, остальные команды плана исполняются. Групповой Start
использует один planning snapshot и не ждёт ACK между получателями. ForceReset проходит тот же
внутренний FleetCommandSink, а его групповой emergency journal отличает confirmed, failed,
unavailable и unconfirmed targets без общего ложного успеха.

## Синхронизация материалов

Controller — единственный источник списка материалов. SyncService формирует desired set,
проверяет Agent cache/readiness и управляет retry/cancel. Передачи привязаны к
`session_id` и `transfer_id`; поддержаны отмена, параллелизм, rate limit и докачка.

Кэш профиля Agent содержит `objects/`, `incoming/` и `index.json`. Частичные `.part`
не считаются готовыми. Объект публикуется атомарно только после полного SHA-256.
Pinned objects не заменяются; `FileCancel` не теряется при заполненных каналах.
Fleet file limit — 10 ГиБ включительно; PSE дополнительно ограничивает PPTX 256 МиБ.

PresentationStatus использует latest-value watch; releases имеют отдельную очередь 64,
Agent outbound — 128, CacheJob/CacheResult — 32, Sync input — 256, cancel — 64,
hash jobs/results — 32, файловые блоки — 8. `FileCancel` не зависит от CacheJob или
Sync progress: при Full запрос сохраняется в `AgentConn.cancelling` и повторяется до
отправки либо честного session reset по deadline. Переполнение обычных команд возвращает
Busy/Failed, terminal backlog при потере доставки становится Unconfirmed, а не успешным Idle.

Sync имеет отдельные bounded ordinary и critical входы по 256. FileOfferResult/FileReady/
FileFailed, AgentOnline/Offline/Removed, LocalFail, SourceChanged и WorkerFinished не
конкурируют с Progress. Critical overflow фиксируется ограниченным набором identity, даёт
затронутой transfer Failed/Unconfirmed и Reset только её session; остальные Agent продолжают
работу. WSS failure terminal сообщения завершает свою session. При Cancel ACK timeout Reset
ставится в канал ёмкости 1: Full означает уже поставленный Reset той же session, Closed
переводит Agent в offline. Ни Progress, ни heartbeat, ни Reset не ждут blocking send.
Отмена/timeout/offline не выполняют `join` зависшего file worker в Sync Manager. Bounded retirement
сохраняет handle и занимает worker budget до exit; новые workers не создаются сверх лимита.
`retiring_workers` и `worker_budget_exhausted` видны в Sync snapshot, stale results не меняют
новую session/transfer. Подтверждение shutdown ожидает transfer/hash workers в отдельном stop-thread
и не выдаёт их timeout за освобождение ресурсов.

Fleet передаёт только оригинальные материалы; специализированных PNG-копий PPTX нет.
Offline import использует тот же SharedCache, но отдельные temporary paths и не смешивается
с сетевой докачкой. Старые пакеты с Raster-полями читаются только ради оригинальной PPTX.
Формат пакета описан в `../design/OFFLINE_PACK.md`.

## Показ и recovery

ShowCommand выполняется только внутри авторизованной сессии и с актуальной identity.
Native/PSE имеют собственные подтверждения. Навигация использует bounded per-Agent
queues; observation не порождает второй пользовательский intent. Fleet передаёт протокольные
команды и capabilities, но не импортирует concrete player drivers: execution находится в
adapter registry на Agent и в Tauri Controller adapters.

Chairman может быть назначен одному поддерживаемому Agent без отзыва постоянных прав
Operator. AuthorityEpoch и accepted outcome предотвращают anti-echo. Reset Chairman
отзывает его authority; Restore создаёт новый ShowId.

Локальный стенд описан в `../testing/FLEET_LAB.md`, регистрация — в
`../testing/FLEET_ENROLLMENT.md`. Same-host Lab не доказывает работу физической сети,
нескольких PowerPoint, DPI или звука.

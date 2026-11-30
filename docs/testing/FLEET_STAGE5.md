# Fleet — этап 5: выбор устройств и синхронизация PowerPoint

**Статус: IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING.** Версия
приложения 3.2.0, Fleet Protocol 4, формат `.fleet` 2. Работа продолжена с WIP
`a802b249aac51928011fa1ecf7776ae19805661b`, архитектура предыдущего Kimi сохранена.
Этап 5.1 исправляет FIX01–FIX06 независимого ревью, этап 5.1.1 — FIX07–FIX10
(разделение текущего состояния и освобождения старого показа, завершение
локального COM, подтверждение закрытия поколения и достоверная индикация
синхронизации). Физические планшеты и независимые Windows-сессии не считаются
проверенными.

## Этап 5.1: исправление замечаний независимого ревью

Замечания подтверждены по исходникам до правок. Ниже — причина, исправление,
детерминированные тесты и ограничения реальной проверки.

### FIX01 — быстрые переходы с возвратом

- **Подтверждение:** `send_pending()` отбрасывал новую цель, если последняя
  известная позиция уже совпадала с ней, хотя ранее отправленный переход в другую
  позицию ещё мог изменить слайд.
- **Исправление:** у участника появился `inflight` (operation + target). Новая
  абсолютная команда отправляется, если есть конфликтующий неподтверждённый
  переход. Совпадение позиции завершает операцию только при подтверждении нужного
  `operation_id`; запоздавшие результаты старых операций не завершают новую.
  Тайм-аут только помечает ошибку и не освобождает in-flight. Повторная ручная
  синхронизация создаёт новую операцию.
- **Тесты:** `fast_seven_eight_seven_keeps_latest_target_and_overrides_inflight`,
  `one_two_three_two_one_never_loses_latest_target`,
  `manual_sync_after_timeout_retries_unconfirmed_transition`,
  `rapid_navigation_keeps_latest_target_and_stale_operation_does_not_complete_it`,
  `local_timeout_does_not_release_inflight_com_operation`.
- **Ограничение:** реальный COM-таймаут на физическом PowerPoint проверяется
  аппаратно; тесты детерминированы и не выдают тайм-аут за завершение.

### FIX02 — подтверждение закрытия группы

- **Подтверждение:** `on_status()` требовал `FileMeta`/SHA-256 даже для `Idle`,
  поэтому подтверждение закрытия могло игнорироваться. При перекрывающихся A/B
  `watch` публиковал только последнее состояние, и освобождение A терялось.
- **Исправление:** корректный `Idle` без `FileMeta` принимается только при
  совпадении авторизованной сессии и уже известного `show_id` (active или retired).
  Произвольный `Idle` другого показа ресурс не освобождает. Agent отправляет
  освобождение каждого прежнего показа отдельным `PresentationState` через
  совместимую очередь, не меняя Protocol 4. Отмена ещё не открытой B и
  освобождение активного COM A различаются. Группа не завершается, пока есть
  retired-показы без подтверждения. Повторный Close безопасен.
- **Тесты:** `idle_without_file_releases_confirmed_show_but_not_arbitrary_idle`,
  `overlapping_a_b_close_waits_for_each_confirmation_in_any_order`,
  `cancelled_queued_b_and_late_a_release_complete_group_close`,
  `rejected_open_b_keeps_retired_a_and_close_retries_after_partial_failure`,
  `last_local_participant_ending_finishes_group`, Agent-тесты
  `release_of_a_while_b_is_current_is_delivered_separately`,
  `cancelled_queued_b_is_confirmed_while_a_is_still_current`,
  `rejected_open_b_gets_failed_status_without_replacing_current_a`,
  `repeated_close_after_finished_show_returns_idle_without_resources`.
- **Ограничение:** сценарий A Shown → Open B → Close с настоящим PowerPoint и
  независимыми окнами остаётся аппаратным; канал подтверждений проверен
  детерминированно.

### FIX03 — независимость локального воспроизведения

- **Подтверждение:** `App::act()` перехватывал Next/Prev/GoTo/Close при любой
  активной группе, даже если локально показывался посторонний PDF/видео/PPTX.
- **Исправление:** введён `fleet_group_takes_input()`: команда группы выполняется,
  только если локальный показ доказанно принадлежит группе по generation и
  материалу, либо локального показа нет. Независимый локальный материал управляется
  локально. Group-кнопки навигации отделены от локальных. `fleet_close_presentations`
  и старт новой группы не закрывают посторонний локальный показ. Замена локального
  участника независимым материалом удаляет его из группы без закрытия нового.
- **Тесты:** `stage51_independent_local_pdf_is_not_captured_by_remote_group`,
  `stage51_independent_local_video_is_not_captured_by_remote_group`,
  `stage51_independent_local_powerpoint_is_not_captured_by_remote_group`,
  `stage51_group_close_does_not_close_independent_local_show`,
  `stage51_local_close_does_not_close_remote_group`,
  `stage51_replaced_local_member_becomes_independent_show`,
  `stage51_plain_local_mode_without_fleet_still_navigates`.
- **Ограничение:** одновременный локальный и удалённый показ на физических
  компьютерах не проверялся; двойной клик/Drag & Drop и локальные анимации
  покрыты прежними тестами.

### FIX04 — надёжная навигация локального участника

- **Подтверждение:** локальный участник использовал обычный `Host::goto()`;
  `Show.page == 0` мог выдаваться за подтверждённый слайд 1.
- **Исправление:** локальный переход идёт через `Host::goto_checked(gen, operation,
  slide)`, `GotoCompleted` привязан к поколению и операции. Controller держит один
  COM-переход, сохраняет последнюю цель до `Shown`/подтверждения, не освобождает
  операцию по тайм-ауту. Фактическая позиция берётся из COM `Pos`; без неё позиция
  Unknown. Переход старого поколения не применяется к новому материалу.
- **Тесты:** `local_checked_transition_is_deferred_until_shown_and_stale_result_is_ignored`,
  `local_timeout_does_not_release_inflight_com_operation`,
  `mixed_group_routes_remote_command_and_local_checked_target_together`,
  `stage51_local_position_requires_com_and_does_not_trust_show_page_zero`,
  `stage51_local_goto_uses_checked_operation_and_waits_for_actual_position`.
- **Ограничение:** настоящий COM `GotoCompleted` и `SlideIndex` проверяются
  аппаратно; в тестах Host не открывает PowerPoint.

### FIX05 — согласование после reconnect

- **Подтверждение:** координатор мог принять статус прежней сессии; остановка
  Fleet-сервера не помечала участников Offline; начальный Idle перезапущенного
  Agent не согласовывался.
- **Исправление:** сессия участника обновляется только по авторизованному
  подключению/Heartbeat из реестра; запоздавшие статусы другой сессии отбрасываются.
  Down/ServerStopped помечает участников Offline, сохраняя сведения о возможных
  ресурсах. Начальный Idle завершает прежний показ, но retired-записи не удаляются
  без подтверждения `show_id`; закрытие прежнего показа адресуется в новую сессию.
  Автоматический Open/GoTo после reconnect не выполняется. Команды старой сессии не
  отправляются.
- **Тесты:** `authorized_session_filters_late_status_and_accepts_current_reconnect`,
  `offline_close_then_reconnect_accepts_idle_without_file`,
  `restarted_agent_initial_idle_reconciles_without_auto_open`,
  `same_show_after_reconnect_requires_manual_sync_for_different_position`,
  `reconnect_with_other_show_does_not_replace_old_show_or_send_to_old_session`,
  `server_stop_marks_sessions_offline_and_preserves_possible_resources`,
  `agent_restart_idle_does_not_erase_retired_possibly_live_show`.
- **Ограничение:** реальный обрыв сети и независимая Windows-сессия — SKIP до
  физических испытаний; полное восстановление желаемого состояния не входит в 5.1.

### FIX06 — Home, End и безопасная адресация

- **Подтверждение:** End передавал `usize::MAX`, а `page as u32 + 1`
  переполнялся.
- **Исправление:** End обрабатывается отдельно через известное `total_slides`
  группы; при неизвестном количестве показывается явное сообщение. Номер
  проверяется через `u32::try_from`/`checked_add`; нулевой слайд не адресуется.
  Вне группы Home/End сохраняют прежнее локальное поведение.
- **Тесты:** `stage51_group_home_end_unknown_total_and_range_are_safe`,
  `stage51_local_home_end_outside_group_keep_previous_behavior`,
  `ui_remote_only_group_supports_next_prev_goto_and_typed_navigation`.
- **Ограничение:** реальные Home/End добавлены в PowerPoint-сценарий, но новый
  физический прогон 5.1 не выполнялся.

### 2/10 Agent

Детерминированные тесты проверяют fan-out на 10 участников, независимость ошибки
одного Agent и отправку только выбранному подмножеству
(`ten_agents_navigate_independently_and_one_failure_does_not_block_others`,
`subset_of_selected_agents_receives_fanout_only`). Простая регистрация 2/10
процессов не считается испытанием группового показа.

## Архитектура и закрытие REVIEW01–REVIEW06

- `ShowCoordinator` разделяет selected targets, active participants и retired shows.
  Выбор по AgentId не зависит от имени, активный состав не меняется от галочек, новый
  Agent сам не присоединяется. Локальный участник проверяется по Show generation и
  SHA-256 материала.
- Next/Prev/GoTo и клавиатура работают при удалённой группе без локального показа.
  Команда всегда абсолютная; Controller владеет целью, Agent сообщает фактическую
  позицию. Обычные локальные PDF/видео/изображения группа не перехватывает.
- Reconnect обновляет session только после совпадения AgentId, материала и show_id;
  фактический слайд восстанавливается, автоматический Open не выполняется.
- При ошибке замены B прежняя A остаётся в retired. Close сохраняет участников до
  подтверждения и адресуется как активной B, так и прежней A, включая сценарий
  A Shown → Open B → немедленный Close. Offline-показ не забывается, повтор разрешён.
- Agent имеет один desired и один in-flight переход. `GotoChecked` содержит COM
  generation и operation; завершение подтверждается `GotoCompleted`. Тайм-аут не
  отменяет COM и не разрешает параллельный вызов; stale результат игнорируется.
- COM читает `Slide.SlideIndex` в той же адресации, что `GotoSlide`.
  `CurrentShowPosition` сохранён только для прежней локальной логики анимаций.

REVIEW01 — удалённое управление без локального показа: **закрыто кодом и тестами**.
REVIEW02 — reconnect участника: **закрыто кодом и тестами**.
REVIEW03 — потеря A при ошибке B: **закрыто retired-состоянием и тестами**.
REVIEW04 — раннее забывание закрываемой группы: **закрыто подтверждениями и повтором**.
REVIEW05 — быстрые переходы/COM generations: **закрыто Host/AgentShow и тестами**.
REVIEW06 — идентичность локального участника: **закрыто generation + материалом**.

## Этап 5.1.1: финальная стабилизация FIX07–FIX10

### FIX07 — текущее состояние и освобождение старого show_id

- **Подтверждение:** `snapshot_presentation()` и GUI безусловно записывали любой
  `PresentationState`; запоздалый `Idle A` после `Shown B` заменял B в снимке и
  интерфейсе. Повторный `Close A` при активной B не подтверждался, если A уже
  отсутствовал.
- **Исправление:** введён `is_release_of_other_show()`: `Idle/Failed` другого
  show_id не заменяет подтверждённый текущий показ, но продолжает обрабатываться
  координатором для active/retired. Agent на `Close` отсутствующего A при активной
  B отправляет отдельный `Idle A` без `FileMeta` и не трогает B.
- **Тесты:** `snapshot_keeps_shown_b_when_late_idle_a_arrives`,
  `release_of_other_show_does_not_replace_current_b`,
  `close_of_absent_old_show_confirms_absence_without_closing_current_b`;
  сценарии Shown B → Idle A, Idle A → Shown B, Failed A при Shown B, повторный
  Close A, сохранение B в snapshot/GUI.
- **Ограничение:** реальный порядок доставки WSS/watch на физической сети не
  заменяется детерминированным тестом.

### FIX08 — подтверждение завершения локального COM

- **Подтверждение:** `show_control_tick()` освобождал `ppt.goto_in_flight` по
  совпадению позиции, а координатор очищал `inflight` в `on_local_position()`.
  Позиция и завершение `GotoChecked` смешивались.
- **Исправление:** физический COM in-flight освобождается только `GotoCompleted`
  (или подтверждённым `Closed`/закрытием поколения). Новая цель ждёт завершения
  предыдущего вызова; тайм-аут только помечает ошибку. `Pos` до `GotoCompleted`
  не выдаётся за завершение, `GotoCompleted` до `Pos` не выдаётся за нужную
  позицию. Завершение старой операции не завершает более новую цель.
- **Тесты:** `local_pos_before_goto_completion_does_not_release_com_operation`,
  `local_goto_completion_before_pos_waits_for_actual_position`,
  `local_seven_eight_seven_waits_for_busy_com_before_override`,
  `local_timeout_keeps_operation_until_late_goto_completion`,
  обновлённые `local_timeout_does_not_release_inflight_com_operation` и
  `local_checked_transition_is_deferred_until_shown_and_stale_result_is_ignored`.
- **Ограничение:** настоящий COM `GotoCompleted` проверяется аппаратно; тестовый
  Host не открывает PowerPoint.

### FIX09 — подтверждение закрытия локального поколения

- **Подтверждение:** `close_show()`/tick могли считать отсутствие текущего
  поколения или смену `current_generation` доказательством закрытия; retired
  локальный A удалялся при получении позиции нового B. При замене независимым
  материалом учёт A терялся.
- **Исправление:** освобождение конкретного поколения подтверждается `Closed`
  либо `CloseFailed` с повтором; `open_gen`/`close_confirmed` заменены на
  множества открытых и подтверждённо закрытых поколений в Controller. Общий
  `release_confirmed` моста стал поколением `released_gen`: закрытие A больше не
  подтверждает B для ShutdownBarrier. `Host::close_generation(gen)` адресует
  повтор именно A и не закрывает текущий B; Close отсутствующего поколения
  подтверждает только его отсутствие. Общая ошибка COM (`PptEvent::Error`) не
  считается доказательством освобождения. При замене A на B до `Closed` A
  сохраняется в retired, B не закрывается. Позиция нового показа retired не
  снимает. Мост отправляет `Closed` прежнего поколения и при автоматическом
  закрытии документа во время `Req::Open`.
- **Тесты:** `local_replacement_keeps_retired_a_until_closed_and_position_does_not_clear_it`,
  `stage511_local_close_keeps_retired_a_until_closed_and_does_not_touch_b`,
  `stage511_local_close_retry_target_is_the_unconfirmed_generation`,
  `host_close_retry_after_failed_keeps_generation_and_posts_again`,
  `host_close_generation_addresses_old_show_without_changing_current_b`,
  `end_guard_does_not_accept_release_of_previous_generation_for_new_show`,
  `shutdown_barrier_needs_release_of_the_same_generation`,
  `stage512_com_error_does_not_confirm_document_release`,
  `stage512_new_generation_open_does_not_confirm_previous_document`.
- **Ограничение:** поздний реальный `Closed`, `CloseFailed` и замена A→B под
  настоящим PowerPoint остаются в аппаратной приёмке.

### FIX10 — достоверная индикация синхронизации

- **Подтверждение:** `Participant::state()` показывал `Synchronized` при совпадении
  позиции без проверки фазы, подтверждения и ошибок.
- **Исправление:** `Synchronized` возможен только для подтверждённого `Shown` без
  pending/inflight и ошибок. `Preparing/Starting/Closing` — `Pending`, `Idle/Failed`
  — `Unknown`, ошибка перехода — `OutOfSync`. Потеря клавиатурного фокуса
  (`PptFocus`) не входит в расчёт синхронизации слайдов.
- **Тесты:** `sync_state_is_only_for_confirmed_shown_slide` (Failed, Preparing,
  Closing, Idle, Offline, Unknown, ошибка и корректный Shown).
- **Ограничение:** визуальная индикация на реальном многооконном стенде не
  перепроверялась в этом сеансе.

## Автоматический контур

База до этапа 5: 853 passed, 29 ignored. Первый прогон унаследованного WIP запустил
896 тестов, но был остановлен лимитом 300 с до итоговой строки; видимых FAIL не
было, успешной базой он не считается. Последующие полные прогоны завершились.

Текущий полный результат этапа 5.1.1: **931 passed, 0 failed, 29 ignored**. Отдельно:
**Fleet 217 passed**, **Vinteo 140 passed**. `cargo check --all-targets` и
`cargo clippy --all-targets` завершились без ошибок (существующие предупреждения
сохраняются), `scan_ui_symbols.py` и `git diff --check` — PASS. Подкоманда
`cargo audit` в окружении не установлена; аудит не выполнен и не считается PASS.

Во время финальных прогонов наблюдалась нестабильность существующих сетевых тестов:
`stale_queued_open_from_previous_session_is_not_executed_after_reconnect` один раз
не дождался reconnect за 8 с под нагрузкой полного прогона, а
`vinteo::tests::concurrent_updates_do_not_lose_changes` один раз столкнулся с
блокировкой файла настроек. Отдельные `cargo test fleet`, `cargo test vinteo` и
последующий полный `cargo test` прошли. Тесты не игнорировались и не объявляются
стабильными без оговорки; это известный тестовый тайминг/файловый конфликт, не
продуктовый FAIL 5.1.1.

Дополнительно проверяются: массовый/индивидуальный выбор и подмножество, неизменность
активной группы, Next/Prev/GoTo/Home/End, пропущенный переход, ручная синхронизация,
локальное листание, быстрые команды, stale operation/show/session/generation, Starting,
Close, A→B→Close, reconnect, локальный+удалённый участники, 10 участников,
независимость ошибки одного Agent, Idle без FileMeta, перекрывающиеся A/B и
проверяемый локальный `GotoChecked`. Fleet Lab и сетевые тесты с `AgentHandle` не
выдаются за реальный PowerPoint.

## Fleet Lab

Выполнено на Release EXE:

```powershell
scripts/test_fleet_lab.ps1 -Agents 2 -Port 15941
scripts/test_fleet_lab.ps1 -Agents 10 -Port 15942
```

Результат: **2 PASS, 0 FAIL**. Два и десять реальных Agent-процессов зарегистрировались
с уникальными AgentId; Controller завершил только своих дочерних Agent. Детерминированный
тест координатора отдельно проверяет fan-out десяти участников и ошибку одного из них.
Это не испытание двух или десяти настоящих PowerPoint.

## Реальный PowerPoint

Команда:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test_fleet_stage5.ps1
```

Один настоящий Agent и один Microsoft PowerPoint, две различимые PPTX. Позиция и
количество слайдов подтверждались через COM, документы — через `Presentations`,
содержимое кэша — через SHA-256. Итог завершённого сценария этапа 5: **21 PASS,
0 FAIL, 10 SKIP**.

Для 5.1 сценарий дополнен проверками Home/End и быстрых переходов. На Release EXE
5.1.1 30.11.2026 выполнены две реальные попытки с одним Agent и настоящим
PowerPoint. Вторая попытка прошла **26 PASS, 0 подтверждённых продуктовых FAIL** до
шага закрытия группы:

1. Agent online, материалы готовы, Agent выбран.
2. Open A → фактический Shown и документ A.
3. Локальная стрелка Right меняет фактический слайд на 2.
4. COM подтверждает количество слайдов 3.
5. Рассинхронизация от локального листания зафиксирована.
6. Ручная синхронизация возвращает слайд 1.
7. Next → COM слайд 2.
8. Prev → COM слайд 1.
9. GoTo 3 → COM слайд 3.
10. GoTo 4 отклонён, позиция осталась 3.
11. GoTo 1 → COM слайд 1.
12. Быстрая серия 2/3/1/2 завершилась на 2.
13. End → COM слайд 3.
14. Home → COM слайд 1.

После этого UI-автоматизация не попала по кнопке «Закрыть группу» (fallback-
координаты окна), и сценарий остановлен по решению пользователя. В первой попытке
также был единичный промах по Prev; при повторе Prev прошёл. Это ограничение
тестового UI-скрипта/координат, а не подтверждённая ошибка продукта. Закрытие,
замены A→B→A, CloseFailed/повтор, поздний Closed A и пять циклов в этом прогоне
не проверены и остаются SKIP до следующей аппаратной приёмки. Результат 21/0/10
относится к предыдущему сценарию этапа 5 и не переписывается как результат 5.1.1.

### PASS

1. Agent online, обе презентации готовы, все Agent явно выбраны одной галочкой.
2. Open A → фактический Shown и документ A.
3. Локальное листание Agent меняет фактическую позицию.
4. Фактическое количество слайдов через COM = 3.
5. Локальная рассинхронизация сохранена в кадре интерфейса.
6. Ручная синхронизация возвращает целевой слайд 1.
7. Next выполняет абсолютный GoToSlide(2).
8. Prev выполняет абсолютный GoToSlide(1).
9. GoTo достигает последнего слайда.
10. Недопустимый номер не меняет фактическую позицию.
11. GoTo достигает первого слайда.
12. Быстрая серия завершается последним запрошенным слайдом.
13. Удалённое закрытие A → Idle, документ освобождён.
14. Повторный Open A в той же сессии.
15. Замена A на B с освобождением A до Shown B.
16. Замена B обратно на A.
17. Повторный Close после Idle безопасен.
18. Пять последовательных Open/Close без накопления документов.
19. SHA-256 A/B в кэше совпадает с исходниками после закрытий.
20. Закрытие Agent при Shown приводит Controller к Offline.
21. Лишних процессов PowerPoint после сценариев нет.

### SKIP

1–2. Close сразу после Open и Close после COM start в этом прогоне достигли Shown
раньше Close; обычное закрытие прошло, отмена запуска реально не подтверждена.
3–4. Запрет/разрешение очистки кэша через отдельные UI-кнопки требует ручного клика.
5. Реальный обрыв сети и reconnect без повторного Open требует независимой сессии.
6. Перезапуск Controller с независимым Agent: Lab имеет общий Job Object.
7. Agent → Controller при активном показе: нужна независимая Windows-сессия.
8. Два и более физических Agent/PowerPoint.
9. Очистка кэша через реальные UI-кнопки (unit-тесты не заменяют клик).
10. Многомониторное размещение.

Реальный совместный локальный Controller + удалённый Agent в этом сценарии не
проверялся: локальный компьютер не выбирался. Он покрыт производственными тестами,
но реальное совместное испытание также остаётся SKIP. Начальные попытки остановились
на UI Automation/PowerShell 5.1; после исправления тестовых fallback-координат и
ASCII-кодирования UI-строк завершённый результат получен выше. Они не считаются
продуктовыми FAIL PowerPoint.

Снимки:

Новых снимков интерфейса 5.1 в этом сеансе нет: приложение с графическим окном не
запускалось. В архив ревью включены снимки этапа 5, они показывают прежнюю
компоновку «Целей показа»; изменения 5.1 (название вместо group_id, прокрутка
списка, отдельные групповые кнопки) проверены сборкой и тестами, но не снимком.

- `docs/screenshots/stage5_targets_expanded.png` — выбор локального/всех Agent.
- `docs/screenshots/stage5_controller_targets.png` — явно выбранный Agent.
- `docs/screenshots/stage5_controller_desynchronized.png` — `2/3`, рассинхронизация
  при цели `1/3`, агрегат `0 из 1`.
- `docs/screenshots/stage5_controller_synchronized.png` — `2/3`, синхронизирован,
  агрегат `1 из 1`.

## Ограничения

- Синхронизируется номер `SlideIndex`, не шаги анимации, триггеры, переходы или кадры.
  Полностью локальный показ вне группы сохраняет прежние анимации.
- Скрытые слайды и пользовательские показы адресуются по индексу документа; их
  расширенная реальная COM-приёмка не проведена.
- После reconnect доступна ручная, не автоматическая синхронизация; полное
  восстановление желаемого состояния — этап 7.
- Удалённые PDF/изображения/видео/аудио, независимые группы и автоматический Open
  после reconnect не входят в этап 5.
- Физические планшеты, несколько независимых PowerPoint, совместный локальный и
  удалённый показ, фокус/моргание и мониторы остаются на аппаратной приёмке.
- Максимальное количество физических планшетов не заявляется.

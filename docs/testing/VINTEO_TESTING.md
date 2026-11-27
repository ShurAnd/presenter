# Тестирование интеграции Vinteo

Версия документа: 27.11.2026. Ветка `v3.0`, релиз 3.1.0.

**Статус: протокол ГТ2-1080/2.9.7.1 реализован по HAR, на физическом кодеке эта
сборка не проверялась.** Автоматические тесты проверяют клиент на локальном
HTTP-сервере (полная последовательность входа, вызова, состояния и завершения,
синтетическая cookie) и исполнитель с Mock-кодеком. `hardware_tested == false` —
реальный вызов, завершение и восстановление сессии требуют испытания на
оборудовании.

## Состав автоматических тестов

`src/vinteo/tests.rs` — тесты с настоящим исполнителем (`worker::run`, свой поток),
настоящими каналами и настоящим `App::poll_vinteo`/`act_vinteo`. Кодек — Mock
(`src/vinteo/mock.rs`, только `cfg(test)`). `src/vinteo/client.rs` содержит
локальные сетевые тесты HTTP-клиента на `127.0.0.1` (без интернета).
Пользовательские настройки не читаются: сохранение — во временные каталоги.

Все 22 теста этапа 1 сохранены. Их ожидания уточнены только там, где изменилась
модель: `pending: bool` заменён состоянием `PendingOp`, у события вызова появилась
свежесть `Freshness`, у запросов — номер операции. Прежнее ожидание «одного bool
достаточно» было неверным по результатам ревью (VK-03).

### Конфигурация, секреты, адрес (5)

| Тест | Что проверяет |
|---|---|
| `disabled_by_default_and_no_worker_without_network` | интеграция выключена по умолчанию; при выключенной — исполнителя нет |
| `settings_roundtrip_and_favorites` | сохранение/чтение и повреждённый файл → значения по умолчанию |
| `settings_file_keeps_password_only_encrypted` | пароля нет в JSON открытым текстом; DPAPI-blob расшифровывается |
| `config_debug_masks_secret` | `Debug` не выдаёт секрет |
| `base_url_validation` | только http/https; `ws://`, `ftp://`, учётные данные в URL отклоняются |

### Опрос и backoff (6)

| Тест | Что проверяет |
|---|---|
| `backoff_grows_for_each_stage_and_is_capped` | рост задержки по любому этапу, предел 6×, границы срока подтверждения |
| `worker_healthy_poll_uses_configured_interval` | успешный опрос идёт с настроенным интервалом |
| `worker_network_errors_increase_delay` | сетевые ошибки уменьшают частоту запросов |
| `worker_state_errors_increase_delay_even_when_probe_ok` | ошибки `call_state` при успешном probe тоже включают backoff |
| `worker_recovers_normal_interval_after_errors` | после восстановления интервал возвращается к обычному |
| `repeated_check_does_not_flood_requests` | частые «Проверить» не создают поток запросов |

### Пароль (5)

| Тест | Что проверяет |
|---|---|
| `password_without_saving_is_used_in_session_only` | пароль работает в сеансе, но не пишется на диск; авторизация проходит |
| `saved_password_works_after_restart_and_never_in_json` | сохранённый пароль расшифровывается после «перезапуска», в JSON только blob |
| `changing_codec_does_not_pass_old_password_to_new_device` | при смене адреса без нового пароля старый не передаётся |
| `explicit_delete_clears_saved_and_session_password` | удаление чистит blob и временный пароль |
| `corrupted_dpapi_blob_is_reported_and_not_destroyed` | ошибка DPAPI видна оператору, blob не уничтожается |

### Исполнитель и Mock-кодек (15)

| Тест | Что проверяет |
|---|---|
| `worker_connects_and_sees_idle` | подключение и подтверждённое «нет вызова» только после опроса |
| `app_keeps_last_confirmed_call_when_codec_disappears` | потеря кодека во время разговора: состояние сохраняется, помечено устаревшим, HangUp не шлётся |
| `worker_authenticates_and_recovers_expired_session` | вход, истечение сессии, повторный вход, состояние снова свежее |
| `worker_bad_password_is_reported_not_retried` | неверный пароль — ошибка, без повторов |
| `worker_auth_network_error_backs_off` | сетевые ошибки входа не вызывают шквал попыток |
| `worker_dial_accepted_then_confirmed_connected` | принятая команда ≠ соединение; `Connected` только от опроса |
| `worker_dial_timeout_is_never_resent` | тайм-аут вызова не повторяется |
| `accepted_dial_with_timeout_is_confirmed_by_state` | команда принята, но ответ потерян — подтверждение состоянием |
| `worker_dial_refused_shows_failed_with_reason` | отказ абонента — `Failed` с причиной |
| `worker_dial_blocked_when_call_is_active` | существующий вызов не прерывается |
| `worker_rejects_conflicting_direct_commands` | конфликтующая команда в обход GUI отклоняется исполнителем |
| `worker_hangup_confirmed_as_idle` | завершение подтверждается опросом, не `Failed` |
| `hanging_up_with_timeout_is_never_resent` | неоднозначное завершение не повторяется |
| `worker_detects_external_call_and_external_hangup` | внешний вызов и завершение обнаруживаются |
| `worker_stop_never_hangs_up_the_call` | остановка не завершает разговор |

### Отмена (4)

| Тест | Что проверяет |
|---|---|
| `stop_with_full_queue_completes` | остановка при заполненной очереди не ждёт её разбора |
| `stop_during_slow_probe_prevents_new_requests` | после отмены нет новых запросов |
| `stop_before_dial_prevents_call` | отмена после сверки, но до dial, не отправляет вызов |
| `stopped_handle_rejects_new_commands` | остановленная ручка отклоняет команды |

### Интеграция с App (6)

| Тест | Что проверяет |
|---|---|
| `app_vinteo_commands_do_not_touch_show_state` | команды ВКС не трогают `session.dirty` и сервер показа |
| `app_blocks_call_when_state_unknown_and_double_press` | вызов при неизвестном состоянии и двойное нажатие блокированы |
| `app_ignores_events_of_stale_generation` | события старого поколения отбрасываются |
| `app_vinteo_sync_stops_worker_when_window_becomes_server` | смена роли останавливает/запускает исполнителя, разговор не трогается |
| `app_vinteo_tab_disables_show_hotkeys` | ввод на вкладке ВКС не управляет показом |
| `app_vinteo_form_apply_roundtrip_and_bad_url` | «Применить»: нормализация, шифрование, стирание открытого пароля; плохой адрес не применяется |

### Управляющая операция (6)

| Тест | Что проверяет |
|---|---|
| `check_done_does_not_clear_call_or_hangup_lock` | Check не снимает блокировку |
| `dial_http_accept_still_waits_for_codec_confirmation` | HTTP-ответ не разрешает повторный вызов; подтверждает состояние |
| `intermediate_idle_does_not_unlock_awaiting_dial` | промежуточный Idle не разрешает вызов; по сроку — сверка |
| `late_command_done_of_previous_operation_is_ignored` | запоздалое событие прежней операции игнорируется |
| `state_error_after_successful_command_keeps_waiting` | ошибка первого опроса после команды не подтверждает её |
| `hangup_timeout_requires_reconcile_before_new_commands` | неоднозначное завершение блокирует команды до сверки |

### Актуальность состояния (9)

| Тест | Что проверяет |
|---|---|
| `probe_error_marks_call_state_stale` | потеря связи помечает состояние устаревшим |
| `call_state_error_marks_stale_even_when_probe_ok` | успешный probe не оживляет состояние |
| `auth_expired_marks_call_state_stale` | истечение авторизации делает состояние устаревшим |
| `recovery_with_same_state_marks_data_fresh` | восстановление снимает устаревание при том же состоянии |
| `stale_state_blocks_dial_and_hangup` | устаревшее состояние запрещает команды |
| `external_hangup_while_offline_is_seen_after_recovery` | внешнее завершение видно после восстановления |
| `stale_timer_is_not_shown_as_current_duration` | старый таймер не выдаётся за текущую длительность |
| `huge_started_duration_does_not_panic` | некорректно большая длительность не паникует |
| `device_change_resets_freshness_and_timer` | смена устройства/остановка сбрасывает свежесть и состояние операции |

### Доступность действий (2)

| Тест | Что проверяет |
|---|---|
| `availability_matrix_is_shared_by_gui_and_actions` | матрица Availability/Auth/Call/Freshness/Pending; `act_vinteo` подчиняется тем же правилам |
| `check_rejected_too_often` | повторная проверка сразу не отправляется |

### Настройки нескольких экземпляров (4)

| Тест | Что проверяет |
|---|---|
| `two_instances_merge_different_fields` | избранное и пароль двух копий не затирают друг друга |
| `concurrent_updates_do_not_lose_changes` | 20 параллельных изменений сохранены все |
| `favorites_change_keeps_password_and_vice_versa` | правка/удаление избранного не трогает пароль; правка по адресу без дубликата |
| `enable_toggle_does_not_revert_other_instance_address` | включение не откатывает новый адрес |

### Ошибки применения (3)

| Тест | Что проверяет |
|---|---|
| `invalid_timeout_names_the_field_and_keeps_config` | имя поля в ошибке, конфигурация не изменена |
| `invalid_poll_interval_is_reported` | неверный интервал не игнорируется молча |
| `save_error_keeps_working_config_and_shows_no_false_success` | ошибка записи видна, прежняя конфигурация и пароль сохранены, ложного успеха нет |

### HTTP-клиент (6, локальный сервер)

| Тест | Что проверяет |
|---|---|
| `probe_401_and_403_mean_reachable_not_authenticated` | 401/403 = доступность веб-сервера |
| `body_over_limit_is_an_explicit_error` | превышение 64 КБ — явная ошибка |
| `redirect_policy_is_same_origin_only` | другой порт/хост и HTTPS→HTTP запрещены; лимит переходов |
| `url_with_credentials_is_rejected_without_echo` | логин/пароль в URL отклоняются, ошибка не повторяет секрет |
| `error_text_urls_are_scrubbed` | URL с параметрами вычищается, TLS отличается от сети |
| `redirect_inside_same_origin_is_followed` | перенаправление внутри origin работает |

### Протокол Vinteo ГТ2-1080 (этап 3, 14 тестов)

| Тест | Что проверяет |
|---|---|
| `wire::tests::csrf_is_extracted_from_meta_and_input_in_any_order` | CSRF из meta/input, порядок атрибутов, мусор отклоняется |
| `wire::tests::login_error_is_parsed_regardless_of_content_type` | JSON входа, поле error |
| `wire::tests::params_accept_numbers_and_strings` | параметры кодека, строки и числа |
| `wire::tests::terminal_is_empty_array_or_object` | terminal массив/объект, дробная длительность, входящий вызов |
| `http_tests::full_protocol_sequence_with_real_http_client` | полный цикл: вход с CSRF, cookie, /main, params, Idle, call, 2 промежуточных Idle, участник, Connected, disconnect, Idle |
| `http_tests::login_form_is_encoded_and_bad_password_is_reported_without_body` | кодирование формы, ошибка входа без текста ответа |
| `http_tests::session_expiry_requires_reauth_and_does_not_repeat_call` | истечение сессии, повторный вход, отсутствие повторного POST |
| `http_tests::corrupt_call_response_is_ambiguous_not_failure` | повреждённый ответ команды — неоднозначность |
| `http_tests::every_coded_call_error_is_reported` | все коды ошибок вызова и неизвестный код |
| `http_tests::disconnect_never_falls_back_to_all_participants` | запрет `participants[]=all` |
| `http_tests::multi_participant_state_has_no_sole_participant` | конференция: участник не выбирается произвольно |
| `tests::worker_rejects_hangup_when_participant_changed` | смена участника перед завершением |
| `tests::successful_poll_updates_time_even_without_state_change` | время успешного опроса обновляется без изменения состояния |
| `tests::external_address_change_stops_worker_and_drops_session_password` | смена адреса другой копией, пароль не переносится |

### Прочее (1)

| Тест | Что проверяет |
|---|---|
| `poll_vinteo_caps_events_per_frame` | очередь событий GUI обрабатывается порциями |

## Результаты прогона

Заполняется фактическим выводом команд (см. ниже); незапущенные проверки не
считаются пройденными.

```powershell
cargo check --all-targets
cargo test vinteo
cargo test
cargo clippy --all-targets
python scripts/scan_ui_symbols.py
powershell -ExecutionPolicy Bypass -File scripts/build_release.ps1
```

- `cargo test vinteo` — **139 passed, 0 failed** (включая сетевые тесты протокола,
  отмены и независимых origin, unit-тесты разбора).
- `cargo test` — **542 passed, 0 failed, 29 ignored**; после этапов 2/3/3.1/4 —
  477 / 492 / 500 / 519.
- Этап 4 добавил 19 тестов ручного подключения: запуск без Worker и запросов,
  Connect/Disconnect, отмена подключения, отсутствие HangUp, потеря сети и
  восстановление, вкладки и WebSocket, разовая проверка, избранное, смена адреса,
  отсутствие повторной команды при перезапуске, реальный HttpApi с неверным
  паролем, обязательные поля участника и обрыв ответа после команды.
- `cargo check --all-targets` — без ошибок и предупреждений.
- `python scripts/scan_ui_symbols.py` — `OK`, подозрительных символов нет.
- `cargo clippy --all-targets` — без ошибок; в `src/vinteo/` новых предупреждений нет
  (остаются исторические в других модулях).
- `scripts/build_release.ps1` — результат в `PROJECT.md` и итоговом отчёте этапа 2.

## Ручные проверки (GUI)

Требуется два ПК и кодек в тестовой сети; интеграция включается в «Настройках».
До подтверждения протокола реальные вызовы недоступны. Проверки 1–4 можно делать
с локальным тестовым HTTP-сервером.

1. Вкладка «ВКС» в меню; светлая и тёмная темы; окно 900×620 и 1000×700.
2. При выключенной интеграции — понятное сообщение и переход в настройки.
3. «Проверить подключение»: доступный адрес — зелёный индикатор и время;
   недоступный — красный и причина; частые нажатия не создают поток запросов.
4. Ввод адреса, логина, пароля: цифры не листают слайды, Enter не открывает
   презентацию, пробел не управляет видео.
5. Пароль без сохранения: вызов (после реализации протокола) работает в сеансе;
   после перезапуска требуется ввод; в `vinteo_settings.json` пароля нет.
6. Потеря связи во время разговора: «Текущее состояние неизвестно», последнее
   подтверждённое состояние и время данных; кнопки вызова/завершения недоступны;
   после восстановления — снова актуально.
7. Смена адреса кодека не отправляет старый пароль новому устройству.
8. Одновременный показ презентации и вызов по ВКС (после протокола).

## Проверки, требующие подтверждённого протокола

Исходящий вызов, завершение, длительность, внешний вызов, отказ абонента,
входящий вызов, перезапуск кодека, истечение сессии за ночь, два оператора
(ПК2 и панель кодека) одновременно.

## Порядок исследования веб-интерфейса Vinteo

Цель — подтвердить реальный протокол и заполнить `HttpApi` (`src/vinteo/client.rs`;
контракт — `src/vinteo/protocol.rs`). Только во время согласованной тестовой сессии;
не прерывать действующую конференцию; не перебирать пароли и недокументированные
команды.

1. **Модель и прошивка**: зафиксировать.
2. **Документация**: официальный API, применимость к модели/прошивке.
3. **Chrome DevTools → Network**: механизм входа (Basic? cookie? JWT? CSRF?),
   долгие опросы/WebSocket, поведение при истечении сессии.
4. **HAR-записи** (обезличенные, без паролей/cookies/токенов):
   `har_login.json`, `har_state.json`, `har_dial.json`, `har_hangup.json`,
   `har_refuse.json`, `har_incoming.json`, `har_error.json`. Не коммитить исходный
   HAR; для WebSocket — обезличенные сообщения.
5. **JavaScript веб-интерфейса**: адреса, методы, тела, различает ли интерфейс
   Dialing и Ringing.
6. Записать подтверждённые команды в `docs/design/VINTEO_INTEGRATION.md` и
   перенести обезличенные ответы в тесты.

После заполнения адаптера — чек-лист на физическом кодеке: вызов, завершение,
отказ, входящий, внешний конец, перезапуск во время разговора, истечение сессии
за ночь, два оператора одновременно.

## Известные ограничения

- Управление вызовами не подтверждено: доступность проверяется, вызовы — нет.
- «Проверить подключение» не авторизуется: механизм входа кодека неизвестен.
- Одновременно различается состояние одного вызова; несколько параллельных
  вызовов кодека не различаются.
- Входящий вызов есть в модели и Mock, на физическом кодеке не определяется;
  принять/отклонить с ПК2 нельзя.
- Блокирующий HTTP-запрос нельзя прервать локально; отмена запрещает следующие
  запросы, но не отменяет уже принятую кодеком команду.

# Этап 5.2.3: финальная стабилизация режима оператора

Дата: 30.11.2026. Ветка `v3.2`, версия приложения 3.2.0, Fleet Protocol 4,
формат `.fleet` 2. Исходный HEAD — `1d692f1b643eea4d8f99479b667b4048f334c20b`
(рабочая копия перед началом была чистой). Этап 6 не начинался.

## 1. Окружение нового компьютера

| Параметр | Значение |
|---|---|
| ОС | Windows 10 (PowerShell 5.1.19041.6456) |
| Экран | 1920×1080, масштабирование Windows **100 %** (DPI 96) |
| PowerPoint | Microsoft PowerPoint 16, COM-открытие без окна проверено |
| Rust / Cargo | 1.98.1 |
| Python | 3.15.2 |
| Ветка / HEAD | `v3.2` / `1d692f1b…` |
| Рабочая копия до начала | чистая (два старых журнала stage4 убраны в Temp) |

Ограничение: масштабирование 125 % и 150 % на этом компьютере не
переключалось (системные настройки не менялись). Компактная компоновка
проверена окном 1366×768 при 100 % и детерминированными тестами
`operator_layout` для 900×500, 1177×648, 1280×720, 1366×768 и 1920×1080.

## 2. Автоматические проверки

| Проверка | Результат |
|---|---|
| Исходная база `cargo test` | 1016 passed, **1 failed**, 37 ignored |
| Причина базового FAIL | известный нестабильный `stale_queued_open_from_previous_session_is_not_executed_after_reconnect` (timeout); в финальном прогоне прошёл |
| `cargo test` после изменений | **1044 passed, 0 failed, 37 ignored** |
| `cargo check --all-targets` | PASS |
| `cargo clippy --all-targets` | PASS; 18 предупреждений bin + 50 test (18 дублей), новых в изменённых файлах нет |
| `python scripts/scan_ui_symbols.py` | OK |
| `git diff --check` | PASS |
| `cargo audit` | 0 уязвимостей; 8 допустимых предупреждений (unmaintained/yanked), журнал в артефактах |
| `scripts/build_release.ps1` | PASS (см. раздел 8) |
| Native PowerPoint | 8 существующих тестов — PASS (5.2.1/5.2.2), новых native-тестов не требовалось |
| Fleet Lab 2 / 10 Agent | см. раздел 7 |

Добавлено 27 детерминированных тестов относительно базы 1017, включая
UI/OPERATOR-FIX, безопасные снимки и завершение COM-моста. Ignored не
увеличивались.

## 3. UI-FIX01–FIX07

| Пункт | Что сделано | Доказательство |
|---|---|---|
| UI-FIX01 адаптивная компоновка | `operator_layout(size)` считает по `viewport.inner_rect`; сначала резервируются шапка, лента и навигация; текущий слайд получает основную площадь, следующий ограничен 30 % и шириной правой панели; пропорции сохраняются `fit_rect` | `compact_layout_current_slide_dominates_next` (900×500…1920×1080, 4:3/16:9); скриншоты 1366×768 и 1782×1011 |
| UI-FIX02 компактная шапка | две строки; материал + номер, контрастный таймер, агрегат синхронизации, кнопки; Group ID и служебный текст перенесены в «Диагностику»; чёрная линия разделителя убрана | скриншоты light/dark; `technical_sync_message_is_not_a_visible_error` |
| UI-FIX03 таймер | текст `ui_ink()`/`ui_muted()` вместо `ui_live()`; семантика `Instant` не менялась | `timer_text_contrasts_with_header_in_both_themes` (контраст ≥ 4.5) |
| UI-FIX04 навигация | «Назад»/«Вперёд», первый/последний, номер + Enter, `>`; одна строка; недопустимый номер отклоняется координатором с пояснением; горячие клавиши подавлены при вводе | `invalid_goto_is_rejected_without_changing_target`, `hotkeys_*`, `navigation_goes_through_show_coordinator`; реальный 1366×768 |
| UI-FIX05 лента | высота 78–120 пт по доступной высоте; ячейка от 84 до 150; виртуализация, `set_thumbnail_range`, автоцентровка, ручная прокрутка, клик | `compact_layout_*`, `thumbnails_are_virtualized_*`, `long_thumbnail_strip_renders_only_visible_items`; 100-слайдовая лента |
| UI-FIX06 правая панель | следующий слайд закреплён вне `ScrollArea`; участники одной строкой, ошибки отдельной; регулируемая ширина 230–460; секции в общей прокрутке | скриншоты; `operator_participant_row` |
| UI-FIX07 состояния | один блок «Предпросмотр» с состояниями готов/готовится/отложен/недоступен/ошибка; одна кнопка «Повторить»; синхронизация акцентируется `INSERT` при рассинхронизации; фокус не смешан с синхронизацией | `preview_state_distinguishes_preparing_and_unavailable`, `stale_material_texture_is_not_shown_as_current`, реальный desync |

Дополнительно: `show_separator_line(false)` и `noninteractive.bg_stroke` в теме
убрали чёрную полосу; длинное имя материала обрезается, не ломая компоновку.

## 4. OPERATOR-FIX01–FIX03

### OPERATOR-FIX01 — безопасность снимков

- Уникальное имя: `.presentator-preview-<profile8>-<pid>-<nonce>-<request>-<tag>-<file>`
  рядом с исходником; два экземпляра и два профиля не пересекаются.
- Создание через `create_new`; публикация `hard_link` (атомарно не перезаписывает)
  или `rename` только после проверки отсутствия цели. Чужой файл и symlink не
  удаляются и не перезаписываются.
- Проверка исходника до/после копирования и SHA-256; отмена удаляет только свой
  `.part`.
- Очистка: только пути, которые этот процесс действительно создал (учёт
  `preview_created_snapshots`), только обычные файлы и только после
  подтверждённого освобождения COM; снимок, выбранный движком, не удаляется.
  Автоматическая очистка чужих снимков/`.part` по PID или возрасту удалена:
  на общем сетевом диске файл может принадлежать другому компьютеру. Ошибка
  worker не даёт права удалить существовавший файл.
- Результат: read-only/недоступный каталог и сетевой сбой дают понятную ошибку
  подготовки; удалённый показ продолжает работать.

Тесты: `snapshot_does_not_overwrite_existing_foreign_file`,
`canceled_snapshot_removes_only_its_part_file`,
`failed_snapshot_does_not_publish_and_keeps_source`,
`foreign_snapshot_and_part_are_never_removed_automatically`,
`snapshot_does_not_follow_or_delete_symlink`,
`snapshot_name_is_unique_per_profile_request_and_instance`,
`snapshot_namespaces_differ_for_two_profiles`,
`cleanup_never_removes_foreign_file_or_active_snapshot`,
`foreign_file_at_snapshot_path_survives_full_worker_path`.

### OPERATOR-FIX02 — изоляция поколений COM-моста

- `restart()` больше не позволяет новому мосту стартовать, пока старый поток не
  завершился. `Ok(())` — освобождение COM подтверждено; `Disconnected` —
  поток вышел без подтверждения и новый мост блокируется; `Timeout` —
  `pending_exit` + понятная ошибка «предпросмотр временно недоступен».
  Удалённая группа работает.
- `stop_async()` учитывает и текущий worker, и `pending_exit`; объединённое
  подтверждение отправляется только если **каждый** канал прислал `Ok(())`.
  Закрытие канала/отсутствие worker/restart сами по себе не являются успехом.
- У каждого моста свой `bridge_token`; запись `preview_released`,
  `release_confirmed`, `waiting`, `pid`, `pid_owned` разрешена только активному
  поколению (`bridge_owns_flags`). Поздний `PreviewClosed`/`Closed` старого
  моста не подтверждает новый.
- `ShutdownBarrier` не получает ложный успех от завершения потока/restart.

Тесты: `stale_bridge_cannot_change_new_bridge_flags`,
`new_bridge_is_blocked_while_previous_thread_is_alive`,
`restart_reason_keeps_preview_unavailable_until_acknowledged`,
`restart_exit_distinguishes_release_from_channel_close`,
`stop_async_includes_pending_exit_and_requires_ok`,
`stop_async_waits_for_worker_and_pending_confirmation`,
`unconfirmed_restart_keeps_new_bridge_blocked`,
`restart_does_not_confirm_preview_release_and_never_kills_foreign_process`,
native shutdown-тест 5.2.1.

### OPERATOR-FIX03 — достоверность изображений

- Текущая текстура принимается только при совпадении SHA-256 материала,
  номера целевого слайда и актуального ключа; иначе placeholder.
- Наличие следующего слайда определяется `target < total`, а не наличием
  текстуры. При отсутствии изображения — «Изображение недоступно», не
  «Нет следующего слайда».
- A→B→A, быстрое листание и поздний Decode отбрасываются движком по
  поколению/ключу; чужая текстура в ленте заменяется прочерком.

Тесты: `next_slide_is_not_confused_with_missing_image`,
`stale_material_texture_is_not_shown_as_current`.
Реальный сценарий: удалён снимок при цели 1 из 3 — показано
«Предпросмотр недоступен», «Изображение недоступно» и пояснение, что слайд
существует; навигация и синхронизация продолжили работать.

## 4.1. Этап 5.2.3.1 — замечания независимого ревью

| Пункт | Исправление | Проверка |
|---|---|---|
| REVIEW-01 снимки | удаление только по учёту `preview_created_snapshots`, ошибка worker не удаляет существовавший файл, stale-результат удаляет только созданный им файл | `foreign_file_at_snapshot_path_survives_full_worker_path` (полный путь worker → `preview_handle_snapshot`), `foreign_snapshot_and_part_are_never_removed_automatically`, symlink-тест |
| REVIEW-02 очистка | автоматическое удаление чужих снимков/`.part` по PID/возрасту удалено; неизвестный владелец не трогается | те же тесты; два профиля/экземпляра дают разные имена |
| REVIEW-03 мост | `stop_async` учитывает `pending_exit`; подтверждение потока и освобождение COM разделены; `Disconnected` не считается успехом; `waiting/pid/pid_owned/release_confirmed` пишет только активное поколение | `restart_exit_distinguishes_release_from_channel_close`, `stop_async_includes_pending_exit_and_requires_ok`, `stop_async_waits_for_worker_and_pending_confirmation`, `unconfirmed_restart_keeps_new_bridge_blocked` |
| REVIEW-04.1 | заголовок «Следующий слайд» показывает **2 / 3** при текущем 1/3 | `next_slide_header_uses_next_number` |
| REVIEW-04.2 | статус участника имеет фиксированную область и не уходит под прокрутку | визуальная проверка 1366×768 |
| REVIEW-04.3 | фон окна закрашивается до панелей; чёрная полоса под шапкой отсутствует | пиксельная проверка скриншота |
| REVIEW-04.4 | зелёный/жёлтый текст статусов светлее в тёмной теме | `timer_text_contrasts_with_header_in_both_themes` (дополнительно ok/warn) |
| REVIEW-05 | согласованный контракт 6.4/6.5 в `STAGE6_HANDOFF.md` | документ обновлён |

### 4.2. Финальные исправления FINAL-FIX01/02

**FINAL-FIX01 — публикация снимка.**
- `publish_snapshot` использует только `hard_link`; fallback `rename` удалён.
  При невозможности атомарной публикации без перезаписи возвращается ошибка;
  предпросмотр становится недоступен, удалённое управление продолжает работать.
- Для каждого созданного файла хранится `SnapshotIdentity` (размер + mtime).
  Удаление разрешено только при совпадении текущего отпечатка; подменённый
  обычный файл сохраняется.
- Ошибка worker не даёт права удалять путь. Автоматическая очистка чужих
  снимков/.part по PID/возрасту отсутствует.
- Тесты: `publish_snapshot_never_overwrites_existing_destination`,
  `foreign_snapshot_and_part_are_never_removed_automatically`,
  `foreign_file_at_snapshot_path_survives_full_worker_path`,
  `replaced_created_snapshot_is_not_deleted`.

**FINAL-FIX02 — достоверное освобождение COM.**
- `EndGuard` больше не использует `current == 0` как доказательство: у каждого
  моста свои `local_show_released`/`local_preview_released`; подтверждение
  отправляется только при фактическом освобождении обоих документов.
- `release_confirmed` как общий флаг удалён; `current`, `waiting`, `pid`,
  `pid_owned`, `preview_released` защищены поколением моста.
- `restart` с неподтверждённым освобождением блокирует новый мост;
  `stop_async` учитывает `pending_exit`; `Disconnected` не является успехом.
- Тесты: `shutdown_barrier_requires_both_documents_released`,
  `current_zero_without_release_does_not_confirm_shutdown`,
  `restart_exit_distinguishes_release_from_channel_close`,
  `stop_async_*`, `unconfirmed_restart_keeps_new_bridge_blocked`,
  `end_guard_*`.

## 5. Реальные испытания

Данные: один lab Agent на том же компьютере, реальный PowerPoint 16.
Это **не** два физических устройства и не планшет.

| № | Сценарий | Результат | Доказательство |
|---|---|---|---|
| 1 | Запуск группы, автооткрытие оператора | PASS | `stage5_2_3_operator_full_1920_light.png` |
| 2 | Текущий/следующий, 4:3 | PASS | тот же |
| 3 | Компактное окно 1366×768 | PASS | `stage5_2_3_operator_1366x768_light.png` |
| 4 | Светлая тема | PASS | `stage5_2_3_operator_full_1920_light.png` |
| 5 | Тёмная тема | PASS | `stage5_2_3_operator_full_1920_dark.png` |
| 6 | 16:9, 100 слайдов | PASS | `stage5_2_3_operator_16_9_100slides.png` |
| 7 | Длинная лента 100 слайдов | PASS (видимы 1–10, цель 1) | `stage5_2_3_operator_long_strip_100.png` |
| 8 | Реальная рассинхронизация | PASS | `stage5_2_3_operator_desync_100.png`: цель 1, Agent слайд 2, 0 из 1, кнопка синхронизации акцентирована |
| 9 | Материалы и готовность | PASS | light/dark скриншоты: «Готов на 1 из 1» |
| 10 | Недоступный предпросмотр | PASS | `stage5_2_3_operator_preview_unavailable.png` |
| 11 | Завершение группы | PASS | `stage5_2_3_operator_closed.png`: «Показ завершён», таймер 00:00:28, окно открыто |
| 12 | Замена A→B→C и retired | PASS | desync-скриншот: «Прежние показы, ожидают закрытия» |
| 13 | Переход 1→50→100→1 на 100 слайдах | **PASS** | Release: Controller «50/100/1 + Enter», фактическая позиция PowerPoint подтверждена через COM |
| 14 | Пять последовательных циклов запуск/закрытие | **PASS** | Release: 5 × Shown/Idle, без лишних PowerPoint-документов |
| 15 | 10 участников в окне | **SKIP** | нужен реальный запуск 10 PowerPoint; lab 10 проверен только на регистрацию/закрытие |
| 16 | 125 % / 150 % Windows | **SKIP** | системное масштабирование не переключалось; компоновка покрыта тестами |
| 17 | Два физических Agent/планшета | **SKIP** | доступен один lab Agent |
| 18 | Удалённые PDF/видео/изображения/аудио | **SKIP** | этап 6 не начинался |

Реальные ограничения: PowerPoint slideshow на том же рабочем столе перекрывает
обычное окно оператора; для скриншотов и кликов окно временно поднималось
TopMost. На реальном Controller с отдельным Agent этого перекрытия нет.

## 6. Измерения

| Показатель | Значение |
|---|---|
| Preview open, 3 слайда | 36–66 мс |
| Preview open, 100 слайдов | 201 мс (тёплый кэш) |
| Экспорт текущего 1440×1080 | 73–79 мс |
| Экспорт следующего 1440×1080 | 23 мс |
| Экспорт миниатюры 240×180 | 6–12 мс |
| Лента 100 слайдов | в кадре 6–10 элементов, запросы только для видимых/соседних |
| Release Controller, после закрытия группы | Working Set 85,4 МиБ; Private 146,7 МиБ |
| Release Agent-процесс | Working Set 74,5 МиБ; Private 98,1 МиБ |
| PowerPoint (скрытый предпросмотр) | Working Set 154,4 МиБ; один процесс |
| Процессы после закрытия группы | Controller + один lab Agent + один PowerPoint; лишних нет |

Длительное 30–60-минутное испытание не выполнялось; короткий smoke не выдаётся
за нагрузочное.

## 7. Fleet Lab 2/10

- `scripts/test_fleet_lab.ps1 -Agents 2` и `-Agents 10`: регистрация,
  Controller-профиль, отсутствие чужих процессов, закрытие дочерних Agent —
  см. журнал `fleet_lab_2.log`/`fleet_lab_10.log`.
- Это проверка процессов и WSS, **не** 2/10 физических PowerPoint. Fan-out
  реальных показов на 10 устройствах не выполнялся.

## 8. Release и архив

- Release EXE: `target\release\presentator.exe`, **77 847 552 байт**,
  собран **2026-11-30 23:43:31**, SHA-256
  `9BCA04A119BC4554DC05B91EE7D3DEC49ED6FC70C85B3B5D057549DFC4C107A1`.
- Release-прогон оператора: запуск группы, 4:3, 1366×768, 100-слайдовая 16:9,
  длинная лента, рассинхронизация, завершение группы, **5 циклов** и переход
  **1→50→100→1** — PASS. Скриншоты 4:3/1366/16:9/лента/desync/closed — Debug
  после финальных правок; Release-поведение подтверждено отдельными прогонами.
- Архив ревью: `review_packages/Presentator_review_stage5_2_3.zip`; точный
  размер, дата, SHA-256 и состав — в `review_packages/RELEASE_STAGE5_2_3.txt`
  (файл не входит в сам архив).
- В архив не входят `target`, секреты, приватные ключи, рабочие профили,
  пользовательские материалы и кэши.

## 9. Скриншоты

| Файл | Фактический размер | Тема | Происхождение |
|---|---|---|---|
| `stage5_2_3_operator_full_1920_light.png` | 1782×1011 (окно; монитор 1920×1080, 100 %) | светлая | lab Agent + реальный PowerPoint |
| `stage5_2_3_operator_1366x768_light.png` | 1366×768 | светлая | тот же, окно уменьшено до 1366×768 |
| `stage5_2_3_operator_full_1920_dark.png` | 1782×1011 | тёмная | lab Agent + реальный PowerPoint |
| `stage5_2_3_operator_16_9_100slides.png` | 1800×1000 | светлая | 100-слайдовая 16:9, реальный PowerPoint |
| `stage5_2_3_operator_long_strip_100.png` | 1800×1000 | светлая | 100 слайдов, видимы 1–10 |
| `stage5_2_3_operator_desync_100.png` | 1800×1000 | светлая | цель 1, Agent слайд 2, retired A |
| `stage5_2_3_operator_preview_unavailable.png` | 1782×1011 | тёмная | снимок удалён, цель 1 из 3 |
| `stage5_2_3_operator_closed.png` | 1800×1000 | светлая | группа завершена, таймер остановлен |

Скриншоты — фактические окна программы, не макеты. Для 16:9/100 слайдов
использован сгенерированный тестовый файл `presentator_stage5_2_3_100.pptx`
(копии слайдов фикстуры 5 слайдов); в Git он не входит.

## 10. Журналы

`docs/testing/stage5_2_3_artifacts/`: `cargo_test.log`, `cargo_check.log`,
`cargo_clippy.log`, `cargo_audit.txt`, `scan_ui_symbols.txt`,
`git_diff_check.txt`, `build_release.log`, `native_suite.log`,
`operator_real_scenarios.txt`, `fleet_lab_2.log`, `fleet_lab_10.log`.
Абсолютные пути пользователя заменены на `%TEMP%`/`%USERPROFILE%`.

## 11. Ограничения и остаточные риски

- Только PowerPoint; удалённые PDF/изображения/видео/аудио — этап 6.
- Аппаратная приёмка на физических Agent не выполнена.
- Масштабирование 125/150 % и многомониторность не проверялись вживую.
- Внешние абсолютные ссылки PowerPoint снимком не фиксируются.
- При активном локальном PowerPoint предпросмотр ждёт; ранее готовые текстуры
  остаются.
- Один COM-поток: медленный PowerPoint задерживает показ и предпросмотр.
- Автоматического восстановления desired state после reconnect нет (этап 7).
- 10 участников — SKIP. Переход 1→50→100→1 на 100 слайдах проверен на Release
  и не является SKIP.
- Статус: **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.

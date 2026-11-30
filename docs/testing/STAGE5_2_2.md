# Этап 5.2.2: испытания режима оператора

Дата: 30.11.2026. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2.
Окружение: Windows, Microsoft PowerPoint 16, один рабочий стол; Controller и
один реальный lab Agent на одном компьютере (общий процесс PowerPoint).
Windows scaling 150 %, экран 1920×1080 физических пикселей.

## Автоматические проверки

| Проверка | Результат |
|---|---|
| `cargo check --all-targets` | PASS |
| `cargo test` | **1017 passed, 0 failed, 37 ignored** |
| `cargo test fleet` | 217 passed |
| `cargo test vinteo` | 140 passed |
| `cargo clippy --all-targets` | 50 существующих/тестовых предупреждений; новых в `preview*`, `ui_operator`, `show_coordinator`, `agent_show` нет |
| `cargo audit` | SKIP: `cargo-audit` не установлен |
| `python scripts/scan_ui_symbols.py` | OK |
| `git diff --check` | PASS (Git предупреждает о LF/CRLF в `show_coordinator.rs`) |
| 8 native-тестов PowerPoint | PASS |
| `scripts/build_release.ps1` | PASS |

Добавлено 19 тестов `ui_operator::tests`, 9 `preview_app::tests` (включая
A→B→C и отмену), регрессионный тест Agent `state_seq`, тесты
`preview::tests` для снимка/диапазона и тесты `Host::restart`. Всего новых
тестов относительно базы 991 — 26; ignored не увеличивались.

### Соответствие обязательному списку

| № | Требование | Тест / доказательство |
|---|---|---|
| 1 | Одно окно оператора | `operator_single_window_and_reopen_preserve_group`; один `ViewportId` |
| 2 | Закрытие окна не закрывает группу | тот же тест + реальное закрытие/повторное открытие |
| 3 | Повторное открытие | тот же тест: цель 4 сохраняется |
| 4 | Автооткрытие по настройке | `auto_open_setting_controls_window`; реальный запуск группы открыл окно |
| 5 | Навигация через ShowCoordinator | `navigation_goes_through_show_coordinator` |
| 6 | Home/End и границы | `hotkeys_home_end_and_bounds` |
| 7 | Подавление клавиш при вводе | `hotkeys_are_suppressed_while_typing` |
| 8 | Клик по миниатюре | `thumbnail_click_selects_slide_through_coordinator` (egui pointer) |
| 9 | Прокрутка не меняет цель | `thumbnails_are_virtualized_and_scroll_does_not_change_target` |
| 10 | Виртуализация длинной ленты | тот же тест + `long_thumbnail_strip_renders_only_visible_items` |
| 11 | Нет текстуры — повторная загрузка | `preview::tests::texture...`, `evicted_preview_texture_reloads_from_disk_without_export` |
| 12 | Смена материала A→B→A | `material_a_b_a_uses_distinct_keys_and_returns_to_a` |
| 13 | Таймер при смене группы | `timer_starts_on_first_shown_and_resets_for_new_group` |
| 14 | Таймер при повторном открытии | `timer_survives_operator_window_reopen` |
| 15 | Offline-участник | `offline_and_out_of_sync_participants_are_explicit` |
| 16 | Рассинхронизация | тот же тест + реальный Agent на слайде 2 при цели 1 |
| 17 | Ручная синхронизация | `manual_sync_uses_existing_group_operation` + реальная кнопка |
| 18 | Ошибка запуска одного участника | `open_error_of_one_participant_is_shown` |
| 19 | Закрытие с частичным успехом | `close_with_partial_success_keeps_window_open` + реальное закрытие |
| 20 | Независимый локальный материал | `independent_local_material_survives_operator_close_and_group_close` |
| 21 | Недоступный предпросмотр не блокирует управление | `preview_unavailable_does_not_block_remote_navigation` + реальное удаление снимка |
| 22 | Закрытие Controller при открытом окне | `controller_shutdown_with_operator_open_is_idempotent` |

Дополнительно: `focus_warning_does_not_break_slide_synchronization` — фокус
Agent не переводит совпавший слайд в `OutOfSync`; `idle_after_close_keeps_monotonic_state_sequence`
— Idle не откатывает `state_seq`; `restart_does_not_confirm_preview_release...`
— restart не даёт ложного успеха `ShutdownBarrier` и не убивает чужой процесс.

## PREVIEW-FIX07–FIX10

| Пункт | Результат | Проверка |
|---|---|---|
| FIX07: A→B→C и отмена | PASS | `stale_snapshot_result_does_not_remove_new_job_a_b_c`, `canceled_stale_snapshot_does_not_remove_running_job`, `late_diagnostic_snapshot...` |
| FIX08: неизменяемый снимок | PASS | `snapshot_worker_copies_and_verifies_source`, `snapshot_worker_rejects_source_changed_during_copy`, `group_snapshot_survives_source_replacement`, `diagnostic_snapshot_is_invalidated...`; реальное удаление снимка → ошибка и повтор |
| FIX09: раздельные диапазоны | PASS | `visible_thumbnail_range_is_replaced_not_accumulated`, `queue_is_bounded_and_keeps_current_slide`; реальные 100 слайдов, видимы 47–53 |
| FIX10: COM restart | PASS | `restart_does_not_confirm_preview_release_and_never_kills_foreign_process`, `restart_may_kill`, native `shutdown_with_active_document`; чужой процесс с видимым `PPTFrameClass` не завершается |

## Реальные испытания

Стенд: `target\debug\presentator.exe --mode controller --profile <lab-profile> --lab
--lab-agents 1 --lab-port 15922 --add ...`; один реальный Agent и реальный
PowerPoint. Скриншоты — фактические окна приложения, не макет. Данные Agent не
имитированы; это один lab Agent, а не два физических устройства.

| № | Сценарий | Результат | Доказательство |
|---|---|---|---|
| 1 | Автооткрытие окна после запуска группы | PASS | окно «Режим оператора» появилось само |
| 2 | PPTX 4:3, 3 слайда: текущий/следующий/лента | PASS | `stage5_2_2_operator_main_1920x1080.png` |
| 3 | 1366×768, Windows 150 % | PASS | `stage5_2_2_operator_1366x768.png`; кнопки/навигация переносятся, таймер не перекрывается |
| 4 | 100 слайдов 16:9, лента и переход на 50 | PASS | `stage5_2_2_operator_long_strip.png`; видимы 47–53, не все 100 |
| 5 | Реальная рассинхронизация Agent | PASS | `stage5_2_2_operator_desync.png`: цель 1, Agent слайд 2, 0 из 1 |
| 6 | Ручная синхронизация | PASS | после кнопки 1 из 1, Agent вернулся на слайд 1 |
| 7 | Выбор материала и готовность | PASS | `stage5_2_2_operator_materials.png`: «Готов на 1 из 1», явный запуск |
| 8 | Замена 3-слайдовой группы на 100-слайдовую | PASS | старый show освобождён, новая группа Shown |
| 9 | Недоступный предпросмотр | PASS | `stage5_2_2_operator_preview_unavailable.png`: снимок удалён, ошибка и «Повторить подготовку», участник 1 из 1 |
| 10 | Повтор подготовки | PASS | после кнопки слайд 50 и лента восстановлены |
| 11 | Завершение группы | PASS | `stage5_2_2_operator_closed.png`: «Показ завершён», таймер 00:00:17, окно открыто |
| 12 | Закрытие окна без завершения группы | PASS | `Escape` закрыл окно, группа продолжила работу; повторное открытие восстановило цель |
| 13 | Таймер после закрытия/открытия окна | PASS | отсчёт продолжился, не сбросился |
| 14 | 100 слайдов: холодный/тёплый предпросмотр | PASS | native: открытие+первый экспорт 390–834 мс; реальный лог: 549 мс первый, 203 мс повторный |
| 15 | 16:9 native PowerPoint | PASS | 5 слайдов, экспорт 1920×1080 |
| 16 | Чужой открытый документ PowerPoint | PASS | native-тест 5.2.1: preview подключился, документ остался открыт |
| 17 | Закрытие Controller с открытым окном | PASS (unit) | `controller_shutdown_with_operator_open_is_idempotent` |
| 18 | 100 % и 125 % Windows | SKIP | переключение scaling на рабочем столе не выполнялось |
| 19 | Два и более физических Agent/планшета | SKIP | доступен один lab Agent |
| 20 | Удалённые PDF/видео/изображения/аудио | SKIP | этап 6 не начинался |
| 21 | Заметки докладчика | SKIP | не требуются |

## Измерения

| Показатель | Значение |
|---|---|
| Открытие preview 3 слайда | 150–199 мс |
| Открытие preview 100 слайдов | 549 мс; повторно 203 мс |
| Экспорт слайда 1 1920×1080 | 91 мс |
| Экспорт слайда 50 1920×1080 | 63 мс |
| Экспорт миниатюры 320×180 | 18–32 мс |
| Native 100 слайдов: открытие + первый экспорт | 416 мс |
| Controller WorkingSet / Private / Peak | 143,4 / 42,0 / 186,8 МиБ |
| Agent WorkingSet / Private | 105,8 / 38,2 МиБ |
| PowerPoint WorkingSet | 100,1 МиБ |
| Лента 100 слайдов | в кадре 6–8 элементов, запросы только для видимых/соседних |

## Скриншоты

- `docs/screenshots/stage5_2_2_operator_main_1920x1080.png` — основной режим,
  синхронизированная группа, 1920×1080.
- `docs/screenshots/stage5_2_2_operator_1366x768.png` — 1366×768, Windows 150 %.
- `docs/screenshots/stage5_2_2_operator_desync.png` — реальная рассинхронизация.
- `docs/screenshots/stage5_2_2_operator_long_strip.png` — 100 слайдов, слайд 50.
- `docs/screenshots/stage5_2_2_operator_materials.png` — выбор материала и
  готовность.
- `docs/screenshots/stage5_2_2_operator_preview_unavailable.png` — недоступный
  предпросмотр при работающем удалённом управлении.
- `docs/screenshots/stage5_2_2_operator_closed.png` — завершённая группа.

Скриншоты сняты с фактического окна; Agent один lab-процесс на том же
компьютере. Два физических Agent не имитировались.

## Журналы

`docs/testing/stage5_2_2_artifacts/`: `cargo_check.log`, `cargo_test.log`,
`cargo_test_fleet.log`, `cargo_test_vinteo.log`, `cargo_clippy.log`,
`cargo_audit.txt`, `scan_ui_symbols.txt`, `git_diff_check.txt`,
`native_suite.log`, `operator_real_scenarios.txt`, `build_release.log`.
Абсолютные пути пользователя заменены на `%TEMP%`/`%USERPROFILE%`, имя
лабораторного профиля — на `<lab-profile>`.

Ключевые строки:

```text
[Preview] open gen=3 slides=100 aspect=1.778 elapsed=549ms
[Preview] export slide=1 1920x1080 elapsed=91ms
[Preview] export slide=50 1920x1080 elapsed=63ms
Large deck preview cold total: 416ms
test result: ok. 1017 passed; 0 failed; 37 ignored
```

## Release и архив

- `target\release\presentator.exe` — 77 796 864 байт,
  SHA-256 `D41EB1AB923C316B4CBD042209E3720984D8EF08D53418632041B5D6CADD5634`,
  собран 30.11.2026 17:42:52.
- Архив независимого ревью — см. `review_packages/RELEASE_STAGE5_2_2.txt`
  (имя, размер, дата и SHA-256 указаны там же).

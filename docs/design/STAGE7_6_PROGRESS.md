# Presentator — этап 7.6. Комплексные аварийные испытания и стабилизация

Дата: 03.12.2026. Ветка `v3.2`. Исходный HEAD:
`c35dea3eeaf5d0ccfe7b8d5930952be7d34e6360`.
Версия приложения 3.2.0, Fleet Protocol 4 и формат `.fleet` 2 не менялись.

## Резюме

Проверены взаимодействия Fleet, `ShowCoordinator`, recovery 7.4, Native/Raster,
анимаций и встроенного медиа, председателя, видео 6.4, Restore 8.8 и маршрутов
GUI 8.9. Объём 7.5 не повторялся как отдельная кампания: использованы его
регрессии и новые комбинированные проверки переходов.

По сценариям A–I: **98 PASS, 0 FAIL, 14 SKIP** (112 сценариев, включая C-AGENT).
O75-01 и полная регрессия учитываются отдельно, без смешивания с этим числом.
PASS означает успех на явно указанном уровне доказательности, а не автоматическую
физическую приёмку. Все C остаются SKIP: обязательный реальный crash Controller
с сохранившимся независимым runtime не выполнен. G15 остаётся SKIP: отдельного
Restore при активном председателе не проводилось.

Исправлены три локальных дефекта; P0/P1 не подтверждены:

- **O75-01 (P2, тест):** `stage18_native_video_stays_above_stage_and_loop_spare`
  ошибочно требовал непосредственного соседства video и stage. Диагностика
  Win32 показала системное окно класса `IME` между ними, при этом video было выше
  stage. Проверка заменена на относительный z-order, diagnostic chain сохранена
  для FAIL. Коммит `e94d2d7`.
- **TEST-76-01 (P2, native-тест):** `stage12_native_ppt_three_slides_navigation_and_close`
  требовал `current == 0` сразу после асинхронного `close()`, хотя контракт
  подтверждает освобождение только `Closed`. Тест использует существующий
  ограниченный `stage87_close`; исходный FAIL воспроизведён, затем PASS.
  Коммит `eff3759`.
- **BUG-76-01 (P2, MFPlay):** в такте `Ready` публиковались `Ready(2.417)` и
  `Pos { dur: 0 }`, потому что `Tick::dur` не заполнялся до раннего return;
  последующий временный нулевой ответ `GetDuration` также мог перезаписать
  известную длительность. Теперь `dur` заполнен сразу, а последнее положительное
  значение сохраняется. Коммит `77f02fc`.

## Уровни доказательности

- **UNIT:** детерминированный тест состояния/контракта без внешнего движка.
- **INTEGRATION:** реальный loopback WSS/Fleet/Transfer/AgentShow в тестовом процессе.
- **REAL PROCESS:** отдельные процессы Presentator или native Win32/windows workers.
- **REAL COM:** настоящий PowerPoint COM и подтверждённые события/документы.
- **GUI:** визуальное действие в окне; регистрация Agent сюда не входит.
- **PHYSICAL:** самостоятельные устройства и физическая сеть/акустика.

Целевые наборы не складываются как уникальные тесты: некоторые фильтры пересекаются
(`video::` включает `agent_video::`, полный `cargo test` повторяет целевые наборы).

## Среда и изоляция

Один Windows-компьютер, интерактивная сессия, PowerPoint 16.0, libmpv и MFPlay.
Использовались тестовые fixtures, временные каталоги `%TEMP%`, отдельные профили
`life-*`, `smoke-*`, `stage76-*` и отдельные loopback-порты. Рабочие профили,
пользовательские исходники, секреты и существующий кэш не изменялись. Чужие
PowerPoint/Presentator не завершались. Перед native PowerPoint проверялось
отсутствие POWERPNT; процессный тест завершал только принадлежащий ему экземпляр.

Ограничения:

- Два lab Agent на одном компьютере не являются независимыми PowerPoint-устройствами.
- Lab Agent входят в Job Object Controller и завершаются вместе с ним, поэтому не
  доказывают recovery сохранившегося на физическом устройстве runtime.
- Надёжной GUI-автоматизации compact/трёхпанельного workspace нет. Проверены
  создание окон и координаты, но не подтверждены активный показ и Continue/Restore
  через GUI. Такие сценарии не выдаются за GUI PASS.
- Физические Agent, Wi-Fi, планшеты, второй монитор, DPI 125/150 % и акустическая
  слышимость недоступны; mute подтверждён только состоянием движка.

## Матрица A — сетевые аварии

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| A01 | Idle, WM_CLOSE/ручной Disconnect, `test_fleet_lifecycle.ps1` | Offline без влияния на других | Ровно один Offline; ручной разрыв 0,002 с, процесс жив; REAL PROCESS | PASS | — |
| A02 | Разрыв во время передачи, отмена finish/verify и reconnect | `.part` не готов, повтор без зависания | Ограниченная отмена, следующий файл и повторная передача работают; UNIT/INTEGRATION | PASS | — |
| A03 | Offline при WaitingMaterial/Preparing | Нет Open вслепую и блокировки группы | Ожидание точного кэша, актуальная цель после reconnect; UNIT | PASS | — |
| A04 | Offline при активном показе | Runtime не считается закрытым, нет повторного Open | Исправный show/SHA принят без Open; UNIT/INTEGRATION | PASS | — |
| A05 | Смена слайда при разрыве | Только последняя абсолютная цель | Последний GoTo после reconnect, без очереди промежуточных команд; UNIT | PASS | — |
| A06 | Разрыв на шаге анимации | Нет скачка/повторного эффекта | Фактический Click принят, автоматический GotoClick после потери runtime не выполняется; UNIT | PASS | — |
| A07 | Разрыв при Playing/Paused | Нет seek/автозапуска, сохранение mute | Исправный runtime принят; отсутствующий готовится до Ready; UNIT/INTEGRATION | PASS | — |
| A08 | Разрыв при Close | Подтверждение по актуальной сессии, без воскрешения | Close после reconnect, отдельные show_id и ограниченные повторы; UNIT | PASS | — |
| A09 | Быстрые разрывы/восстановления | Backoff, нет цикла и stale session | Существующий reconnect/backoff и фильтрация сессий; INTEGRATION | PASS | — |
| A10 | Один из двух Agent offline | Другой продолжает работу | Lifecycle и fan-out подтверждают независимость; REAL PROCESS/UNIT | PASS | — |
| A11 | Все Agent offline | Последняя цель каждому после reconnect | `stage751_two_offline_agents_get_latest_target_after_reconnect`; UNIT | PASS | — |
| A12 | Agent после пропущенных команд | Не исполнять историю, применить актуальное состояние | Материал/show/режим/позиция согласованы по последнему intent; UNIT | PASS | — |

## Матрица B — передача и Fleet Cache

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| B01 | Прерывание крупной передачи, неполные/пропущенные блоки | Неполный файл не запускается | `missing_or_duplicate_block_fails_finish`, `.part` удаляется; UNIT/INTEGRATION | PASS | — |
| B02 | Reconnect с частичным файлом | Повтор с начала, без ложного Cached | Индекс восстанавливается, частичный объект не Ready; INTEGRATION | PASS | — |
| B03 | Несовпадение SHA-256 | Отклонение и удаление `.part` | `cache_rejects_bad_hash_and_removes_part`; UNIT | PASS | — |
| B04 | Повреждение объекта до Open | Повторная проверка и передача | Даже одинаковые size/mtime не дают Ready; INTEGRATION | PASS | — |
| B05 | Безопасная имитация лимита/переполнения | Ошибка записи не выдаётся за готовность | Лимиты файла/кэша/incoming и overflow; UNIT | PASS | — |
| B06 | Ошибка rename при публикации | Старый исправный объект сохраняется | `failed_publish_keeps_previous_verified_object`; UNIT | PASS | BUG-752-01, регрессия PASS |
| B07 | Очистка/замена активного кэша | Pin до подтверждённого release | Clear/invalidate/alias/publish блокируются; UNIT | PASS | — |
| B08 | То же имя, другой SHA | Отдельный объект, старый не теряется | `same_name_different_content_creates_new_object`; UNIT | PASS | — |
| B09 | Повторный запуск кэшированного материала | Нет дубликатов и повторных байтов | Общий object/alias, повторный Cached; UNIT/INTEGRATION | PASS | — |
| B10 | Ошибка одного Agent при успехе других | Независимые ошибки и повтор только неудачного | `retry_repeats_only_failed_material_and_clears_error`; UNIT/INTEGRATION | PASS | — |

## Матрица C — аварийное завершение и Recovery 7.4

Для всех строк существуют UNIT-проверки сохранения/согласования, но задание требует
реальный аварийный процесс. GUI-автоматизация Continue не подтверждена, а lab Job
Object не оставляет независимый Agent. Поэтому строки не повышаются до PASS.

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| C01 | Crash Controller до показа | Нет устаревшего Active | UNIT Missing/Completed; REAL PROCESS crash не выполнен | SKIP | — |
| C02 | Crash во время передачи | Нет ложной готовности/Open | UNIT transfer + critical save; REAL PROCESS не выполнен | SKIP | — |
| C03 | Crash во время подготовки | Новый show_id/Open после Continue | UNIT `stage74_missing_runtime...`; REAL PROCESS не выполнен | SKIP | — |
| C04 | Crash во время PowerPoint | Исправный runtime без переоткрытия | UNIT `stage74_running_native...`; REAL COM crash Controller не выполнен | SKIP | — |
| C05 | Crash на шаге анимации | Сохранить шаг, не применять его автоматически | UNIT `stage674_restored_animation...`; REAL PROCESS/COM не выполнен | SKIP | — |
| C06 | Crash во время PDF | Позиция согласуется без лишнего Open | UNIT PDF/recovery; REAL PROCESS не выполнен | SKIP | — |
| C07 | Crash при Playing | Нет Start/seek, mute сохраняется | UNIT video recovery; REAL PROCESS не выполнен | SKIP | — |
| C08 | Crash при Paused | Остаться без автозапуска | UNIT Playing/Paused принимается; REAL PROCESS не выполнен | SKIP | — |
| C09 | Crash при смене материала | Только новый материал и известные retired | UNIT `stage74_saved_material_change...`; REAL PROCESS не выполнен | SKIP | — |
| C10 | Crash при Close | Closing продолжается без Open | UNIT `stage74_restored_closing...`; REAL PROCESS не выполнен | SKIP | — |
| C11 | Crash сразу после завершения | Completed не воскрешает Active | UNIT Completed/tombstone; REAL PROCESS не выполнен | SKIP | — |
| C12 | Crash во время записи recovery | Основной файл цел, lock/tombstone действуют | UNIT atomic write/lock/late-write; внезапный kill во время write не выполнен | SKIP | — |
| C-AGENT | Авария/перезапуск Agent | Только актуальная цель, без stale session | UNIT restart recovery; REAL PROCESS выполнен лишь штатный WM_CLOSE, не crash | SKIP | — |

## Матрица D — PowerPoint, анимации и встроенное медиа

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| D01 | Запуск без явного режима | Native по умолчанию | `stage674_default_native...`; UNIT | PASS | — |
| D02 | Индивидуальный Raster | Только выбранный Agent меняет режим | `mixed_group_keeps_individual_modes...`; UNIT | PASS | — |
| D03 | Ошибка Native | Нет скрытого Raster fallback | Ошибка сохраняет Native и предлагает явный выбор; UNIT | PASS | — |
| D04 | Быстрые Next/Previous с анимациями | Нет пропуска шага | Pending target увеличивается, stale ответ не завершает новую цель; UNIT | PASS | — |
| D05 | Первый/последний слайд с анимациями | Границы по ClickIndex/ClickCount | `stage898_*`, доступность кнопок и переходы; UNIT | PASS | — |
| D06 | Один слайд с анимациями | Next/Prev до последнего шага, затем граница | `stage898_group_single_slide...`; UNIT | PASS | — |
| D07 | Разновременные подтверждения участников | Нет пропуска из-за отставшего Agent | Приоритет target/min confirmed, неизвестный шаг не ноль; UNIT | PASS | — |
| D08 | Reconnect на промежуточном шаге | Нет слепого GotoClick | Явное продолжение оператором; UNIT | PASS | — |
| D09 | Внутренняя гиперссылка | Абсолютный SlideIndex, не ±1 | `stage7_chair2_arbitrary_slide_jump...`; UNIT | PASS | — |
| D10 | Выбранное встроенное видео | Только выбранный Shape.Id | `stage673_media_control_targets_selected_shape...`; UNIT | PASS | — |
| D11 | Выбранное встроенное аудио | Те же абсолютные команды | MediaControl без mute/seek; UNIT | PASS | — |
| D12 | Два медиа на слайде | Один не затрагивает другой | Адресация `(slide, Shape.Id)`; UNIT | PASS | — |
| D13 | Одинаковый Shape.Id на разных слайдах | Нет команды другому слайду | Проверка фактического слайда и Shape; UNIT | PASS | — |
| D14 | Смена слайда при ожидающей медиакоманде | Старая команда отклоняется | Проверка show/SHA/slide/shape/operation; UNIT | PASS | — |
| D15 | Смена материала при ожидающей команде | Старая команда не применяется | Инвалидация поколения и SHA; UNIT | PASS | — |
| D16 | Ошибка COM/завершение PowerPoint | Ошибка видима, повторный Open безопасен | Missing-file recovery и завершение только собственного POWERPNT, затем Ready/Goto/Close; REAL COM | PASS | — |
| D17 | Смешанная Native/Raster | Native шаги, Raster только слайд | `stage672/stage674` mixed group; UNIT | PASS | — |

REAL COM для D04–D15 и двух независимых Native Agent в этом прогоне не заявляется.

## Матрица E — председатель

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| E01 | Назначение во время показа | Подготовка Native и ack | `stage7_chair2_assignment...`; UNIT/INTEGRATION | PASS | — |
| E02 | Смена A→B | Новый epoch, третий не перезапускается | `stage7_chair2_switch_a_to_b...`; UNIT | PASS | — |
| E03 | Отзыв | Управление оператору, старые события запрещены | Capture/revoke, монотонный epoch; UNIT | PASS | — |
| E04 | Offline председателя | Немедленный отзыв, нет авторeturn | `stage7_chair2_revokes_on_offline...`; UNIT | PASS | — |
| E05 | Restart Agent-председателя | Recovery показа без authority | Reconnect не восстанавливает право/appointment; UNIT | PASS | — |
| E06 | Команда прежнего председателя | Отклонение по Agent/epoch/show | `stage7_chair2_ordinary_agent_and_stale_epoch...`; UNIT | PASS | — |
| E07 | Устаревшие epoch/sequence | Не более одного исполнения | Stale ack/event/sequence отклонены; UNIT/INTEGRATION | PASS | — |
| E08 | Гиперссылка председателя | Абсолютный скачок остальным | Произвольный SlideIndex без обратного GoTo; UNIT | PASS | — |
| E09 | Шаги анимации | GoToClick другим Native, Raster только слайд | `stage674_chairman_click...`; UNIT | PASS | — |
| E10 | Медиа при единственном Native | Команда и на председателе | `stage674_chairman_media_executes_on_single_native...`; UNIT | PASS | — |
| E11 | Медиа при нескольких Native | Все подходящие Native по одному разу | `stage674_chairman_media_targets...`; UNIT | PASS | — |
| E12 | Отдельное видео | Абсолютные Start/Pause/Resume/Stop/Restart | `stage644_video_chairman_assigns_controls...`; UNIT/INTEGRATION | PASS | — |
| E13 | Попытка председателя в Raster | Отклонено, полномочия сохранены | `stage674_chairman_click...` проверяет запрет; UNIT | PASS | — |
| E14 | Одновременно оператор и председатель | Нет цикла/двойной команды | Pending operation/sequence, явный capture; UNIT | PASS | — |

## Матрица F — удалённое видео 6.4

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| F01 | Два loopback Agent, оба движка | Проверенный кэш и Ready без автозапуска | Оба Agent Ready, SHA проверен; INTEGRATION/REAL PROCESS | PASS | — |
| F02 | Start/Pause/Resume/Stop/Restart | Абсолютные состояния | libmpv/MFPlay native runtime и Fleet smoke; REAL PROCESS/INTEGRATION | PASS | — |
| F03 | Быстрые команды | Последнее намерение, без дублей | Coalescing/intent/operation history; UNIT | PASS | — |
| F04 | Запуск по умолчанию | Звук включён и подтверждён | `muted_confirmed=false`; UNIT/REAL PROCESS, не акустика | PASS | — |
| F05 | Group Mute/Unmute | Подтверждение на всех | Оба Agent изменились независимо; INTEGRATION | PASS | — |
| F06 | Individual Mute | Другой Agent не меняется | A muted, B unmuted; INTEGRATION | PASS | — |
| F07 | Ошибка одного Agent | Остальные продолжают | Invalid file → Failed, независимые ошибки; UNIT/REAL PROCESS | PASS | — |
| F08 | Естественное завершение | Ended без автоповтора | libmpv/MFPlay natural end; REAL PROCESS | PASS | — |
| F09 | Restart после Ended | Явный запуск работает | `natural_end_does_not_auto_play...` и native rearm; UNIT/REAL PROCESS | PASS | — |
| F10 | Потеря связи Playing/Paused | Нет seek/автозапуска | Reconnect/recovery Ready, mute по последнему intent; UNIT | PASS | — |
| F11 | Смена материала при Playing | Старый runtime закрыт до нового | Video→Video/PDF ждёт release, late events отброшены; UNIT | PASS | — |
| F12 | Close во время Preparing | Подтверждённый Closed, нет позднего окна | Close-before-worker и native immediate Close; UNIT/REAL PROCESS | PASS | — |
| F13 | Новый Open до старого Close | Нет двух runtime | `new_video_waits_for_previous_runtime_release`; UNIT | PASS | — |
| F14 | Отсутствующий runtime | Только Ready, без Start/seek | `stage644_video_reconnect...`; UNIT | PASS | — |
| F15 | Повторные циклы | Нет накопления окон/файловых блокировок | 24 libmpv + 12 MFPlay Open/Close, rename после каждого; REAL PROCESS | PASS | BUG-76-01 исправлен |

## Матрица G — комплексное восстановление 8.8

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| G01 | Потеря TopMost | Guard восстанавливает без лишнего Open | Agent window guard + AlreadyHealthy; UNIT | PASS | — |
| G02 | Потеря фокуса | Подтверждение/Unknown, не ложный успех | `stage88_18_windows_focus_denial...`; UNIT | PASS | — |
| G03 | Свёрнутое окно | Видимость/минимизация восстанавливаются | Существующий guard, без второго координатора; UNIT | PASS | — |
| G04 | Отсутствующее окно/runtime | Recovery до подтверждённого показа | `stage88_05_missing_runtime...`; UNIT | PASS | — |
| G05 | Неверный слайд | Абсолютный GoTo без Open | `stage88_03_lagging_agent...`; UNIT | PASS | — |
| G06 | Неверный шаг | Только GoToClick | `stage674_restore_8_8_applies_saved_click...`; UNIT | PASS | — |
| G07 | Отсутствующий runtime | Один Open на актуальную цель | RecoveryState/VideoRecovery без дублей; UNIT | PASS | — |
| G08 | Устаревший материал | Open только актуального SHA | `stage88_04_wrong_material...`; UNIT | PASS | — |
| G09 | Неверный режим | DisplayTransition с сохранением назначения | `stage88_16_native_and_raster...`; UNIT | PASS | — |
| G10 | Offline в группе | Unavailable, остальные восстанавливаются | `stage88_06/07`; UNIT | PASS | — |
| G11 | Повторный Restore | Нет конкурирующей операции | `stage88_11_repeated_click...`; UNIT | PASS | — |
| G12 | Смена материала во время Restore | Старая операция инвалидируется | `stage88_12_material_change...`; UNIT | PASS | — |
| G13 | Исправный PowerPoint | Нет полного Open/Goto | `stage88_02` + совпадающий Click; UNIT, обычный REAL COM Open/Close отдельно PASS | PASS | — |
| G14 | Исправное Playing video | Нет Restart/seek/изменения фазы | `stage88_17_healthy_video...`; UNIT/REAL PROCESS отдельно | PASS | — |
| G15 | Restore при активном председателе | Нет потери прав/дубля/переоткрытия | Отдельный комбинированный сценарий не выполнен | SKIP | — |

## Матрица H — GUI и управление 8.9

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| H01 | Double click без Agent | Локальный Open | `list_double_click_uses_local_show...`; UNIT | PASS | — |
| H02 | Double click с группой | Групповой Open | Общий `launch_material_from_list`; UNIT | PASS | — |
| H03 | Ошибка группового запуска | Нет скрытого локального fallback | `list_double_click_group_error...`; UNIT | PASS | — |
| H04 | Единые ◀/▶ | Один маршрут, приоритет группы | `presentation_arrows_route_group_first...`; UNIT | PASS | — |
| H05 | Left/Right в главном окне | Один шаг, без автоповтора | `commands::flow_tests`; UNIT | PASS | — |
| H06 | Left/Right в отдельном операторе | Общий helper, нет старого обработчика | `operator_key_nav_does_not_handle_left_right`; UNIT | PASS | — |
| H07 | Left/Right на локальной PDF-сцене | Переход страницы | `stage_screen_arrow_helper...`; UNIT | PASS | — |
| H08 | Ctrl+стрелки | Панорамирование, не смена слайда | `ui_keyboard_ctrl_arrows_pan...`; UNIT | PASS | — |
| H09 | Стрелки в текстовом поле | Навигация не перехватывается | `presentation_arrows_do_not_change_slides_while_typing`; UNIT | PASS | — |
| H10 | Границы слайдов с анимациями | Кнопки по фактическому шагу | `local_powerpoint_buttons...` и `stage898`; UNIT | PASS | — |
| H11 | Активный председатель | Оператор заблокирован до capture | `stage898_group_raster_pdf_and_chairman...`; UNIT | PASS | — |
| H12 | Светлая/тёмная темы | Контраст сохраняется | `timer_and_status_contrast_with_both_palettes`; UNIT | PASS | — |
| H13 | Закрыть/открыть отдельный оператор | Группа/таймер сохраняются | `operator_single_window_and_reopen...`; UNIT | PASS | — |
| H14 | Быстрые PPT/PDF/Image/Video | Только актуальное поколение | Замены и late events в coordinator/AgentShow; UNIT + отдельные native движки | PASS | — |
| H15 | Удалённый Classic ПК1/ПК2 | Навигация/recovery не сломаны | `network_resume_*`, remote-only group и общий router; UNIT | PASS | — |

Визуальные клики/клавиши H01–H15 на физических окнах остаются ручной приёмкой;
UNIT не объявляется GUI smoke.

## Блок I — ресурсы и последовательная эксплуатация

| ID | Условия и способ | Ожидаемый результат | Фактический результат и уровень | Статус | Дефект |
|---|---|---|---|---|---|
| I01 | Не менее 20 циклов и сопоставимая нагрузка форматов | Нет монотонного накопления/зависших ресурсов | 24 PPT + 24 libmpv + 12 MFPlay Open/Close, 60 PDF rounds, mixed replacements UNIT; REAL PROCESS/REAL COM/UNIT | PASS | — |

Это сопоставимый по операциям прогон, а не единая 30-минутная видимая цепочка
PPT→PDF→Image→Video. Изображения и смешанные переходы проверены UNIT; отдельная
длительная GUI-цепочка остаётся в аппаратном чек-листе.

| Движок | Циклы | После прогрева: private / working set | Handles / threads после Close | Пик и очистка |
|---|---:|---|---|---|
| PowerPoint COM | 24 (включая probe) | 2,28–2,35 / 13,42–13,47 МиБ | 212–215 / 8 | handles max 230, threads max 9; POWERPNT в конце 0 |
| libmpv | 24 | 24,94–27,87 / 44,49–45,09 МиБ | 281–282 / 8 | handles 401–410, threads max 26; окна 0, rename PASS |
| MFPlay | 12 | 34,30–34,61 / 47,77–48,02 МиБ | 320–325 / 5 | handles max 500, threads max 17; окна 0, rename PASS |
| PDFium, 60 rounds | 60 renders | 17,31 / 36,75 МиБ | 189 / 9 | handles max 189, threads max 11 |

Память сравнивалась после прогрева, а не с пустым процессом. libmpv/MFPlay сохраняют
process-wide библиотеки; итог ниже пиков, монотонного роста между повторными сериями
нет. Новых `presentator_stage87_*` и новых оставшихся POWERPNT после завершения нет.
Дочерних процессов у test EXE не накопилось; COM POWERPNT учитывался отдельно.
Native серии завершались с кодом 0; лимит корректного shutdown Fleet smoke — 15 с.

## Блок J — O75-01 и нестабильные тесты

| ID | Результат | Статус |
|---|---|---|
| O75-01 | Исходный FAIL сохранён. Фактическая цепочка: `stage ← IME ← video`, TopMost у stage снят. Относительный порядок правильный, соседство не гарантировано. После исправления 3/3 isolated PASS. Production z-order не ослаблен | FIXED |
| Vinteo/PDFium | Исходный Vinteo FAIL сохранён. В 7.6 FIX подтверждён `WSAEWOULDBLOCK` (10035) на принятом неблокирующем сокете; сервер и синхронизация исправлены, 20/20 повторов и 139/139 Vinteo PASS. Новый полный прогон прошёл для Vinteo, но упал на `stage87_pdfium_cancel_allows_rename_and_reopen` | VINTEO FIXED / FULL FAIL PDFium |

## Полная регрессия исходного 7.6

- `cargo check --all-targets` — **PASS**.
- Единственный полный `cargo test` — **FAILED: 1421 passed, 1 failed, 47 ignored**,
  182,16 с. Исходный результат сохранён в `target/stage76-full-regression.log`.
  Падение только `vinteo::http_tests::cancel_during_main_prevents_params`;
  это известный нестабильный тест, не изменённый подсистемами 7.6. Второй полный
  прогон без исправления не выполнялся и не выдаётся за PASS.
- Два ограниченных изолированных повтора упавшего теста — **PASS**; это отдельный
  результат, а не опровержение исходного FAIL.
- Целевые наборы изменённых подсистем — **PASS**; их количество не суммируется
  с полным прогоном как уникальные тесты.
- `git diff --check` — **PASS**; `python scripts/scan_ui_symbols.py` — **PASS**.
- `scripts/build_release.ps1 -SkipTests` — **PASS**; Release собран из итогового
  исходного кода после всех исправлений.

## 7.6 FIX — стабилизация HTTP-теста Vinteo

Фактическая причина подтверждена диагностическим прогоном `cargo test vinteo::`:
`cancel_during_params_or_state_stops_next_poll` завершился с тем же «этап не
начался», а сохранённые ошибки сервера показали два `os error 10035`
(`WSAEWOULDBLOCK`). Неблокирующий listener передавал этот режим принятому
`TcpStream` на Windows, тогда как `read_request` ожидал блокирующее чтение с
тайм-аутом. Чтение завершалось ошибкой до нужного этапа; `let _ = handle_conn`
её отбрасывал, а `wait_flag` скрывал преждевременное завершение HTTP-worker за
пятисекундным ожиданием. Конфликт портов или production-дефект отмены не
подтверждён. Диагностический FAIL: **138 passed, 1 failed**, журнал —
`target/stage76-fix-vinteo-tests.log`.

Изменения ограничены `src/vinteo/http_tests.rs`:

- принятый сокет явно переведён в блокирующий режим перед установкой read timeout;
- ошибки `accept`/соединения сохраняются и включаются в диагностику `wait_flag`;
- вместо задержки `/main` на 500 мс используются ограниченные каналы подтверждения
  входа на этап и разрешения ответа;
- тест выполняет `authenticate` → `call_params`, проверяет один фактический
  `/main`, `Cancelled` и отсутствие `/terminal/params` после отмены;
- преждевременный результат потока и фактические счётчики запросов выводятся при
  ошибке. Автоматических повторов, `ignore` и увеличения тайм-аута нет.

Проверки окончательного кода:

- 20 последовательных повторов `cancel_during_main_prevents_params` — **20/20 PASS**;
- `cargo test vinteo::` — **139 passed, 0 failed**, 20,90 с; журнал —
  `target/stage76-fix-vinteo-tests-after-socket-fix.log`;
- один полный `cargo test` со стандартным параллелизмом — **FAILED: 1421 passed,
  1 failed, 47 ignored**, 165,34 с. Оба проверенных HTTP-теста отмены прошли;
  единственный FAIL — не связанный с правкой
  `render::stage8_tests::stage87_pdfium_cancel_allows_rename_and_reopen` на
  ожидании `Out::Page` (`src/render.rs:1601`). Полный журнал —
  `target/stage76-fix-full-regression.log`; полный прогон не объявляется успешным;
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` и `scripts/build_release.ps1 -SkipTests` —
  **PASS**. Production-код Vinteo и физический протокол ГТ2-1080 не изменялись.
  Версия 3.2.0, Fleet Protocol 4 и `.fleet` 2 сохранены.

## Release и финальный Fleet Lab smoke

- EXE: `target\release\presentator.exe`.
- Размер: **80 266 240 байт**.
- Дата сборки: **03.12.2026 13:08:45 +03:00**.
- SHA-256: **`4DEE714C5F1C0E922B188F27A3887FF0ABA5B4DD4BACD6E493C29A05F67E6D08`**.
- `scripts/test_fleet_lab.ps1 -Agents 2 -Exe target/release/presentator.exe
  -Port 17655 -TimeoutSeconds 30` — **PASS**: два реальных Agent зарегистрировались
  с уникальными AgentId, Controller завершился кодом 0 и закрыл только своих
  lab Agent. Это registration/shutdown smoke, не визуальный активный показ.

## Оставшиеся проблемы и риски

- Полный `cargo test` после Vinteo FIX не зелёный из-за PDFium-теста
  `stage87_pdfium_cancel_allows_rename_and_reopen`; Vinteo 20/20 и 139/139 PASS,
  но общий FAILED не скрывается. PDFium в другие подсистемы этого FIX не входит.

- Нет доказательства REAL PROCESS crash Controller с независимым Agent для C01–C12.
- Нет отдельного G15 Restore при действующем председателе.
- Два Native Agent и смешанная Native/Raster группа не проверены на независимых
  PowerPoint; REAL COM для D04–D15 не выполнен в этом прогоне.
- Визуальные Restore, Continue, compact GUI, оба окна оператора и Classic ПК1/ПК2
  требуют ручной приёмки.
- Нет seek/временной синхронизации видео и акустического подтверждения mute.
- Сложные триггеры/автоэффекты PowerPoint не синхронизируются; авторский автозапуск
  медиа не отменяется.

## Аппаратный чек-лист владельца

1. На двух независимых устройствах повторить A01–A12 с реальным отключением Wi-Fi
   во время передачи, подготовки, показа, шага, видео и Close.
2. Запустить Agent вне Lab Job Object; для C01–C12 аварийно завершать Controller,
   проверить Continue, runtime, mute, Closing/Completed и отсутствие председателя.
3. Аварийно завершить Agent-председателя и обычный Agent; проверить отсутствие
   восстановления authority и исполнения старых epoch/sequence.
4. На двух Native Agent выполнить D04–D15: быстрые шаги, первый/последний/один
   слайд, гиперссылки, два медиа, Shape.Id, смену слайда/материала при команде.
5. Проверить смешанную Native/Raster группу и отказ Native без скрытого fallback;
   сверить SHA-256 оригинального PPTX.
6. Выполнить G01–G15 мышью, включая Restore при председателе, Offline и смену
   материала; проверить, что исправные runtime не переоткрываются.
7. Провести H01–H15 визуально на главном/отдельном окне и PDF-сцене, отдельно
   Classic ПК1/ПК2, светлую/тёмную темы, DPI 100/125/150 % и второй монитор.
8. Проверить слышимость group/individual mute на физической акустике; не заменять
   её `muted_confirmed`.
9. Выполнить единую 30-минутную цепочку PPT→PDF→Image→Video с двумя–пятью
   физическими Agent, снимая те же метрики после прогрева и после Close.
10. На изолированном desktop повторить native PowerPoint crash и video z-order;
    не завершать чужие документы.

## Коммиты

- `e94d2d7` — `test: проверять относительный z-order видео 7.6`.
- `eff3759` — `test: ожидать подтверждение закрытия PowerPoint 7.6`.
- `77f02fc` — `fix: сохранять длительность видео MFPlay при готовности 7.6`.
- Итоговый коммит документации и регрессии: `test: провести комплексные аварийные испытания Presentator 7.6`.
- Vinteo FIX: `test: стабилизировать проверку отмены HTTP-запроса Vinteo`.

Push, merge и tag не выполняются.

## 7.6.1 — независимые процессы и аварийное восстановление

Дата: 03.12.2026. Версия 3.2.0, Fleet Protocol 4 и `.fleet` 2 сохранены.

### Стенд и доказательство независимости

- Controller и Agent запускались отдельными Release-процессами: Controller PID
  `18076`, Agent PID `19968`, PowerPoint PID `5260`; порт `127.0.0.1:17763`,
  отдельные профили `stage761` и `stage761-lab-agent-01`. Agent запускался
  вручную, вне Job Object Controller; принадлежность проверялась по PID,
  времени старта и родительскому процессу.
- Перед аварией активный показ `anim_2.pptx` (SHA-256
  `ab63473ad8f69fdedfcded3af2e4ab77980225209d032fac7f82d12db510eeaf`,
  show_id `1796297499257503`) был подтверждён как `Shown`.
- Controller `18076` завершён принудительно (`Stop-Process -Force`). Agent
  `19968` и PowerPoint `5260` остались запущенными; Agent зафиксировал разрыв
  соединения и продолжил переподключение. Recovery-файл сохранил фазу `active`,
  тот же материал, SHA-256, группу и show_id. Это подтверждает независимый
  жизненный цикл процессов, но не является PASS сценария восстановления.
- После перезапуска Controller `3260` и `Continue` Agent переподключился.
  Во время проверки в GUI поступили внешние интерактивные клики: они изменили
  шаг/слайд и инициировали закрытие показа, поэтому принять или отклонить
  отсутствие повторного Open по этому прогону нельзя. C04 и вся серия C
  остаются **SKIP**, а не PASS/FAIL.

### Изолированный драйвер испытаний

Добавлен `src/stage761_test_driver.rs`, включаемый только feature-флагом
`stage761-test-driver` и работающий только при `--lab` и переменной
`PRESENTATOR_STAGE761_COMMANDS`. Он вызывает существующие методы `App`
(`fleet_controller_start`, `fleet_open_selected_presentation`,
`fleet_recovery_continue`, `show_next`, `fleet_video_control`,
`show_assign_chairman`, `show_restore_all`) и не является вторым
координатором. В обычной сборке модуль не компилируется; финальный Release
собран без feature.

### Матрица 7.6.1

| ID | Условие | Фактический результат | Статус |
|---|---|---|---|
| C01 | Авария до показа | Не выполнялось | SKIP |
| C02 | Авария во время передачи | Не выполнялось | SKIP |
| C03 | Авария во время подготовки | Не выполнялось | SKIP |
| C04 | Авария при активном PowerPoint | Runtime пережил аварию Controller; `Continue` и проверка принятия runtime загрязнены внешними GUI-кликами | SKIP |
| C05 | Авария на шаге анимации | Не выполнялось | SKIP |
| C06 | Авария во время PDF | Не выполнялось; зависимость от известного PDFium-теста не проверялась | SKIP |
| C07 | Playing видео | Не выполнялось | SKIP |
| C08 | Paused видео | Не выполнялось | SKIP |
| C09 | Смена материала | Не выполнялось | SKIP |
| C10 | Авария во время Close | Не выполнялось | SKIP |
| C11 | Авария после завершения | Не выполнялось | SKIP |
| C12 | Авария во время записи recovery | Не выполнялось; fault injection не добавлялась | SKIP |
| C-AGENT | Авария/перезапуск Agent | Controller пережил аварию; Agent не перезапускался | SKIP |
| G15 | Restore при председателе | Не выполнялось | SKIP |

Итог: **0 PASS, 0 FAIL, 14 SKIP**. Независимость Controller/Agent доказана
отдельно (REAL PROCESS), но она не подменяет сценарные PASS.

### Проверки

- `cargo check --all-targets` — PASS.
- `cargo check --all-targets --features stage761-test-driver` — PASS.
- `git diff --check` — PASS; `python scripts/scan_ui_symbols.py` — PASS.
- Финальный Release собран без feature `stage761-test-driver`:
  `target\release\presentator.exe`, **80 266 240 байт**, 03.12.2026 14:37,
  SHA-256 **1C684744165F6C9DD39C3AE003A894FE8B1FEB3A2FFF147E91E9A675782E8A6B**.
- Полная регрессия не запускалась; известный PDFium FAIL
  `stage87_pdfium_cancel_allows_rename_and_reopen` остаётся вне 7.6.1.
- Временные профили `stage761*` удалены; тестовые процессы завершены.
  Копии журналов и recovery-файла сохранены в
  `target/stage761-evidence/` (не в Git).

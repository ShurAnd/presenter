# Пакет №6 FIX №6.1 — видимость и запуск Native PowerPoint на Agent

Дата: 06.12.2026. Ветка `v3.2`, исходный HEAD `4873eca`. Версия 3.2.0,
Fleet Protocol 4, `.fleet` 2, `.presentatorpack` v1 сохранены.

Подэтап FIX №6.1 восстанавливает запуск Native PowerPoint на Agent и
стабилизирует передачу от фоновой сцены к готовому показу. Встраивание
PowerPoint в Controller (SetParent/PptHost/Mixed DPI, «Этот компьютер»)
сохранено без изменений; FIX №6.2 не начинался.

## BUG-810-24 — регрессия запуска Native PowerPoint на Agent

### Проверенный путь

FIX №5 сделал `hide_slideshow` общим для всех режимов и добавил
`ShowWindow(SW_HIDE)`. На Agent окно показывалось по `PptEvent::Ready`,
скрывалось, а `reveal_windows` выполнял только `SetWindowPos` без
`SWP_SHOWWINDOW`/`ShowWindow`. Затем `confirm_slideshow_window` проверял
`IsWindowVisible` и возвращал «окно показа невидимо», после чего
`AgentShow::fail_current` закрывал runtime. Этот код-путь прослежен полностью.

Точная причина конкретного физического отказа не объявляется подтверждённой:
журнал Agent с этого стенда не предоставлен. Гипотеза объясняет регрессию
кодом, но окончательная физическая приёмка остаётся за владельцем.

### Разделение политик видимости

| Режим | Подготовка окна | Reveal |
|---|---|---|
| Native Agent | `hide_slideshow`: только `HWND_BOTTOM`, без `SW_HIDE` | `reveal_windows`: подтверждение, при необходимости `SW_SHOWNOACTIVATE`, затем Z-order |
| Локальный полноэкранный PowerPoint Controller | То же: окно видимо, но опущено за сцену | То же |
| Встроенный Controller (`local_ppt_windowed=true`) | `hide_slideshow_for_embed`: `SW_HIDE` до DPI preflight/SetParent | Ранний выход `is_embedded`, отдельная политика host |
| Classic | Как Native: без скрытия | Как Native |

`slideshow_prepare_hidden(windowed)` — единственная точка выбора политики;
`windowed` в `Req::Open` означает встраиваемый режим Controller. Native
PowerPoint, локальный полноэкранный показ и Classic больше не скрываются.

### Reveal: идентичность и восстановление видимости

`Host::reveal_windows(gen, hwnd, target)` теперь:

1. Проверяет поколение показа до любых действий с окном. Устаревший вызов
   возвращает `окно показа относится к устаревшему поколению`.
2. Проверяет `IsWindow`, класс (`screenClass`/`PPTFrameClass`) и PID
   управляемого PowerPoint **до** `ShowWindow`/`SetWindowPos`. Чужое или
   устаревшее окно не показывается даже на один кадр.
3. Восстанавливает видимость `SW_SHOWNOACTIVATE`, только если окно скрыто.
4. Выполняет `SetWindowPos` с `SWP_SHOWWINDOW` только при фактическом
   нарушении Z-order.
5. Подтверждает видимость, отсутствие `IsIconic`, PID/класс и геометрию
   целевого монитора через существующий `confirm_slideshow_window`.

Диагностика: `PPT_REVEAL_BEGIN`, `PPT_VISIBILITY_RESTORED`,
`PPT_REVEAL_ZORDER`, `PPT_REVEAL_CONFIRMED`, `PPT_REVEAL_FAILED`,
`PPT_PREPARE_VISIBILITY mode=native|embed`.

### Ограниченные повторные проверки

Временная невидимость окна после `Run` не считается потерей показа.
Координаторы Controller и Agent повторяют Reveal не дольше
`REVEAL_CONFIRM_TIMEOUT = 1200 мс` с интервалом `REVEAL_RETRY = 50 мс`
(чистая функция `reveal_retry_delay`). После срока используется прежний
`ppt_fail`/`fail_current` с конкретной причиной. Бесконечного ожидания,
второго координатора и новой очереди команд нет.

### Относительный Z-order фона и показа

`hold_slideshow_topmost` проверяет не только `WS_EX_TOPMOST`, но и фактический
порядок пары через `GetWindow(GW_HWNDPREV)`:

- показ не TopMost — однократно поднимается `HWND_TOPMOST`;
- сцена оказалась выше показа — однократно опускается непосредственно под
  показ (`SetWindowPos(stage, slideshow, …)`);
- корректный порядок не трогается: повторного `SetWindowPos` нет.

`reveal_windows` использует то же решение `z_order_fix`. Фон Agent остаётся
`AlwaysOnTop` и позади готового PowerPoint; попеременного поднятия сцены и
показа нет. `stage_topmost` по-прежнему отправляет команду только при смене
уровня окна. HOTFIX 8.4 (видео/libmpv/MFPlay) не менялся.

### Ошибка запуска и возврат фона

`AgentShow::fail_current` сохраняет уже показанную сцену
(`stage_sent && stage_window_ready()`), а `release_finishing` удерживает её до
подтверждённого освобождения runtime. Если сцена не создавалась, она не
выдумывается: основное окно Agent возвращается. Подключение Agent, кэш и
возможность повторного Open не затрагиваются. Controller показывает причину и
возвращается на фон существующим `ppt_fail`/`close_show`.

## Геометрия

Проверено без изменения параметров панели задач, Explorer и дисплеев:

- `display::list` использует `MONITORINFOEXW.rcMonitor` — полный монитор, не
  рабочую область;
- координаты физические, DPI каждого монитора учитывается Windows;
- `display::fit_hwnd` не трогает окно, если прямоугольник уже совпадает;
- сцена Agent получает `+1` точку по высоте существующим путём;
- `confirm_slideshow_window` допускает расхождение 4 px и проверяет целевой
  монитор.

## Проверки

- `cargo test ppt::` — 76 passed, 0 failed, 14 ignored.
- `cargo test agent_show::tests` — 60 passed, 0 failed.
- `cargo test commands::flow_tests` — 285 passed, 0 failed.
- `cargo test ppt_embed_tests` — 8 passed, 0 failed.
- `cargo test display::` — 4 passed; `cargo test screen::` — 3 passed.
- `cargo check --all-targets` — PASS.
- `git diff --check` — PASS.
- `python scripts/scan_ui_symbols.py` — PASS.
- Release — 81 260 544 байт, SHA-256
  `EA80332D55C8A6A49A00F9727026CC40337473074B7B15D69369520E113A6ED6`,
  дата 2026-12-06 11:15:28.

Добавлены проверки: `native_slideshow_is_not_hidden_and_reveal_restores_hidden_window`,
`reveal_accepts_only_current_generation_and_managed_window`,
`z_order_fixes_only_actual_inversion`,
`reveal_retry_is_bounded_and_keeps_transient_window_alive`,
`failed_launch_keeps_only_already_shown_background`.

## Ограничения и SKIP

- Реальная визуальная проверка на физическом Agent (фон → PowerPoint,
  отсутствие мелькания, повторный запуск после ошибки) — **SKIP** по
  ограничению автоматизации рабочего стола.
- Второй монитор, DPI 125/150 %, планшеты и длительная нагрузка — **SKIP**.
- Точная причина исходного физического отказа не подтверждена журналом; код-путь
  регрессии проверен и исправлен.
- FIX №6.2 (удаление/переработка SetParent/PptHost, Mixed DPI, «Этот
  компьютер») не начинался.
- Merger, тайм-синхронизация, самообновление и GUI не менялись.


## FIX №6.2 — удаление встраивания PowerPoint и локального участника Controller

Дата: 06.12.2026. Ветка `v3.2`. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2,
`.presentatorpack` v1. Владелец разрешил продолжить без физической приёмки
FIX №6.1; она остаётся **SKIP**.

### Архитектурное решение

Настоящее межпроцессное встраивание PowerPoint через `SetParent` удалено.
Причины: нестабильность межпроцессного host, аварийные завершения PowerPoint,
Mixed DPI Hosting, сложный жизненный цикл `PptHost` и регрессии Native
PowerPoint на Agent. Причинная связь SetParent с CFG-сбоем не доказана; это
архитектурное решение, а не подтверждённое устранение первопричины.

Новая роль Controller — управление мероприятием и предпросмотр. Controller не
является демонстрационным участником Fleet. В будущем FIX №6.4 добавит
необязательное отдельное операторское окно, не входящее в группу.

### Замечания FIX №6.1

- `reveal_windows` после `SetWindowPos` повторно читает фактический
  `GetWindow(GW_HWNDPREV)` и проверяет, что видимая сцена этого процесса не
  перекрывает показ. Иначе — `PPT_REVEAL_ZORDER_UNCONFIRMED` и ошибка Reveal,
  без ложного `Shown`. Отсутствующая/невидимая/чужая сцена не учитывается;
  `SetWindowPos` не повторяется, если порядок уже верный.
- HWND управляемого показа хранится в `managed_hwnd`. Фallback по классу
  `FindWindow` удалён; Win32-поиск требует уникального окна процесса и
  совпадения имени документа для `PPTFrameClass`. Несколько подходящих окон —
  `PPT_WINDOW_IDENTITY_AMBIGUOUS` и отказ. COM HWND проверяется по PID/классу;
  несовпадение — `PPT_WINDOW_IDENTITY_REJECTED`.
- Добавлены компактные события идентичности и Z-order; одинаковые состояния не
  пишутся каждый кадр.

### Удалённые компоненты

- `src/ppt_host.rs` (SetParent, PptEmbedder, Mixed DPI Hosting, host-геометрия,
  rollback/detach) и `src/ppt_embed_tests.rs`.
- Поля/состояния `ppt_embed*`, `operator_ppt_group/item/runtime/restore`,
  интерактивное встроенное превью и настройки `operator_ppt_interactive`,
  `operator_ppt_static_preview`. Старые JSON-поля безопасно игнорируются.
- `hide_slideshow_for_embed`, host-ветки закрытия, ожидание attach/detach,
  восстановление встроенного host, локальный seed Controller в UI/группе.
- Controller больше не открывает локальный PowerPoint для группы. Native
  PowerPoint на Agent и Classic остаётся обычным оконным/полноэкранным COM-
  показом.

### Controller без локального слайд-шоу

- Состав группы — только выбранные Agent. «Этот компьютер» удалён; локальные
  счётчики готовности и ошибок не участвуют в N/N.
- При отсутствии выбранных устройств показ не запускается, выводится
  «Выберите устройства на панели «Цели показа»».
- Двойной клик, Enter, Shift+1…9 и кнопки запуска в Controller маршрутизируются
  в групповой запуск, а не в локальный показ.
- Кнопки «Фон», «Часы», «Таймер» и Close адресуются только Agent; локальная
  сцена/фон на Controller не создаются.
- Статическое превью, миниатюры, Raster, PDFium, изображения и офлайн-пакеты
  сохранены. Локальный COM-документ предпросмотра не является slideshow.

### Настройки, Recovery и Restore

- Старые настройки Controller читаются без ошибки; устаревшие поля не
  запускают локальный показ.
- Сохранённое мероприятие фильтрует `LOCAL_TARGET`: реальные Agent, их
  `show_id`, материал, позиция и retired-очистка сохраняются. Если удалённых
  участников не было, группа не создаётся и показ не подменяется запуском на
  всех подключённых Agent.
- Recovery не открывает локальный PowerPoint и не ждёт его подтверждений.
- Restore восстанавливает только реальные Agent; отдельный операторский
  runtime и ожидание attach удалены.

### Проверки

Целевые модули: `show_coordinator`, `commands::flow_tests`, `ppt`,
`agent_show`, `preview`, `preview_app`, `ui_operator`, `ui_fleet`,
`ui_fleet_agent`, `screen`, `stage`, `background`, `display`, `config`,
`fleet::recovery`, `raster`. Итог без двойного подсчёта:
**883 PASS**, **15 ignored**, 0 FAIL. `cargo check --all-targets`,
`git diff --check`, `python scripts/scan_ui_symbols.py` — PASS.
Release: **81 179 136 байт**, SHA-256
`BBC58DB06D60E01F2EF74D59F4CA7FD8555A78FFCEF387DD7078CC67E94E3516`,
дата 2026-12-06 14:19:36. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2 и
`.presentatorpack` v1 сохранены.

Удалённые тесты: `ppt_embed_tests` (8) проверяли исключительно SetParent/host и
неприменимы. Тест локального двойного клика заменён проверкой отсутствия
локального показа; тесты операторского restore и локального recovery удалены.
Общие проверки поколений, COM, Close, HWND и восстановления сохранены и
адаптированы.

### SKIP

- Реальная визуальная проверка Native PowerPoint на Agent, фона и Reveal.
- Два физических Agent, DPI 125/150 %, второй монитор, 24 устройства.
- Реальная проверка отсутствия мерцания/перекрытия фона.
- Физическая приёмка FIX №6.1 остаётся невыполненной.


## FIX №6.3 — независимая групповая навигация и последовательные анимации

Дата: 06.12.2026. Ветка `v3.2`. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2,
`.presentatorpack` v1. Физическая приёмка FIX №6.1/6.2 остаётся **SKIP**.

### Независимая модель

- Намерение оператора (Next/Previous/GoTo/Sync) больше не связано с локальным
  PowerPoint Controller.
- Групповая цель (`ActiveShow.target_slide/target_click`) принадлежит
  координатору; фактические позиции и ClickIndex/ClickCount принадлежат
  конкретным Agent.
- `NavigationPlan` больше не содержит локальных целей, операторского runtime и
  локальных медиакоманд.
- Controller не создаёт `OperatorRuntime`; `LOCAL_TARGET` сохранён только как
  маркер совместимости при чтении старых мероприятий и отбрасывается при
  запуске группы. Группа без удалённых Agent не создаётся.
- Каждый Agent имеет отдельную ожидающую операцию и inflight; медленный или
  отключённый Agent не блокирует остальных.

### ClickCount без локального PowerPoint

Источник — подтверждённые Native Agent: текущий слайд, ClickIndex, ClickCount,
фаза Shown и материал/show_id. Raster не участвует в анимационном источнике и
не считается отставшим из-за отсутствия ClickIndex. Если Native-участников
нет, навигация идёт по номерам слайдов (полностью Raster-группа).

Политика:

- `None` не равен нулю; при неизвестном ClickCount следующий шаг не угадывается
  и переход на следующий слайд не выполняется;
- конфликт разных ClickCount одного слайда блокирует анимационный шаг, а не
  выбирает произвольный максимум;
- ClickCount предыдущего слайда не применяется к новому;
- явный GoTo/миниатюра/Restore/Sync остаются абсолютными;
- обычные слайды без анимаций используют прежний быстрый путь COM.

### Agent: конечная цель и новые команды

`GotoRequest.click` для последовательной команды остаётся конечной целью.
Промежуточный шаг выполняется COM worker, но не заменяет цель: 0→1→2→3→4
проходит через все шаги и подтверждается только на 4. `goto_request_seq` даёт
каждому внутреннему COM-вызову отдельный request_id, поэтому поздний
GotoCompleted предыдущего шага не подтверждает следующий. Новая команда,
пришедшая во время старой последовательности, имеет приоритет и не
перезаписывается старым продолжением. Отсутствие прогресса останавливает
последовательность с диагностикой, без подмены абсолютным GotoClick.

### Устаревшие события

`on_operator_position` и локальные обработчики удалены. Для оставшихся
удалённых путей любая нормализация цели выполняется только после проверки
show_id/session/show_id материала/закрытия. Устаревшие `GotoCompleted`,
PresentationState, chairman epoch и Close не меняют новую цель, target_click,
target_click_count, подавление повторов и восстановление.

### HWND

- fallback после `Run` исключает окна, существовавшие до запуска;
- COM HWND принимается только после проверки PID и класса/заголовка документа;
- неоднозначный или чужой screenClass отклоняется;
- `managed_hwnd` обновляется при подтверждённой смене окна и передаётся runtime
  событием `WindowChanged`; старый HWND больше не используется;
- повторное обнаружение выполняется только при живом управляемом документе;
  неизвестное состояние не выдаётся за восстановление;
- `PPT_HWND_REPLACED`, `PPT_HWND_REDISCOVERY_STARTED`,
  `PPT_HWND_REDISCOVERY_UNCONFIRMED`, `PPT_WINDOW_IDENTITY_*` пишутся без
  повторов каждый кадр.

### Проверки

Целевые модули: `show_coordinator` 186, `commands::flow_tests` 279, `ppt` 79
(14 ignored), `agent_show` 84 (1 ignored), `preview` 80, `preview_app` 14,
`ui_operator` 44, `ui_fleet` 24, `ui_fleet_agent` 1, `screen` 3, `stage` 0,
`background` 8, `display` 4, `config` 9, `fleet::recovery` 13, `raster` 15,
`fleet::protocol` 27, `fleet::controller` 10. Итог без двойного подсчёта:
**880 PASS**, **15 ignored**, 0 FAIL. `cargo check --all-targets`,
`git diff --check`, `python scripts/scan_ui_symbols.py` — PASS.

Удалены тесты, проверявшие локальный OperatorRuntime/локального участника
(около 40 сценариев). Сохранены и адаптированы тесты поколений, stale
operation, Close, restore, Native/Raster, председателя и фактической позиции.
Добавлены тесты конечной цели 0→1→2→3→4, защиты новой команды, отсутствия
прогресса, stale-полей, Unknown/Conflict ClickCount, полностью Raster и
смешанной группы, нового HWND и исключения preexisting screenClass.

Release: **81 171 456 байт**, SHA-256
`EF7CA89937488CA30E2D9D4E86B7A4AFF5A77BED4CBA2879E9A4E97CFED827CA`,
дата 2026-12-06 15:08:45. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2 и
`.presentatorpack` v1 сохранены.

### SKIP

- Реальная визуальная проверка последовательных анимаций, With/After Previous,
  триггеров, гиперссылок, встроенного видео и председателя.
- Два физических Native Agent и 24 устройства; DPI 125/150 %.
- Реальный экранный HWND при живом документе после смены окна.
- Физическая приёмка FIX №6.1/6.2 остаётся невыполненной.

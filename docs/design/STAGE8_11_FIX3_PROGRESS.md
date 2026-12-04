# Пакет №6 FIX №3 — отзывчивость навигации и закрытие фона Agent

Дата: 04.12.2026. Ветка `v3.2`. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2,
`.presentatorpack` v1 сохранены. Успешно принятые изменения FIX №2 не откатывались.

## BUG-810-12.2 — задержки встроенного PowerPoint

### Установленная причина

`Bridge::command_inner` после каждого `Next`/`Previous`/`Goto`/`GotoClick`
выполнял до отправки `GotoCompleted`:

- `Presentation.Saved`;
- чтение `SlideIndex`;
- чтение `ClickIndex`/`ClickCount`;
- полный `media_report` с перебором фигур и медиа.

`GotoCompleted` отправлялся только после всего этого. Дополнительно
`ShowCoordinator::on_operator_position` освобождал `expected` уже при
совпавшем `Pos` до `GotoCompleted`, а неожиданный `Pos` очищал `expected` и
`pending`. Поэтому следующая команда либо ждала диагностику, либо теряла
подтверждение и могла откатывать цель. Обычная очередь также могла отдать
`PreviewExport`/`MediaPoll` раньше priority-навигации.

### Новая модель

- Fast path: transition → чтение фактических `SlideIndex`/`ClickIndex`/
  `ClickCount` → `Pos`/`Click` → `GotoCompleted`.
- `Presentation.Saved` и `media_report` отложены. Они выполняются только после
  120 мс тишины в priority-очереди (`NAV_DIAGNOSTICS_IDLE`), затем очередь
  возвращается к отложенным `PreviewExport`/`MediaPoll`.
- `PreviewExport` и `MediaPoll` во время серии навигации откладываются; уже
  выполняющийся COM-вызов не прерывается.
- Одна фактическая COM-операция. `pending` хранит только последнюю цель.
  `expected` освобождают только `GotoCompleted`, ошибка или timeout.
- Наблюдаемый `Pos` больше не освобождает `expected` и не очищает `pending`.
  Промежуточные и запоздавшие позиции не откатывают цель и не запускают
  повторную рассылку.
- Timeout отображается диагностикой; UI снимает ожидание через
  `operator_command_failed` и заново сверяет фактическую позицию. Новая
  команда остаётся одной последней pending-целью; работающий COM-вызов не
  прерывается. Если сам COM worker завис, команда ждёт его завершения, но
  логическое ожидание больше не бесконечно.
- Сохранены HOTFIX 6.7.6 (последовательные `View.Next/Previous`), абсолютный
  `GotoClick` для догоняющей синхронизации, гиперссылки, встроенное медиа,
  председатель, `NavigationPlan` и `OperatorRuntime`.

### Измерения

В COM worker добавлены метки `[ComTiming]`:

- `request kind=... apply_ms=... emit_ms=... total_ms=...`;
- `command kind=... transition_ms=... position_ms=... total_ms=...`;
- `nav_diagnostics saved_ms=... media_ms=... total_ms=...`;
- существующие метки `[Preview] export ... elapsed=...ms`.

`OPERATOR_NAV_STARTED` координатора означает постановку команды, а
`[ComTiming]` — фактическое выполнение в worker. Реальные численные замеры
на встроенном PowerPoint в этом прогоне — **SKIP**: автоматические клики,
ввод и создание полноэкранных тестовых окон без разрешения владельца не
выполнялись.

## BUG-811-04 — закрытие фоновой сцены Agent

### Причина

`ppt::grab_esc(self.current.is_some())` включал глобальный Escape только при
открытом материале. `close_local` обрабатывал `current`/`finishing`, но не
самостоятельный фон без материала. Поэтому двойной Escape не мог закрыть
экран после команды «Фон», завершения презентации/PDF/видео/изображения.

### Реализация

- `background_scene_active` определяет только самостоятельный фон: сцена
  видима, нет `current`/`finishing`/`queued_open`, сцена отсутствует или имеет
  `SceneKind::Background`. Часы и таймер исключены.
- `grab_esc` включается и для такого фона. Используется существующий детектор
  двух нажатий `DOUBLE_ESC`; автоповтор не создаёт второе нажатие, позднее
  нажатие начинает новый интервал.
- `close_background_scene` — единый путь для двойного Escape и двойного
  щелчка: очищает `scene`, `pending_scene_ack`, `keep_stage_after_close`,
  `bg`, `esc_at`, скрывает сцену и возвращает управляющее окно Agent.
- В `stage_window` двойной щелчок по фону проверяется через `Response` только
  при `background_scene_active`; активный PowerPoint, PDF, изображение, часы и
  таймер не затрагиваются.
- При открытии материала или новой сцене сбрасываются незавершённая
  последовательность Escape и локальное уведомление.
- Новый Agent отправляет совместимый `SceneStatus`: `operation_id=0`,
  `accepted=false`, `applied=false`, `error=None`. Старый Controller считает
  его устаревшим; новый Controller очищает `confirmed`, снимает `pending` и
  ставит `locally_closed`, поэтому скрытый фон не считается подтверждённым.
- `scene_reconcile_now` не воскрешает локально закрытый фон после reconnect.
  Новая явная команда «Фон»/«Часы»/«Таймер» снимает `locally_closed`.

### Проверки

- `ppt::` — **71 passed, 14 ignored**.
- `show_coordinator::tests` — **222 passed**.
- `agent_show::tests` — **58 passed**.
- `ui_fleet::tests` — **24 passed**.
- `commands::flow_tests` — **284 passed**.
- `cargo check --all-targets` — PASS.
- `git diff --check`, `python scripts/scan_ui_symbols.py` — PASS.
- Реальный визуальный smoke встроенного PowerPoint, двойного клика/Escape,
  DPI и физических Agent — **SKIP**: автоматические клики/ввод и
  полноэкранные окна без разрешения владельца не выполнялись.
- Release: `target\release\presentator.exe`, 81 263 616 байт, SHA-256
  `628EDB9C9B99F33552F4E591506F1748F82CB8186C382221FA5FA28460A83050`,
  дата 2026-12-04 08:36:46. Сборка выполнена один раз.

## Ручной чек-лист

1. Встроенный PowerPoint: 20 быстрых Next, 20 Previous, чередование, переход
   через несколько слайдов; удалённые Agent не должны опережать оператора.
2. Повторить на анимациях первого/последнего слайда, гиперссылке, медиа,
   миниатюрах и при задержанном preview export/media_report.
3. Проверить Close во время навигации, timeout, потерянный GotoCompleted,
   запоздавший Pos и председателя; mixed Native/Raster.
4. Agent: фон без материала — одно Escape оставляет, два закрывают; позднее
   второе нажатие не закрывает; двойной щелчок закрывает, одиночный нет.
5. Повторить после удалённого Close, после завершения PPTX/PDF/видео/
   изображения; проверить возврат окна Agent, Online, повторную команду
   «Фон» и отсутствие самовосстановления.
6. Проверить, что часы/таймер и активный материал сохраняют прежний Escape;
   двойной щелчок не закрывает активный показ.

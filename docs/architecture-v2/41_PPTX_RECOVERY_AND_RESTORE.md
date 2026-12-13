# Пакет №13.3 — Reconnect, Restore и рабочие процессы оператора

Дата: 13 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `3e05ec4fcff1bf611ffabdfd003227d2171f31d0`.

Статус: **технически завершён в проверенном объёме; ожидается внешнее ревью**.
Физическая приёмка владельцем и перечисленные ниже PENDING остаются отдельными этапами.
Release/artefact данные зафиксированы в этом документе и внешнем review manifest.

## 1. Результат

- Восстановление использует существующие Application Runtime, ShowRuntime,
  PlaybackRuntime, ShowCoordinator, ParticipationService и RecoveryService.
  Второй координатор или отдельный recovery runtime не создавался.
- Reconnect, перезапуск Agent, RestoreDevice, RestoreAll, late join и повторное
  включение используют индивидуальный RecoveryState каждого участника. Material
  readiness предшествует Open; текущий absolute target заменяет сохранённую позицию.
- Unsent relative NativeAction отменяются при offline/session change/OFF. Sent
  Unconfirmed не повторяется и требует fresh observation/reconciliation.
- OOXML recovery восстанавливает материал и слайд без преобразования semantic step
  в Native ClickIndex. Неизвестная фаза публикуется как
  `slide_observed_animation_unknown` / `visual_phase_unknown`.
- Исправлены остаточные замечания №13.2: dispatch baseline, единый timeout,
  учёт skipped participants и защита projection от старых terminal results.
- Автоматические profile names ограничены с учётом дочернего Lab suffix; startup
  diagnostics больше не блокируются MessageBox при ошибке профиля.
- Подтверждение LARGE preview resource меняет preview generation и автоматически
  заменяет временный thumbnail без повторного выбора материала.
- Controller получил native Tauri Drag & Drop через существующий `add_materials`.

## 2. Авторитетное состояние

Application Runtime владеет desired material/slide и пользовательскими намерениями.
Операторский OOXML Player предоставляет observed slide/step. Каждый Agent предоставляет
собственные session/show/material/slide/click observations.

| Состояние | Источник и применение |
|---|---|
| Desired slide | ShowCoordinator; обновляется, пока Agent offline/recovering |
| Operator observed slide | OOXML/StageHost observation; не заменяется requested target |
| OOXML semantic step | Только модель tracked animation groups OOXML |
| Native ClickIndex | Только подтверждённый Native observation |
| Recovery target | Текущие material identity и absolute slide, не старый queued Next |
| Recovery result | Per-Agent material/mode/slide/focus/animation detail |
| Unknown visual phase | Явное состояние, не ошибка Raster и не confirmed full sync |

`semantic_native_mapping_known=false` для OOXML→Native. Совпадение slide или ClickIndex
не доказывает идентичность всех активных эффектов PowerPoint.

## 3. Остаточные замечания №13.2

### Dispatch baseline

Queued NativeAction сохраняет исходный intent identity, но непосредственно перед
`Queued → Planned` получает baseline из актуального `Participant.current_position` и
`current_click`. Поэтому предыдущая операция, изменившая ClickIndex, влияет на оценку
следующей: AnimationStarted/PreviousStep, same-click correction и unexpected slide
не используют устаревший baseline.

### Единый timeout

`native_action_status()` и `expire_native_actions()` вызывают один
`unconfirm_native_action()`: terminal Unconfirmed, отмена оставшегося per-Agent
backlog, RequiresReconciliation и VisualPhaseUnknown. Просроченное действие не
повторяется. Late ACK может дать fresh observation, но не воскрешает relative queue.

### Полнота результата и stale projection

Для semantic intent bounded map различает Pending(operation), Skipped, NotRequired
и Terminal(result). Agent, пропущенный из-за Busy/readiness/capability/offline,
остаётся в результате и получает RequiresReconciliation. Aggregate API добавляет
`requires_reconciliation`; ответ одного Agent не подтверждает остальных.

`NativeParticipantNavigation.last_operation_id` и проверка более новых pending
операций не позволяют старому terminal перезаписать last_outcome, ACK, visual unknown
или текущий статус нового намерения. Terminal history остаётся ограниченной 64.

## 4. Reconnect/session lifecycle

1. Fleet авторизация связывает стабильный AgentId с новым SessionId.
2. Старые session/show/group/material/epoch/operation statuses отклоняются.
3. Initial Idle нового процесса очищает только retired resources этого Agent.
4. Recovery сохраняет desired show и ждёт подтверждённой material readiness.
5. Существующий ресурс с нужной identity используется повторно; лишний Open не
   отправляется. Чужой/отсутствующий resource проходит существующий Close/Open lifecycle.
6. Shown подтверждает material/mode; затем отправляется актуальный absolute slide,
   если фактическая позиция отличается.
7. Native/Raster observations завершают recovery отдельно для каждого устройства.

Offline Agent не накапливает Next/Previous. Оператор и другие участники продолжают
навигацию; recovery request всегда читает последний target. Close, material change,
OFF, Role Switch и shutdown отменяют соответствующие recovery intents.

RestoreDevice и RestoreAll не возвращают вручную исключённого Agent. Повторный ON
использует существующий recovery route. Late join при `show_enabled=true` ждёт trust,
readiness и открывает текущий material/slide. Standalone→group сохраняет OOXML
PlayerInstance/EngineGeneration через LocalRebind.

## 5. Native animation restoration

Для Native operator/доказанного Native authority сохранён прежний маршрут:

`restore_click → target_click/target_click_count → GoToClickAbsolute → correlated status`.

Для OOXML operator этот маршрут запрещён: `restore_selected()` очищает неподтверждённый
click, а `on_recovery_status()` использует только slide. Состояние отстающего Agent не
становится эталоном оператора. Raster получает material/profile/export version/PNG/slide
и не получает Native animation actions.

Результат Native OOXML recovery разделяет:

- material/mode/slide восстановлены;
- `slide_observed_animation_unknown`;
- VisualPhaseUnknown или RequiresReconciliation при неопределённом результате;
- focus Unconfirmed отдельно от подтверждённой позиции.

Сложные transforms, media/triggers и точная активная CSS/COM фаза — Partial support.
Полная визуальная эквивалентность всех PowerPoint animations не заявляется.

## 6. Очереди и диагностика

Сохранены пределы: local FIFO 32, Native global 32, per-Agent 4 и один in-flight,
OOXML operations 32, outbound 256 = 222 normal + 34 critical, terminal history 64.
Recovery повторы Open ограничены тремя; новый неограниченный backlog не создан.

`RESTORE_88` теперь содержит monotonic `elapsed_ms`. Native terminal traces сохраняют
AgentId/operation/intent/result. PreviewHost публикует фактические dimensions ресурса.
Технические identity остаются в журнале и расширенной диагностике, компактный список
устройств показывает восстановление, slide/unknown/reconciliation/offline/error.

## 7. Ошибка длины профиля

Конкретный источник: `scripts/test_ooxml_player.ps1` и аналогичная строка в
`scripts/test_embedded_player.ps1`. Например, сценарий с
`Prefix=package121-debug-long-animation` формировал:

`ooxml-player-package121-debug-long-animation-235959-12345` — 57 символов.

`presentator-storage::profile::validate_name` правильно возвращал ошибку лимита 48.
`bootstrap::run()` вызывал `MessageBoxW` до обработки `--embedded-player-probe` и
затем возвращал `Ok(())`; runner ждал маркер до ручного OK.

Исправление:

- общий `scripts/test_profile.ps1` сохраняет допустимые символы и ограничивает parent
  35 символами, чтобы `-lab-agent-10` помещался в 48;
- если имя длиннее, сохраняется префикс и добавляются 12 hex SHA-256 полного имени;
  это не простое обрезание и различает timestamp/PID/полный Prefix;
- probe/lab startup ошибка идёт в журнал/stderr и завершается ненулевым кодом без
  MessageBox; обычный пользовательский запуск сохраняет понятный диалог.

Проверка примера: новый parent `ooxml-player-package12-88fa1d621101` — 35,
child — 48; два разных полных имени дали разные profile names. Отдельный запуск с
49-символьным профилем и `--application-probe` завершился кодом 1 за 0,8 с без OK.

## 8. Preview quality

Подтверждённый code route дефекта: `PreviewSnapshot.ready` означал готовность исходника,
а не LARGE JPEG. Frontend мог запросить LARGE до завершения COM/PDF preparation,
исчерпать retry и показать 320×180 fallback. Запись LARGE в cache не меняла
`preview_generation`, поэтому ресурс мог оставаться низкого качества до reselect/resize.

Теперь PreviewHost проверяет фактически читаемый resource не чаще одного раза в 250 мс
и отправляет `PreviewCommand::ObserveResourceReady` с generation/material/SHA/slide.
PreviewService принимает только актуальную identity и меняет generation при переходе
`resource_ready=false → true`. `PreviewUrlManager` загружает новый resource и отзывает
старый Blob URL; late generation отбрасывается.

Политика качества сохранена: thumbnails 320×180, static central preview до 1920×1080,
active PPTX — OOXML Player, video — существующий native engine. Raster export quality,
cache format/version и размер очередей не изменены. Постоянного 4K rendering нет;
virtualization/lazy loading/three concurrent Tile jobs сохранены.

Исходная непостоянная визуальная проблема не воспроизводилась на baseline как отдельный
screenshot case. Причина подтверждена маршрутом readiness/generation; проверенные GUI
traces и размеры перечислены в результатах ниже.

## 9. Native Drag & Drop

`frontend/src/App.tsx` использует один
`getCurrentWebviewWindow().onDragDropEvent` в Controller role:

- enter/over включают компактный overlay «Добавить материалы / Отпустите файлы»;
- leave/drop скрывают его; drop один раз вызывает существующий
  `UserCommand::AddMaterials` со всеми paths;
- cleanup отменяет subscription при unmount/reload/Role Switch;
- Agent role не монтирует Controller handler;
- file picker, file validation, SHA-256, preparation, duplicate policy, preview/sync
  и ограничения размера остаются в существующем Rust workflow.

HTML5 DataTransfer и произвольный filesystem/shell capability не используются.
`core:default` сохранён. Основной надёжный target — окно Controller и панель материалов.
Поведение непосредственно над native video child HWND требует физической проверки:
native surface может не передавать WebView те же enter/leave события.

## 10. Проверки

Baseline: HEAD совпал; tracked tree был чист, 17 untracked screenshots владельца
сохранены. Baseline Application/API 40/40, Agent lifecycle, Role Switch и
ShowCoordinator 184/184 PASS. Первый baseline OOXML GUI запуск на default profile
достиг timeout и не засчитан.

Финальные технические проверки текущего дерева:

- `cargo check --locked`, workspace, workspace all-targets: PASS;
- feature checks `custom-protocol`, `stage761-test-driver`: PASS;
- ShowCoordinator: **189/189 PASS**;
- OOXML Host: **16/16 PASS**;
- profile/lab naming: **8/8 и 6/6 PASS**; startup regression **1/1 PASS**;
- frontend typecheck, store/preview/OOXML selftests, production build: PASS;
- Debug Application probe, Application API **40/40**, shell/executor,
  Agent lifecycle/stage, Role Switch, WebView2: PASS;
- реальный WebView2 PDF: LARGE readiness/generation для страниц 1→2→3, `presented=true`,
  Open **828 мс**, Next **927 мс**, GoTo **827 мс**; Controller/Agent production probes PASS;
- штатный `scripts/build_release.ps1 -SkipTests`: PASS; Release Application probe,
  Application API **38/38**, shell/executor, Agent lifecycle/stage, Role Switch,
  Controller/Agent production probes и WebView2: PASS;
- UI symbol scan и `git diff --check`: PASS.

Первый recovery Lab runner остановил Raster вместо назначенного Native из-за выбора
процесса по порядку запуска. Probe честно завершил RestoreAll timeout; FAIL сохранён
в истории проверки. Runner исправлен на выбор Native по фактическому COM_OPEN/AgentId.

Повторный реальный Lab подтвердил остановку только Native, новый SessionId и тот же
AgentId/профиль, переход оператора на слайд 3 во время offline и восстановление Native
material/slide 3 за **6,711 с** (повтор — **6,188 с**) без смены OOXML EngineGeneration.
`RESTORE_88` публикует `slide_observed_animation_unknown`.

Смешанный RestoreAll на одном мониторе не засчитан: Raster получил GOTO 3, PNG был
декодирован (`frame=Some((3,true))`, `stage_ready=true`), но `shown` остался 2: перекрытый
окном Native PowerPoint Raster HWND не получил новый WM_PAINT; результат честно
Unconfirmed. Принудительный focus другого экрана или подтверждение по cache не
использовались. Same-host mixed paint и RestoreAll на раздельных физических экранах —
PENDING. Release PDF/OOXML GUI, бездиалоговый invalid profile и отдельный реальный
Native+Raster navigation Lab PASS: Native ACK **180 мс**, оба участника подтвердили слайд 2,
queues/correction/reconciliation = 0, Close **172 мс**. Первый Release Lab запуск использовал
`stage12_three_slides.pptx` вместо long-animation fixture и был отклонён assertion; повтор с
правильным `long-animation.pptx` PASS.

Полный `cargo test`, Clippy, audit, полный Fleet Lab и Vinteo smoke не запускались.

Release EXE: `target/release/presentator.exe`, один встроенный Tauri frontend для обеих ролей.
Размер и SHA-256 приведены в метриках. Review traces/screenshots находятся в
`review_packages/Presentator_package133_review/evidence/` и не входят в Git.

## 11. Метрики

Все интервалы monotonic внутри соответствующего процесса. Network ACK не считается
полной визуальной задержкой.

| Метрика | Подтверждённое значение |
|---|---|
| Release EXE size | 108 009 472 байт |
| Release EXE SHA-256 | `a061c9b03c73bc235842402bbf4f3d33e39f18c8a297c7d2e7c4c22a48ffc97c` |
| Invalid diagnostic profile | exit 1 за 0,8 с, без MessageBox |
| Native restart → material/slide 3 | 6,711 с; повтор 6,188 с |
| RestoreDevice command → confirmed slide 3 | 6,711 с; повтор 6,188 с |
| OOXML EngineGeneration during Native recovery | сохранена |
| Same-host Raster paint | PENDING: desired PNG3 готов, WM_PAINT не подтверждён |
| Generated parent/child profile | 35/48 символов |
| Local/per-Agent/global Native limits | 32/4/32 |
| OOXML operations/outbound | 32/256 |
| Navigation history | 64 |
| Correction attempts | не более 1 |
| PreviewHost resource probe interval | 250 мс |
| PDF central resource / thumbnails | 1527×1080 / 255×180 (aspect fit) |
| PDF Open / Next / GoTo + presented | 828 / 927 / 827 мс |
| PDF diagnostic process tree, 2 Debug runs | 410,1–416,4 МиБ; 17,19–41,41% одного CPU core |
| Release PDF process tree | 363,2 МиБ; 14,84% одного CPU core |
| Release OOXML Open / Next / Close | 1643 / 70 / 70 мс |
| Release mixed NativeAction dispatch → ACK | 180 мс |
| Release mixed Native/Raster terminal queues | 0/0; correction 0; reconciliation=false |
| Release mixed Close | 172 мс |
| Thumbnail/LARGE bounds | 320×180 / 1920×1080 |

Значения получены из финальных Debug/Release traces. RestoreAll на раздельных физических
экранах, время native Drag & Drop и сравнительный baseline RAM/CPU не измерялись.

## 12. Physical checklist и PENDING

- Два физических Native Agent на отдельных компьютерах: PENDING.
- Pixel-level visual sync и сложные PowerPoint animations: PENDING/Partial.
- DPI 100/125/150%, несколько мониторов, resize/zoom и длительная нагрузка: PENDING.
- Реальный Drag & Drop из Проводника, несколько файлов, active PPTX/video,
  drop после Role Switch/reload: PENDING до физического GUI сценария.
- Drop непосредственно над native video HWND: PENDING.
- Точная video position после повторного включения Agent: прежнее ограничение,
  крупная видеосинхронизация в пакет не входила.
- Физическая приёмка владельцем: PENDING.

## 13. Handoff №13.4

Следующий пакет — Chairman authority и передача управления:

1. Назначение/передача/возврат authority с monotonic AuthorityEpoch и явными ACK.
2. Отмена pending local/Native/recovery operations прежнего authority без replay.
3. Синхронизация OOXML operator с фактическими действиями председателя; semantic
   step по-прежнему не присваивается Native ClickIndex.
4. Chairman во время reconnect/RestoreDevice/RestoreAll и ручного OFF/ON.
5. Возврат оператора к актуальному материалу/слайду без пересоздания OOXML Player.
6. Комплексная проверка нескольких Agent, включая медленный/offline Native и Raster.
7. Сохранить Close priority, bounded queues, manual exclusion и подтверждённый shutdown.

Hyperlinks/triggers/media №14 и пилотная эксплуатация №14.5 в этот пакет не входили.

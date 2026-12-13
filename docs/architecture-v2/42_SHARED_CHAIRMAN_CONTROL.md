# Пакет №13.4 — Shared Chairman Control и пользовательские исправления

Дата: 14 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4. Baseline HEAD: `e0234f843ba48eebea9f5455644730e34128ab10`.

Статус: технически завершён в проверенном объёме. Физические сценарии,
которые не были выполнены или не подтверждены, остаются PENDING и не заменяются
unit tests. Полная перемежающаяся серия двух физических источников и новая native
область Drag & Drop требуют внешней физической приёмки.

## 1. Shared Chairman model

Controller сохраняет постоянные административные полномочия и постоянное право
навигации. Назначение одного Native Agent председателем добавляет второй
разрешённый источник навигации. Назначение не блокирует Operator, а действие
Operator не отзывает назначение и не меняет `AuthorityEpoch`.

Сохраняются один Application Runtime, PlaybackRuntime, ShowRuntime и
ShowCoordinator. `ControlSource::Chairman(agent)` описывает назначенного
владельца дополнительного права; он не означает, что каждое новое действие
произошло от этого Agent. `TargetOrigin` различает Operator command, Chairman
observation, local observation, recovery, synchronization и Agent telemetry.

- Operator: Next/Previous/GoTo, выбор материала, Open/Close, назначение/снятие,
  Restore, participation и остальные административные команды.
- Appointed Chairman: существующая Native PPTX navigation текущего материала.
- Ordinary Agent не получает нового права изменять общую цель.
- Видео и embedded media сохраняют прежние ограничения; №14 не начинался.

`navigation_availability`, Next/Previous/GoTo, semantic local navigation и
NativeAction больше не отклоняют Operator из-за активного Chairman. Closing,
engine/session/show/material/generation/epoch, capability и queue guards
сохранены. Аналогичные запреты удалены из Legacy Native adapter; pending adapter
operations по-прежнему не прерываются обратной коррекцией.

## 2. Единый порядок и anti-echo

Operator проходит существующий bounded semantic FIFO: Application Runtime →
LocalStep → OOXML outcome → per-Agent Native/Raster dispatch. Назначенный
Chairman входит в получатели Operator actions наравне с другими участниками.

Chairman input в Protocol 4 является наблюдением уже исполненной Native
позиции, а не явным отдельным Next/Previous intent. `AgentShow` по-прежнему
сохраняет только последнюю неподтверждённую позицию. Поэтому протокол не
гарантирует каждый отдельный одновременный click и не превращает произвольное
изменение ClickIndex в доказанное пользовательское намерение. Protocol 4 не
изменён.

Для принятого Chairman observation Controller обновляет существующую absolute
цель и исключает исходного Agent из обратного GoTo. Затем Runtime выдаёт
OOXML absolute GoTo как automatic correction с новым EffectId. Такая operation
не регистрируется как второй пользовательский navigation intent; её terminal
outcome не вызывает повторный Fleet dispatch. Cursor содержит только последнюю
обработанную `(AgentId, SessionId, AuthorityEpoch, sequence)` identity.

Если Native ClickIndex > 0 на том же слайде, raw значение не присваивается OOXML
step. При совпадающем слайде не выполняется GoTo, который мог бы откатить OOXML
фазу; журнал публикует `visual_phase_unknown`. При смене слайда допустима
безопасная абсолютная позиция, но полная визуальная эквивалентность не заявлена.

На Agent результаты Controller GoTo и NativeAction обновляют baseline и не
создают ChairmanNavigation. Duplicate/stale sequence, session/show/material/
epoch и generation сохраняют существующие отклонения. Close сохраняет приоритет;
старые события не открывают презентацию повторно.

## 3. Authority lifecycle и GUI

Назначение использует существующие AgentId, authorized SessionId, participation,
Native capability, material readiness, show identity, AuthorityEpoch и ACK.
Pending assignment, смена A→B, снятие, offline/reconnect и Restore не создают
второго Chairman или второго Runtime. Reconnect сам по себе не восстанавливает
старое право.

`CancelChairman` теперь снимает как pending, так и активное назначение через
существующий revoke lifecycle. Обычное участие Agent сохраняется. Совместимый
`CaptureControl` остаётся alias, но основной GUI показывает только «Снять
председателя».

Application API 1 получил optional `ActiveShowDto.chairman_agent_id` и
`chairman_status`. Существующий компактный список устройств показывает активного/
назначаемого/недоступного/восстанавливаемого Chairman и ошибку назначения.
Readiness кнопок и клавиатура используют общий Runtime navigation contract.

## 4. Подтверждённая причина размытого PPTX preview

Baseline воспроизведён на обычном production Release Controller без Fleet и
Agent. Новый 35-слайдовый PPTX показывал размытый первый и последующие слайды;
в cache были только файлы 320×180, LARGE-файлы отсутствовали.

Причины состояли в маршруте выбора, а не в PDF renderer:

1. React `selected()` визуально показывал первый материал, но Runtime не получал
   `SelectMaterial` после добавления. PreviewHost поэтому подготавливал
   миниатюры, но не открывал target для LARGE preview.
2. Статические Next/Previous/thumbnails меняли только локальный React `browse`;
   PreviewService и PreviewHost не узнавали новый слайд.
3. После Close компонент монтируется заново и мог потерять последний
   подтверждённый слайд.
4. Resource readiness мог учитывать состояние движка без читаемого cache file.

`PreviewService` получил явный `SelectSlide`, отдельный от playback command.
Существующий `UserCommand::SelectPreviewMaterial` получил optional `slide`:
старые вызовы без поля сохраняются, Application API 1 не меняется. Выбор слайда
обновляет material/slide identity, target и preview generation; поздние
readiness/responses отклоняются по identity. После Close статический component
использует последний подтверждённый слайд. При статической навигации команды
Agent не создаются.

PreviewHost использует существующий PowerPoint COM export без видимого показа,
bounded current/next priorities и существующий cache. Центральный ресурс — до
1920×1080 с сохранением пропорций; миниатюры — 320×180. Readiness публикуется
только после чтения фактических dimensions cache-файла. Автоматическая замена
thumbnail использует новый generation через существующий PreviewUrlManager.

## 5. Геометрия Controller

Чистый Controller использует до 1366×860 logical px, центрирование и фактическую
work area монитора. Меньшая рабочая область ограничивает размер; принудительного
maximized/fullscreen нет. Минимум остаётся 640×430 для небольших экранов.

Новое optional `Config.controller_window` сохраняет `[x,y,width,height]` в
logical px через существующую атомарную запись настроек при Close и Role Switch.
Валидный пользовательский размер сохраняется. Слишком маленькое, offscreen,
NaN/Infinity или не помещающееся состояние корректируется. Выбор монитора по
центру сохранённого окна и DPI scale учитываются. Agent geometry не меняется.

## 6. Drag & Drop только через «Материалы»

Сохранён один native `getCurrentWebviewWindow().onDragDropEvent` и существующий
`AddMaterials`. Левая панель передаётся по React context как единственный target.

Enter/Over/Drop используют одинаковую проверку: физические координаты делятся на
`devicePixelRatio` и сравниваются с актуальным `getBoundingClientRect()` панели.
Overlay получает тот же rectangle. Drop за пределами панели не вызывает import;
Drop очищает overlay. Свёрнутая/скрытая панель имеет нулевой или отсутствующий
rect и не принимает файлы. Новых filesystem capabilities, HTML5 workflow и
автоматического запуска материала нет.

Coordinate selftest проверил left/center/right boundaries, collapsed panel и DPI
200%. Автоматизированный реальный Explorer runner завершился FAIL: Drop в левую
панель не импортировал файл, overlay на screenshot не появился. Не установлено,
относится ли причина к runner или production route. Ранее полученный владельцем
PASS базового Drag & Drop сохраняется в истории №13.3, но физическая приёмка
новой ограниченной области — PENDING; `drag-drop-native.log` и
`drag-left-overlay.png` сохранены как evidence.

## 7. Остаточное замечание №13.3

Новый regression подтвердил Offline Skipped defect: ранее установленный Skipped
не проходил ветку индивидуального reconciliation, рассчитанную на Pending.
Теперь каждый итоговый Skipped получает `requires_reconciliation=true` и
`last_outcome=skipped`; aggregate после terminal других участников —
RequiresReconciliation. Recovery target остаётся актуальным absolute slide.

Same-host перекрытый Raster WM_PAINT не выдаётся за PASS. Независимые физические
экраны и смешанный RestoreAll остаются PENDING до отдельной аппаратной приёмки.

## 8. Проверки и измерения

Baseline: cargo check, Application probe, Application API 40/40, Agent lifecycle,
Role Switch, 189 Coordinator и 16 OOXML Host tests PASS. Отдельный реальный
Release PPTX baseline воспроизвёл размытие и отсутствие LARGE cache.

После изменений выполнены:

- `cargo check --locked`, workspace, all-targets, `custom-protocol` и
  `stage761-test-driver` PASS;
- 214 Coordinator tests и 16 OOXML Host tests PASS; Agent NativeAction anti-echo,
  PreviewService static slide/readiness, четыре geometry и profile naming/startup
  regressions PASS;
- frontend typecheck, store/preview/OOXML selftests, Drag&Drop coordinate
  selftest и production build PASS;
- Debug Application/API 40/40, shell/executor, Agent lifecycle/stage, Role Switch
  и WebView2 PASS; Release Application/API 38/38, Controller/Agent production,
  shell/executor, Agent lifecycle/stage, Role Switch и WebView2 PASS;
- штатный `build_release.ps1 -SkipTests` PASS; финальный `presentator.exe` —
  108069888 bytes, SHA-256
  `375f89e0a4d0268c370949433a09763db0f90fc6dc6d63bf4cc51104838688ae`;
- реальные Debug и Release Controller: Static slides 1/2/3 → Open → Close
  current 3 → Next 4 → Reopen, без Fleet/Agent, с реальными screenshots;
- Release PDF, Image и Video embedded-player probes PASS, включая embedded video
  surface и реальные screenshots;
- Release Native+Raster Shared Chairman Lab: назначение, Operator Next/GoTo при
  активном Chairman, снятие и следующий Operator Next PASS. Физический ввод был
  явно отложен и помечен PENDING;
- отдельный Debug Lab: один реальный Native Chairman input синхронизировал OOXML
  на slide 5, echo подавлен, затем Operator Previous PASS. Второй физический
  input и полная перемежающаяся серия не подтверждены;
- LARGE cache выбранных слайдов 1–5: 1920×1080; thumbnails: 320×180. В Release
  lifecycle 35 thumbnails + 5 LARGE занимали 304344 bytes;
- чистый Controller: 1366×860 logical, outer screenshot 1382×899 physical px,
  DPI scale 1, обе боковые панели видимы сразу. Два последовательных запуска
  одного профиля восстановили те же 1366×860 и позицию 277,90 без накопления
  window chrome. Фактически проверенный монитор — 1920×1080 при 100%; остальные
  DPI/разрешения не выдаются за PASS.

Первый после-изменений Debug EXE был ошибочно собран до production frontend
build и сохранил старый UI. Этот прогон не засчитан; после правильного порядка
сборки весь visual lifecycle повторён. Промежуточные Shared Lab FAIL сохранены
в evidence. Дополнительный объединённый финальный runner был остановлен по
timeout на `tauri-production-probe` до начала visual-части; отдельный повтор с
явными одноразовыми Controller/Agent профилями и все последующие проверки PASS.
Оба журнала сохранены, timeout не засчитан как PASS.

| Метрика | Значение |
|---|---|
| Preview thumbnails / LARGE | 320×180 / 1920×1080 |
| PreviewHost resource probe | 250 мс |
| Release process tree, static PPTX | 397.5 MiB RAM; 0.05% одного CPU core |
| Release process tree, active OOXML | 599.0 MiB RAM; 0.08% одного CPU core |
| Release PDF / Image / Video RAM | 364.3 / 334.6 / 440.7 MiB |
| Release PDF / Image / Video CPU | 12.50 / 17.19 / 22.40% одного CPU core |
| Debug Chairman assignment / first input→OOXML | 71 / 405 мс |
| Release Chairman assignment / revoke | 70 / 242 мс |
| Release Operator Next / GoTo4 с Chairman | 172 / 121 мс до заданных observed conditions |
| Local / per-Agent / global Native limits | 32 / 4 / 32 |
| OOXML operations / outbound | 32 / 256 |
| Navigation history | 64 |
| Correction attempts | не более 1 существующей policy |
| Controller default / minimum | 1366×860 / 640×430 logical |

Timing Shared Chairman — это application observed/ACK conditions, а не измеренная
пиксельная визуальная задержка. Отдельные холодный/тёплый timing, максимальная
глубина очередей и счётчики duplicate/stale за весь Lab не инструментированы;
соответствующие пределы проверены regressions, но численные максимумы не
выдумываются. Изменение DPI и multi-monitor geometry физически не проверялись.

Screenshots и traces находятся в review evidence: `baseline-slide-*.png`,
`fixed-release-start.png`, `fixed-release-slide-1/2/3.png`,
`fixed-release-active.png`, `fixed-release-after-close.png`,
`fixed-release-after-close-next.png`, `fixed-release-reopened.png`; финальный EXE
дополнительно проверен `final-release-*.png` и `final-geometry-first/second-*.png`.
Traces: `shared-chairman-physical-trace.log`, `final-shared-chairman-deferred.log`,
`final-release-probes.log`, `final-release-preview.log` и
`final-geometry-relaunch.log`.

## 9. Known limitations и PENDING

- Точная Native animation phase не отображается на OOXML semantic step. Protocol 4
  observation coalescing не гарантирует каждый отдельный одновременный click.
- Два физических Native Agent на отдельных компьютерах, pixel visual sync,
  сложные animations, одновременные/полные перемежающиеся физические серии,
  reconnect/restart Chairman и полный authority stress — PENDING.
- DPI 125/150%, несколько мониторов, дополнительные разрешения и soak — PENDING.
  Мелкий PPTX текст, серия нескольких PPTX, часть error/reload/resize сценариев
  и расширенный cache matrix не получили отдельной физической приёмки.
- Новая native Drop область не подтверждена: Explorer automation FAIL описан
  выше. Synthetic/coordinate selftest не заменяет реальный Drag & Drop.
- Same-host occluded Raster paint и RestoreAll на независимых физических
  мониторах — PENDING.
- Точная позиция видео после повторного включения остаётся задачей следующего
  функционального пакета; крупная video recovery переработка не начиналась.
- Hyperlinks, triggers и embedded media — №14, не реализуются здесь.

## 10. Handoff №14

Следующий функциональный пакет должен использовать Shared Chairman, а не
возвращать exclusive capture:

1. Hyperlinks и interactive regions с подтверждённой Shape.Id identity.
2. Triggers и mapping Native/OOXML interaction; источник Operator/Chairman
   сохраняется в diagnostics.
3. Embedded audio/video и поддерживаемые media controls без расширения
   административных прав Chairman.
4. Unsupported capabilities публикуются честно, без фиктивного Completed.
5. Сохранить AuthorityEpoch, causal ordering, anti-echo, bounded queues,
   reconnect/Restore и Close priority.
6. Физические PENDING переносятся в отдельную приёмку; видео playhead recovery
   остаётся отдельной задачей.

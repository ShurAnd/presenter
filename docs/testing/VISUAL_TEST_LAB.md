# Presentator Visual Test Lab

## Назначение

Visual Test Lab — developer-only стенд настоящего Tauri Operator и 1–3 настоящих
Fleet Agent на одном мониторе. Operator расположен слева вверху, Agent 1 — справа
вверху, Agent 2 — слева внизу, Agent 3 — справа внизу. Области не перекрываются и
остаются видимыми одновременно во время показа, Close, Reset и смены материалов.

Production `presentator.exe` работает самостоятельно и не зависит от Test Lab. Обычный
`--profile lab-*` и прежний Fleet Lab не включают Visual Lab geometry.

## Архитектура

- `presentator-test-lab.exe` — небольшой native Win32 host из workspace crate
  `presentator-visual-lab`. Он создаёт fullscreen раскладку, кнопки запуска, остановки,
  перезапуска, разворачивания и возврата 2×2, а также JSON manifest.
- Host запускает один настоящий Tauri Controller. Controller использует существующий
  `LabManager` для подготовки изолированных профилей, DPAPI/invite, запуска Agent,
  Job Object и shutdown. Второго Agent launcher, Application Runtime, ShowCoordinator,
  Fleet Controller или Player Supervisor не создаётся.
- Agent проходят настоящие WSS/TLS, registration, HMAC authentication, cache и file sync
  через Fleet Protocol 4. Application API остаётся версии 1. Секреты не передаются
  аргументами командной строки и не записываются в manifest.
- `DisplayTarget::Monitor` сохраняет production geometry. `DisplayTarget::LabViewport`
  содержит физические `x/y/width/height`, DPI, `session_id`, `participant_id`, `generation`
  и `visible`. Атомарный `layout.json` — единственный источник лабораторной геометрии;
  координаты не сохраняются в пользовательские настройки.
- Host позиционирует только primary surface каждого участника. Служебный Agent main
  не восстанавливается из minimized состояния. Полосы управления имеют отдельный
  TopMost region только вне content rect. Для активного PDF/Image rect и подготовленный
  кадр атомарно применяет владелец StageHost; Host не меняет его rect до завершения prepare.
- Перед чтением участника Host проверяет schema/session/participant/PID/profile/engine и
  layout generation. Перед каждым воздействием на HWND заново проверяются IsWindow,
  фактический owner PID, published owner PID, class и player identity. Native допускает
  общий POWERPNT PID, но требует совпадающий show/generation и отклоняет closing player.
- Чужие окна размещаются через `SetWindowPos(SWP_ASYNCWINDOWPOS)` и `ShowWindowAsync`.
  Повторные запросы coalesced на 750 мс, после стабилизации допускаются не более трёх
  коррекций; отправка команды не считается подтверждением геометрии.

### StageHost и движки

Persistent StageHost получает rect из того же `LabViewport` на создании, refresh, Open,
Close, Reset, resize и повторный Start. `extra_h=0`, поэтому окно не выходит за нижнюю
границу tile. Физический монитор не подставляется повторно во время Visual session.
BackgroundVisible проверяется фактическими HWND и девятью точками внутри области;
`occluded_by_peer` допуск старого Fleet Lab в Visual Lab не используется.

PSE остаётся production viewer в настоящем WebView2: borderless viewport вместо monitor
fullscreen, без TopMost и без автоматического foreground захвата. После первого кадра Tauri
восстанавливает собственный HWND и проверяет видимость/PID/class/rect до передачи Ready в Runtime.
При активном PSE Lab выбирает только этот surface: minimized/missing viewer даёт явный
CaptureUnavailable, а не захват StageHost с защитным фоном. Анимации, hyperlinks,
triggers, embedded media, keyboard, Chairman и identity guards используют прежний код.
Operator применяет WebView2 ZoomFactor, а `ooxml_probe_regions` дополнительно учитывает
его при преобразовании DOM rect в физические координаты.

Native использует настоящий `ShowType=window` slideshow и существующие COM worker,
PID/HWND/document guards. `SlideShowWindow.Left/Top/Width/Height` привязывает окно к
назначенному viewport, поэтому два Native на одном desktop различаются даже с общим
POWERPNT и одинаковым cached document. Native TopMost ограничен его rect. Глобальные
Esc/Chairman hotkeys в Visual Lab отключены; ввод принимает только активная область.
Production hotkey и Chairman политика не изменяются.

Video использует существующий libmpv/MFPlay и `VCmd::SetRect` без перезапуска движка.
PDF/Image используют тот же persistent StageHost.

## Запуск

Из корня репозитория:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start_visual_lab.ps1
```

По умолчанию выбирается доступная Release сборка, затем Debug. Operator и три Agent
запускаются в раскладке 2×2 с движками PSE, Native, PSE. Сборка при обычном запуске
не пересобирается.

Расширенный пример:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start_visual_lab.ps1 `
  -Agents 3 -Engines PSE,Native,PSE -Configuration Release
```

Параметры:

- `-Configuration Debug|Release`;
- `-Exe <presentator.exe>` и `-TestLabExe <presentator-test-lab.exe>`;
- `-Agents 1..3`, `-Engines <CSV или массив>` с одним значением на Agent;
- `-Monitor <номер или \\.\DISPLAYN>`;
- `-RunId <id>`, `-Port <1..65535>`, `-OutDir <каталог>`;
- `-NoDialogs` для запуска без ручных диалогов;
- `-Wait` для ожидания завершения host;
- `-Build` для явной сборки выбранной конфигурации перед запуском;
- `-Automation` для включения существующего production embedded probe с заданными
  `PRESENTATOR_PROBE_*` переменными окружения.

Доступные движки: `PSE`, `Native`. Неподдерживаемое сочетание получает явную
ошибку до запуска процессов.

## Управление и завершение

Кнопки host: «Запуск», «Стоп», «Перезапуск», «2×2», «Развернуть» для каждой области.
Разворачивание скрывает остальные области без остановки процессов или потери материала;
возврат восстанавливает их прежние rect.

Штатное завершение из PowerShell:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\stop_visual_lab.ps1 `
  -RunDir .\target\test-results\visual-lab\<run-id> -Wait
```

Также принимается `-Manifest <путь к manifest.json>`. Controller завершает активный показ,
закрывает своих Agent через `LabManager`, затем завершается host. Принудительное завершение
выполняется только для принадлежащих запуску процессов после deadline; `taskkill /IM`,
глобальное завершение WebView2/POWERPNT и завершение окон по заголовку не применяются.

## Результаты и manifest

Все файлы создаются в:

```text
target/test-results/visual-lab/<run-id>/
├── manifest.json
├── layout.json
├── test-lab.log
├── results.json
├── summary.md
├── performance.json
├── captures/<scenario-id>/
└── participants/<participant-id>.json
```

`manifest.json` содержит PID Test Lab и Controller, PID/AgentId каждого Agent, viewport,
фактические process/connection/frontend/stage состояния, HWND/owner/rect и timestamps
`started_at_ms`, `agents_connected_at_ms`, `ready_at_ms`. `readiness` раздельно сообщает
процессы, подключения, активную layout generation и видимость ожидаемых участников: при
Expand требуется одна видимая область, при Restore — все области, процессы и Show identity
сохраняются.

`visibility` содержит 9-точечную проверку, expected/actual rect до и после коррекции,
offender, причину, число коррекций, время, generation и результат `PASS`, `RECOVERED`,
`FAIL` или `UNKNOWN`. Первоначальное наблюдение read-only и предшествует решению о
коррекции; initial placement и плановый resize не считаются нарушением. `violations`
хранит не более 32 последних спонтанных нарушений. `ready=true` ставится только при
фактической готовности участников и видимости primary surfaces текущей раскладки.

`participants/*.json` дополнительно содержит Lab-only render evidence: material/show/generation,
page/frame identity, requested/decoded/rendered sizes и content rect. Эти данные не входят в
Application API или Fleet Protocol.

## Автоматические сценарии

Из корня репозитория:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite quick
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite dual-pse
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite agent-session -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite reconciliation -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite automatic-reconciliation -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite render
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite lifecycle
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite full -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite switching-stress -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite performance -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite fault-injection -Configuration Release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\run_visual_tests.ps1 -Suite render -Scenario pdf-render
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test_production_render.ps1 -File .\tests\fixtures\3.0\pdf_10_slides.pdf -RunId prod-pdf
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test_production_render.ps1 -File .\tests\fixtures\3.0\image_1920x1080.png -RunId prod-image
```

`quick`, `dual-pse`, `agent-session`, `reconciliation`, `automatic-reconciliation`, `render`, `lifecycle`, `full`, `switching-stress` и `performance` — JSON в
`tests/fixtures/visual-lab/`. `-Build` выполняет одну сборку перед запуском; без него бинарники
не пересобираются. `full` объединяет quick/render/lifecycle, добавляет последовательности
мерцания, Video motion, 21 переключение и negative control. `switching-stress` разворачивается
в 100 отдельно отчитываемых переходов `PPTX → PDF → Image → Video` с повторами, навигацией,
Close/Reset/Restore/reconnect и resource samples на initial, после первого полного цикла,
шагах 10/25/50/75/100, после Reset и через 30/60 секунд простоя. Действие `preview` меняет
только `SelectPreviewMaterial` и не создаёт Show/players, что позволяет изолировать Controller preview.
`dual-pse` использует двух независимых PSE и Native: сравнивает кадр PSE, выполняет навигацию,
индивидуальный Reset/Restore, reconnect второго PSE, PPTX→PDF→Image→PPTX, Group Reset и release.
`agent-session` отключает один PSE через LabManager, исключает его из текущего участия и продолжает
Next и Image на здоровых PSE/Native. После восстановления процесса runner требует новую ненулевую
Fleet SessionId, сохраняет прежнюю/новую identity в StepEvidence и выполняет явный Restore текущего
материала. Затем проверяются PDF, индивидуальный Reset без остановки двух других Agent, повторный
Restore, групповой Close и Background/release. При смене `show_enabled` Lab пересчитывает ожидаемый
активный набор только для своих assertions; production participation и Application API не меняются.
`reconciliation` сохраняет participation отключённого PSE, продолжает Next и смену на Image на двух
исправных Agent, затем выполняет **restart процесса** первого Agent с новой Fleet SessionId и явный Restore.
Capture проверяет актуальный material/ShowId, отсутствие возврата старого PPTX, индивидуальный Reset,
работу остальных, повторный Restore и финальный Background/release. `automatic-reconciliation` выполняет
тот же restart первого PSE Agent, но без Restore/ForceReset/повторного Start/GoTo/participation между
авторизацией новой сессии и capture: приложение само восстанавливает актуальный Image, затем сценарий
проверяет следующий PPTX, Next всех трёх Agent и финальный Background/release. Lab-only `wait_shown`
использует существующие snapshot/render expectations и не отправляет команду восстановления. Restart не считается сохранением
живого player; для этого требуется отдельный network reconnect сценарий. Во время disconnect Lab
сохраняет offline участника в desired ActiveShow, но ожидает material readiness/Shown/render identity
только от connected Agent; после восстановления процесса снова требуются все участники.
Для короткой серии используется `-Suite switching-stress -Transitions 20`; сохранённый сценарий
без параметра по-прежнему выполняет 100 переходов.
`performance` выполняет три 10-секундных idle измерения после прогрева. `fault-injection`
завершает только принадлежащий LabManager PID выбранного Agent во время Start/Close/смены материала,
проверяет остальных участников, затем восстанавливает процесс через тот же LabManager и выполняет явный
Restore. Действия доступны только внутри активной Visual Lab и не входят в Application API/Fleet Protocol.
Один Operator и три Agent используются для всех сценариев набора, без перезапуска процессов между обычными шагами.

Каждый шаг имеет уникальный ID, timeout, expected/actual, elapsed_ms, identities, диагностику и
ссылки на PNG. Верхнеуровневый `intentional_duplicate_starts` считает только явные
`Start { repeated: true }`; сохранённое `performance.stress.repeated_commands` содержит то же
значение для совместимости. `automatic_retries` измеряет автоматические повторы capture после
ошибки: `0` означает измеренное отсутствие, а `null` при чтении старого отчёта — отсутствие
измерения. `process_restarts` копируется из фактических восстановлений процессов LabManager,
`timeouts` — из диагностики timeout. Прежнее `repeated_actions` сохранено как сумма намеренных
duplicate Start и automatic retries, а не как независимо измеренная категория.
Команды отправляются через существующий Application API; Next/Previous/MediaAction
не повторяются после неопределённого результата. Ожидания используют snapshots и manifest с
deadline, а не длинные фиксированные паузы. Shown требует точного active-набора ожидаемых AgentId и
ненулевых ShowId, поэтому Shown прежнего материала не подтверждает частично присоединённую группу.
Reconnect ждёт фактический `sync.stop_confirmed` перед StartFleet. Невалидный participant manifest
сохраняется в отчёте с явным `failed` и причиной вместо исчезновения ожидаемого Agent. Обязательные `FAIL`, `UNCONFIRMED`, `UNKNOWN` и
`NOT_TESTED` дают ненулевой exit code; `RECOVERED` сохраняется в истории.

Capture выполняется через Win32 в PNG без потерь после `DwmFlush`: общий layout, Operator, каждый
Agent и фактический content rect. Для активного показа требуется подтверждённый `render.ready`;
у PDF/Image он дополнительно зависит от `stage_frame_painted` для текущего prepare ID после
resize. Capture диагностика содержит expected/actual rect, а не только список offenders;
`expect_released` отдельно требует отсутствия current/retired/queued/render, PSE release, нулевых pins
и BackgroundPainted/BackgroundVisible именно у захваченного Agent, включая индивидуальный Reset.
Metadata связывает run/scenario/step/participant, engine, material/show/generation,
viewport, размеры и timestamp. Перед любым сохранением выполняется preflight всех областей: при
перекрытии результат `UNKNOWN`, посторонние окна не попадают в review-файлы. Production вне Visual
Lab capture не выполняет.

При `FAIL`, `UNCONFIRMED`, `UNKNOWN` и `RECOVERED`, включая синтетический `__ready`, сохраняется
`diagnostics/<scenario>/<step>.json` с последней
командой, Controller playback, состоянием каждого Agent, identity, current/retired/queued, PSE lease,
StageHost, pins, окнами и ограниченным journal tail. Отсутствующие сведения обозначаются
`Unknown/Unavailable`; diagnostic collector и failure capture имеют отдельный 2-секундный deadline.
При повторном успешном capture исходная ошибка сохраняется в `recovered_from`, а неудачные кадры
получают bounded `attempt-N` имена. Собственный test-lab использует GUI subsystem и не создаёт
ConsoleWindowClass; stdout/stderr сохраняются в `test-lab.stdout.log` и `test-lab.stderr.log`.
Внешний offender получает не более 1 секунды на освобождение capture и классифицируется отдельно
от production/видеодвижка.

`test_production_render.ps1` проверяет обычный production fullscreen на одном настоящем Agent с
изолированным профилем и существующим Fleet Lab. Он использует тот же production embedded probe,
не Visual Lab, и завершается только после foreground/ownership проверки и подтверждённого Close.

Visual assertions проверяют не только HWND/9 точек, но и ожидаемое содержимое, material/show/frame
identity, generation/page, aspect ratio, основные цвета, угловые метки, детали, ориентацию,
Background, совпадение статических Agent и движение Video. Число expected/checked Agent и assertions
обязано совпадать; отсутствующий target или пустой assertion list не даёт PASS. PPTX дополнительно
отличается от защитного Background и проверяет смену кадра. Размеры задаются долями фактического
viewport/render target, без фиксированного 960×478. Эталон создаётся независимо от экранного capture;
для Image используется строгий diff, для PSE/Native — допустимые различия рендеринга.
Generation каждого Agent связывается с его ShowId: после индивидуального Restore она может отличаться
от локальной Controller engine generation. Lab сохраняет только актуальную пару ShowId/generation на
Agent, обновляет её после подтверждённого Start/Restore и не присваивает удалённому player локальную
generation Controller. Явные Q25/Q26 ожидания по-прежнему отклоняют старый ShowId/другую generation.
G11–G24 проверяют XYWH/LTRB, origin, DPI, resize и stale generation; Q01–Q35 используют production
capture/assertion/report paths для повреждённых кадров, identity, lifecycle и внешних помех.

Flicker steps выполняют ограниченную по времени серию captures после подтверждённого Shown/Background,
проверяя identity, содержимое, offenders, geometry и Z-order. `performance.json` сохраняет фактические
интервалы и минимальную обнаруживаемую длительность; однокадровое мерцание короче интервала выборки
не считается исключённым. Resource samples содержат PID/parent, creation time, process name,
Private Bytes, Working Set, handles, GDI/USER objects, HWND, threads, CPU и `lifecycles` каждого участника:
current/retired/queued, PSE lease/pending operations, cache pin counts и background evidence;
недоступные поля не заменяются нулями. Общий WebView2 browser/renderer tree выделяется в
`shared:webview2`: его процессы учитываются по одному PID и не приписываются Controller или одному Agent,
поскольку надёжного per-participant владельца у общего `EBWebView` нет. `preview` дополнительно
содержит textures, учётные LRU bytes, фактические pending delta bytes, cumulative released bytes и
число известных workers PreviewHost; учётный размер texture entries не выдаётся за живой RGBA buffer.
Для адресной heap-диагностики `PRESENTATOR_VISUAL_LAB_CDP_PORT=<port>` вместе со scenario включает
WebView2 CDP только в Lab; production defaults и autoplay/feature flags сохраняются.
Close и Reset отдельно требуют логического результата, отсутствия
current/retired/queued, PSE release, нулевых pins и BackgroundPainted/BackgroundVisible. Перед capture
дополнительно ждут согласованный LabManifest: отсутствие active render, видимый StageHost и скрытые
прежние PSE/Native windows, поэтому устаревший primary HWND не выбирается после индивидуального Reset.
Failure JSON дополнительно
содержит Controller `RecoveryState`/queued Open, фазу и operation/intent identity, текущий MaterialDto с per-Agent
readiness и Sync metadata; доступ к внутреннему snapshot есть только у trusted Tauri Controller, Application API 1 и
Fleet Protocol 4 не расширяются.

## Ограничения и отличия от production

- Same-host стенд не заменяет независимые Windows/PowerPoint sessions, физические Agent,
  мониторы, DPI, Wi-Fi и звук. G01–G24 являются детерминированными geometry tests,
  а не физической проверкой DPI 125/150 или отрицательных координат.
- Windowed Native не является эквивалентом физического fullscreen PowerPoint.
- Повторный Native Close использует подтверждённый managed HWND без повторного enumeration
  и проверяет документ после `View.Exit`; уже закрытый документ не получает лишние
  `Saved/Presentation.Close`. `PPT_CLOSE_TRACE` содержит BEGIN/END, duration и identity
  каждого потенциально блокирующего этапа. Навсегда зависший in-process COM Invoke по-прежнему
  даёт честный `Unconfirmed`; ресурс не освобождается по одному исчезновению HWND.
- Постороннее окно может перекрыть область. Manifest сообщает offender вместо ложного PASS.
- Физические DPI 125/150 и мониторы с отрицательным origin требуют отдельной приёмки.

## Постоянные регрессии

`cargo test --locked -p presentator-visual-lab --lib` покрывает stale/wrong manifests,
owner PID и reused HWND, exited participant, Expand/Restore readiness, сохранение первого
наблюдения, `RECOVERED`, запрет Show для closing player, собственное зависшее тестовое окно,
G01–G10 и Q01–Q35. G11–G24 и чистые RGBA/BGRA/resize tests находятся в root binary;
PDFium и Hayro проверяются существующим PDF runtime suite.
Native decision tests R12–R14 находятся в `engines::powerpoint::close_after_exit_tests`.
Диагностический embedded probe принимает `PRESENTATOR_PROBE_REPEAT_GROUP_RESET=1` и
`PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES=1..50`; повторные циклы сохраняют фактический engine
каждого участника.

## Предварительные измерения Release

На Windows 10 x64, 1920×1040 work area, DPI 100%, трёх Agent: подключение 2009 мс,
фактическая готовность 2256 мс. `presentator-test-lab.exe` занимает около 10.8 МБ;
Idle CPU самого host за 10 с — 0.2812 процессорных секунды (2.81% одного ядра).
Прежний Fleet Lab на том же host: подключение 1881 мс, готовность 4706 мс. Это измерения
одного стенда, а не обещание ускорения или показатели слабого планшета.

Постоянного screenshot loop нет: capture выполняется только по шагам сценария и при FAIL.
Физические DPI 125/150, мониторы с отрицательным origin, слабые планшеты, независимые
Windows/PowerPoint sessions и полная аппаратная приёмка остаются **OWNER PENDING**.

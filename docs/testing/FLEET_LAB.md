# Локальный стенд Fleet

Стенд запускает настоящие процессы Controller/Agent и WSS/TLS на одном Windows-компьютере.
Он проверяет процессы, регистрацию, команды и кэш, но не заменяет физические устройства,
реальный Wi-Fi, независимые PowerPoint, DPI и звук.

## Профили и безопасность

```powershell
presentator.exe --mode controller --profile lab-controller
presentator.exe --mode agent --profile lab-agent-01
```

Данные находятся в `%APPDATA%\presenter\profiles\<profile>\`. Профили имеют независимые
настройки, AgentId, trust, журналы и кэш. Один профиль запускается один раз; имена
ограничены безопасным набором символов и длиной.

Лабораторные Agent используют обычную регистрацию по приглашению и индивидуальную
HMAC-авторизацию. Секреты хранятся через DPAPI и не передаются аргументами командной
строки. Настройки, `.fleet`, identity/trust и журналы профилей не добавляются в Git.

Controller закрывает только созданные им лабораторные процессы. Они входят в Job Object,
поэтому не проверяют сценарий независимого Agent после аварии Controller.

## Запуск

После сборки EXE:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\start_fleet_lab.ps1 -Agents 2
```

Параметры: `-Agents 1..10`, `-Exe`, `-ControllerProfile`, `-Port`, `-DisconnectAfter`,
`-Wait`. Скрипт запускает Controller; Agent создаются штатным LabManager без второго
механизма управления процессами.

Многопроцессный smoke и Offline lifecycle:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\test_fleet_lab.ps1 -Agents 2
powershell -ExecutionPolicy Bypass -File .\scripts\test_fleet_lifecycle.ps1
```

Они создают уникальные профили, проверяют регистрацию/AgentId и завершают только свои
процессы. Для повторного запуска сначала дождитесь освобождения прежнего профиля.

## Reconnect и resource ownership

Diagnostic probe может разорвать и восстановить WSS через Application API `StopFleet`/`StartFleet`,
сохраняя Agent processes и их players. `PRESENTATOR_PROBE_RECONNECT=1` задаёт один reconnect,
`2` — два последовательных; `PRESENTATOR_PROBE_RECONNECT_DURING_CLOSE=1` переносит его после
dispatch Close. Например:

```powershell
$env:PRESENTATOR_PROBE_RECONNECT = '2'
powershell -ExecutionPolicy Bypass -File .\scripts\test_multi_agent_navigation.ps1 `
  -File .\tests\fixtures\ooxml\fixtures\many-slides.pptx `
  -SecondFile .\tests\fixtures\3.0\image_1920x1080.png `
  -ThirdFile .\tests\fixtures\3.0\pptx_5_slides.pptx -AgentModes pse,raster
Remove-Item Env:PRESENTATOR_PROBE_RECONNECT
```

`PLAYER_RESOURCE_RELEASED` в журнале Agent фиксирует состояние после `PlayerSlot::reap`:
`current`, `retired`, `queued` и фактический `sha_pins` материала. После терминального Close
ожидаются `current=0 retired=0 queued=0 sha_pins=Some(0)`; отсутствие GUI Idle само по себе
доказательством release не считается.

Для отказа при исчерпанном retirement storage в `--lab` предусмотрен fault injection
`PRESENTATOR_PROBE_AGENT_SATURATED_RETIREMENT=1`: только в этом режиме `max_retired=0`.
Вместе с `PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE=1` второй Start отклоняется, первый player
сохраняется, а Reset подтверждает освобождение. Эти переменные не изменяют production policy
и не передаются через Application API или Fleet Protocol.

## Основной ручной сценарий

1. Запустите Controller и два Agent, дождитесь Online на вкладке «Агенты».
2. Выполните проверку/идентификацию каждого Agent и закройте одного; второй должен
   продолжить работу.
3. Остановите и снова запустите Server. Agent должны переподключиться без нового
   файла подключения и без потери доверия.
4. Добавьте PPTX, PDF, Image и Video. Дождитесь готовности и сравните SHA-256 объекта
   в `cache\objects\` с исходником.
5. Добавьте тот же объект повторно: Agent отвечает Cached без повторной передачи.
6. Запустите показ, выполните Next/Previous/GoTo, Selective Sync, Close и Restore.
   Проверяйте desired и observed position отдельно.
7. Проверьте Native/PSE/Raster по участнику, Chairman, индивидуальный/групповой Reset
   и сохранение Fleet после Reset.

## Отказы и ограничение кэша

Для проверки отключения используйте явные лабораторные действия Agent или остановку
Server. Ручной Disconnect прекращает попытки reconnect; имитация разрыва сохраняет
намерение восстановления. Это разные сценарии.

Ограничение кэша доступно только с `--lab`:

```powershell
$env:PRESENTATOR_LAB_CACHE_LIMIT_BYTES = '52428800'
powershell -ExecutionPolicy Bypass -File .\scripts\start_fleet_lab.ps1 -Agents 2
```

Добавьте файл больше лимита, проверьте честный отказ одного Agent, продолжение работы
другого и повтор после устранения причины. Не удаляйте реальный кэш пользователя.

## Chairman и recovery runners

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\test_shared_chairman.ps1 `
  -File .\tests\fixtures\ooxml\fixtures\many-slides.pptx -Explicit
powershell -ExecutionPolicy Bypass -File .\scripts\test_multi_agent_recovery.ps1 `
  -File .\tests\fixtures\ooxml\fixtures\many-slides.pptx -ExplicitChairman
```

Runners используют реальные Tauri/WSS и foreground/DPI guards. Дополнительные параметры
и сценарии указаны в заголовках соответствующих scripts. Выходные файлы создаются в
`target/test-results/` или явно переданном каталоге.

## StageHost visual capture

`scripts/test_stage_host_visual.ps1` запускает реальный Release/Tauri/WSS navigation probe и
контролируемую magenta-подложку в малой тестовой области. Capture выполняется только в этот rect,
в памяти сохраняются timestamp и цветовая статистика кадров, изображения desktop и окон не
записываются. Локальный Agent handoff, первая acquisition-фаза покрытия и protected continuity
после подтверждённого фона измеряются отдельно до финального OK/Reset/release. Пример:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test_stage_host_visual.ps1 `
  -File tests\fixtures\3.0\pptx_5_slides.pptx `
  -SecondFile tests\fixtures\3.0\image_1920x1080.png `
  -ThirdFile tests\fixtures\3.0\pptx_5_slides.pptx `
  -AgentModes pse -Prefix pse-image-pse -DuplicateStart -OpenCloseCycles 2
```

Для Video, который использует обычный window layer, добавляется `-NonTopmostUnderlay`. Быстрые
Reset сценарии могут использовать `-CaptureFps 60 -Width 64 -Height 64`. `-ImageFailure` использует
Lab injection, compiled только в Debug; на Release этот fault-сценарий не запускается. JSON в
`target/test-results/15.5/visual/` содержит фактический FPS, число кадров, exposure timestamps,
capture failures и ресурсные samples (processes/RAM/threads/handles/visible HWND). `PASS` означает только
отсутствие обнаруженной экспозиции в проверенных кадрах; `NOT TESTED`/`UNCONFIRMED` не выдаются
за визуальную гарантию. Same-host functional серии с двумя Agent выполняются отдельно от capture.
На одном мониторе `occluded_by_peer` явно распознаёт перекрытие другим Presentator StageHost:
только Lab допускает Open с painted/positioned evidence, сохраняя `BackgroundVisible=false`;
production и Reset visibility guards этот Lab-допуск не используют. Два Native на одном desktop также
конкурируют за глобальный Escape hotkey; для same-host Native серий используется смешанный
`native,pse`/`native,raster` состав. Физические Agent с отдельными мониторами проверяются отдельно.

## Что требует отдельной приёмки

- несколько физических Agent и независимые Windows/PowerPoint sessions;
- обрывы реального Wi-Fi, latency под передачей и большие файлы;
- мониторы, DPI 125/150 %, foreground, fullscreen и визуальная синхронизация;
- слышимый звук/mute, длительный soak и авария Controller с независимым Agent.

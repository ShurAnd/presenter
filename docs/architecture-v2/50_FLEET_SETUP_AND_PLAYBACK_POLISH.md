# FIX №14.4.2 — Fleet Setup GUI & Playback Polish

Дата: 16 декабря 2026. Ветка `v3.2`, приложение **3.2.0**, Application API **1**,
Fleet Protocol **4**, `.fleet` **2**, `.presentatorpack` **1**.
Baseline HEAD: `ae9dbf718ba79e04106d458d36d022bc4f496604`.

Статус: **реализация и адресная Debug-проверка завершены; физическая приёмка владельца PENDING**.
Единый Application Runtime, `ShowCoordinator`, per-Agent FIFO, accepted-only outcomes,
Chairman, anti-echo, Close priority и существующий Fleet transport сохранены. Номера протоколов
и форматов не изменены.

## 1. P0 — быстрые Next/Previous и animation recovery

### Первопричины

- `pump_native_action` обновлял baseline уже после absolute recovery. Старый semantic intent мог
  создать correction и выполнить `Next` от нового `ClickIndex=0`, хотя Operator уже находился на
  более позднем semantic step.
- Relative actions могли диспетчеризоваться во время `PendingSlide`/absolute recovery. Поздний
  terminal ACK и меняющийся ClickIndex затем выглядели как разрешение для нового correction.
- Absolute slide recovery восстанавливал только слайд и терял поддерживаемую animation phase.
- Initial automatic group и последующий completion требуют разных guards: после absolute входа на
  слайд mapping ещё не создан, но Native baseline 0 и OOXML step 1 являются доказанным initial route.

### Исправления

- Relative NativeAction удерживается во время `PendingSlide` и другого inflight absolute recovery.
  Queued corrections предыдущего baseline аннулируются; stale in-flight получает `superseded`.
- Dispatch проверяет актуальный baseline slide/click. Для обычных sequential Next/Previous используется
  фактический свежий Native baseline. Для `AnimationCompleted` допускаются:
  - initial completion: OOXML step 1 и Native ClickIndex 0;
  - последующий completion: подтверждённый semantic step → Native ClickIndex mapping.
- SlideChanged начальной фазы использует существующий `GotoClickAbsolute(0)` с range/readback.
  Это не приравнивание OOXML step к COM ClickIndex.
- Mapping хранится per Native participant и ограничен 512 записями. Он создаётся только по ACK
  текущего semantic intent или совпадающему absolute readback. Старый absolute ACK не присваивается
  более новому semantic step.
- Обычный быстрый absolute Next сохраняет отзывчивость без глобального debounce и без ожидания
  самого медленного Agent. `send_pending` задерживает только принудительную recovery за текущим
  per-Agent inflight; обычные absolute Next/Previous сохранены.

### Принудительная синхронизация

Под стрелками центрального превью добавлена компактная кнопка с refresh-cw и текстом
«Синхронизировать». Она доступна при активном OOXML PPTX и вызывает существующий
`UserCommand::synchronize`, а не Fleet file sync.

Операция:

1. Использует последний accepted OOXML snapshot: material/show/slide/semantic step/generation/
   authority/intent watermark.
2. Создаёт не более одной recovery на Agent для текущего intent; повторный click возвращает
   «уже выполняется» без второй recovery.
3. Учитывает только участвующих Agent. Offline/locally closed/display transition остаются в
   существующем recovery, исключённые устройства не затрагиваются, Chairman не отзывается.
4. Ждёт per-Agent inflight и затем использует absolute slide+ClickIndex при доказанном mapping.
   Raster получает только номер слайда. Triggers/hyperlinks/embedded media не replay.
5. Проверяет terminal ACK и фактический readback. `ActiveShowDto.restore_results` публикует
   `already_healthy`, `restored`, `in_progress`, `unavailable`, `impossible`, `unconfirmed` и detail.
6. Не изменяет слайд/шаг Operator. Материал/generation/authority/intent изменение помечает recovery
   устаревшей; Close сохраняет приоритет.

`AlreadyHealthy` означает отсутствие команды при достоверно подтверждённом совпадении. UNKNOWN
возвращается без mapping, LIMITED — при недоказанной промежуточной automatic phase. Числовые
совпадения слайда или ClickIndex сами по себе не называются полной визуальной синхронизацией.

## 2. P1 — курсор Agent

Production `PresentatorAgentNativeStage` не обрабатывал `WM_SETCURSOR`, поэтому Windows оставлял
стрелку на фоне и PDF/Raster/Image. Теперь оконный wndproc возвращает скрытый курсор на каждом
`WM_SETCURSOR`. Механизм ограничен HWND stage, не использует `ShowCursor`, системный counter или
глобальный цикл. Возврат к фону не восстанавливает стрелку; настройки и интерактивный Operator
используют обычный курсор своего окна. `video::set_cursor(false)` устанавливается при создании
AgentShow. Native PowerPoint `PointerType` и managed trigger/media clicks не изменены.

Проверка `--agent-stage-probe` дополнена прямым `WM_SETCURSOR` readback:
`cursor_hidden=true`, `wm_paint=confirmed`, HWND освобождён. Переходы всех форматов и видимое
движение мыши на физических устройствах остаются owner PENDING.

## 3. P1 — ориентация видео после Stop

### Первопричина

Static thumbnail извлекается через Media Foundation, а live frame — через libmpv. Код трактовал
положительный `MF_MT_DEFAULT_STRIDE` как bottom-up и выполнял лишний вертикальный flip. Документация
Microsoft определяет positive stride как top-down, negative — bottom-up:
[MF_MT_DEFAULT_STRIDE attribute](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-mt-default-stride-attribute).
После Stop/Close переход к static preview делал ошибку заметной. CSS rotate, frontend transform,
сетевой playback и безусловный поворот на 180° не использовались.

### Исправление и проверка

- `bottom_up = stride < 0`; BGRA→RGBA и размеры буфера не изменены.
- Asymmetric fixture `tests/fixtures/stage12_video.mp4` проверяет TOP timestamp background и BOTTOM
  left red field. До исправления regression воспроизводил flip, после — PASS.
- `target/fix1442-evidence/stage12-mf-thumbnail.png` визуально подтверждает правильную ориентацию.
- Оригинальный MP4 владельца прошёл Start → Pause → Resume → Restart → Stop → Close:
  `review_packages/Presentator_package114_evidence/fix1442-video-original.out.log`.
  Telemetry Stop подтверждена; playing screenshot сохраняет правильную ориентацию.
- Второй файл `17937200309030462768.mp4` в предоставленных материалах отсутствует. Его orientation
  и физические 4:3/rotation-metadata сценарии не выдаются за проверенные и остаются owner PENDING.

## 4. P1 — Fleet Setup GUI и backend

Существующее окно «Синхронизация» получило минималистичный Fleet Setup в светлой и тёмной темах:

- «Сервер»: status, bind address/port, advertised address с local IPv4 + ручной ввод, start/stop,
  connected count и ошибки. Bind и advertised разделены; 0.0.0.0/127.0.0.1 не предлагаются как
  физический tablet address, loopback требует предупреждения/acknowledgement.
- «Подключение устройств»: Controller/invitation names, expiry, registration limit, manual/auto
  approval, save `.fleet`, native clipboard. Обычный сценарий не создаёт приглашение при открытии.
- Свёрнутые «Приглашения», «Доверенные устройства», «Сертификат и безопасность» и отдельная
  «Синхронизация файлов и offline export». Основные панели Operator не изменены.

Backend находится в существующей Tauri composition. `UserWorkflowAdapter` сохраняет единственный
transport/SecurityStore; второй Runtime/FleetService не создан. Trusted IPC
`fleet_setup_snapshot`/`fleet_setup_execute` проверяет API version и RuntimeInstanceId.

- Export file/clipboard создаётся только по действию. File picker cancellation не создаёт invite;
  build/write/clipboard failure удаляет его. Clipboard содержит полный `.fleet` v2 с Protocol 4.
- Invites/pending/trust используют существующие `SecurityStore` и `ControllerHandle` operations.
  Async rename/disconnect/remove сообщают об отправке, а не о ложном terminal success.
- TLS replacement требует stopped server + confirmation, использует backups и rollback при ошибке
  identity/trust load. Fingerprint/expiry публичны; private key, token, DPAPI-blob и Agent HMAC
  отсутствуют в snapshots, telemetry и журналах.
- `ActiveShowDto.restore_results` — additive optional-compatible поле API 1. Контракт обновлён в
  `31_APPLICATION_API.md` и `31_APPLICATION_API_CONTRACT.json`.

### Подключение нового Agent без Legacy

1. В Tauri Operator открыть «Настройки» → «Fleet, синхронизация и экспорт».
2. Проверить bind и отдельный advertised IPv4, запустить Fleet.
3. Нажать «Сохранить .fleet» или «Копировать приглашение».
4. На Agent выбрать «Импорт .fleet» либо «Настройки» → «Вставить файл» и вставить текст.
5. Подтвердить файл на Agent. При ручной политике принять устройство на Operator в
   «Доверенные устройства». Приглашения можно аннулировать без отзыва уже выданного доверия.
6. Для замены сертификата сначала остановить сервер; после замены обновить `.fleet` на Agent.

Владелец отдельно попросил не продолжать автоматический import smoke в этом пакете: импорт/подключение,
ручное подтверждение, trust after restart и stop проверяются им на следующем этапе.

## 5. Выполненные проверки

### Unit/integration и статические проверки

- Coordinator: **31 multi_agent + 25 animations = 56 PASS**. Покрыты stale baseline, deferred
  absolute/relative ordering, initial/subsequent completion, per-Agent dedup, mapping, UNKNOWN,
  rapid series, Close и bounded queues.
- Video thumbnail asymmetric orientation: **1 regression PASS**.
- `cargo check --locked --workspace --all-targets`: **PASS**.
- Frontend typecheck, `selftest:store`, `selftest:preview`, `selftest:ooxml`, production build:
  **PASS**. API contract JSON parse PASS.
- `git diff --check`: **PASS**. Полный cargo test, Clippy, audit, R0–R5, full Fleet Lab,
  Vinteo smoke и old/mixed-version Agent не запускались по ограничению задания.

### Runtime probes

- `--application-api-probe`: **40 scenarios PASS**, secret redaction и confirmed shutdown.
- `--tauri-shell-probe`, `--tauri-executor-probe`, `--webview2-check`: **PASS**.
- `--agent-production-probe`, `--agent-lifecycle-probe`: **PASS**.
- `--agent-stage-probe`: **PASS**, `cursor_hidden=true`.
- `--role-switch-probe`: **5 transitions PASS**, stable AgentId и stale rejection.
- Original PPTX `runtime_stability` + `PRESENTATOR_PROBE_RESYNC` на реальных Native+Raster Agent:
  `INTEGRATED144_LAB OK`, auto-chain/Previous/rapid/Close/A→B→A. Результат:
  `target/fix1442-evidence/runtime-resync/result.json`.
  Resync завершился одним `already_healthy` и одним UNKNOWN без relative Next/replay.
  Generic long probe с другим initial timing не засчитывается как PASS.

### Fleet GUI

- Запуск/остановка сервера и экспорт `.fleet` проверены на Debug Tauri. Clipboard содержит валидный
  `.fleet` v2/Protocol 4; токен экспортированного файла в Controller log отсутствует. File picker cancellation не оставило
  активного приглашения. Скриншоты: `docs/screenshots/fix1442-fleet-light.png` и
  `fix1442-fleet-dark.png`.
- Полный import/connection/trust/restart не заявляется: сценарий остановлен по просьбе владельца и
  остаётся owner PENDING. Лабораторный UI/export не является физической приёмкой.

## 6. Ограничения и физический чек-лист

- Произвольная WithPrevious/AfterPrevious phase и промежуточный кадр эффекта не гарантируются.
  Поддерживаются initial completion и доказанные mappings; остальное — LIMITED/UNKNOWN.
- Владельцу проверить быстрые Next/Previous, отставание/опережение Agent, same/different-slide
  resync, Close во время recovery, Shared Chairman/scoped participation и видимые состояния объектов,
  а не только slide/ClickIndex.
- Владельцу проверить cursor на Idle/PDF/Image/Video/Raster/black, движение мыши, Close→background,
  настройки и Agent↔Operator, Native PPTX и managed clicks.
- Владельцу проверить второй MP4, 4:3 и rotation metadata до Start/Playing/Pause/Stop/Restart/Close
  и при смене материалов. Файл в пакете отсутствует.
- Владельцу выполнить import .fleet/clipboard, manual approval, invite revoke, trust after restart
  и server stop. Физические планшеты, multi-monitor/DPI и soak не проверялись.
- Повторяющийся autosave_failed остаётся отдельной P2-задачей без изменений.

## 7. Время и артефакты

Начало анализа: `2026-12-16T16:13:24+03:00`. Реализация/диагностика: до `2026-12-16T18:56:56+03:00`.
Debug regressions и real Native+Raster probes: `18:14–18:36`. Fleet GUI screenshots: `18:55`.
Workspace/frontend checks: `18:57`. Release build и финальные артефакты фиксируются ниже.

- Release build: `scripts/build_release.ps1 -SkipTests` — **PASS**, release profile 7m20s,
  общий wall task 523.523s.
- Release smoke: Application API **38 scenarios PASS**, Agent stage `cursor_hidden=true`, оригинальный
  MP4 Start/Stop/Close PASS. Release runtime-resync: `INTEGRATED144_LAB OK`,
  `target/fix1442-evidence/runtime-resync-release/result.json`; один `already_healthy`, один UNKNOWN
  без relative Next/replay.
- Release EXE: `target/release/presentator.exe`, **108 033 536 bytes**, SHA-256
  `bee840fbe72741547101b4d34beb76778bc27d9cb584ac4bc85979eff3935492`.
- Release smoke завершён `2026-12-16T19:13:37+03:00`.
- Commit: `fix(ui): add Fleet setup and animation resync with playback polish`.
- Git status после commit: только ранее существовавшие untracked backup/review папки владельца.
- Финальный HEAD, diff, review ZIP и SHA-256 артефактов фиксируются во внешнем
  `review_packages/Presentator_fix1442_review.hashes.txt` после упаковки.

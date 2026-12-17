# №14.4.6 — Fleet Stability, PSE Optimization, Navigation & Media Fixes

Дата: 17 декабря 2026. Ветка `v3.2`; baseline `8018ab01d6e33ebc126c5e837b26811fc12f22ee`.
Application API **1**, Fleet Protocol **4**, `.fleet` **2**, `.presentatorpack` **1** сохранены.

## 1. Fleet, сохранённый показ и revision

Запуск Fleet в Tauri проходит `FleetSetup.tsx` → trusted `fleet_setup_execute(save_server)` →
`UserCommand::start_fleet` → `WorkflowAdapter::start_fleet` → `start_with_sync` →
`FleetCommand::Attach`. Поля `expected_revision` в этом маршруте нет и его отсутствие не было
причиной отказа. До исправления `WorkflowAdapter::start_fleet` отклонял запуск при любом
`recovery.prompt/load_error`, то есть до создания transport. Сохранённый `fleet_active_show`
мог поэтому полностью блокировать кнопку «Запустить»; сообщение относилось только к сохранению
настроек и не доказывало запуск сервера.

Теперь сохранённый показ предыдущего экземпляра Operator не загружается и не сохраняется.
`RecoveryService::open` создаёт отключённую реализацию без открытия `fleet_active_show`,
writer lock или фонового writer. RecoveryTick/RecoveryFinishPoll удалены из scheduler.
Старый файл может остаться в профиле, но не читается и не влияет на Fleet, Runtime revision,
StartShow, Chairman или позицию нового показа. API recovery DTO сохранены неактивными для
совместимости; кнопки восстановления старого показа удалены из React. Материалы мероприятия,
профили, TLS/trust/enrollment, Agent cache, engine preferences и Scene сохранены.

Повторный Start при живом ControllerHandle отклоняется до создания второго сервера. Stop
сигнализирует завершение и ждёт фактический `finished`; timeout не считается освобождением
порта. Затем выполняются StopSync и Detach. Start после Stop повторно создаёт один transport.
Frontend отдельно сообщает принятие команды и несколько раз читает фактическое состояние
сервера/ошибку bind, не выдавая сохранение настроек за запуск.

Agent получает пятисекундный grace для обычного reconnect. Новый Open отменяет его. Если в
новой сессии Open не поступил, прежний показ закрывается и Agent возвращается к фону;
команды старой session по-прежнему отклоняются. Reconnect Agent в текущем Runtime, RestoreAll,
RestoreDevice, Manual Sync и scoped participation recovery сохранены.

Источники лишних revision, найденные адресной диагностикой:

- `FleetService::reconcile_from_handle` безусловно отмечал registry/server dirty каждые 250 мс;
- `ShowRuntime::tick` безусловно отмечал dirty каждые 100 мс;
- `drain_local_navigation` делал то же даже при пустом FIFO;
- ShowService wrappers увеличивали revision для no-op ticks пустого показа;
- ежесекундная публикация metrics шла без изменения пользовательского состояния;
- durable recovery добавлял собственные периодические публикации.

Теперь Fleet reconcile сравнивает registry/server state перед dirty, ShowRuntime отслеживает
фактический `ShowService.revision`, пустой ShowRuntime завершает group tick без изменений,
ошибки по-прежнему dirty, metrics публикуются вместе со следующим реальным состоянием.
`PRESENTATOR_DEBUG_REVISION=1` включает адресный список dirty-причин без секретов.

## 2. Диагностика команд

Runtime журналирует RuntimeInstanceId, CommandId, тип подсистемы и результат/фактическую
причину отказа. Application API дополнительно фиксирует точный serde `type` команды и ошибки
mapping/submission без payload и секретов. React сохраняет текст IPC/transport error в console
и показывает его пользователю вместо общего «Нет подтверждения команды». Pending, rejection,
serialization/transport errors и отсутствие terminal ACK различаются по receipt.

## 3. Навигация и PSE identity

Существующий `go_to_slide` остаётся единственным маршрутом: React → Application API → Runtime →
accepted OOXML outcome → absolute Fleet dispatch. Статический Preview отражает принятую позицию;
новых Next-серий для GoTo нет. Поле номера теперь сообщает недопустимый/недоступный переход.

Добавлен прямой ввод `цифры + Enter` для активных PPTX и PDF: верхний ряд и NumPad в режиме
NumLock, многозначный номер, Backspace, Escape, NumPad Enter, индикатор рядом с навигацией.
Переход выполняется только после Enter, буфер до 9 цифр очищается после подтверждения/отмены,
смены материала, Close и blur. Input/textarea/select/contenteditable/dialog и Ctrl/Alt/Meta не
перехватываются. Enter с пустым буфером сохраняет прежнее поведение. Ноль и номер вне диапазона
не меняют показ и сообщают причину. Video/Audio/Image не используют цифровую навигацию.

По журналу `17:57:32` новый ShowId появлялся до фактического `Closed` прежнего PSE lease.
`AgentShow::poll_resolve` вызывал `PseBridge::open`, хотя старый lease ещё существовал;
последующие команды нового ShowId закономерно отклонялись identity guard. Теперь разрешённый
материал хранится в текущем AgentPresentation, а PSE Open запускается только после release
`finishing` и свободного lease. `start_pse` вызывается повторно из обычного tick, а не создаёт
второй Runtime.

Добавлен один ограниченный recovery: `PseGoTo` при точном `PSE show identity не совпадает`
закрывает фактически старый lease, затем обычный tick открывает актуальный материал и целевой
слайд. Повторная автоматическая попытка для того же показа запрещена. Identity guards не
ослаблены. Close timeout Failed публикуется только при изменении phase/error, а не десятки раз
в секунду. Отдельно `validate_position` принимает `observed_slide/total_slides=0` только как
Closing/Closed lifecycle reset; активная позиция по-прежнему валидируется.

## 4. Плавность, измерения и предварительная подготовка

Нативный фон Agent остаётся видимым во время PSE resolve/analysis/loading. Он скрывается только
при `current.phase=Shown` и `PresentationPhase::Shown`; Close и ошибка возвращают фон до
освобождения lease. WebView fullscreen reveal выполняется по тому же фактическому Shown.
`controls=false` скрывает техническую плашку загрузки у зрителя. Искусственный fade и задержки
не добавлены.

PSE resource больше не читается дважды: один File проход одновременно наполняет bounded buffer
и SHA-256, затем проверяются identity и ZIP signature. Лимит **256 МиБ на весь PPTX** сохранён:
это отдельный защитный лимит PSE, а не сетевой лимит. Большой PPTX получает явную ошибку с
предложением Native/Raster; MAX_RESOURCE_BYTES не увеличен и многогигабайтный IPC payload не
создаётся. Rust владеет одной полной копией перед существующим frontend transfer.

`analyze_interactive_metadata` вынесен из mutex bridge и кешируется максимум для 8 материалов по
SHA-256, analyzer version и schema version. Состояние анимаций не входит в кеш. Добавлены
журналы `OPEN_PREPARED`, `RESOURCE_VERIFIED`, `ANALYSIS_CACHED` и frontend
`attach/resource/first_frame` с elapsed ms. Это адресные измерения, не новый benchmark runner.

Выбор PPTX запускает только ограниченную подготовку metadata: Runtime отбирает online,
show_enabled, PSE-capable Agent с `agent_ready` для выбранного SHA и эффективным PSE режимом
(forced/scoped/preference). Protocol 4 получил capability-gated `PsePrepare`; player lease,
ShowId, автоматические анимации, звук и media не создаются. Одна последняя preparation на Agent,
проверенный pin до конца анализа, быстрая смена выбора отбрасывает прежний результат. Полный
скрытый player не создаётся, чтобы не увеличивать CPU/RAM планшета в простое. Ленивая загрузка
ресурсов внутри vendored viewer и полный prewarm player не переписывались.

## 5. Циклические ошибки и видео

По журналу подтверждены ровно 429 `phase=Failed`, 248 `autosave_failed`, 87
`MEDIA_THUMBNAIL_FAILED` и 174 `0xC00D36B4`.

- Autosave без пути мероприятия больше не выполняется каждые две секунды. Dirty и рабочий список
  сохраняются; после выбора пути автосохранение возобновляется. Явная ошибка записи по-прежнему
  ограниченно повторяется, shutdown не выдаёт отсутствие пути за сброс данных.
- `PreviewHost` вызывал `rebind_document_for_active_show()` после каждой попытки миниатюры.
  Теперь rebind выполняется только после PowerPoint task; ошибка видео не переоткрывает PPTX.
- Отрицательный video-thumbnail result кешируется максимум для 128 SHA с учётом path/len/mtime;
  изменение файла или процесса/decoder build сбрасывает его. Manifest/pixel cache не фальсифицируется.
- Повторяющийся PSE Close timeout Failed публикуется один раз до нового состояния.

### MPEG — незавершённая часть

Оригинальный `5. Ролик Першина.mpeg` на машине разработки отсутствует (`ffprobe` также нет), поэтому
контейнер, кодек, pixel format и причина RGB32 для именно исходного файла не установлены. SHA
`ca92bece2322` относится к файлу размером 107 239 320 байт, который в журнале достигал READY и
Shown через libmpv. Отказ thumbnail не доказывает отказ воспроизведения.

Экспериментальный libmpv screenshot fallback был проверен на сохранённом MP4 fixture, но не дал
готового кадра: `vo=null` не публиковал `PLAYBACK_RESTART`, `vo=gpu` не инициализировался в
headless host, немедленный screenshot возвращал `error running command`. Этот код и failing test
удалены и **не входят в пакет**. Безопасный libmpv fallback для MPEG preview остаётся **BLOCKED**.
Текущий Media Foundation путь сохранён и прошёл существующий MP4 regression с правильной
ориентацией. Оригинальный MPEG, физический Windows 10 Agent и слышимый звук — **OWNER PENDING**.
Сетевой путь воспроизведения и аппаратная decoding policy не изменялись.

## 6. Лимит файлов

`presentator_fleet::transfer::MAX_FILE_BYTES` увеличен с 2 до **10 ГиБ**:
`10_737_418_240` байт включительно; `+1` отклоняется. Связанные FileSync/offline/cache проверки
используют ту же константу и сообщают новый лимит автоматически. Смещения и размеры остаются
`u64`, chunk 32 КиБ, WebSocket limit, resume/cancel/SHA/pinning и streaming I/O сохранены.

Адресный unit проверяет 2/4/10 ГиБ offsets и граничную арифметику без создания файлов.
**Реальные передачи многогигабайтных файлов — NOT TESTED** по решению владельца; большие тестовые
файлы и нагрузочные runners не создавались. Передача 10 ГиБ не означает открытие такого PPTX в PSE.

## 7. Проверки

| Проверка | Результат |
|---|---|
| Frontend `npm run typecheck` | PASS |
| `selftest:store`, `selftest:preview`, `selftest:ooxml` | PASS |
| Frontend production build | PASS |
| Limit/offset unit 2/4/10 ГиБ | PASS |
| PSE stale lease Close regression | PASS |
| Media Foundation real MP4 frame/orientation regression | PASS |
| Autosave no-path regression | PASS |
| Fleet Protocol tests | PASS |
| OOXML Closed zero-position regression | PASS; Closing/Closed reset не выдаётся за damaged show position |
| Workspace `cargo check --locked --workspace --all-targets` | PASS |
| Application API probe | **41 scenarios PASS**, включая `02_idle_revision_stable` |
| Debug OOXML GUI smoke с Vite | PASS, исходный комплексный PPTX из `package144_input` |
| Debug Agent production/lifecycle/stage | NOT TESTED: две попытки завершились timeout без marker; результатов недостаточно |
| `git diff --check` | PASS |
| Реальный MPEG и физические Agent | NOT TESTED / OWNER PENDING |
| 30-секундный CPU/RAM mixed-engine benchmark | NOT TESTED; API idle revision проверена отдельно, isolated physical CPU/RAM не заявляется |
| Большие файлы | NOT TESTED |

Штатная Release-сборка `scripts/build_release.ps1 -SkipTests` **PASS** (294.294 с).
`target/release/presentator.exe`: **109 245 440 bytes**, SHA-256
`75850ecb41118c01431576ba7bfdb514f8b200b940631283cef485acf6c1450a`.
Первая попытка остановилась на `EPERM` native rolldown binding от Vite; после завершения точных
Node PID сборка прошла штатно. После обнаружения Close zero-position кадра выполнен rebuild
(215.565 с) с тем же скриптом; повторный Release smoke визуально чист, ошибки позиции нет.

Release Application API **39 scenarios PASS**, `tauri-shell-probe` PASS; Release OOXML GUI smoke
без Vite **PASS** (526 MiB и 21.09% одного CPU-equivalent за короткий 2-секундный замер, не isolated
benchmark). С явным `--mode agent` также PASS: production, lifecycle, stage (`wm_paint=confirmed`,
`cursor_hidden=true`, HWND released) и WebView2 `159.0.4402.55`. Незавершённые проверки не
считаются PASS. Полный `cargo test`, Clippy, audit, полный Fleet Lab, R0–R5, mixed-version Labs,
Vinteo smoke и передача больших файлов не запускались.

## 8. Физическая приёмка владельца

1. Сохранить активный показ, перезапустить Operator: показа нет, материалы/trust сохранены, Fleet
   Start работает; Agent возвращается к фону. Проверить Start → Stop → Start и занятый порт.
2. В простое 30 секунд сравнить revision/CPU для Fleet stopped/running без Agent и с Agent.
3. PPTX/PDF: проверить `4`, `12`, `25 Backspace 3`, NumPad, Escape, invalid 0 и out-of-range,
   ввод в настройках, быстрые переходы и чередование Next/Previous. Подтвердить кадры Agent.
4. Повторный PSE Open/Close, быструю смену материала, Manual Sync, RestoreDevice/All и Close после
   Failed. Убедиться, что stale ShowId не возвращается.
5. Проверить фон до первого готового PSE кадра, Close во время Preparing и отсутствие технических
   плашек/чёрных промежуточных кадров.
6. На оригинальном MPEG проверить thumbnail, центральный preview, Start/Pause/Resume/Seek/Stop,
   звук и Windows 10 Agent. Для blocked fallback потребуется отдельная задача с исходным файлом.
7. Выполнить короткую передачу обычного файла. Реальная передача >2 ГиБ по решению владельца не
   требуется для закрытия пакета.

Реализация и диагностика велись в одной рабочей сессии без отдельного человеко-учёта времени;
wall time команд сохранён в проверках. №14.5 не начинать.

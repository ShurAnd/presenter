# AGENTS.md — навигация для ИИ-агентов

Компактная точка входа. Сначала прочитать этот файл, затем только разделы
`PROJECT.md` и документов, относящиеся к заданию. Не читать весь проект
целиком без необходимости.

## Назначение

Presentator — Windows-приложение для показа презентаций, PDF, изображений,
видео и аудио. Основной режим — **Controller**: пять вкладок («Презентации»,
«Плеер», «ВКС», «Агенты», «Настройки»), локальный показ, Vinteo и Fleet.
**Agent** — облегчённое управляемое устройство с кэшем и удалённым показом
PowerPoint по командам Controller.

Версия приложения — **3.2.0**. Fleet Protocol — **4**. Формат `.fleet` — **2**.
Не менять их без отдельного согласования.

## Архитектура

- Controller и Agent — режимы одного процесса (`--mode controller|agent`,
  `--profile`, `--lab`). Переключение выполняется без перезапуска EXE.
- Fleet — единственный штатный удалённый транспорт: WSS/TLS, pinning
  сертификата Controller, индивидуальный HMAC-секрет Agent.
- Списки презентаций и аудио Controller — единственный источник истины.
- Agent хранит полученные материалы в `%APPDATA%\presenter\profiles\<profile>\cache\`
  (`objects/`, `incoming/`, `index.json`), проверяя SHA-256.
- Этап 4 реализует удалённый запуск, замену и закрытие PowerPoint на Agent,
  подтверждение Shown/HWND, отдельный фокус, подтверждаемое закрытие и защиту
  используемого кэша. Этап 5 добавляет выбор устройств, одну управляемую группу,
  абсолютные GoToSlide, фактические позиции и ручную синхронизацию. Этап 5.2.1
  добавляет технический предпросмотр Controller без локального показа:
  headless-экспорт PowerPoint в отдельном COM-документе, приоритетную очередь,
  дисковый кэш по SHA-256 и LRU-текстуры. Этап 5.2.2 добавляет отдельное окно
  режима оператора поверх того же `App` и `ShowCoordinator`: текущий/следующий
  слайд, таймер, участники, лента миниатюр, материалы и устройства. Этап 5.2.3
  стабилизирует компоновку и безопасность снимков, изолирует поколения COM-моста
  и не выдаёт устаревшие изображения за актуальные. Этап 6.1 вводит общие
  `MaterialKind`/`ShowPosition`; этап 6.2 добавляет удалённый PDF через
  `PdfRuntime` на существующем PDFium/Hayro и отдельный PDF-предпросмотр без
  COM. Этап 6.3 добавляет удалённый показ одного изображения (PNG/JPEG/BMP/WebP,
  `ShowPosition::Single`, async decode, preview без COM). Этапы 6.4.2–6.4.3
  добавляют удалённое видео через проверенный кэш, capability `video_show`,
  групповые абсолютные команды и видеопульт оператора; удалённое аудио
  отложено. 6.7.1–6.7.6 добавляют анализ PPTX, шаги Native-анимаций, встроенное
  медиа, Native по умолчанию, председателя, восстановление и интерактивную
  групповую навигацию из локального Native PowerPoint Controller. Независимые
  группы не реализованы.

## Карта подсистем

| Подсистема | Основные файлы |
|---|---|
| Точка входа, окно, смена режимов, ShutdownBarrier | `src/main.rs` |
| Список, команды, добавление/загрузка материалов, аудио | `src/commands.rs`, `src/ui.rs`, `src/ui_player.rs` |
| Локальный показ PPTX/PDF/видео/изображений | `src/ppt.rs`, `src/render.rs`, `src/video.rs`, `src/stage.rs`, `src/screen.rs` |
| Классификация материалов и нейтральная позиция | `src/material.rs` |
| Автоматический OOXML-анализ PPTX (6.7.1) | `src/pptx_analysis.rs`, `src/pptx_analysis_app.rs`, `src/preview.rs`, `src/ui_operator.rs` |
| Fleet Controller, сессии, протокол | `src/fleet/controller.rs`, `src/fleet/protocol.rs` |
| Fleet Agent, переподключение, cache worker | `src/fleet/agent.rs` |
| Показной runtime Agent | `src/agent_show.rs`, `src/agent_pdf.rs`, `src/agent_image.rs`, `src/ppt.rs` |
| PDF-предпросмотр Controller (6.2) | `src/pdf_preview.rs`, `src/preview_app.rs` |
| Изображения Agent (6.3) | `src/agent_image.rs`, `src/background.rs`, `src/render.rs` |
| Синхронизация материалов и отмена передач | `src/fleet/sync.rs` |
| Офлайн-пакеты материалов (6.9) | `src/fleet/offline.rs`, `src/fleet/transfer.rs`, `src/ui_operator.rs`, `src/ui_fleet_agent.rs` |
| Кэш, SHA-256, бинарные блоки, лимиты | `src/fleet/transfer.rs` |
| Доверие, сертификаты, приглашения | `src/fleet/trust.rs`, `src/fleet/tls.rs`, `src/fleet/enrollment.rs` |
| UI Fleet Controller/Agent | `src/ui_fleet.rs`, `src/ui_fleet_agent.rs` |
| Vinteo | `src/vinteo/`, `src/ui_vinteo.rs` |
| Профили и пути данных | `src/profile.rs`, `src/config.rs` |
| Предпросмотр оператора (этап 5.2.1) | `src/preview.rs`, `src/preview_app.rs`, `src/ppt.rs` |
| Raster: подготовка, передача, показ, режимы и восстановление (7.IMG.2–7.IMG.5) | `src/raster.rs`, `src/fleet/raster.rs`, `src/fleet/sync.rs`, `src/fleet/transfer.rs`, `src/agent_raster.rs`, `src/agent_show.rs`, `src/show_coordinator.rs`, `src/ui_fleet.rs`, `src/ui_fleet_agent.rs`, `src/ui_operator.rs` |
| Режим председателя (7.CHAIR.1–7.CHAIR.2) | `src/show_coordinator.rs`, `src/agent_show.rs`, `src/fleet/protocol.rs`, `src/fleet/agent.rs`, `src/fleet/controller.rs`, `src/ui_fleet.rs`, `src/ui_fleet_agent.rs`, `src/ui_operator.rs`, `src/ui.rs` |
| Восстановление Controller после аварии (7.4) | `src/fleet/recovery.rs`, `src/show_coordinator.rs`, `src/ui_fleet.rs`, `src/main.rs` |
| Встроенное рабочее место и отдельное окно оператора (5.2.2–7.GUI) | `src/ui_operator.rs`, `src/ui.rs`, `src/theme.rs`, `src/commands_flow_tests.rs` |
| Native PowerPoint: окно/полный экран (Classic, Agent) | `src/ppt.rs`, `src/commands.rs`, `src/agent_show.rs`, `src/main.rs` |
| Безопасные снимки и поколения COM (5.2.3) | `src/preview.rs`, `src/preview_app.rs`, `src/ppt.rs` |
| Локальный стенд | `src/fleet/lab.rs`, `scripts/start_fleet_lab.ps1` |

## Этап 5: основные места

- `src/show_coordinator.rs` — selected/active/retired, цель группы, фактические
  позиции, reconnect, ручная синхронизация и независимые ошибки участников.
- `src/ui_fleet.rs`, `src/ui.rs`, `src/commands.rs` — «Цели показа», запуск/закрытие
  группы, Next/Prev/GoTo и клавиатура без обязательного локального показа.
- `src/fleet/protocol.rs` — `GoToSlide`, `slide_sync`, фактические поля статуса;
  Protocol 4 и `.fleet` 2 сохранены.
- `src/agent_show.rs`, `src/ppt.rs` — latest desired slide wins, `com_gen`,
  `Req::GotoChecked`/`GotoCompleted`, фактический `SlideIndex`, прежний Host и COM.
- Тесты: `show_coordinator`, `agent_show`, `ppt_flow_tests`, Fleet presentation;
  реальный сценарий — `scripts/test_fleet_stage5.ps1`, стенд — `start_fleet_lab.ps1`.

Подробности и ограничения: `docs/design/FLEET_INTEGRATION.md`,
`docs/testing/FLEET_STAGE5.md`, `docs/backlog.md`. Второй COM-движок, независимые
группы не добавлять. Автоматическое восстановление после reconnect реализуется
только в существующем `ShowCoordinator` (этап 7.1–7.2), без второго координатора.

## Этап 5.2.1: предпросмотр

- `src/preview.rs` — ключ `(SHA-256, слайд, назначение, профиль, формат, версия)`,
  кэш `preview-cache/v1/…`, очередь Current → Next → Previous → Other → Thumbnail,
  состояния NotRequested/Queued/Generating/Ready/Failed/Unavailable, LRU-текстуры.
  7.IMG.1 добавляет точечный полноразмерный PNG для Raster Agent через тот же
  COM/worker; готовность подтверждается декодированием, размерами и SHA-256 без
  GPU-текстуры. 7.IMG.3 показывает эти PNG на Agent через `src/agent_raster.rs`.
  API и проверки — `docs/design/STAGE7_IMG_PROGRESS.md`.
- `src/preview_app.rs` — связь с `ShowCoordinator`, COM-события, `PreviewWorker`,
  временная диагностическая панель на вкладке «Презентации».
- `src/ppt.rs` — `Req::PreviewOpen/Export/Close`, отдельный документ без
  `SlideShowSettings.Run()`, экспорт через `Slides.Item(n).Export`.
- `PreviewCache` не смешивается с кэшем материалов Agent. Пока идёт локальный
  показ, предпросмотр закрывает свой документ и ждёт; второй COM-клиент не
  создаётся. Fleet Protocol 4 не расширялся.
- Передача этапу 5.2.2: `docs/design/STAGE5_2_1_HANDOFF.md`. Реальные испытания:
  `scripts/test_preview_stage5_2.ps1`.

## Этап 5.2.2: режим оператора

- `src/ui_operator.rs` — единственное окно оператора (`ViewportId`), состояние
  `OperatorState` в `App`, компоновка, таймер, миниатюры, материалы, устройства
  и горячие клавиши. Второго Controller и второй очереди команд нет.
- Открытие: кнопка «Режим оператора», автооткрытие после запуска группы и
  сохраняемая настройка `Config::operator_auto_open`. Начиная с 7.GUI оператор
  встроен в основное окно, поэтому для новых конфигураций автооткрытие отдельного
  окна выключено; явно сохранённый выбор пользователя сохраняется.
- `ShowCoordinator` остаётся единственным источником цели, участников,
  `active/retired`, синхронизации и `started_at` таймера. Навигация — только
  через `show_next/show_prev/show_go_to/show_go_to_last/show_synchronize`.
- `Participant::focus` отделён от синхронизации: предупреждение Agent о
  клавиатурном фокусе не делает показанный слайд `OutOfSync`.
- Лента использует `PreviewEngine::set_thumbnail_range`; виджеты создаются
  только для видимых индексов, далёкие слайды не запрашиваются.
- `src/agent_show.rs` сохраняет монотонный `state_seq` при переходе в Idle,
  иначе подтверждённое закрытие группы отбрасывалось Controller.
- Передача этапу 5.2.3: `docs/design/STAGE5_2_2_HANDOFF.md`; испытания —
  `docs/testing/STAGE5_2_2.md`. Следующий этап — **5.2.3**; его объём
  определяется отдельным заданием, текущая реализация 5.2.2 считается
  завершённой и остановлена для независимого ревью.

## Этап 5.2.3: стабилизация оператора

- `src/ui_operator.rs` — компоновка по `viewport.inner_rect`, компактная шапка,
  контрастный таймер, один блок состояния предпросмотра, адаптивная лента,
  закреплённый следующий слайд, достоверность текстуры (SHA-256 + слайд).
- `src/preview.rs`, `src/preview_app.rs` — уникальные снимки
  `.presentator-preview-<profile>-<pid>-<nonce>-<request>-…`, создание без
  перезаписи, учёт фактически созданных файлов и очистка только их после
  подтверждённого COM; автоматическое удаление чужих снимков/`.part` отсутствует.
- `src/ppt.rs` — `bridge_owns_flags`, `pending_exit`, `restart_blocked`:
  новый мост не стартует до завершения старого; поздние события старого моста не
  меняют флаги нового. Подтверждение завершения — только по фактическому
  освобождению документов показа и предпросмотра (`local_show_released`/
  `local_preview_released`); `current == 0` и `Disconnected` не успех.
- 5.2.3.1: публикация снимка только через `hard_link` без `rename`-fallback;
  принадлежность файла подтверждается сохранённым отпечатком (размер + mtime).
- `src/theme.rs` — разделители панелей цветом темы.
- Передача этапу 6: `docs/design/STAGE6_HANDOFF.md`; испытания —
  `docs/testing/STAGE5_2_3.md`. Это историческая точка передачи: затем завершены
  6.1–6.6, видео 6.4.1–6.4.4 и анализ 6.7.1; аудио 6.5 отложено.

## Этап 6: правила Kimi Code

- План и контракты — `docs/design/STAGE6_HANDOFF.md`. Общие
  `MaterialKind`/`ShowPosition` находятся в `src/material.rs`; capability
  `remote_show_materials` перечисляет только реальные удалённые runtime.
  `AgentShow::open` диспетчеризует формат: `open_powerpoint` сохраняет прежний
  COM, `open_pdf` использует `agent_pdf::PdfRuntime` и `render::Renderer`.
  изображения/видео/аудио не объявляются готовыми без фактического runtime;
  сейчас удалённо готовы PowerPoint, PDF, изображения и видео (6.4.2), а 6.4.3
  добавляет общий видеопульт оператора; видео согласуется отдельной capability
  `video_show` и не входит в `remote_show_materials`.
- Вести `docs/design/STAGE6_PROGRESS.md`; не отмечать подэтап выполненным без
  реальной проверки.
- Подэтапы 6.1–6.3: тесты нового функционала + регрессия затронутых подсистем,
  `cargo check --all-targets`, `git diff --check`, реальная проверка в приложении.
- Не повторять полный `cargo test`/Fleet Lab/Vinteo/Clippy/audit без необходимости;
  сокращённый комплекс — на 6.6 (PowerPoint+PDF+изображения).
- 6.1 требует регрессии PowerPoint, Fleet, `ShowCoordinator` и режима оператора.
- Не создавать полный архив ревью после каждого подэтапа.
- 6.4.1–6.4.4 выполнены, включая председателя и восстановление; 6.5 (аудио)
  отложено. Автоповтор, seek для выравнивания и временная синхронизация не
  входят в текущий план.
- 6.7.1 выполняет только структурный анализ PPTX через `quick-xml` и существующий
  `PreviewWorker`: без COM, сети, извлечения ZIP и блокировки GUI. 6.7.2
  синхронизирует обычные шаги Native-анимаций через `slide_animations`,
  `click_index/click_count` и абсолютный `GoToClick`; Raster получает только
  слайд. 6.7.3 управляет встроенными видео/аудио Native по `embedded_media`,
  `Shape.Id` и абсолютным `MediaControl`. 6.7.4 завершает политику Native по
  умолчанию, председателя с шагами/медиа, recovery шага и Restore 8.8; 6.8 —
  Merger.

## Документация

- `PROJECT.md` — полная сводка, история, известные ограничения.
- `docs/README.md` — индекс документов.
- `docs/design/FLEET_INTEGRATION.md` — архитектура и протокол Fleet.
- `docs/design/FLEET_SECURITY.md` — TLS, доверие, передача файлов.
- `docs/design/FLEET_MIGRATION_MAP.md` — карта переиспользования старого кода.
- `docs/design/STAGE5_2_HANDOFF.md` — передача этапу 5.2: экспорт слайдов,
  миниатюры, кэш и текстуры без локального показа.
- `docs/design/STAGE5_2_1_HANDOFF.md` — реализация и API предпросмотра этапа
  5.2.1 для интерфейса 5.2.2.
- `docs/design/STAGE5_2_2_HANDOFF.md` — окно оператора, `OperatorState`,
  таймер, лента, материалы и передача этапу 5.2.3.
- `docs/testing/STAGE5_2_2.md` — автоматические и реальные испытания 5.2.2.
- `docs/design/STAGE6_HANDOFF.md` — передача этапу 6: контракты форматов,
  PreviewEngine, оператор, ShutdownBarrier, план 6.1–6.6.
- `docs/design/STAGE6_PROGRESS.md` — накопительный журнал подэтапов 6.1–6.7.4.
- `docs/design/STAGE7_PROGRESS.md` — desired state, recovery 7.1–7.4, 7.GUI,
  7.RETURN и комплексная аварийная устойчивость 7.5 (сеть, передача/кэш,
  движки) со статусом проверок.
- `docs/design/STAGE8_PROGRESS.md` — удержание окна показа на Agent (8.1),
  принудительная ручная синхронизация PowerPoint после чёрного экрана (8.2),
  клавиатурный фокус локального/удалённого показа (8.3), освобождение ресурсов
  (8.7), комплексное восстановление активного показа (8.8), проверки и ограничения.
- `docs/design/STAGE8_10_PROGRESS.md` — исторический экспериментальный Win32
  host PowerPoint через SetParent (удалён в FIX №6.2), интеграция в окно
  оператора, группа/председатель, жизненный цикл, TopMost/DPI и SKIP.
- `docs/design/STAGE8_11_PROGRESS.md` — управление сценой Agent (фон, таймер,
  часы, Close), capability `scene_control`, статическое превью и остаточные
  исправления GUI 8.10.7.
- `docs/design/STAGE8_11_FIX_PROGRESS.md` — FIX пакета №6: SceneStatus Mutex,
  навигация операторского PowerPoint, звук отдельных видео, начальная ширина
  Controller, PDFium при старте и адресные ревизии сцены Agent.
- `docs/design/STAGE8_11_FIX2_PROGRESS.md` — FIX №2: GotoCompleted и быстрая
  навигация, приоритет COM-очереди, стабильное JPG-превью, упрощённая панель
  материалов и фон под часами/таймером Agent.
- `docs/design/STAGE8_11_FIX3_PROGRESS.md` — FIX №3: fast path COM-навигации,
  отложенные Saved/media_report/экспорты, timeout без бесконечного expected и
  закрытие фоновой сцены Agent двойным Escape/двойным щелчком.
- `docs/design/STAGE8_11_FIX4_PROGRESS.md` — FIX №4: защита от ложного Ended,
  восстановление после потери COM-документа, Restore операторского PowerPoint,
  надёжность очереди предпросмотра и отключение необязательного Raster для
  Native-группы.
- `docs/design/STAGE8_11_FIX5_PROGRESS.md` — FIX №5: последовательные
  анимации без бесконечных коррекций, диагностика аварийного PowerPoint,
  скрытый запуск, Recovery-встраивание, Z-order фона Agent и предпросмотр.
- `docs/design/STAGE8_11_FIX6_PROGRESS.md` — FIX №6.1: раздельные политики
  видимости Native/встроенного slideshow, восстановление видимости и
  идентичности в Reveal, ограниченные повторы, фактический Z-order пары
  «сцена — показ» и возврат фона после ошибки запуска Agent. FIX №6.2:
  подтверждение относительного Z-order и идентичности HWND, удаление
  SetParent/PptHost/Mixed DPI, исключение Controller из демонстрационной
  группы и совместимость настроек/Recovery/Restore. FIX №6.3: независимая
  групповая навигация, конечная цель последовательных анимаций, защита от
  устаревших событий, удаление OperatorRuntime и безопасное обновление
  managed HWND.
- `docs/design/STAGE7_IMG_PROGRESS.md` — полноразмерный PNG-экспорт 7.IMG.1,
  передача и manifest 7.IMG.2, RasterRuntime и протокол 7.IMG.3, индивидуальные
  режимы и переходы 7.IMG.4, проверки и точки интеграции 7.IMG.5.
- `docs/design/STAGE6_9_OFFLINE_PACK.md` — формат `.presentatorpack`, экспорт
  Native/Raster, безопасный импорт в Fleet Cache, совместимость с передачей и
  ограничения внешних зависимостей.
- `docs/design/STAGE7_CHAIR_PROGRESS.md` — режим председателя 7.CHAIR.1–2:
  автоматическая подготовка Native/Raster, смена A→B, authority_epoch и
  chairman_intent_seq, подтверждение `chairman_ack`, сохранение между PPTX,
  отзыв при аварии, проверки и точки интеграции 7.4.
- `docs/testing/STAGE5_2_3.md` — испытания 5.2.3 и честный список SKIP.
- `docs/testing/FLEET_LAB.md` — локальный стенд и ручные сценарии.
- `docs/backlog.md` — технический долг и открытые задачи.

## Текущее состояние

- Пакет №6 FIX №6.3 завершает независимую групповую навигацию: Controller
  хранит только цель группы, Native Agent сообщают фактический слайд,
  ClickIndex и ClickCount. Удалены `OperatorRuntime`, локальные ветки
  `NavigationPlan`, локальные навигационные/медиа/Restore-подтверждения и
  создание локального участника; `LOCAL_TARGET` остаётся только маркером
  совместимости старых мероприятий. Agent сохраняет конечную цель
  последовательности 0→1→2→3→4, получает отдельный внутренний COM request_id
  на шаг, не перезаписывает новую команду старым продолжением и останавливает
  последовательность при отсутствии прогресса. Неизвестный ClickCount и
  конфликт Native-отчётов не превращаются в произвольный ноль/максимум;
  Raster и полностью Raster-группа работают по номерам слайдов. Навигационные
  события проверяют show_id/сессию/материал/закрытие до изменения цели.
  HWND fallback исключает окна, существовавшие до Run, проверяет
  PID/класс/заголовок документа и обновляет `managed_hwnd` при подтверждённой
  смене окна (`WindowChanged`). Реальная визуальная приёмка анимаций, HWND,
  двух Native Agent, DPI 125/150 % и 24 устройств — **SKIP**; физическая
  приёмка FIX №6.1/6.2 также остаётся **SKIP**. Release: **81 171 456 байт**,
  SHA-256
  `EF7CA89937488CA30E2D9D4E86B7A4AFF5A77BED4CBA2879E9A4E97CFED827CA`,
  дата 2026-12-06 15:08:45.
- Пакет №6 FIX №6.2 удаляет настоящее межпроцессное встраивание PowerPoint:
  модуль `ppt_host`, SetParent/Mixed DPI Hosting, PptEmbedder, attach/detach,
  host-геометрия и интерактивное встроенное превью удалены. Native PowerPoint
  на Agent и Classic остаются обычным оконным/полноэкранным COM-показом.
  Controller больше не является демонстрационным участником: «Этот компьютер»
  удалён, группа состоит только из выбранных Agent, локальный фон/часы/таймер
  не создаются, при отсутствии устройств выводится сообщение. Recovery
  игнорирует старую локальную запись, Restore не ждёт отсутствующий runtime.
  FIX №6.1 замечания закрыты: Reveal повторно проверяет фактический Z-order и
  не подтверждает Shown при перекрытии фоном; HWND управляемого показа
  проверяется по COM/уникальному Win32-поиску, неоднозначные окна отклоняются.
  Реальная визуальная/физическая приёмка FIX №6.1 и №6.2 — **SKIP**.
  Protocol 4, `.fleet` 2 и `.presentatorpack` v1 сохранены. Release:
  **81 179 136 байт**, SHA-256
  `BBC58DB06D60E01F2EF74D59F4CA7FD8555A78FFCEF387DD7078CC67E94E3516`,
  дата 2026-12-06 14:19:36.
- Пакет №6 FIX №5 устраняет бесконечные абсолютные коррекции `1/0` и ложное
  подтверждение недостигнутого шага, выполняет анимационные Next/Previous по
  одному шагу за COM-вызов, различает Busy/Unknown/Exited процесса и
  документа, пишет расширенный контекст аварийного PowerPoint, скрывает
  slideshow до встраивания, принудительно встраивает операторский runtime при
  Recovery и удерживает сцену Agent в стабильном Z-order. Мерцание фона,
  визуальные анимации и CFG-сбой требуют физической приёмки — **SKIP**.
  Protocol 4, `.fleet` 2 и `.presentatorpack` v1 сохранены. Release:
  **81 142 272 байт**, SHA-256
  `B5D6B0CAC3C2A326BC09C8D1107936E5781465549F4FF21163F429A92ACD2BD0`,
  дата 2026-12-04 11:36:02.
- Пакет №6 FIX №4 устраняет ложное завершение встроенного PowerPoint при
  ошибках COM: `Ended` выдаётся только после подтверждённого отсутствия
  документа/процесса, а busy, Unknown и пропавший HWND сохраняют runtime с
  ограниченной диагностикой. Добавлены поиск управляемого документа по полному
  пути, безопасное восстановление после CloseFailed и явный `Recover` при
  Open/Restore. «Восстановить показ» восстанавливает операторский PowerPoint
  даже без галочки «Этот компьютер», не перезапуская исправные Agent и не меняя
  цель группы. Очередь предпросмотра не теряет `PreviewExport`; для потерянного
  ответа есть 20-секундный страховочный timeout. Raster готовится только для
  фактических Raster-участников, явной подготовки или recovery. Реальная
  визуальная/физическая приёмка — **SKIP**. Protocol 4, `.fleet` 2 и
  `.presentatorpack` v1 сохранены. Release: **81 227 776 байт**, SHA-256
  `6A8FE463720D8957462256D33D687160B7C33557C9F901BB79D0B85B9B4D3EC2`,
  дата 2026-12-04 10:14:54.
- Пакет №6 FIX №3 устраняет оставшуюся задержку встроенного PowerPoint:
  `command_inner` сначала выполняет переход, читает позицию/шаг и отправляет
  GotoCompleted, а `Presentation.Saved`, `media_report`, `PreviewExport` и
  `MediaPoll` откладываются до 120 мс тишины priority-очереди. `expected`
  освобождают только GotoCompleted/ошибка/timeout; `Pos` больше не очищает
  выполняемую операцию и pending. Timeout снимает ожидание и запускает сверку,
  сохраняя одну последнюю цель. Фон Agent без материала закрывается существующим
  двойным Escape и двойным щелчком; Controller получает совместимый
  `SceneStatus` (`operation_id=0`) и не считает скрытый фон подтверждённым.
  Реальный визуальный smoke и численные замеры — **SKIP** по ограничению
  автоматизации. Protocol 4, `.fleet` 2 и `.presentatorpack` v1 сохранены.
- Пакет №6 FIX №2 устраняет пятисекундные задержки операторской навигации:
  успешный GotoCompleted завершает одну COM-операцию, timeout только
  диагностируется, навигация и Close идут в priority-очередь существующего COM
  worker, а необязательный preview export откладывается. Одиночное изображение
  декодируется без COM-документа и не ждёт закрытия старого PPTX/PDF.
  Панель материалов упрощена: нет Raster-блока, сведений о завершённом показе и
  поиска по названию; «Запустить» перенесена в верхнюю панель, «Восстановить»
  стала янтарной. Agent рисует настроенный фон перед часами/таймером и
  использует `background::load`, а не только встроенную картинку. Реальная
  визуальная проверка и замеры задержек — **SKIP**.
- Пакет №6 FIX исправляет шесть дефектов после 8.10.7/8.11: повторный захват
  snapshot Mutex в SceneStatus; откат слайдов из-за очереди операторских
  COM-команд; явную инициализацию звука libmpv/MFPlay и диагностику
  аудиотракта; начальную ширину Controller 1040; принудительный PDFium при
  старте Controller с согласованным `PdfPreview`; адресную область действия
  сцены, ревизии и `accepted`/`applied` подтверждения. `RemoteScene` хранит
  цель, сессию, ревизию и результат по каждому Agent; reconnect не затрагивает
  устройства вне исходной команды. Сохранение сцены после полного перезапуска
  Controller — ограничение. Реальная визуальная и физическая приёмка — **SKIP**.
- Пакет №6 (8.10.7 + 8.11) реализует остаточные исправления GUI и удалённое
  управление сценой Agent: `SceneCommand`/`SceneStatus` с capability
  `scene_control`, фон/таймер/часы/Close без `show_id`, отдельный жизненный цикл
  сцены, `scene_reconcile_agent` после reconnect. Активная запись материала
  определяется по `item_id`; статическое превью скрывает host без detach;
  одиночное изображение использует target=1. Реальная визуальная проверка
  переключений и физические Agent — **SKIP**.
- Пакет №5 (8.10) + FIX: Win32 host настоящего PowerPoint через `SetParent`
  (`src/ppt_host.rs`) использует PID из `Host::powerpoint_pid`, проверяет DPI
  Awareness до styles/SetParent, сохраняет/восстанавливает
  parent/styles/owner/rect/visibility/enabled и выполняет подтверждённый
  rollback/detach. Полноэкранный локальный показ разрешён только при выбранном
  Controller и Fullscreen; иначе локальный PowerPoint автоматически открывается
  оконно и встраивается. Controller без участия в группе получает
  операторский runtime, не входящий в participants/счётчики; навигация идёт
  через существующий LocalNavigationEvent/ShowCoordinator, источник не получает
  обратную команду. При председателе ввод ограничивается, после возврата
  управления восстанавливается. TopMost/reveal/focus/monitor-fit точечно
  исключают встроенный HWND; Close/force finish/material change/shutdown
  освобождают host. FIX №2 добавляет единый NavigationPlan.operator, pending/
  expected для операторского runtime, защиту от запоздавшей локальной позиции,
  отмену закрытия viewport при неудачном detach и фиксацию режима текущего
  runtime при запуске. FIX №3 реализует mixed DPI hosting (`SetThreadDpiHostingBehavior` +
  RAII, preflight/post-attach проверки), раннее встраивание до Reveal, удаляет
  отдельную панель следующего слайда/страницы, подтверждает Close по
  идентичности HWND/PID/класса/заголовка и разделяет уникальных Agent и
  операции закрытия. FIX №4 убирает фоновую сцену во встроенном режиме, вводит
  Closing с COM-закрытием внутри host, исправляет parent/owner/desktop-семантику
  detach и готовит миниатюры из активного Presentation без второй копии.
  Реальная визуальная приёмка SetParent, гиперссылок, анимаций, видео, DPI и
  мониторов — **SKIP** по ограничениям рабочего стола.
  Версия 3.2.0, Protocol 4, `.fleet` 2 и `.presentatorpack` v1 сохранены.
  Release 81 069 568 байт, SHA-256
  `7281475839D4FEFE277206F0BD045BB1F70FD900051B2ECAACDB5305C71EE0AF`,
  дата 2026-12-04 04:35:32.
- Пакет №4 (6.9) реализует `.presentatorpack`: ZIP с манифестом версии 1 и
  уникальными объектами по SHA-256. Controller экспортирует выбранные/все
  Native-материалы и по выбору Raster-слайды через существующую подготовку;
  экспорт фоновый, потоковый, с прогрессом, отменой и публикацией только после
  проверки. Agent импортирует пакет или отдельные материалы в существующий
  SharedCache без сети: проверяет ZIP/манифест/пути/размеры/SHA-256, не трогает
  `.part` сетевой докачки, не заменяет pinned-объекты и обновляет индекс.
  После подключения штатные FileOffer/Cached повторно используют импортированные
  объекты; содержимое не передаётся. Protocol 4, `.fleet` 2 и версия 3.2.0
  сохранены. Целевые тесты и Release PASS; Release 81 012 224 байт, SHA-256
  `D7B97211963404B8646A77ABF957EDA1C0BD48B3DA9E585AB40B6B18EA6F0143`.
  Реальная флешка, 24 физических Agent и длительная нагрузка — SKIP.
- Пакет №3 завершён: 7.6.4.4 восстанавливает slide+ClickIndex после reconnect
  через существующий ShowCoordinator, использует optional `absolute_click` и
  не переоткрывает исправный Native; старые Agent сохраняют fallback. 7.6.5
  удерживает запрос подключения после импорта .fleet до подтверждённого
  завершения старого worker; причина редкого аварийного закрытия не
  воспроизведена и считается неустановленной. 7.6.4.5 добавляет матрицу
  reconnect/transfer/rate/Raster/видео и loopback-измерения. Накопленные
  замечания Cleanup-ID, Raster-планировщика и checkpoint/prefix-hash исправлены.
  Версия 3.2.0, Fleet Protocol 4 и `.fleet` 2 сохранены. Целевые тесты и
  Release PASS; Release 80 477 184 байт, SHA-256
  `E7F864209A4954DF859FC3E96DFDD94B24C9A3A9B0AFCBCF5A13CFC2E5E8AAA8`;
  реальный Wi-Fi с 24 планшетами — SKIP.
- Пакет №2 по надёжной передаче завершён: 7.6.4.1 хранит подтверждённое
  наличие материала отдельно от текущей сессии, различает known/online/ready,
  перепроверяет Cached после reconnect и не теряет индикацию при Offline;
  7.6.4.2 использует опциональную capability `resume_transfer`, сохраняет
  частичный объект с SHA-256, размером, непрерывным offset, prefix-SHA и TTL,
  продолжает передачу с нового transfer_id и публикует объект только после
  полного SHA-256; 7.6.4.3 добавляет настройки 1–4 параллельных передач и
  общего лимита Мбит/с, живое применение, глобальный limiter и резерв слота
  для Raster. Старые Controller/Agent работают без докачки. Версия 3.2.0,
  Fleet Protocol 4 и `.fleet` 2 сохранены. Целевые тесты и Release PASS;
  Release 80 466 432 байт, SHA-256
  `15CD37A9B48962E800FA0F21C71C3FA7B7A5C1B778E2398032CD48A77A883A93`;
  реальный Wi-Fi с 24 планшетами — SKIP.
- Пакет №1 завершён: 7.6.3 добавляет принудительное завершение группового
  показа с подтверждением, `CloseSummary`, переносом незакрытых runtime в
  `retired` и записью `SavedPhase::Cleanup` (мероприятие не воскресает после
  рестарта, старые show_id закрываются отдельно). 7.6.4.4.1 отправляет
  «Синхронизировать» только реально отставшим Shown-участникам, учитывает
  SHA/show_id, Native/Raster, шаг, pending/inflight, Offline и неизвестную
  позицию; Sync не переоткрывает показ и не запускает медиа. 8.9.9 заменяет
  подробное перечисление Agent одной строкой
  «Показ открыт/Подготовка/Открыто/Завершение: N/N»; таблица устройств и
  журналы сохранены. Версия 3.2.0, Fleet Protocol 4 и `.fleet` 2 не менялись.
  Целевые тесты и Release PASS; Release 80 230 912 байт, SHA-256
  `B87160B39B5AA346447AA4BF68FE91E4390BE36A02E887E3176132DD04B57C1C`;
  реальная multi-device/визуальная приёмка — SKIP.
- 6.7.6 HOTFIX восстанавливает визуальное воспроизведение Native-анимаций:
  последовательные шаги используют `View.Next()/Previous()` вместо
  `GotoClick`; абсолютный механизм оставлен для сброса, `-2`, неизвестной
  позиции и восстановления. FIX ограничивает серию целевым слайдом: перед
  каждым `Next`/`Previous` проверяются generation, фактический слайд,
  `ClickIndex`/`ClickCount` и края слайда; `ClickCount` старого слайда не
  применяется к новому, после `GotoSlide` проверяется `ClickCount` нового.
  `GotoClick` по-прежнему не считается доказательством визуального эффекта.
  Sleep и собственная очередь не добавлялись; 6.7.2–6.7.5, медиа, Raster,
  председатель, recovery 7.4, Restore 8.8 и HOTFIX 8.4 сохранены. Целевые
  тесты и Release PASS; реальная визуальная приёмка — SKIP по ограничению
  рабочего стола. Подробности — `docs/design/STAGE6_PROGRESS.md`, разделы
  6.7.6 и FIX.
- HOTFIX 8.4 устраняет борьбу TopMost видео и фона: актуальный HWND основного
  проигрывателя (включая loop spare) проверяется по поколению, IsWindow, PID и
  классу. Видео выше stage во всех состояниях до фактического Closed; GUI и
  периодический guard пару не меняют, повтор корректного z-order не вызывает
  SetWindowPos. Общий путь libmpv/MFPlay, Classic/Controller/Agent и Restore 8.8
  сохранён; ShowCoordinator, Protocol 4, `.fleet` 2 и 3.2.0 не менялись. Целевые
  тесты и Release PASS; физическая приёмка мерцания — SKIP. Подробности —
  `docs/design/STAGE8_PROGRESS.md`.
- 6.7.5 принимает интерактивную навигацию локального Native PowerPoint Controller
  как цель активной группы через существующий `ShowCoordinator`: слайды и шаги
  проверяются по SHA-256/show_id/authority_epoch, подтверждения собственных
  Goto, recovery и Restore не порождают команды, локальный источник обратного
  GoTo не получает. Председатель сохраняет приоритет; Native/Raster и старые
  Agent сохраняют прежние возможности. Целевые тесты и Release PASS; реальный
  интерактивный GUI smoke — SKIP по ограничению испытаний. Protocol 4,
  `.fleet` 2 и 3.2.0 сохранены. Подробности — `docs/design/STAGE6_PROGRESS.md`.
- 7.6 завершил комплексные аварийные испытания: A–I — 98 PASS, 0 FAIL, 14 SKIP
  (112 сценариев, включая C-AGENT); C01–C12, C-AGENT и G15 остаются на
  физическую приёмку. Исправлены проверка относительного
  z-order O75-01, ожидание `Closed` в native PPT-тесте и нулевая длительность
  MFPlay в такте Ready. Выполнены 24 PPT + 24 libmpv + 12 MFPlay Open/Close и
  60 PDF rounds. 7.6 FIX подтвердил и устранил неблокирующий режим принятого
  сокета в HTTP-тестах Vinteo (`WSAEWOULDBLOCK` 10035), добавил канальную
  синхронизацию `/main`: 20/20 повторов и 139/139 Vinteo PASS. Полный `cargo test`
  остаётся FAILED (1421 passed, 1 failed, 47 ignored), теперь только из-за
  `stage87_pdfium_cancel_allows_rename_and_reopen`; общий FAIL не скрывается.
  Protocol 4, `.fleet` 2 и 3.2.0 сохранены. Подробности —
  `docs/design/STAGE7_6_PROGRESS.md`.
- 8.9.8 учитывает шаги анимаций в доступности ◀/▶: общая
  `material::navigation_availability`, локальный `PptClickState` с привязкой к
  поколению и слайду, групповое состояние из `ShowCoordinator`. На первом и
  последнем слайде кнопки работают по фактическому ClickIndex/ClickCount,
  неизвестный шаг не считается нулевым, Raster/PDF сохраняют границы страниц,
  председатель и Closing блокируют кнопки. COM-защита последнего шага,
  клавиатура и `preview_nav_pair` не менялись. Protocol 4, `.fleet` 2 и 3.2.0
  сохранены. Подробности — `docs/design/STAGE8_PROGRESS.md`.
- 8.9.7 унифицирует запуск по двойному клику и навигацию: выбранные удалённые
  устройства запускают группу через существующий `fleet_open_selected_presentation`,
  иначе используется локальный `Cmd::Open`; скрытого fallback нет. Одна пара
  ◀/▶ под текущим превью и клавиши Left/Right используют общий
  `presentation_prev/next` с приоритетом группы; экран показа использует тот же
  helper. Текстовый ввод и автоповтор игнорируются, Ctrl+стрелки остаются
  панорамированием. Отдельное окно оператора показывает локальный слайд при
  отсутствии группы. Отдельное видео сохраняет видеопульт. Protocol 4, `.fleet` 2
  и 3.2.0 не менялись. Подробности — `docs/design/STAGE8_PROGRESS.md`.
- 6.7.1 реализован: автоматический безопасный анализ PPTX/PPSX без PowerPoint,
  порядок слайдов по presentation.xml, динамика/медиа/внешние зависимости,
  фоновый PreviewWorker, кэш по SHA-256, индикаторы и подробности оператора.
  Целевые тесты и реальный GUI smoke PASS; Protocol 4, `.fleet` 2 и 3.2.0 сохранены.
  Подробности — `docs/design/STAGE6_PROGRESS.md`, раздел 6.7.1.
- 6.7.2 реализован: capability `slide_animations`, фактические
  `click_index/click_count`, абсолютный `GoToClick`, пошаговые Next/Prev,
  предыдущий слайд в состояние после всех анимаций (-2) и индикация шага в GUI.
  Raster остаётся статическим и синхронизируется только по слайду. Реальный
  COM-smoke на одном Native Agent визуально подтвердил шаги 1/2/3; два Native
  Agent и смешанная Native/Raster-группа — SKIP из-за общего PowerPoint на
  lab-машине. Protocol 4, `.fleet` 2 и 3.2.0 сохранены.
- 6.7.3 реализован: capability `embedded_media`, список медиа текущего слайда
  с `Shape.Id`, абсолютные Play/Pause/Resume/Stop/Restart, индивидуальное
  управление каждым объектом, компактный блок оператора и фактические
  состояния участников. Raster не получает команды. Управление громкостью
  через COM в активном slideshow не подтверждено, поэтому mute-кнопок нет.
  Реальный smoke на одном Native Agent: два видео, аудио, все команды, переходы
  слайдов и неизменность SHA-256 PPTX — PASS; два Native Agent и смешанная
  Native/Raster-группа — SKIP из-за общего PowerPoint на lab-машине.
- 6.7.4 реализован: Native по умолчанию для PowerPoint, Raster только по явному
  выбору, председатель всегда Native; шаги анимации председателя через
  `ChairmanNavigationEvent.click_index/click_count`, встроенное медиа через
  `ChairmanMediaCommand`; быстрое Next/Prev не пропускает шаги ожиданием/
  целевым шагом; recovery сохраняет `click_index`, Restore 8.8 не переоткрывает
  исправный Native и применяет шаг без полного GotoSlide. Подробности и
  ограничения — `docs/design/STAGE6_PROGRESS.md`, раздел 6.7.4.
- Этапы 3, 3.1 и 3.2 реализованы; этап 3 принят пользователем.
- Ручная приёмка этапа 3: **16 PASS, 0 FAIL, 9 SKIP**; пропущенные сценарии
  перенесены на физические устройства, а не считаются пройденными.
- Этапы 4, 4.1 и 4.2 реализованы и зафиксированы: удалённый запуск, замена и
  закрытие PowerPoint, состояния по Agent, безопасное разрешение кэша по SHA-256
  и расширению, session-bound команды, подтверждение HWND и закрытия, pin кэша,
  отдельные ожидания Controller, корректная проверка COM-документа и безопасное
  завершение runtime.
- Статус этапа 4: **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.
  Ручная приёмка отложена до физических компьютеров/планшетов; чек-лист —
  `docs/testing/FLEET_STAGE4.md`.
- Этап 5 реализован: выбор локального/удалённых устройств, групповые абсолютные
  переходы, фактические позиции, ручная синхронизация, reconnect и сохранение
  прежних показов до подтверждённого закрытия. Этапы 5.1 и 5.1.1 исправляют
  FIX01–FIX10 независимого ревью: latest desired wins, подтверждение A/B и Idle
  без FileMeta, независимый локальный показ, проверяемый локальный `GotoChecked`,
  согласование авторизованной сессии, безопасные Home/End, разделение текущего
  показа и освобождения старого show_id, завершение локального COM и достоверную
  индикацию синхронизации. Статус:
  **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.
- Этап 5.2.1 реализован: предпросмотр Controller без локального показа,
  отдельный COM-документ PowerPoint, приоритетная очередь, дисковый кэш
  `preview-cache` и LRU-текстуры. Этап 5.2.1.1 стабилизирует отмену Hash/Decode,
  жизненный цикл физического COM-документа, ShutdownBarrier, идентичность
  Decode, перезагрузку вытесненных текстур и проверку SHA-256 исходника.
  Реальные испытания: экспорт 4:3/16:9 и 100 слайдов без slideshow/видимых
  окон, холодный/тёплый кэш, отложенный экспорт при локальном показе,
  A→B→A, чужой открытый документ и shutdown с активным предпросмотром. Статус:
  **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING** (возобновление
  после локального показа и Fleet+предпросмотр на физических Agent — SKIP).
  Передача 5.2.2 — `docs/design/STAGE5_2_1_HANDOFF.md`.
- Этап 5.2.2 реализован: отдельное окно оператора, автоматическое открытие,
  таймер на монотонном времени, виртуализированная лента, список материалов с
  готовностью/причинами пропуска, независимые состояния участников,
  существующие групповая синхронизация и закрытие. Остаточные PREVIEW-FIX07–10
  исправлены: идентичность снимка A→B→C, неизменяемый снимок SHA-256, раздельные
  диапазоны миниатюр, подтверждаемое освобождение COM без завершения чужих
  документов. Дополнительно исправлен `state_seq` Agent при Idle, из-за которого
  группа могла не завершиться. Статус: **IMPLEMENTATION COMPLETE — HARDWARE
  ACCEPTANCE PENDING**; передача — `docs/design/STAGE5_2_2_HANDOFF.md`.
- Этап 5.2.3 реализован: адаптивная компоновка по `viewport.inner_rect`,
  компактная шапка, контрастный таймер, один блок состояния предпросмотра,
  адаптивная лента, закреплённый следующий слайд; уникальные безопасные снимки
  без перезаписи чужих файлов; изоляция поколений COM-моста; достоверность
  текущей/следующей текстуры и честный placeholder. Статус:
  **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.
- Автоматические тесты после 6.6 (целевые, не полный комплекс): agent_image 3,
  agent_pdf 8, pdf_preview 4, agent_show 39, show_coordinator 46, ui_operator 30,
  material 2, render 42 (4 ignored), preview 89 (9 ignored), shutdown 13
  (1 ignored), PPT 105 (12 ignored), Fleet 223, commands::flow_tests 261;
  `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS.
  Протокол 4, `.fleet` 2.
- Этап 6.1 ввёл общие `MaterialKind`/`ShowPosition`, `ShowCommand` и
  `remote_show_materials`; 6.2 добавил удалённый PDF; 6.3 — удалённое
  изображение: `ImageRuntime`, async decode PNG/JPEG/BMP/WebP с лимитами
  памяти, `ShowPosition::Single`, подтверждение фактической отрисовки,
  preview без COM. Реальный smoke на Debug EXE с одним lab Agent: PNG/JPEG,
  портрет/альбом, 5000×3000, повреждённый файл, Image→Image,
  PPTX→Image→PDF→PPTX, preview, закрытие во время подготовки и завершение —
  PASS. Анимированные форматы — только первый кадр. Несколько физических Agent,
  125/150 %, длительная нагрузка и визуальная сверка оператора — SKIP.
  Подробности — `docs/design/STAGE6_PROGRESS.md`.
- 6.6 выполнен сокращённо: PowerPoint+PDF+изображения, исправление PDF-кэша и
  ImageRuntime, короткий smoke PASS. 6.4.1 выполнен: абсолютные команды видео,
  mute, Agent `VideoRuntime` и подтверждённый Closed. 6.4.2 выполнен:
  `video_show`, `VideoControl`/`VideoStatus`, передача через проверенный кэш,
  групповые Start/Pause/Resume/Stop/Restart и индивидуальный mute, активный
  smoke с двумя loopback Agent PASS. 6.4.3 выполнен: общий видеопульт
  встроенного/отдельного рабочего места, групповой и индивидуальный mute,
  фактический локальный статус и ожидание подтверждённого Closed; GUI-матрица
  DPI — SKIP. 6.4.4 выполнен: capability `chairman_video`, абсолютные команды
  председателя через `ShowCoordinator` и клавиши окна показа, сохранение видео
  в 7.4 без фиктивной позиции, `VideoRecovery` после reconnect и Restore 8.8
  до Ready без автозапуска; исправлены Restart/mute и потеря VideoRecovery
  Open. Реальный GUI smoke chairman и аварийное восстановление Controller PASS;
  операторские Mute/Restore/Close через GUI и независимые Agent — SKIP. 6.5
  (аудио) отложен. Общая контрольная точка (полный тест, Release, Clippy,
  audit, Vinteo, Fleet Lab 2/10 и GUI) перенесена после этапа 7.
- 7.1–7.3 реализуют desired state и recovery после reconnect в существующем
  `ShowCoordinator`: Open/GoTo/Close по последнему намерению, ожидание точного
  кэша, ограниченные попытки и минимальная индикация. 7.3 исправляет навигацию
  во время ожидания материала (фактические `show_id`/SHA-256), автоматическое
  закрытие retired-показа исключённого Agent и согласование начального Idle
  перезапущенного Agent с его retired-записями. Закрытие retired-показа работает
  и при уже начатом закрытии группы; неудачная отправка Close имеет ограниченный
  повтор. Ожидания команд хранятся по `(AgentId, operation_id)`, поэтому несколько
  Close одному Agent не теряют операции и ошибки. Целевые тесты — show_coordinator
  60, ui_fleet 11 PASS. Полный PDF reconnect-smoke и реальный перезапуск процесса
  Agent **НЕ ЗАВЕРШЕНЫ** из-за UI-автоматизации; они переданы для ручной проверки.
  Подробности — `docs/design/STAGE7_PROGRESS.md`.
- 7.GUI встраивает трёхпанельное рабочее место оператора во вкладку
  «Презентации»: материалы, общий центральный предпросмотр/навигация и устройства.
  Отдельное окно сохранено для второго монитора; оба интерфейса используют один
  `ShowCoordinator`, `PreviewEngine`, `ui.selected` и таймер. Новые конфигурации
  не открывают отдельное окно автоматически. Ручная визуальная приёмка активного
  показа передана пользователю; подробности — `docs/design/STAGE7_PROGRESS.md`.
- 8.1–8.2 реализованы: окно активного показа PPTX/PDF/изображения удерживается
  поверх обычных окон (PPTX — `HWND_TOPMOST` по PID и классу, PDF/изображения —
  AlwaysOnTop сцены), основное окно Agent минимизируется и проверяется не чаще
  500 мс, восстанавливается только после подтверждённого завершения. Ручная
  синхронизация принудительно отправляет `GoToSlide` даже при совпадении позиции
  и восстанавливает PowerPoint из `Done`/`BlackScreen`/`WhiteScreen`, проверяя
  `State` и фактический `SlideIndex`. Целевые тесты и короткий smoke на одном lab
  Agent — PASS; физические планшеты, несколько Agent, DPI 125/150 % и длительная
  нагрузка — на ручную проверку. Подробности — `docs/design/STAGE8_PROGRESS.md`.
- 8.3 стабилизирует клавиатурный фокус без новой оконной подсистемы: подготовленное
  видео Armed использует существующее ограниченное восстановление, консоль и
  нативное окно видео не считаются клавиатурной целью сцены, Agent запрашивает
  фокус сцены только при создании/возврате поверх Native. Целевые тесты и реальные
  smoke видео Space/Pause/Resume и PowerPoint Space — PASS; физические Agent,
  переходы форматов, второй монитор и DPI — ручная приёмка. Protocol 4 и `.fleet` 2
  сохранены. Подробности — `docs/design/STAGE8_PROGRESS.md`.
- 8.8 добавляет общую и индивидуальную операцию комплексного восстановления в
  существующем `ShowCoordinator`: A — проверка/окно/фокус, B — актуальный GoTo,
  C — прежние RecoveryState/DisplayTransition с подтверждаемым освобождением.
  Результаты раздельны по устройствам; повторные нажатия, смена поколения, Offline,
  Native/Raster и независимый локальный материал обрабатываются без второго
  координатора и без изменения Protocol 4/`.fleet` 2. Целевые тесты и Release PASS;
  Fleet Lab 2 проверяет только регистрацию процессов. Активный GUI/PowerPoint smoke
  не завершён, существующий native video z-order тест воспроизводимо FAIL на
  `src/video.rs:435`; физическая приёмка обязательна. Подробности — STAGE8_PROGRESS.
- 7.RETURN разделяет локальный Escape Agent и завершение мероприятия оператором.
  Активная группа сохраняется при `Idle` участников; намеренный локальный выход не
  открывается автоматически после reconnect. Явный возврат с Agent или выборочное
  восстановление с Controller использует capability `show_return`, проверку
  сессии/`show_id`/`intent_seq`, точный кэш и прежний recovery; синхронизация также
  восстанавливает отсутствующие PPTX/PDF/изображения, не добавляя посторонние
  устройства. Protocol 4 и `.fleet` 2 сохранены. Целевые тесты PASS; физическая
  приёмка остаётся ручной. Подробности — `docs/design/STAGE7_PROGRESS.md`.
- 7.IMG.1 реализует только полноразмерный PNG-экспорт отдельных слайдов на
  Controller в существующем `PreviewEngine`/COM/worker. Профиль 1920×1080 вписывает
  слайд с сохранением пропорций; общий кэш проверяет готовый файл и переживает
  перезапуск. Fleet, Agent runtime, GUI и передача изображений не изменялись.
  Целевые тесты 73 PASS, реальный smoke 16:9/4:3 и тёплого кэша PASS.
  Подробности и API 7.IMG.2 — `docs/design/STAGE7_IMG_PROGRESS.md`.
- 7.IMG.2 реализует порционную подготовку выбранной презентации, RasterManifest,
  передачу производных PNG через существующий Fleet Transfer и проверенный кэш Agent.
  Capability `raster_slides` сохраняет совместимость; Protocol 4 и `.fleet` 2 не
  изменены. Runtime показа последовательности PNG реализован в 7.IMG.3.
  Целевые тесты, `cargo check --all-targets` и реальный smoke с одним loopback Agent
  PASS. Подробности, состояния и API 7.IMG.2–7.IMG.3 — `docs/design/STAGE7_IMG_PROGRESS.md`.
- 7.IMG.3 реализует удалённый показ PowerPoint как последовательности PNG без
  PowerPoint/COM на Agent: `DisplayMode` отдельно от `MaterialKind`, capability
  `raster_show` отдельно от приёма PNG `raster_slides`, команда `OpenRaster`,
  `RasterRuntime` с одним worker, pin/unpin проверенного PNG, ограниченным кэшем
  текстур и latest-desired; локальная навигация Agent заблокирована, TopMost и
  минимизация сохранены. Старые Agent остаются Native; reconnect/restart Raster
  не подменяется Native, полное восстановление — 7.IMG.5. Protocol 4 и `.fleet` 2
  не изменены. Целевые тесты и реальный smoke на одном lab Agent — PASS.
  Подробности — `docs/design/STAGE7_IMG_PROGRESS.md`.
- 7.IMG.4 реализует индивидуальные режимы Native/Raster для каждого Agent и
  управляемое переключение во время активной группы: `ShowCoordinator` хранит
  отдельно режим следующего запуска, желаемый/фактический режим участника и
  `DisplayTransition` (`Preparing`/`ClosingOld`/`OpeningNew`/`Navigating`/`Failed`).
  Смешанная группа использует один материал, таймер и цель; старый runtime
  закрывается только после готовности PNG/PPTX, новый открывается с отдельным
  `show_id` и восстанавливает актуальную позицию. Поздние статусы, быстрая смена
  режима, ошибки, локальный Escape и завершение группы обрабатываются без
  Native-подмены Raster. UI получил per-device переключатели и общие действия.
  TASK09 исправлен (`raster_navigation_total`). Protocol 4 и `.fleet` 2 не
  изменены. Целевые тесты PASS; реальный smoke с двумя lab Agent — PASS.
- 7.IMG.5 завершает восстановление Raster и 7.RETURN: один `ShowCoordinator`
  владеет `RecoveryState`/`DisplayTransition`; смена сессии инвалидирует старый
  переход, сохраняет желаемый режим и при необходимости восстанавливает
  `OpenRaster` на последней позиции. Точная готовность PNG проверяется по
  SHA-256/профилю/версии/слайду, `recheck_raster_slide` повторно запускает
  существующий Transfer, а `RasterPreparation` приоритизирует цель. Возврат
  после Escape и ручная синхронизация используют тот же recovery; Native, PDF и
  изображения не менялись. Целевые тесты PASS; визуальный smoke — ручная
  проверка. Подробности — `docs/design/STAGE7_IMG_PROGRESS.md`.
- 7.CHAIR.2 завершает режим председателя: `chairman_appointment`,
  `chairman_transfer` и действующие полномочия разделены, подготовка Native/
  Raster автоматическая, A→B и быстрое A→B→C используют одно последнее
  намерение. Добавлена совместимая capability `chairman_ack` и типизированное
  подтверждение применения/отзыва; до ack Controller не показывает председателя
  действующим, для старого Agent 7.CHAIR.1 сохранён legacy-путь. Навигация
  ограниченно накапливает только последнюю позицию, `goto_operation_id`
  отделяет ручной переход от запоздавшего Pos, Pos finishing runtime
  игнорируется. Выбранное устройство сохраняется между PPTX-докладами с новым
  epoch; reconnect, Escape, ошибки, смена материала и завершение права не
  возвращают. Protocol 4, `.fleet` 2 и 3.2.0 сохранены; визуальный PowerPoint
  smoke и физические Agent — ручная приёмка. Подробности и точки 7.4 —
  `docs/design/STAGE7_CHAIR_PROGRESS.md`.
- 7.4 восстанавливает активное мероприятие после аварии Controller через
  отдельный `fleet_active_show.json` профиля: материал/SHA-256, участники,
  сохранённые show_id, режимы, цель, retired и Closing. Запись атомарная,
  ограничена 64 КиБ, обычная навигация coalesce ≤700 мс; критические изменения
  сохраняются до Open/Close. После Continue существующий `ShowCoordinator`
  согласует статусы: исправный Native/Raster принимается без Open, разница
  позиции — GoTo, режим — DisplayTransition, отсутствие runtime — RecoveryState
  с новым show_id. Локальный источник проверяется по SHA-256; полномочия
  председателя не восстанавливаются. Целевой crash-smoke с независимым Agent —
  SKIP из-за Lab Job Object и GUI-автоматизации; подробности —
  `docs/design/STAGE7_PROGRESS.md`.
- 7.CHAIR.1 реализовал базового председателя на Native PPTX:
  `ChairmanAuthority`, `authority_epoch`, `chairman_control`, событие
  `ChairmanNavigation`, групповую рассылку через `change_target` и блокировку
  обычной навигации. История сохранена в том же документе.
- 7.5 выполнен как аудит и регрессия аварийной устойчивости: сеть (7.5.1),
  передача и кэш (7.5.2), движки (7.5.3). Подтверждён и исправлен один дефект
  публикации кэша (BUG-752-01); добавлены регрессии для одновременного offline
  нескольких Agent, смешанной Native/Raster-группы, Restore All, Close до
  запуска Raster и потери подтверждения освобождения Raster. Native video
  z-order тест воспроизводимо FAIL (O75-01; в прогоне 6.4.4 —
  `src/video.rs:546`) и вынесен на отдельное расследование; TopMost-проверка не
  ослаблялась. Подробности, коммиты и
  ограничения — `docs/design/STAGE7_PROGRESS.md`.

## Правила разработки

### Переиспользование

- Сначала искать существующую функцию/компонент, затем писать новое.
- `add_files`/`add_local`, `Cmd` → `App::act`/`App::apply`, общие пути профилей,
  `safe_name`, существующие COM/PDF/видео/аудио-подсистемы переиспользовать.
- Не дублировать списки презентаций, кэш не является вторым списком.
- Не возвращать Classic, старый сервер/клиент, общий пароль, резервный сервер
  и вкладку «Сеть».

### Fleet

- Работать только внутри авторизованной WSS-сессии; Agent не может загружать
  файлы на Controller.
- Не менять Fleet Protocol 4, `.fleet` 2, ControllerId/AgentId и доверие без
  отдельного согласования.
- Новые сообщения/поля — только с обратной совместимостью и capability.
- Соблюдать лимит сообщения 64 КиБ; данные — ограниченными бинарными блоками.
- Передачи и отмену привязывать к `session_id` и `transfer_id`; не терять
  `FileCancel` при заполненных каналах.
- Не удалять готовый кэш и пользовательские исходники автоматически.

### COM, показ и ShutdownBarrier

- Не возвращать межпроцессное встраивание PowerPoint (`SetParent`, `PptHost`,
  Mixed DPI) и не делать Controller демонстрационным участником Fleet.
- PptLaunch, COM-активацию, автофокус, TopMost, PDFium/Hayro, Vinteo не ломать
  без прямой необходимости.
- Действия показа — через `Cmd` и существующий `App::act`/`apply`.
- Фоновые workers, файловые операции, хеширование и кэш должны иметь
  подтверждаемое завершение и входить в `ShutdownBarrier`.
- Тайм-аут не считать подтверждением завершения; новый runtime не создавать при
  незавершённых конфликтующих ресурсах.
- Не завершать чужие/физические процессы Agent при закрытии Controller.

## Тестирование с 6.6 (сокращённое)

Начиная с 6.6 применяется сокращённое тестирование. После изменений выполнять
только необходимое:

```powershell
cargo check
git diff --check
# целевые тесты изменённой логики
python scripts/scan_ui_symbols.py   # только при изменении GUI
# короткий реальный smoke при изменении runtime/жизненного цикла
```

- Не запускать пересекающиеся группы тестов и не повторять проверки
  неизменённых подсистем.
- Полный `cargo test`, Release, Clippy, audit, Vinteo, Fleet Lab 2/10 и
  расширенную приёмку перенести на общую контрольную точку после этапа 7 и GUI.
- При критической ошибке разрешается расширить тестирование в необходимом
  объёме.
- Не выдавать наличие тестов или статический анализ за успешный прогон; для
  передачи файлов проверять фактическое содержимое/SHA-256 на диске.
- Локальный стенд: `scripts/start_fleet_lab.ps1`; подробности в
  `docs/testing/FLEET_LAB.md`.
- Release: `target\release\presentator.exe`.

## Git

- Работать в `v3.2`; не менять `origin/v3.0`.
- Не выполнять commit, push, merge или tag без явной команды пользователя.
- Перед коммитом проверить `git status`, `git diff`, отсутствие секретов,
  сертификатов, приватных ключей, пользовательских материалов, кэшей,
  временных файлов, журналов и артефактов сборки.
- Секреты, токены, cookies, пароли и приватные ключи не хранить в Git/логах.

## Известные ограничения

- Полноэкранный PPTX/PDF/видео: автофокус не прошёл ручную приёмку; TopMost
  работает без гарантии клавиатурного ввода; возможно моргание PPTX и редкая
  потеря первоначального фокуса.
- Многомониторные испытания отложены.
- Передача Fleet не продолжается с байтового смещения.
- Источник проверяется по размеру/mtime; постоянного watcher нет.
- Готовые объекты перепроверяются по SHA-256 при переподключении.
- Одинаковое содержимое с разными расширениями использует жёсткие ссылки на
  один проверенный объект; удалённо реализованы PowerPoint, PDF, изображения и
  видео.
- Режим оператора и удалённые PDF/изображения проверены на одном lab Agent;
  несколько физических Agent/планшетов, 125/150 % и длительная нагрузка — SKIP.
  Видео: локальный Agent `VideoRuntime` 6.4.1, сетевые команды/групповое
  управление 6.4.2, видеопульт 6.4.3, председатель и восстановление 6.4.4
  готовы; аудио 6.5 ещё нет. Синхронизация анимаций, seek и временная
  синхронизация видео — нет. PDF/изображение подтверждаются по нарисованной
  текстуре окна
  сцены, без аппаратной гарантии отсутствия перекрытий. Для анимированных
  GIF/APNG/WebP удалённо показывается только первый кадр.
- Снимок предпросмотра сохраняет относительные ссылки PowerPoint, но не
  фиксирует внешние абсолютные ресурсы. При активном локальном PowerPoint
  новые изображения не экспортируются, показываются ранее готовые.
- 6.7.4: штатный медиаплеер PowerPoint не распознаёт пользовательские действия
  достоверно; поддержаны явные команды панели председателя. Автозапуск при
  GotoSlide, сложные триггеры и точная временная синхронизация медиа не
  гарантируются. Реальный GUI smoke на одном Native Agent не завершён; два
  Native Agent/смешанная группа, DPI и физические планшеты — SKIP.
- Часть замечаний независимого анализа — архитектурные риски, а не
  подтверждённые ошибки; полный список — `docs/backlog.md`.
- Локальный стенд не заменяет испытания физической сети и планшетов.

## Экономия контекста

- Сначала `AGENTS.md`, затем нужный раздел `PROJECT.md`/документа.
- Использовать поиск по символам и выборочное чтение.
- Не читать `target/`, бинарные файлы, изображения, журналы, тестовые видео без
  необходимости.
- Не перечитывать все исходники при каждом задании.
- В отчёте указывать только реально выполненные проверки и известные ограничения.

# Документация Presentator

Актуальная документация — в [`../PROJECT.md`](../PROJECT.md). Здесь — релизы,
отчёты о тестировании, дизайн-заметки и архив этапов разработки.

## Architecture v2

- [`architecture-v2/README.md`](architecture-v2/README.md) — входная точка нового
  Roadmap и результаты полного архитектурного аудита.
- [`architecture-v2/11_ROADMAP.md`](architecture-v2/11_ROADMAP.md) — 22 пакета,
  зависимости, риски и критерии завершения.
- [`architecture-v2/01_CURRENT_ARCHITECTURE.md`](architecture-v2/01_CURRENT_ARCHITECTURE.md) —
  фактическая карта подсистем, GUI-связанность и границы старого operator PowerPoint.
- [`architecture-v2/06_TARGET_ARCHITECTURE.md`](architecture-v2/06_TARGET_ARCHITECTURE.md) —
  целевой Cargo Workspace; [`architecture-v2/08_APPLICATION_API.md`](architecture-v2/08_APPLICATION_API.md) —
  независимый контракт GUI/Rust.
- [`architecture-v2/13_OOXML_FEASIBILITY.md`](architecture-v2/13_OOXML_FEASIBILITY.md) —
  результаты пакета №2: прототип OOXML + Tauri 2 + WebView2, матрица
  совместимости, ограничения и решение **C**.
- [`architecture-v2/14_OOXML_PLAYER_CONTROL.md`](architecture-v2/14_OOXML_PLAYER_CONTROL.md) —
  пакет №2.1: исправление Next на последней анимации, базовый Previous,
  очередь/поколения, lifecycle, миниатюры и Tauri-замер Wheel.

Выбранный стек Controller — Tauri 2 + React + TypeScript + WebView2.
ChristopherVR/ooxml проверен изолированным прототипом: рендеринг,
forward-анимации, триггеры, медиа и offline работают. В 2.1/2.1.1 локальная
source-сборка добавила step state, базовый Previous и исправление последней и
автоматически запущенной анимации; официального upstream in-container/step API
по-прежнему нет. Предварительное решение — **C: контролируемый пилот, замена
операторского PowerPoint сейчас NO-GO**. Развитие отдельного operator PowerPoint
прекращено, но его общий COM/Native Agent/Classic/Preview код не удаляется до
доказанной миграции. Полный прогон тестов временно отключён владельцем;
результаты прошлых этапов ниже являются историческими, а не проверками
Architecture v2.

## История: 3.2.0, этапы 5–5.2.3 реализованы

Ветка `v3.2`. Режимы Controller/Agent, WSS/TLS, индивидуальное доверие,
автоматическая передача материалов, локальный кэш и удалённый PowerPoint
реализованы. Этап 5 добавляет выбор устройств, групповые абсолютные переходы,
фактические позиции, ручную синхронизацию и сохранение прежних показов до
подтверждённого закрытия. Этапы 5.1 и 5.1.1 закрывают FIX01–FIX10 независимого
ревью: быстрые переходы, подтверждение A/B, независимый локальный показ,
проверяемый локальный `GotoChecked`, reconnect, безопасные Home/End, разделение
текущего показа и освобождения старого show_id, завершение локального COM и
достоверную индикацию синхронизации. Этап 5.2.1 реализует технический
предпросмотр Controller без локального показа: headless-экспорт PowerPoint,
приоритетную очередь, дисковый кэш по SHA-256 и LRU-текстуры. Этап 5.2.2
добавляет отдельное окно оператора с текущим/следующим слайдом, таймером,
участниками, виртуализированной лентой, материалами и устройствами; навигация
и закрытие идут через существующий `ShowCoordinator`. Этап 5.2.3 стабилизирует
компоновку и таймер, делает снимки предпросмотра безопасными и уникальными,
изолирует поколения COM-моста и не показывает устаревшие изображения как
актуальные. Этап 5.2.3.1 закрыл финальные замечания: атомарная публикация
снимков без перезаписи и подтверждение освобождения COM по фактическим
документам моста. Этап 3 принят пользователем: **16 PASS, 0 FAIL, 9 SKIP**.
Этапы 4–5.2.3: **IMPLEMENTATION COMPLETE — HARDWARE ACCEPTANCE PENDING**.
Этап 6.2 добавил удалённый PDF, этап 6.3 — удалённые изображения:
`PdfRuntime`/`ImageRuntime`, подтверждение фактической страницы/отрисовки,
предпросмотр PDF и изображений без COM. Целевые тесты и реальный smoke — в
[`design/STAGE6_PROGRESS.md`](design/STAGE6_PROGRESS.md). Этап 6.6 выполнен
в сокращённом объёме: PDF-кэш и ImageRuntime, короткий smoke; 6.4/6.5
отложены. Этапы 7.1–7.3 добавляют desired state и автоматическое восстановление
после reconnect, 7.GUI встраивает трёхпанельное рабочее место оператора в
основное окно. Этапы 8.1–8.2 стабилизируют удержание показа на Agent
(TopMost PPTX, минимизация окна Agent, периодическая проверка порядка окон) и
делает ручную синхронизацию принудительной, включая восстановление PowerPoint
после чёрного экрана. Навигация для
ИИ-агентов — [`../AGENTS.md`](../AGENTS.md).

- [`design/STAGE5_2_1_HANDOFF.md`](design/STAGE5_2_1_HANDOFF.md) — реализация,
  API предпросмотра, кэш, COM и результаты испытаний этапа 5.2.1.
- [`design/STAGE5_2_2_HANDOFF.md`](design/STAGE5_2_2_HANDOFF.md) — окно
  оператора, `OperatorState`, таймер, лента, материалы, устройства и передача
  этапу 5.2.3.
- [`testing/STAGE5_2_2.md`](testing/STAGE5_2_2.md) — автоматические и реальные
  испытания режима оператора 5.2.2.
- [`design/STAGE6_HANDOFF.md`](design/STAGE6_HANDOFF.md) — передача этапу 6:
  контракты форматов, PreviewEngine, оператор, ShutdownBarrier, план 6.1–6.6.
- [`design/STAGE6_PROGRESS.md`](design/STAGE6_PROGRESS.md) — накопительный журнал
  подэтапов 6.1–6.6; 6.1–6.3 и 6.6 (сокращённо) завершены, 6.4/6.5 отложены.
- [`design/STAGE7_PROGRESS.md`](design/STAGE7_PROGRESS.md) — desired state,
  восстановление после reconnect (7.1–7.4), встроенное рабочее место оператора
  (7.GUI), 7.RETURN и комплексная аварийная устойчивость 7.5 (сеть,
  передача/кэш, движки).
- [`design/STAGE7_6_PROGRESS.md`](design/STAGE7_6_PROGRESS.md) — комплексные
  аварийные испытания 7.6: матрица A–J, исправления MFPlay и native-тестов,
  ресурсные серии, полная регрессия, SKIP и аппаратный чек-лист.
- [`design/STAGE8_PROGRESS.md`](design/STAGE8_PROGRESS.md) — удержание окна
  показа на Agent (8.1) и принудительная ручная синхронизация PowerPoint
  после чёрного экрана (8.2), причины, проверки и ограничения.
- [`design/STAGE8_10_PROGRESS.md`](design/STAGE8_10_PROGRESS.md) — Win32 host
  интерактивного PowerPoint через SetParent, режим оператора, группа,
  председатель, TopMost/DPI и ручная визуальная приёмка (SKIP).
- [`design/STAGE8_11_PROGRESS.md`](design/STAGE8_11_PROGRESS.md) — сцена Agent
  (фон, таймер, часы, Close), capability `scene_control` и остаточные
  исправления GUI 8.10.7.
- [`design/STAGE8_11_FIX_PROGRESS.md`](design/STAGE8_11_FIX_PROGRESS.md) — FIX
  пакета №6: SceneStatus Mutex, навигация, звук видео, ширина Controller,
  PDFium при старте и адресные ревизии сцены.
- [`design/STAGE8_11_FIX2_PROGRESS.md`](design/STAGE8_11_FIX2_PROGRESS.md) —
  FIX №2: быстрая навигация по GotoCompleted, priority-очередь COM,
  стабильное JPG-превью, упрощённая панель материалов и фон под часами и
  таймером Agent.
- [`design/STAGE8_11_FIX3_PROGRESS.md`](design/STAGE8_11_FIX3_PROGRESS.md) —
  FIX №3: fast path COM-навигации, отложенные Saved/media_report/экспорты,
  timeout без бесконечного expected и закрытие фоновой сцены Agent двойным
  Escape/двойным щелчком.
- [`design/STAGE8_11_FIX4_PROGRESS.md`](design/STAGE8_11_FIX4_PROGRESS.md) —
  FIX №4: защита от ложного Ended при ошибках COM, восстановление после
  потери COM-документа, Restore операторского PowerPoint, надёжность очереди
  предпросмотра и отключение необязательного Raster для Native-группы.
- [`design/STAGE8_11_FIX5_PROGRESS.md`](design/STAGE8_11_FIX5_PROGRESS.md) —
  FIX №5: последовательные анимации без бесконечных коррекций, диагностика
  аварийного PowerPoint, скрытый запуск slideshow, Recovery-встраивание,
  Z-order фона Agent и возобновление предпросмотра.
- [`design/STAGE8_11_FIX6_PROGRESS.md`](design/STAGE8_11_FIX6_PROGRESS.md) —
  FIX №6.1: раздельные политики видимости Native/встроенного slideshow,
  восстановление видимости и идентичности в Reveal, ограниченные повторы,
  фактический Z-order фона и возврат сцены после ошибки запуска Agent.
  FIX №6.2: удаление SetParent/PptHost/Mixed DPI и локального демонстрационного
  участника Controller, подтверждение Z-order/HWND, совместимость настроек,
  Recovery и Restore. FIX №6.3: независимая групповая навигация,
  последовательные анимации без потери конечной цели, защита от устаревших
  событий, удаление OperatorRuntime и безопасное обновление managed HWND.
  FIX №6.4: ограниченная очередь шагов между слайдами, HWND только по COM,
  независимый оконный runtime оператора для PPTX/PDF/изображений/видео,
  единая опция и Hide/Show без завершения группы. FIX №6.5: удаление большого
  статического превью, вертикальная виртуализированная лента миниатюр,
  thumbnail-only экспорт, подтверждённое освобождение операторских runtime,
  ограниченные коррекции PowerPoint и строгая идентификация HWND перед
  Hide/Show, сессионная опция операторского материала. FIX №6.5.1: служебная
  временная папка превью с сессионной очисткой, миниатюры изображений и первого
  кадра видео, самостоятельный оконный показ без Agent, безопасное
  восстановление зависших workers, привязка ClickCount к слайду, направленный
  прогресс и очередь 32, Hide/Show внутри COM worker. FIX №6.5.2: фиксированные
  верхние панели Controller, нижняя статусная строка, удаление технических
  сообщений из рабочего GUI, восстановление экранной и клавиатурной навигации,
  сохранение последовательных Next, телеметрический порядок Click/Pos и
  корректное подтверждение `-2`. FIX №6.5.3: единая COM-идентичность окна
  PowerPoint без ложного Failed, устойчивая политика Hidden, безопасный
  fallback managed HWND, последовательные намерения Next/Previous, атомарный
  снимок телеметрии Pos/Click, закрепление нижней панели Controller, очистка
  временных превью после подтверждённого shutdown, защита reparse points и
  ограниченная политика зависшего Media Foundation ReadSample. FIX №6.5.4:
  фактическое обнаружение окна PowerPoint при недоступном COM HWND,
  подтверждаемые Hide/Show с backoff, скрытие служебной рамки PowerPoint у
  оператора, Left/Right в PDF viewport, самостоятельное видеоуправление,
  Space из окна видео и контекстные сообщения standalone. FIX №6.5.5:
  корректное чтение class/title HWND, безопасный выбор без площади, стабильная
  подпись Hide/Show, ограниченное скрытие служебных рамок, перемотка Left/Right,
  проверка идентичности COM-документа предпросмотра, карта анимаций PPTX и
  предзагрузка ±3 слайдов с защитой от преждевременного Next. FIX №6.5.6:
  сохранение миниатюр/текстур при запуске PPTX, единая SHA-256-идентичность
  оригинала и снимка, проверка fingerprint карты анализа, фиолетовая кнопка
  Hide/Show, видимый курсор оператора, безопасный пустой/неоднозначный выбор
  HWND, запрет перехода после timeout конфликта анимаций и независимое
  COM-уточнение ±3 с раздельными источниками; карта используется Native Agent
  и ShowCoordinator без изменения Protocol 4. FIX №6.5.7: единый SHA-256
  содержимого и асинхронная проверка, предварительная подготовка всех миниатюр
  PPTX/PDF/видео/изображений, постоянный manifest и чтение диска без COM,
  жизненный цикл по списку материалов, отказ от дискового LRU Controller,
  подтверждение foreground операторского PowerPoint и исправление маршрутизации
  AnimationMetadata. Физическая приёмка №6.5.7: PASS — видео/изображения,
  повторный запуск, foreground, Hide/Show, анимации, сохранение и дубликат;
  FAIL — отображение PPTX/PDF, после запуска PPTX, A→B→A, быстрое листание,
  удаление; остальное — SKIP. FIX №6.5.8: cache-only Decode без открытого
  документа, отсутствие циклического декодирования, ремонт повреждённого JPEG,
  порядок JPEG → manifest, повторная очистка, осиротевшие JPEG без manifest,
  защита standalone/workers и жизненный цикл постоянных карт анимаций без
  дискового лимита 64. FIX №6.5.9: отказ от подтверждения анимаций по времени,
  приоритет кэшированной COM-карты над XML, ограниченное ожидание временного
  нулевого ClickCount и безопасный generation-checked `SlideShowView.Next`,
  очистка очереди навигации от повторной обработки, единая фактическая позиция
  для рамки/автопрокрутки без смешивания выбранного и демонстрируемого
  материала, изоляция тестового кэша. FIX №6.5.10: подтверждение фактического
  выполнения `NextChecked` через `NextCompleted`, сохранение очереди до COM-
  результата, защита последнего слайда при временном нуле без разрешения выхода,
  полная/частичная классификация COM-метаданных без ложного нуля и приоритет
  полного COM над XML. FIX №6.6: различение выполненного и намеренно
  заблокированного Next (`executed`), аудит ShutdownBarrier/жизненного
  цикла/HWND/кэша/Recovery/Controller-Agent, сохранение геометрии окна
  оператора, диагностика подготовки миниатюр и единый сценарий физической
  приёмки групп A–D. FIX №6.6.1: независимый выбор B и manifest total при
  активной группе, разделение PPTX COM и безопасной подготовки, tick отложенного
  намерения, защита Next после Previous, групповая перемотка видео по capability
  `video_seek` и устранение повторов CACHE_HIT. FIX №6.6.2: COM busy по
  фактическому runtime и незавершённому closing, обход заблокированного PPTX в
  фоновой очереди, полная готовность участников группового Seek, pending target
  ползунка и позиционное подтверждение/ timeout. FIX №6.6.3: последовательный
  маршрут Native-анимаций из локального шага оператора, телеметрия видео 350 мс,
  подтверждение Seek всеми получателями по operation/show/generation/session,
  фиксированный допуск, ожидание ранних видеокоманд и исключение видео из
  слайдового PreviewEngine. FIX №6.6.4: прямое Native-действие Next/Previous
  без предварительного ClickIndex и 600-мс ожидания, COM `SlideShowView.Next/
  Previous` и capability `native_action`, пассивное распознавание физических
  Left/Right в окне PowerPoint, фиксация предпросмотра на активном материале,
  Stop при перемотке видео в конец и независимые ранние Mute/Start.
- [`design/STAGE7_IMG_PROGRESS.md`](design/STAGE7_IMG_PROGRESS.md) — PNG-экспорт
  слайдов Controller (7.IMG.1), передача и manifest (7.IMG.2), RasterRuntime с
  удалённым показом без PowerPoint (7.IMG.3), индивидуальные режимы Native/Raster
  и управляемые переходы (7.IMG.4), восстановление Raster и возврат (7.IMG.5).
- [`design/STAGE6_9_OFFLINE_PACK.md`](design/STAGE6_9_OFFLINE_PACK.md) — формат
  `.presentatorpack`, экспорт Native/Raster и безопасный импорт в Fleet Cache
  без сети, повторное использование объектов через FileOffer/Cached.
- [`design/STAGE7_CHAIR_PROGRESS.md`](design/STAGE7_CHAIR_PROGRESS.md) — режим
  председателя 7.CHAIR.1–2: автоматическая подготовка Native/Raster, смена A→B,
  authority_epoch, подтверждение `chairman_ack`, сохранение между PPTX, отзыв
  при аварии и точки интеграции 7.4.
- [`testing/STAGE5_2_3.md`](testing/STAGE5_2_3.md) — стабилизация 5.2.3:
  UI/OPERATOR-FIX, реальные сценарии, скриншоты и SKIP.
- [`testing/STAGE8_11_FIX6_ACCEPTANCE.md`](testing/STAGE8_11_FIX6_ACCEPTANCE.md) —
  единая физическая приёмка серии FIX №6: Controller, нестандартные сценарии,
  длительная работа и реальные Agent; все сценарии PENDING до прогона владельцем.
- [`design/FLEET_INTEGRATION.md`](design/FLEET_INTEGRATION.md) — архитектура и
  протокол Fleet, синхронизация материалов, кэш, отмена передач.
- [`design/FLEET_SECURITY.md`](design/FLEET_SECURITY.md) — TLS, доверие,
  авторизация и безопасность передачи файлов.
- [`design/FLEET_MIGRATION_MAP.md`](design/FLEET_MIGRATION_MAP.md) — карта
  переиспользования существующих подсистем.
- [`design/STAGE5_2_HANDOFF.md`](design/STAGE5_2_HANDOFF.md) — передача этапу 5.2:
  экспорт слайдов, миниатюры, кэш и текстуры без локального показа.
- [`testing/FLEET_LAB.md`](testing/FLEET_LAB.md) — локальный стенд и сценарии.
- [`testing/FLEET_STAGE4.md`](testing/FLEET_STAGE4.md) — автоматические и реальные
  проверки удалённого PowerPoint.
- [`testing/FLEET_STAGE5.md`](testing/FLEET_STAGE5.md) — выбор устройств, групповая
  навигация, синхронизация и результаты испытаний.
- [`backlog.md`](backlog.md) — технический долг, включая замечания ревью Kimi.

Текущий релиз Vinteo — 3.1.0 (27.11.2026). Интеграция Vinteo ГТ2-1080
(ПО 2.9.7.1): ручное подключение/отключение, вызовы, завершение конкретного
участника, разовая диагностика, DPAPI, восстановление связи. Совместимость
подтверждена физическими испытаниями (16/16 и 28/28).
История этапов 1–4.1 и решения — [дизайн](design/VINTEO_INTEGRATION.md),
[тестирование](testing/VINTEO_TESTING.md), [релиз 3.1.0](releases/3.1.0.md).

## Релизы

- [`releases/3.1.0.md`](releases/3.1.0.md) — интеграция Vinteo: ручное подключение,
  вызовы, завершение, диагностика, DPAPI.
- [`releases/3.0.3.md`](releases/3.0.3.md) — сервер закрывает молчащие соединения,
  временный файл настроек у каждой копии программы свой.
- [`releases/3.0.2.md`](releases/3.0.2.md) — белый фон плеера в тёмной теме,
  сброс «Показать курсор» при смене роли окна (оператор → сервер).
- [`releases/3.0.1.md`](releases/3.0.1.md) — визуальные правки после проверки
  3.0.0 на двух компьютерах: компактные шапка, список и превью, иконка клавиатуры.
- [`releases/3.0.0.md`](releases/3.0.0.md) — новый интерфейс, две темы,
  разделение `App`, исправления по ревью.
- [`releases/2.5.2.md`](releases/2.5.2.md) — порядок окон «видео — сцена».
- [`releases/2.5.1-update.md`](releases/2.5.1-update.md) — обновление 2.5.1.
- [`releases/2.4.1-update.txt`](releases/2.4.1-update.txt) — обновление 2.4.1.

## Тестирование

- [`testing/`](testing/) — отчёты по этапам 2–10, аудит, инвентарь тестов.
- [`testing/PPT_FOCUS_TESTS.md`](testing/PPT_FOCUS_TESTS.md) — проверка фокуса
  PowerPoint на живом показе.
- [`testing/PDFIUM_TESTS.md`](testing/PDFIUM_TESTS.md) — проверка PDFium.
- [`testing/AUDIT_STAGE10.md`](testing/AUDIT_STAGE10.md) — аудит и план.
- [`testing/VINTEO_TESTING.md`](testing/VINTEO_TESTING.md) — тесты и порядок
  исследования веб-интерфейса Vinteo (HAR-чеклист).
- [`../tests/fixtures/3.0/README.md`](../tests/fixtures/3.0/README.md) — тестовые
  файлы 3.0 и чек-лист ручной проверки.

## Дизайн и сборка

- [`design/VINTEO_INTEGRATION.md`](design/VINTEO_INTEGRATION.md) — интеграция
  управления кодеком ВКС Vinteo: архитектура, настройки, статус протокола.
- [`design/APPLY_SINGLE_EXE.md`](design/APPLY_SINGLE_EXE.md) — как применялись
  патчи «один exe» (историческая инструкция).
- [`design/SINGLE_EXE_BUILD.md`](design/SINGLE_EXE_BUILD.md) — сборка одного exe
  с PDFium и libmpv.

## История

- [`history/`](history/) — отчёты этапов 11–17 и точечные исправления
  (фокус, окна PowerPoint, видео, фон).
- [`history/patches/`](history/patches/) — патчи этапов 11 и 4.

Это архивные документы. Команды, пути и номера версий в них относятся ко времени
написания; актуальные инструкции — в корневом `README.md` и `PROJECT.md`.

## Backlog

- [`backlog.md`](backlog.md) — открытые задачи по Vinteo, разделение настроек
  сервера/клиента и технический долг прежних этапов.

## Снимки

- [`screenshots/light.png`](screenshots/light.png) — светлая тема.
- [`screenshots/dark.png`](screenshots/dark.png) — тёмная тема.
- [`screenshots/empty.png`](screenshots/empty.png) — пустой список.
- [`screenshots/network_client_connected.png`](screenshots/network_client_connected.png) —
  клиент 3.0.0 подключён к серверу, список и состояние пришли по сети.
- [`screenshots/network_client_next.png`](screenshots/network_client_next.png) —
  после команды «Вперёд» с клиента: слайд 2 из 10.
- [`screenshots/network_server_slide2.png`](screenshots/network_server_slide2.png) —
  сцена сервера после удалённой команды.

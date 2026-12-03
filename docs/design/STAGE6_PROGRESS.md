# STAGE6_PROGRESS — накопительный журнал этапа 6

Дата начала: 30.11.2026; 6.2 завершён 01.12.2026, 6.3 — 01.12.2026,
6.6 — 01.12.2026 в сокращённом объёме, 6.4.1 — 02.12.2026, 6.4.2 — 02.12.2026,
6.4.3 — 02.12.2026. Версия приложения 3.2.0, Fleet Protocol 4, `.fleet` 2.
Этапы 6.1–6.3 **ВЫПОЛНЕНЫ**; 6.6 **ВЫПОЛНЕН (СОКРАЩЁННЫЙ ОБЪЁМ)**;
6.4.1–6.4.4 **ВЫПОЛНЕНЫ**, включая председателя, reconnect, 7.4 и Restore 8.8.
6.5 остаётся отложенным. Начат 6.7.1 — автоматический OOXML-анализ PowerPoint.

## Исходное состояние

- Ветка `v3.2`, этап 5 завершён и закоммичен отдельно.
- Работает Controller/Agent, Fleet WSS/TLS, PowerPoint runtime,
  `ShowCoordinator`, `PreviewEngine`, режим оператора, ShutdownBarrier.
- 6.1–6.2 завершены, реальный PDF принят. 6.3 добавляет удалённый показ одного
  изображения; видео/аудио отложены на более поздний срок.
- Передача архитектуры: `docs/design/STAGE6_HANDOFF.md`.

## Правила ведения

- Отмечать только фактически выполненные подэтапы.
- Для каждого подэтапа фиксировать: цель, изменённые файлы, новые тесты,
  целевые регрессии, реальную проверку, известные ограничения.
- Не повторять полный комплекс тестирования без необходимости; полный комплекс —
  на 6.6.
- Не создавать полный архив ревью после каждого подэтапа.
- Не менять Protocol 4 и `.fleet` 2 без отдельного согласования.

## Подэтапы

| Подэтап | Статус | Комментарий |
|---|---|---|
| 6.1 — общая архитектура удалённого показа | ВЫПОЛНЕН | контракты форматов, capability, целевая регрессия и реальный PowerPoint smoke PASS |
| 6.2 — удалённый PDF | **ВЫПОЛНЕН** | runtime/preview/UI завершены; REVIEW01–07 закрыты; реальный PDF Open/навигация/закрытие PASS |
| 6.3 — удалённые изображения | **ВЫПОЛНЕН** | PNG/JPEG/BMP/WebP, Single, async decode, preview и оператор; реальный smoke PASS |
| 6.4 — удалённое видео | **ВЫПОЛНЕН (6.4.1–6.4.4)** | runtime, сеть, видеопульт, председатель, reconnect, сохранение 7.4 и Restore 8.8 |
| 6.5 — удалённое аудио | **ОТЛОЖЕН** | локальное аудио не менялось |
| 6.6 — интеграция и приёмка | **ВЫПОЛНЕН (СОКРАЩЁННЫЙ ОБЪЁМ)** | PDF-кэш и ImageRuntime проверены; короткий smoke PASS; полная регрессия/Release — после этапа 7 и GUI |
| 6.7.1 — автоматический анализ PPTX | **ВЫПОЛНЕН** | безопасный OOXML-анализ, фоновый worker, кэш по SHA-256, индикаторы/подробности и реальный GUI smoke |
| 6.7.2 — шаги Native-анимаций | **ВЫПОЛНЕН** | `slide_animations`, `click_index/click_count`, `GoToClick`, реальный COM-smoke |
| 6.7.3 — встроенное медиа PowerPoint | **ВЫПОЛНЕН** | `embedded_media`, Shape.Id, абсолютные команды и реальный smoke |
| 6.7.4 — финальная интеграция | **ВЫПОЛНЕН (GUI SMOKE PENDING)** | Native по умолчанию, председатель/медиа/шаги, recovery шага и Restore 8.8; реальный multi-device smoke — SKIP |
| 6.7.5 — интерактивная навигация Controller | **ВЫПОЛНЕН (GUI SMOKE SKIP)** | локальный Native PowerPoint задаёт слайд/шаг группы через ShowCoordinator, без циклов и обратного GoTo; ручной чек-лист ниже |

## Журнал

Ведётся ниже. 6.1 завершён; 6.2 сохранён как незавершённая реализация и требует
продолжения другим агентом (Агент X).

### 6.1 — аудит и план реализации

Исходная база проверена: ветка `v3.2`, HEAD `7f0f7b818386da9b0dc0d1afa9277e141df1db90`, рабочая копия чистая.

PowerPoint-специализация найдена в следующих местах:

- `ui_fleet.rs`, `ui.rs`, `ui_operator.rs`: фильтр PPTX, готовность по `remote_show`/`powerpoint`, запуск, подписи и навигация;
- `show_coordinator.rs`: `target_slide`, `current_slide`, `SlideCommand` с нулевым слайдом у Close и безусловная навигация;
- `agent_show.rs`: вход `Open` непосредственно запускает существующий PPT runtime; кэш pin/resolve, active/finishing/queued, статусы и Close уже общие по жизненному циклу, а `PptPhase`, HWND, COM generation/request и фокус должны остаться в PPT-ветке;
- `fleet/protocol.rs`, `fleet/controller.rs`, `fleet/agent.rs`: старые `pdf/video/image` описывают только локальные движки; нужен отдельный список удалённо поддерживаемых форматов с безопасным default;
- `fleet/transfer.rs`: проверка SHA-256, размера, управляемого пути и alias общая; фильтр PowerPoint относится только к выбору runtime, а не к безопасности кэша;
- `main.rs`, `preview_app.rs`, `ppt.rs`: COM release, pending/restart и ShutdownBarrier остаются без изменений; новый runtime в 6.1 не добавляется.

План:

1. Ввести единый `MaterialKind`, `ShowPosition` и команду Coordinator без не имеющего смысла номера слайда у Close; PowerPoint использует индексированную позицию и прежний wire `GoToSlide`.
2. Добавить `AgentCapabilities::remote_show_materials` с serde default. Отсутствие поля у старого Agent означает только прежний PowerPoint по `remote_show`; локальные `pdf/video/image` поддержку удалённого показа не доказывают.
3. Пропустить существующий PPT через общий вход AgentShow и единый Coordinator; неподдерживаемые форматы/операции отклонять до создания runtime и без изменения фактического показа.
4. Централизовать распознавание расширений и использовать его в локальном добавлении, кэше, Controller и UI. Оператор показывает неподдерживаемые материалы с причиной, но не предлагает несуществующие операции.
5. Добавить целевые тесты совместимости и жизненного цикла, выполнить сокращённую регрессию 6.1 и реальный PPT smoke при доступном окружении.

### 6.1 — реализация и автоматические проверки

Реализовано:

- `src/material.rs`: единые `MaterialKind::{PowerPoint, Pdf, Image, Video, Audio}`, списки расширений и `ShowPosition::{Indexed, Single, NotApplicable}`. Неизвестная фактическая позиция — `None`; видео/аудио не получают номер слайда.
- `AgentCapabilities::remote_show_materials: Vec<MaterialKind>` с `#[serde(default)]`. Новый Agent объявляет только `powerpoint`; старый Agent без поля безопасно получает прежнюю PowerPoint-capability по `remote_show`. Локальные `pdf/video/image` в расчёт удалённой готовности не входят.
- `ActiveShow` хранит распознанный `kind` и нейтральную позицию. `Participant.current_position` использует `Option<ShowPosition>`. `ShowCommand.position` у Close равен `NotApplicable`, а не фиктивному слайду 0; прежнее имя `SlideCommand` оставлено alias. Навигация неиндексированных материалов отклоняется без смены цели.
- `AgentShow::open` — общий вход, `open_powerpoint` — существующий COM runtime. `AgentPresentation`/`QueuedOpen` хранят kind. Pin, resolve, active/finishing/queued, state_seq, Close и подтверждение освобождения остаются общими; PptPhase/HWND/COM generation/request/focus не вынесены в новую абстракцию.
- `Cache::material_candidate`/`ensure_material_alias` и `AgentHandle::resolve_material` обслуживают известные форматы через прежние SHA-256, размер, управляемый путь и pin. Это не объявляет соответствующие runtime реализованными.
- Controller перед Open проверяет формат по capability. UI запускает только PowerPoint; оператор распознаёт остальные материалы, показывает причину и отключает запуск. Навигация и hotkeys зависят от kind; компоновка и PreviewEngine не менялись.
- Wire PowerPoint `Open`/`Close`/`GoToSlide` и `PresentationStatus.current_slide` сохранены. Protocol 4 и `.fleet` 2 не изменены.

Выполненные проверки (все PASS, журналы `target/stage61-*.log`):

- `cargo test material::` — 2 passed;
- `cargo test fleet::protocol::` — 14 passed;
- `cargo test show_coordinator::` — 43 passed;
- `cargo test agent_show::` — 28 passed;
- `cargo test ui_operator::` — 28 passed;
- `cargo test stage51` — 15 passed; `cargo test ui_remote_only_group` — 1 passed;
- `cargo test preview` — 83 passed, 9 ignored;
- `cargo test shutdown` — 13 passed, 1 ignored;
- `cargo test ppt` — 105 passed, 12 ignored;
- `cargo test fleet` — 220 passed;
- `cargo check --all-targets`, `git diff --check`, `python scripts/scan_ui_symbols.py` — PASS.

Реальный smoke: **PASS**, Debug EXE, один реальный локальный Agent, отдельные временные профили, порт 15936, сценарий завершён с кодом 0. Подтверждены передача A/B и SHA-256 кэша, Open→Shown, фактические COM-позиции, ручная синхронизация, Next/Prev/GoTo/Home/End, A→B→A с освобождением прежнего документа, Close→Idle, повторный Open, пять циклов Open/Close, завершение Agent/Controller и отсутствие лишнего PowerPoint. Условные Close до Shown не пойманы (SKIP); reconnect/физические устройства/многомониторность и UI-очистка кэша — SKIP. Автооткрытие оператора использовалось сценарием, но визуальная сверка current/next отдельно не автоматизирована. Для существующего coordinate fallback потребовались временные поправки тестового скрипта; они отменены и не входят в изменения, ограничение записано как O61-01. Журнал: `target/stage61-real-smoke-final.log`.

#### Передача 6.2: конкретное подключение PDF

1. В `AgentShow::open` добавить ветку `Some(MaterialKind::Pdf)` и отдельный PDF runtime, не меняя `open_powerpoint`; использовать общие `resolve_material`, pin, current/finishing/queued и монотонный статус.
2. Объявить `MaterialKind::Pdf` в `remote_show_materials` только после фактического runtime. После этого Controller и готовность UI начнут использовать существующую типизированную проверку.
3. Сохранить wire `GoToSlide` как абсолютный индекс страницы для Protocol 4; на границе UI/Coordinator использовать `ShowPosition::Indexed`, фактическую страницу по-прежнему передавать в `current_slide`, Unknown оставлять `None`.
4. Подтверждать запуск и закрытие фактическим состоянием PDF renderer/window; тайм-аут и завершение worker освобождением не считаются. Новый worker включается в ShutdownBarrier.
5. Убрать PowerPoint-only guard запуска для PDF и добавить PDF-предпросмотр отдельно; не вызывать PPT PreviewEngine для PDF. Проверить A→B→A PowerPoint↔PDF, retired и поздние события обоих поколений.

### 6.2 — ВЫПОЛНЕН: удалённый показ PDF

Исходная точка: ветка `v3.2`, WIP-коммит `0dba69b` поверх завершённого 6.1
`6022ed5`. Архитектура Kimi сохранена: отдельный `PdfRuntime`, общий
`AgentShow`, существующий `render::Renderer`, `ShowCoordinator` и
`PreviewEngine`; Protocol 4, `.fleet` 2 и версия 3.2.0 не менялись.

#### Диагностика исходного отказа

На новом компьютере журналов `target/stage62-*` не было. После чистой сборки
актуального исходника реальный Open PDF на Debug EXE и одном lab Agent прошёл:
`OPEN_ACCEPTED → PDF_OPEN → PDF_PAGE_COUNT=10 → PDF_PRESENTED page=1`, Controller
получил `Shown`. Исходный отказ на этом стенде не воспроизвёлся; проверялись
свежий профиль, повторный запуск, смешанный список с PPTX, Hayro и PDFium.
Поэтому причина не объявляется найденной «по догадке»: исправления ниже сделаны
по конкретным дефектам, обнаруженным при ревью кода, а не подменой проверок
готовности, capability или принадлежности материала.

#### Что доделано и исправлено

- **REVIEW01 — очередь PDF runtime.** `PdfRuntime` больше не отправляет `Want`
  на каждый кадр. Желаемый набор сравнивается с предыдущим, хранится в
  ограниченном слоте под `Mutex`, worker будится через `sync_channel(1)`;
  устаревшие наборы перезаписываются, а не накапливаются. `Stop` выставляет
  атомарный флаг, будит worker и не ждёт разбора очереди устаревших `Want`.
  Предзагрузка по-прежнему приоритетна для текущей страницы.
- **REVIEW02 — память.** Кэш текстур ограничен 8 страницами и 64 МиБ; при
  вытеснении сохраняется текущая и последняя фактически показанная страница
  (`shown_texture`), поэтому сцена не пустеет до появления новой. `failed`
  ограничен 24 ключами и очищается от далёких страниц; размеры `width/height`
  входят в ключ, поэтому смена окна/DPI не накапливает бесконечные варианты.
- **REVIEW03 — пропорции PDF.** `render::Out::PdfSize` передаёт реальные
  размеры первой страницы; `PdfPreview` использует их вместо фиксированных
  16:9. Текущая/следующая страница и миниатюры рисуются по фактическому размеру
  текстуры. Проверено на портретном A5 (762×1080), смешанном PDF и A4 landscape.
- **REVIEW04 — освобождение renderer.** `PdfPreview::Open` при неудачном
  завершении старого renderer больше не создаёт новый: ошибка/тайм-аут
  помечают состояние `uncertain`, Open отклоняется. `Close` ждёт подтверждения
  с ограниченным тайм-аутом; тайм-аут не считается освобождением.
  `AgentShow::stop_current_pdf`/`stop_finishing_pdf` завершают показ и без
  runtime, не оставляя вечный `Closing`; `stop_async` учитывает отдельный PDF
  runtime; канал освобождения считается подтверждением только при полученном
  сообщении, `Disconnected` ресурсы не освобождает.
- **REVIEW05 — фактическая страница.** `AgentShow::pdf_target_matches` проверяет
  поколение, формат и отсутствие закрытия; `pdf_presented` дополнительно требует
  реально видимое окно сцены. `PdfPosition::confirm_presented` принимает только
  запрошенную страницу, поэтому поздний/старый кадр не двигает позицию назад;
  до отрисовки статус остаётся `Preparing/Starting`, без фиктивной страницы 1.
- **REVIEW06 — предпросмотр.** PDF preview идёт отдельным renderer без COM;
  `Out::PdfSize` даёт реальные пропорции; закрытие снимает ожидающие
  Open/Render и поздние события не принимаются; `on_rendered` проверяет
  generation/request/key/SHA-256; PDF→PPTX и PPTX→PDF используют разные
  ветки Close. Недоступность preview не блокирует удалённый показ.
- **REVIEW07 — кэш.** Проверка фактического SHA-256 конечного alias сохранена;
  добавлен отдельный тест подменённого pinned PDF-alias
  (`resolve_material_rejects_substituted_pinned_pdf_alias`). Pin, управляемые
  пути и проверка размера не ослаблены.
- Дополнительно `PdfRuntime` использует настроенный `pdf_engine` (PDFium либо
  Hayro), а не всегда PDFium.

#### Автоматические проверки

- `cargo test agent_pdf` — 7 passed.
- `cargo test pdf_preview` — 4 passed.
- `cargo test agent_show` — 34 passed.
- `cargo test show_coordinator` — 44 passed.
- `cargo test ui_operator` — 28 passed.
- `cargo test render::` — 42 passed, 4 ignored.
- `cargo test preview` — 87 passed, 9 ignored.
- `cargo test shutdown` — 13 passed, 1 ignored.
- `cargo test ppt` — 105 passed, 12 ignored.
- `cargo test fleet` — 222 passed.
- `cargo test commands::flow_tests` — 261 passed.
- `cargo test resolve_material_rejects_substituted` — 2 passed (PPTX и PDF alias).
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS.

#### Реальный smoke (Debug EXE, один lab Agent, отдельные профили)

PASS:

1. Передача PDF, SHA-256 в кэше Agent и capability PDF.
2. Полноэкранный Open PDF и подтверждение первой страницы (`PDF_PRESENTED page=1`).
3. Next/Prev, Home/End, GoTo 5/10/1 (GoTo — через тот же production-метод
   `show_go_to`; ввод цифр через UI-автоматизацию на этом стенде не сработал).
4. PDF на 100 страниц: Open, 50/100/1, Close→Idle.
5. Книжный портретный PDF (A5), альбомный A4 и PDF со смешанными размерами.
6. PDF→PDF, PDF↔PPTX replacement; retired/освобождение прежнего показа.
7. Повторный запуск и закрытие; закрытие до `PDF_OPEN` и после `PDF_OPEN` до
   `PDF_PRESENTED`.
8. Локальная навигация Agent (десинхронизация) и ручная синхронизация.
9. Текущая/следующая страница и миниатюры PDF-предпросмотра; реальные пропорции
   (портрет 762×1080, смешанный 720×1080, A4 1528×1080).
10. PDFium (по умолчанию) и Hayro (профиль с `pdf_engine=hayro`).
11. Завершение Controller вместе с lab Agent; лишних процессов не осталось.

SKIP (не считать пройденным):

- Несколько физических Agent/планшетов и настоящий fan-out.
- Многомониторность и масштабирование Windows 125/150 %.
- Длительная нагрузка 30–60 минут.
- Быстрая серия GoTo через UI-ввод цифр (покрыта детерминированными тестами
  Coordinator/UI); визуальная сверка окна оператора отдельно не автоматизирована.
- Независимый локальный показ Controller во время PDF-группы (покрыт тестами).

#### Остаточные ограничения

- `PdfRuntime` подтверждает страницу по фактически нарисованной текстуре в окне
  сцены; аппаратная гарантия отсутствия перекрытий другими окнами не заявляется.
- PDF-предпросмотр использует пропорции первой страницы для выбора размера
  экспорта; сами страницы рендерятся с сохранением собственных пропорций.
- Один локальный Agent не заменяет приёмку на нескольких физических устройствах.

#### Передача 6.3: удалённые изображения

- Использовать общий `MaterialKind::Image`, `ShowPosition::Single`,
  `AgentShow` и существующий `background`/`render` без второго координатора.
- Для изображения позиция не индексируется; Next/Prev/GoTo отклонять.
- Предпросмотр изображения подключать через существующий `PreviewEngine`, не
  через PDF/COM-ветку; SHA-256 и поколение материала сохранять.
- Capability `remote_show_materials` расширять только после реального runtime и
  smoke; Protocol 4/`.fleet` 2 не менять.

### 6.3 — ВЫПОЛНЕН: удалённый показ изображений

Исходная точка: ветка `v3.2`, HEAD `20e348f`; 6.1 и 6.2 завершены.
Архитектура сохранена: один `AgentShow`, один `ShowCoordinator`, проверенный
кэш Fleet, существующая сцена и `PreviewEngine`; Protocol 4, `.fleet` 2 и
версия 3.2.0 не менялись.

#### Первая контрольная точка

До дальнейшей интеграции собран Debug EXE и запущен Controller с одним реальным
lab Agent и отдельными профилями. PNG `image_1920x1080.png` передан в кэш,
SHA-256 проверен; групповой запуск дал `OPEN_ACCEPTED → IMAGE_OPEN →
IMAGE_PRESENTED`, Controller получил `Shown`, закрытие дало `Idle`. Минимальный
удалённый показ работает.

#### Реализация

- Новый `src/agent_image.rs`: декодирование в отдельном потоке, один
  `egui::TextureHandle`, подтверждаемое завершение worker, отбрасывание чужих
  поколений. Для анимированных GIF/APNG/WebP берётся первый кадр; отдельного
  движка анимаций нет.
- `background::load_static_file`: PNG/JPEG/BMP/WebP через `image::ImageReader`,
  лимиты 8192 по стороне, 32 Мпикс и 256 МиБ на декодирование; большие файлы
  уменьшаются с сохранением пропорций, слишком большие — понятная ошибка.
- `AgentShow`: `open_image`, `image_release`, `poll_image`, `image_presented`;
  изображение рисуется на чёрной сцене через `min(scale_x, scale_y)` — целиком,
  без обрезки и растяжения. `Shown` выставляется только после фактической
  отрисовки в видимом окне сцены; Close отменяет ожидание и удерживает pin до
  подтверждённого завершения decoder.
- `MaterialKind::has_remote_runtime` и capability Agent включают `Image`;
  PowerPoint не требуется. Старый Agent без поля capability изображение не
  получает.
- `ShowCoordinator`: `ShowPosition::Single`, подтверждение Single по Shown и
  идентичности материала; отсутствие номера слайда не считается
  рассинхронизацией. Next/Prev/Home/End/GoTo для Image отклоняются.
- `PreviewEngine`/`preview_app`: изображение декодируется существующим
  `PreviewWorker` напрямую, без COM и PDF renderer; проверяются generation,
  request, SHA-256; поздние результаты после Close не принимаются.
- Оператор: текущее изображение, таймер, статусы устройств, завершение показа,
  выбор следующего материала; навигация/следующий слайд/лента скрыты или
  заменены пояснением. Компоновка GUI не переделывалась.

#### Автоматические проверки

- `cargo test agent_image` — 3 passed.
- `cargo test agent_show` — 39 passed.
- `cargo test show_coordinator` — 46 passed.
- `cargo test ui_operator` — 30 passed.
- `cargo test material::` — 2 passed.
- `cargo test preview` — 89 passed, 9 ignored.
- `cargo test render::` — 42 passed, 4 ignored.
- `cargo test shutdown` — 13 passed, 1 ignored.
- `cargo test ppt` — 105 passed, 12 ignored.
- `cargo test fleet` — 223 passed.
- `cargo test commands::flow_tests` — 261 passed.
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS.

#### Реальный smoke (Debug EXE, один lab Agent)

PASS:

1. PNG 1920×1080 и JPEG 1920×1080.
2. Альбомное и портретное изображение (1080×1920).
3. Большое 5000×3000 PNG, декодирование с ограничением и корректным показом.
4. Повреждённый PNG с валидным заголовком: Agent/Controller `Failed`, без
   зависания и без показа.
5. Image → Image.
6. PPTX → Image → PDF → PPTX на четырёх материалах, с подтверждённым Shown на
   каждом шаге.
7. Предпросмотр оператора: `[Preview] image decode ... without COM`, без
   PowerPoint COM и PDF renderer.
8. Повторные Open/Close, закрытие во время подготовки изображения, отсутствие
   позднего появления кадра, завершение Controller/Agent.

SKIP:

- Несколько физических Agent/планшетов и реальная сеть.
- Многомониторность и 125/150 %.
- Длительная нагрузка 30–60 минут.
- Анимированные GIF/APNG/WebP как анимация (реализован только первый кадр).
- Визуальная сверка окна оператора отдельно не автоматизирована.

#### Остаточные ограничения и передача 6.6

- Анимированные форматы показывают только первый кадр.
- Изображение подтверждается по фактически нарисованной текстуре в видимом окне
  сцены; аппаратная гарантия z-order/фокуса не заявляется.
- 6.4 (видео) и 6.5 (аудио) отложены; 6.6 сокращён до PowerPoint, PDF,
  изображений, общей регрессии и Release.
- В задачи 6.6 добавлена проверка ограничения PDF-кэша при многочисленных
  изменениях размера текстуры одной показанной страницы: текущий `trim`
  защищает все ключи `shown page`, поэтому при смене width/height одного
  показанного кадра суммарный объём может превысить лимит.
- Следующие этапы самостоятельно не начинать.

### 6.6 — ВЫПОЛНЕН: сокращённая интеграция PowerPoint/PDF/изображений

Исходная точка: ветка `v3.2`, HEAD `e42e03b`; 6.1–6.3 завершены. Этап 6.6
выполнен в сокращённом объёме; 6.4/6.5 остаются отложенными. Сетевой протокол,
Vinteo, локальные видео/аудио и компоновка GUI не менялись.

#### PDF-кэш

Исправлен `PdfRuntime::trim`: раньше все текстуры страницы, совпадающей с
`shown`, защищались от вытеснения независимо от размера. При многократном
изменении width/height одной показанной страницы это могло превышать лимит
8 текстур/64 МиБ. Теперь:

- фактически отображаемый кадр хранится отдельно в `shown_texture` и не
  теряется во время подготовки нового;
- в карте текстур защищается только текущий ключ желаемой страницы с текущими
  `width/height`;
- старые варианты размера той же страницы вытесняются по общим лимитам.

Добавлен целевой регрессионный тест
`trim_does_not_protect_all_resized_variants_of_the_shown_page`: 16 вариантов
одной показанной страницы обрезаются до лимита, `shown_texture` сохраняется.

#### ImageRuntime

Тест `stale_generation_and_corrupt_image_are_reported_without_hanging` больше
не ждёт полный 10-секундный тайм-аут. Он подтверждает завершение worker через
`stop_async`/release-receiver, затем проверяет, что готовый результат чужого
поколения не создаёт событий и текстуру. Проверка не ослаблена; время теста
сократилось примерно с 10 с до 0,9 с.

#### Короткая интеграция

Просмотрены общие точки жизненного цикла `AgentShow`, `ShowCoordinator`,
capability `remote_show_materials`, переключения PPTX/PDF/Image и release
PDF/Image. Блокирующих дефектов не выявлено; архитектурный рефакторинг не
проводился.

#### Проверки

- `cargo test agent_pdf` — 8 passed (включая новый regression).
- `cargo test agent_image` — 3 passed (stale-тест без 10-секундного ожидания).
- `cargo check`, `git diff --check`, `scan_ui_symbols.py` — PASS.
- Короткий реальный smoke на Debug EXE и одном lab Agent: PDF open →
  `PDF_PRESENTED page=1`; смена страницы через локальное управление Agent →
  `page=2`; Close → `Idle` — PASS.

#### Отложено до общей контрольной точки после этапа 7 и GUI

- Полный `cargo test`, Release, Clippy, audit, Vinteo, Fleet Lab 2/10 и
  расширенная приёмка.
- 6.4.2–6.4.4 (сеть/GUI/председатель и восстановление видео) и 6.5 (аудио).
- Физические Agent/планшеты, сеть, многомониторность, 125/150 %, длительная
  нагрузка и визуальная приёмка GUI.

Следующий этап — 7; самостоятельно не начинать.

### 6.4.1 — видеодвижок и Agent VideoRuntime

Дата: 02.12.2026. Исходный HEAD: `2f0c06d`. Версия 3.2.0, Fleet Protocol 4,
`.fleet` 2 не изменялись; публичная Fleet capability видео не добавлялась.

#### Что реализовано

- `src/video.rs`: абсолютные команды `Pause`, `Resume`, `Stop`, `Restart`,
  `SetMuted`; `start_prepared` для подготовки без playback; события `Stopped`,
  `Mute` и `Closed`; `Closed` отправляется только после уничтожения окна,
  Player/движка и `CoUninitialize`.
- `src/player.rs`/Classic не переведены на новые команды; существующие
  Start/Toggle/Repeat/Seek/Quit сохранены. Классический видеопоказ проверен
  отдельным native-тестом.
- libmpv mute — через собственное свойство `mute` с чтением подтверждения;
  MFPlay — `SetMute`/`GetMute`; системная громкость Windows не затрагивается.
- `src/agent_video.rs`: состояния Preparing/Ready/Playing/Paused/Stopped/Ended/
  Closing/Closed/Failed, фактическая позиция/длительность, desired/confirmed
  mute и ошибка. `Restart` дедуплицируется по `operation_id`; Start/Pause/Resume
  абсолютные; ошибка mute не выдаётся за подтверждение и не останавливает видео.
- `src/agent_show.rs`: поле `video`, `open` диспетчеризует `MaterialKind::Video`,
  `start_video`/`poll_video`, `video_command`/`video_status` как локальный
  контракт 6.4.1, `video_release`, закрытие через подтверждённый `Closed`,
  pin файла до фактического освобождения, интеграция в `stop_async`
  (ShutdownBarrier).
- Видео использует существующий `Video` (libmpv/MFPlay), окно сцены, TopMost,
  background и window guard; второго движка/оконной подсистемы нет.
- Звук по умолчанию включён; `start_prepared` применяет mute до первого кадра.

#### Автоматические проверки

- `agent_video::` — **10 passed, 3 ignored** (ignored — реальные native
  libmpv/MFPlay сценарии).
- `agent_show::` — **58 passed, 1 ignored**, включая Close до worker, pin до
  Closed, потерю release, Video→Video/PDF, shutdown и подтверждение Closed.
- `video::flow_tests::` — **9 passed**; `agent_video::` — **10 passed,
  3 ignored**.
- `commands::flow_tests::` — 262 passed; `player::` — 14 passed; `audio::` —
  6 passed; регрессии Agent PDF/Image/Raster — 8/3/7 passed.
- `cargo check --all-targets` — PASS; `git diff --check` — PASS;
  `scan_ui_symbols.py` — PASS.

#### Реальный Windows smoke

- libmpv, `tests/fixtures/3.0/video_10s.mp4`: Prepare → Ready без playback,
  Start → Playing, Pause → Paused, Resume → Playing, Mute/Unmute, Restart,
  Stop → Stopped, Close → Closed — PASS.
- MFPlay (`PRESENTATOR_VIDEO=mf`) — тот же сценарий PASS; фактическое звуковое
  подтверждение на слух — **SKIP**, проверено только состояние mute движка.
- libmpv/MFPlay natural Ended без автоповтора — PASS.
- libmpv/MFPlay повреждённый медиафайл → Failed без Ready/Playing — PASS.
- `stage87_native_video_repeated_open_close_releases_windows_and_file` — PASS
  (окна/файл освобождены), Classic `stage12_native_video_play_end_rearm_and_replay`
  — PASS.
- Полный Agent GUI smoke с видеоматериалом через Fleet — **SKIP**: сетевые
  команды 6.4.1 ещё не реализованы; проверен локальный runtime-контракт.

#### Native video z-order

До и после изменений тест
`video::win::layer_tests::stage18_native_video_stays_above_stage_and_loop_spare`
воспроизводимо **FAIL**: `GW_HWNDPREV` stage не равен ожидаемому video HWND.
TopMost-проверка не ослаблялась, тест не менялся. Новый VideoRuntime реально
прошёл playback/close, но z-order требует отдельного расследования (O75-01).

#### Файлы и ограничения

- Изменены: `src/video.rs`, `src/agent_video.rs`, `src/agent_show.rs`,
  `src/main.rs`, `src/video_flow_tests.rs`, `src/video_stage12_native_tests.rs`,
  документация.
- Нет сетевых сообщений, GUI-команд, председателя, reconnect-восстановления
  видео (6.4.2–6.4.4), удалённого аудио (6.5), seek/временной синхронизации.
- Полная регрессия, Clippy, audit, Vinteo и физические Agent не запускались.

#### Release

`scripts/build_release.ps1 -SkipTests` — PASS; `target\release\presentator.exe`,
**79 515 648 байт**, SHA-256
`a5f1cea218ea7fb0e6f00d45021265e54c944939e93630f266693056554d2fc2`.
Регистрационный Fleet Lab smoke с двумя Agent (`-Port 16957`) — PASS; это не
проверка сетевых команд видео.

Коммит 6.4.1: `feat: добавить Agent VideoRuntime и абсолютное управление видео 6.4.1`.

### 6.4.2 — передача и групповое управление видео

Дата: 02.12.2026. Исходный HEAD: `3a1a1cd`. Версия 3.2.0, Fleet Protocol 4,
`.fleet` 2 сохранены.

#### Capability и wire

- `AgentCapabilities.video_show` (default false), одноимённое поле в
  `HelloAck`/`Registered`. Видео **не добавлено** в `remote_show_materials`,
  чтобы старый Controller не начал удалённый видеопоказ.
- `PresentationCommand::VideoControl { operation_id, show_id, control }` с
  `VideoControl::{Start,Pause,Resume,Stop,Restart,SetMuted}`. Prepare использует
  существующий `Open` с `FileMeta` видео.
- `PresentationStatus.video: Option<VideoStatus>`: generation, state
  (Preparing/Ready/Playing/Paused/Stopped/Ended/Closing/Closed/Failed),
  duration/position для диагностики, desired/confirmed mute, ошибки. Поле
  отсутствует в старых сообщениях; `serde(default)`.
- Новый Agent со старым Controller получает `video_show=false`, не объявляет
  видео и не отправляет типизированный статус. Новый Controller со старым Agent
  сохраняет остальные форматы и не отправляет `VideoControl`.

#### Controller/Agent

- `AgentShow` обрабатывает `VideoControl` только для текущего `show_id` и
  монотонной истории `operation_id`; повтор/старая команда игнорируется.
- `ShowCoordinator` хранит `VideoParticipantState` (фактический статус, desired
  mute, pending, последняя операция), методы групповых команд и индивидуального
  mute; Start не отправляется неготовому участнику, ошибки не отменяют
  остальных.
- `ui_fleet` отправляет `VideoControl` через существующий ControllerHandle,
  обрабатывает `plan.video`, `local_video` и ошибки. Для локального Controller
  реализованы абсолютные Start/Pause/Resume/Stop/Restart/Mute через существующий
  локальный видеоплеер; полноценная GUI-панель — 6.4.3.
- Передача видео переиспользует Fleet Transfer/SHA-256/.part/pin; FileReady не
  считается VideoReady. `MaterialKind::Video.has_remote_runtime()` включён,
  несовместимый Agent явно пропускается.

#### Регрессия рисков 6.4.1

- Новый `VideoRuntime` не создаётся, пока `AgentShow::finishing` не подтвердил
  освобождение предыдущего материала; ожидание проверено отдельным тестом.
- `VideoRuntime` хранит последнее абсолютное намерение Play/Pause/Stop.
  Start→Pause до Playing, Pause→Resume до Paused, Stop→Start и поздний Ended
  после Restart обрабатываются корректировкой/ожиданием, а не прежним
  фактическим статусом. Повторные корректировки ограничены одним ожиданием.
- `ShowCoordinator` игнорирует видео-статус с чужим `show_id`, не-Idle статус с
  нулевым `show_id` и статус другого SHA-256. Позиция видео не используется для
  навигации; GoToSlide для видео отклоняется.

#### Проверки 6.4.2

- `fleet::protocol::` — **20 passed**.
- `show_coordinator::` — **159 passed**, включая смешанную готовность,
  групповые Start/Stop/Mute, индивидуальный mute, stale `state_seq` и Close.
- `fleet::tests::` — **83 passed, 2 ignored** (включая реальный
  `stage642_video_fleet_smoke`).
- `agent_show::` — **60 passed, 1 ignored**; `agent_video::` — **14 passed,
  3 ignored**; `ui_fleet::` — **14 passed**; `ui_operator::` — **34 passed**.
- `commands::flow_tests::` — 262 passed; `fleet::transfer::` — 34;
  `fleet::sync::` — 18; `fleet::recovery::` — 11.
- `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS.

#### Реальный Fleet smoke

`stage642_video_fleet_smoke` с настоящими loopback Controller и двумя Agent,
проверенным видео из кэша: оба Agent получили файл, SHA-256 проверен, оба
VideoRuntime достигли Ready, Start/Pause/Resume, individual mute (второй Agent
не изменился), group mute/unmute, Stop/Restart, Close с подтверждённым Idle —
**PASS**. Использован тестовый локальный цикл AgentShow без GUI-автоматизации;
MFPlay и libmpv — PASS.

#### Release 6.4.2

`scripts/build_release.ps1 -SkipTests` — PASS. EXE: `target\release\presentator.exe`,
размер **79 524 864** байт, SHA-256
**971F0714AB174AC5D6C49E4B6F3B6219002AAB3D69BBD6A84510AB1E1BD52995**.

#### Ограничения 6.4.2

- Полноценная GUI-панель видео/звука и визуальная проверка — 6.4.3.
- Полное восстановление после reconnect/restart и 7.4/8.8 — 6.4.4; текущий
  reconnect сохраняет фактический runtime и не делает автоматический seek/Start.
- Физические Agent, отдельные дисплеи, акустическая проверка mute и длительная
  нагрузка — ручная приёмка.
- Native video z-order FAIL O75-01 не изменён и не скрыт.

Коммит 6.4.2: `feat: добавить передачу и групповое управление видео 6.4.2`.

### 6.4.3 — видеопульт оператора и управление звуком

Дата: 02.12.2026. Исходный HEAD: `f801f53`. Версия 3.2.0, Fleet Protocol 4,
`.fleet` 2 сохранены.

#### Видеопульт

- Встроенное рабочее место на вкладке «Презентации» и отдельное окно оператора
  используют один `operator_video_panel`. Для видео скрыты номер/количество
  слайдов, переход по номеру, стрелки, лента миниатюр, следующий слайд,
  Native/Raster и синхронизация позиции. Заголовок показывает «видео», а не
  0/0.
- Панель содержит сводку выбранных, онлайн, готовых к запуску,
  воспроизводящих, приостановленных, недоступных и ошибочных участников.
- Кнопки: «Запустить», «Пауза», «Продолжить», «Стоп», «С начала»; завершение
  остаётся существующей кнопкой «Завершить показ».
- Карточки участников показывают файл (передан/передаётся/ошибка), фактическую
  `VideoPhase`, позицию/длительность для диагностики, звук и ошибки. FileReady
  явно не считается VideoReady.
- Желаемый и подтверждённый mute разделены: видны ожидание подтверждения и
  ошибка движка. Индивидуальный mute доступен до запуска, во время
  воспроизведения, паузы и после Stop; для offline сохраняется намерение.

#### Команды и локальный Controller

- `ShowCoordinator` блокирует Start/Resume участника с желаемым mute, пока
  движок не подтвердил отключение звука. Start отправляется только готовым;
  ошибка одного участника не отменяет остальных.
- `ui_fleet::apply_local_video_control` применяет команды только к локальному
  runtime актуальной группы; независимое локальное видео не затрагивается.
- Локальные команды отправляются в worker безусловно, поэтому Start→Pause,
  Pause→Resume, Stop→Start и Restart→Pause не теряются из-за старого
  `VideoState`.
- `VideoShow` хранит отдельную `VideoPhase`, desired/confirmed mute и ошибки.
  `show_control_tick` передаёт фактическое состояние локального Controller в
  `ShowCoordinator`; Shown больше не используется как Playing.
- Локальное закрытие видео ждёт `VideoEvent::Closed`; до него группа остаётся в
  Closing. `ShutdownBarrier` и COM-закрытие PowerPoint не изменялись.
- Протокол не расширялся командами: добавлено только совместимое
  `VideoStatus.material_sha256` с `serde(default)` для проверки принадлежности
  локального/удалённого runtime.

#### Проверки 6.4.3

- `ui_operator::` — **47 passed**, включая видеопульт, частичную готовность,
  групповой/индивидуальный mute, offline, ошибку mute, локальные Ready/Stopped/
  Ended, независимое локальное видео, ожидание Closed и одиночную обработку
  пробела.
- `show_coordinator::` — **161 passed**, включая Start после подтверждения mute
  и отклонение локального статуса чужого материала/generation.
- `commands::flow_tests::` — **266 passed**, включая фазы локального видео и
  передачу фактического статуса в координатор.
- `fleet::protocol::` — 20; `agent_show::` — 60 (1 ignored); `agent_video::` —
  14 (3 ignored); `ui_fleet::` — 14; `video::flow_tests::` — 9; `shutdown` — 14
  (1 ignored); `fleet::tests::` — 83 (2 ignored); `fleet::transfer::` — 34;
  `fleet::sync::` — 18; `fleet::recovery::` — 11; agent PDF/image/raster — 8/3/7.
- `cargo check --all-targets`, `git diff --check`, `scan_ui_symbols.py` — PASS.
- Реальный loopback `stage642_video_fleet_smoke` повторён на libmpv и MFPlay —
  PASS. Это сетевой smoke, а не визуальная приёмка GUI.

#### Реальный GUI smoke

Release Controller + два loopback Agent (`--lab --lab-agents 2`,
`video_10s.mp4`) — **PASS**:

- видео добавлено через `--add` и отображается как `MaterialKind::Video`;
- выбраны два Agent, Controller исключён; после Ready воспроизведение не
  началось автоматически;
- групповой Start → оба Agent `VIDEO_PLAYING`; Pause → `VIDEO_PAUSED`;
  Restart → `VIDEO_PLAYING`; Stop → `VIDEO_STOPPED`;
- «Выключить звук всем» → SetMuted на 2 Agent, затем индивидуальный Unmute
  одного Agent;
- естественное завершение `VIDEO_ENDED`; Space в рабочем месте выполнил
  групповые Pause/Resume/Start без двойной команды;
- Close во время воспроизведения: фазы Closing → Idle на обоих Agent,
  видимых окон видео не осталось.

Найдены и исправлены в ходе smoke: команда использовала `max(group_id,
show_id)` вместо фактического `show_id` Agent; запуск видео блокировался
отсутствующим snapshot восстановления 7.4; источник/подпись слайдового
предпросмотра попадали в видео, а кнопка восстановления отображалась для видео.

Скриншоты: `docs/screenshots/stage643_video_pult.png` (готовность и пульт) и
`docs/screenshots/stage643_video_paused_mute.png` (пауза, групповой/
индивидуальный mute).

#### Release 6.4.3

`scripts/build_release.ps1 -SkipTests` — PASS. EXE: `target\release\presentator.exe`,
размер **79 633 408** байт, SHA-256
**5B899D7CB4E7008BA9883CE98501776C9382CDAB82863E5A67193833A0C547DF**.

#### Ограничения 6.4.3

- Закрытие/повторное открытие отдельного окна оператора под активной группой,
  переход видео → PowerPoint/PDF и независимое локальное видео проверены
  целевыми тестами, но не в этом визуальном GUI smoke.
- Физические Agent/планшеты, отдельные дисплеи, 125/150 % и акустическая
  проверка mute — SKIP.
- Полное восстановление видео после restart/reconnect и 7.4/8.8 — 6.4.4.
- Native video z-order `stage18_native_video_stays_above_stage_and_loop_spare`
  остаётся известным FAIL O75-01; проверка Topmost не ослаблялась.

Коммит 6.4.3: `feat: добавить видеопульт оператора и управление звуком 6.4.3`.

## 6.4.4 — председатель, восстановление и интеграционная приёмка видео

Этап 6.4 завершён: групповое видео управляется назначенным председателем,
сохраняется и восстанавливается после аварии Controller, согласуется после
reconnect Agent и входит в комплексное восстановление 8.8. Версия 3.2.0,
Fleet Protocol 4 и `.fleet` 2 не менялись.

### Председатель видео

- Добавлена совместимая capability `chairman_video` в `AgentCapabilities`,
  `HelloAck` и `Registered` (`serde(default)`, старые сборки получают `false`).
  Она отделена от `chairman_control` (PowerPoint) и требует `video_show`.
- `ChairmanVideoControl { Start, Pause, Resume, Stop, Restart }` и
  `ChairmanVideoCommand { show_id, presentation_sha256, authority_epoch,
  sequence, control }`; сообщения `AgentToController::ChairmanVideoCommand` и
  `FleetEvent::ChairmanVideoCommand`. Команды идут только через существующий
  `ShowCoordinator`, затем применяются обычным групповым `VideoControl`.
- `ChairmanAuthority`/`ChairmanTransfer` учитывают формат. Для видео не
  выполняются проверка слайда, GoToSlide, Native/Raster-переключение и
  синхронизация временной позиции. Проверяются авторизованная сессия,
  `show_id`, SHA-256, `authority_epoch`, `sequence`, актуальный `VideoRuntime`
  и отсутствие Closing/Failed. Повтор и устаревший epoch отклоняются.
- Председатель не может менять звук, материал, состав группы, назначать другого
  председателя или завершать мероприятие. Оператор отзывает полномочия;
  offline председателя и смена сессии отзывают их автоматически и не
  восстанавливают при reconnect.
- Информационное назначение сохраняется при переходе PowerPoint → видео →
  PowerPoint, но старое право не переносится: для нового материала выдаётся
  новый `authority_epoch` и требуется подтверждение Agent.
- На Agent добавлена компактная панель и управление из окна показа:
  Space — абсолютный Start/Pause/Resume по фактической фазе, S — Stop,
  R — Restart. Видеоокно не активируется, поэтому клавиши обрабатывает окно
  сцены; локальный видеодвижок не дублирует управление. Обычный Agent без
  действующих полномочий команды не отправляет.

### Предварительный FIX звука

`ShowCoordinator::video_control_inner` теперь относит `Restart` к операциям,
запускающим воспроизведение. При желаемом mute=true Restart не отправляется,
пока Agent не подтвердил актуальный mute; устаревшее подтверждение и ошибка
mute не считаются успехом. Покрыты Start/Pause/Resume/Restart, быстрый
Mute → Unmute → Mute, локальный Controller и удалённый Agent.

### Сохранение и восстановление Controller

- `SavedActiveShow` версии 1 принимает видео без фиктивной позиции слайда:
  `position=None`, `single=false`, `total=None`. `SavedParticipant` получил
  совместимое `muted: Option<bool>`; старые сохранения читаются как `None`.
- Сохраняются группа, материал/SHA-256/размер/имя, локальный источник,
  участники и show_id, локальное участие, желаемый mute, retired-показы,
  признак закрытия и информационное назначение председателя. HWND, сетевые
  сессии, активные полномочия и незавершённые команды не сохраняются.
- `VideoRecovery` восстанавливает только проигрыватель: сохранённые
  Playing/Paused/Ended принимаются, отсутствующий runtime открывается заново
  до Ready, mute применяется повторно. Start/Restart/Resume/seek автоматически
  не выполняются; временная позиция не является целью восстановления.
- Завершение сохранённого видео переводит группу в Closing, закрывает runtime
  и не открывает отсутствующий материал; после подтверждений запись очищается
  существующим механизмом Completed.
- Исправлен подтверждённый дефект: `recovery_action_current` и
  `recovery_open_matches` проверяли только слайдовый `RecoveryState`, поэтому
  `Open` для `VideoRecovery` формировался, но отбрасывался при отправке.
  Проверка стала формато-зависимой; добавлена регрессия, что Open доходит до
  Agent, а повторный Restore All не создаёт второй Open.

### Reconnect Agent

- Исправный runtime принимается по актуальным show/SHA/сессии без повторного
  Open и без Start. Потерянный runtime готовится через проверенный кэш до Ready;
  воспроизведение ждёт явной команды оператора или председателя.
- Желаемый mute сохраняется и повторно применяется после Ready; ранние
  отклонённые SetMuted не подменяют подтверждённое состояние. Смена материала
  или завершение мероприятия во время offline не восстанавливают старый ролик.

### Комплексное восстановление 8.8

- Для видео возвращены «Восстановить показ на всех устройствах», индивидуальное
  восстановление и восстановление локального Controller. Используются прежние
  результаты AlreadyHealthy/Restored/InProgress/Unavailable/Impossible/
  Unconfirmed; дополнительно показывается «подготовлено, ожидает запуска».
- Уровень A проверяет окно/фокус/звук и фактическое состояние, уровень B
  согласует материал и mute без GoToSlide, уровень C при отсутствии runtime
  освобождает старый, проверяет материал и готовит новый до Ready. Playing не
  перезапускается, Paused остаётся паузой, Ended/Stopped не запускаются.
  Повторные Restore All, смена материала и закрытие группы безопасно
  отменяют/не дублируют операцию; независимое локальное видео не затрагивается.

### Автоматические проверки

- `show_coordinator::` — **170 passed**.
- `agent_show::` — **62 passed, 1 ignored**.
- `ui_operator::` — **46 passed**; `ui_fleet::` — **16 passed**.
- `fleet::protocol::` — **21 passed**; `fleet::recovery::` — **12 passed**.
- `agent_video::` — **14 passed, 3 ignored**.
- `commands::flow_tests::` — **266 passed**; `shutdown` — **14 passed, 1 ignored**.
- `agent_pdf::` 8, `agent_image::` 3, `agent_raster::` 7, `ppt::` 64
  (14 ignored).
- `cargo check --all-targets`, `git diff --check`, `scripts/scan_ui_symbols.py` —
  PASS.
- Native video z-order O75-01 остаётся FAIL (в текущем прогоне
  `src/video.rs:546`); TopMost-проверка не ослаблялась.

### Реальный GUI smoke

Release Controller + два lab Agent (`--profile stage644-final`, порт 15945,
`video_10s.mp4`, группа без локального Controller) — **PASS**:

- видео передано обоим Agent, оба дошли до Ready, звук включён и подтверждён;
- председатель назначен через видеопульт и подтвердил полномочия;
- Space в окне показа председателя: Start → `VIDEO_PLAYING`, повторный Space →
  `VIDEO_PAUSED`, ещё Space → `VIDEO_PLAYING`;
- `S` → `VIDEO_STOPPED`, `R` → `VIDEO_PLAYING` с начала;
- «Забрать управление» отозвало полномочия (`CHAIRMAN_REVOKE`), последующий
  Space не запустил воспроизведение.

Отдельно проверено локальное участие и аварийное восстановление Controller:
группа из локального Controller и двух Agent была запущена, локальный runtime
дошёл до Ready, затем Controller аварийно завершён. После повторного запуска и
«Продолжить мероприятие» восстановлены 3 участника, таймер и сохранённый mute;
все runtime подготовлены до Ready без автозапуска, полномочия председателя не
восстановлены. Выбор «Завершить предыдущее мероприятие» перевёл группу в
Closing без открытия отсутствующего материала; после подключения Agent
завершение обработано, повторное предложение не появлялось.

Частичные SKIP этого GUI-прогона:

- операторские Mute/Restore All/Close через мышь не подтверждены визуально:
  автоматизация указателя в сессии теряла фокус между окнами Controller,
  Agent и сцены; это ограничение стенда, а не воспроизведённый дефект. Эти
  действия покрыты `ui_operator::`, `show_coordinator::` и сетевыми тестами;
- независимый аварийный smoke с Agent вне Lab Job Object — **SKIP**: lab Agent
  входят в Job Object Controller и завершаются вместе с ним, отдельных
  физических устройств в сессии нет. Registration smoke это не подменяет;
- физические Agent/планшеты, 125/150 %, отдельные дисплеи и акустическая
  проверка mute — ручная приёмка.

### Release 6.4.4

`scripts/build_release.ps1 -SkipTests` — PASS. EXE: `target\release\presentator.exe`,
размер **79 668 736** байт, SHA-256
**0244F0BAF7483118EEB40B7ADD7F2D27DE7C5525CFE719A69D21C824BCDFAF70**.

Коммиты 6.4.4: `83270f0` (председатель видео и FIX звука), `16f5225`
(сохранение и восстановление Controller), третий коммит — Restore 8.8,
интеграционные проверки и документация.


## 6.7.1 — ВЫПОЛНЕН: автоматический анализ презентаций PowerPoint

Исходный HEAD: `d7e6c7a6433caddae0423e52679549261edb3373`, ветка `v3.2`.
Версия 3.2.0, Fleet Protocol 4 и `.fleet` 2 не менялись. `ShowCoordinator`,
председатель, видео 6.4 и восстановление 7.4/8.8 не затрагивались.

### Реализация

- Новый `src/pptx_analysis.rs` использует существующий `zip` и прямую зависимость
  `quick-xml 0.41` (уже была в lockfile). `NsReader` разрешает пространства имён,
  поэтому префиксы и порядок атрибутов не фиксированы. DTD запрещены, внешние
  entities и сеть не используются. XML читаются с лимитами 4 МиБ на часть и
  64 МиБ суммарно; ограничены 16 384 ZIP entries, глубина 256 и 200 000 узлов.
  Медиа не распаковываются и не читаются для классификации.
- Число и порядок слайдов определяются списком `p:sldId` и relationships
  `presentation.xml`. Для каждого фактического номера разбираются только
  используемые relationships слайда. Встроенное, связанное и гиперссылочное
  медиа разделены. Повторные relationships одного медиаконтейнера
  дедуплицируются; объекты, уникальные файлы и слайды считаются раздельно.
- Обнаруживаются анимации объектов, пошаговые/автоматические/триггерные
  элементы, переходы и автоматическая смена, встроенные/связанные видео и
  аудио, интернет-зависимости, ссылки на презентации и отдельные медиафайлы.
  Статусы внешних файлов: существует на Controller, отсутствует, небезопасный/
  неразрешимый путь, сетевой ресурс. Содержимое внешних файлов не читается.
- `render::count_slides` и `linked_media` переведены на тот же анализатор;
  строкового параллельного анализатора не осталось. `linked_media` сохраняет
  прежний список отсутствующих связанных медиа.
- `src/pptx_analysis_app.rs` использует существующий ограниченный
  `PreviewWorker` и его ShutdownBarrier. Подтверждённый SHA-256 Fleet
  переиспользуется, иначе SHA-256 вычисляется worker. Не более двух активных
  задач; успешный кэш — 64 записи `(SHA-256, путь)`. Размер/mtime, путь, item_id,
  request_id и актуальный SHA-256 проверяются при публикации; поздние результаты
  отбрасываются. Ошибка остаётся `Failed`, не пустым успешным анализом.
- `src/ui.rs` и `src/ui_operator.rs`: компактный `PPT:` индикатор во встроенном
  и отдельном списках, подсказка и общий раскрывающийся блок с прокруткой.
  Показываются слайды/динамика/медиа/ссылки, статусы внешних файлов и
  рекомендации. Предупреждение не выбирает Native и не блокирует запуск.

### Автоматические проверки

- `cargo test pptx_analysis`: **37 passed, 0 failed, 1 ignored** (ignored —
  явный real-file smoke). Покрыты статический файл, шаги, автоматические
  анимации, триггеры, переходы/автосмена, встроенные видео/аудио, несколько
  объектов, общий файл, дубли relationships, существующий/отсутствующий/
  внешний/сетевой медиафайл, PPTX/MP4/web-ссылки, порядок слайдов, префиксы,
  кириллица/пробелы, повреждённые ZIP/XML, отсутствующие relationship/части,
  лимиты XML/ZIP, DTD, небезопасный URI, кэш/инвалидация/stale-результаты,
  ограничение параллелизма и отсутствие ложного успеха.
- `cargo test preview`: **101 passed, 9 ignored**.
- `cargo test material::`: **3 passed**.
- `cargo test ui_operator::`: **47 passed**, включая неизменный Raster и
  разрешённый запуск при предупреждении.
- `cargo test render::`: **43 passed, 4 ignored**, включая прежний linked_media.
- `cargo test commands::flow_tests`: **266 passed**.
- `cargo test ppt`: **143 passed, 15 ignored**; ignored — существующие явные
  native PowerPoint сценарии, не новые провалы.
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS.
- `cargo audit`: уязвимостей не найдено; 9 allowed warnings (unmaintained/yanked
  существующих транзитивных пакетов). Для `quick-xml` новых предупреждений нет.

### Реальный smoke и снимки

Реальные PPTX: обычная; созданная PowerPoint с объектной анимацией, пошаговой
последовательностью и автоматическим переходом; встроенные видео и аудио;
отсутствующее связанное видео; существующие ссылки на другую PPTX и отдельный
MP4. Все анализируются с ожидаемыми номерами слайдов и типами. Обычный GUI
показывает статический/предупреждающий индикатор, подробности, рекомендации и
честную ошибку повреждённого PPTX. Исходники после анализа и GUI имеют прежний
SHA-256. PowerPoint для анализа не запускается.

Отдельно добавлен PPTX **128 МиБ** с неиспользуемым `ppt/media/unused-large.bin`:
он остаётся статическим по анализу, GUI отвечает во время фонового SHA-256/OOXML
и позволяет выбирать другие материалы. Повторён короткий smoke на Release EXE —
PASS. Отдельное окно оператора визуально в этом прогоне не открывалось (SKIP;
общий индикатор/подробности используются кодом и целевыми тестами). Физические
Agent не требуются для локального анализа и не проверялись.

Скриншоты:

- `docs/screenshots/stage671_analysis_list.png`;
- `stage671_static_details.png`;
- `stage671_animation_details.png`;
- `stage671_media_details.png`;
- `stage671_links_details.png` и `stage671_links_recommendation.png`;
- `stage671_linked_details.png`;
- `stage671_analysis_error.png`.

### Ограничения и FAIL/SKIP

- Это структурный анализ, не визуальная сверка: идентичность Native/Raster не
  гарантируется. Сложная семантика анимаций обозначается как динамический
  элемент без выдуманного числа шагов.
- PPT/PPS и неподдерживаемые/зашифрованные контейнеры не проверяются; обычный
  показ старого формата сохраняется.
- Существование внешнего файла известно только на Controller на момент анализа;
  доступность на Agent не утверждается. Внешние зависимости не передаются,
  связанные презентации не открываются, интернет не загружается.
- Новых FAIL нет. Известный независимый Native video z-order O75-01 в этот объём
  не входил и не запускался. Native PowerPoint ignored-тесты и визуальная
  проверка отдельного окна отмечены выше как SKIP, а не PASS.

### Release

`scripts/build_release.ps1 -SkipTests` - PASS.
`target\release\presentator.exe`: **79 989 760 байт**, SHA-256
**14BFEA19BD737B8ECFCA619CF3EB96FB561CBD697C49A14DFDEC512899227D7E**.

## 6.7.2. Синхронизация шагов Native-анимаций

### Фактическая семантика PowerPoint COM

Проверено на созданной средствами PowerPoint презентации: слайд 1 без
анимаций, слайд 2 с тремя последовательными появлениями по щелчку, слайд 3 без
анимаций.

- На слайде 1 `GetClickIndex=0`, `GetClickCount=0`.
- `Next` на слайд 2 даёт `ClickIndex=0`, `ClickCount=3`; следующие `Next` —
  `1`, `2`, `3`, затем переход на слайд 3 с `0/0`.
- `Previous` со слайда 3 возвращает слайд 2 в состояние `ClickIndex=3`.
- `GotoSlide(2)` сбрасывает обычные анимации в `0/3`.
- `GotoClick(0..3)` на текущем слайде задаёт точный шаг; `GotoClick(-1)`
  даёт `0`, `GotoClick(-2)` — `3` (после всех анимаций).
- `GotoClick` не меняет слайд; для другого слайда нужен `GotoSlide`, затем
  `GotoClick` при необходимости.
- `ClickIndex` отражает позицию шага, но не доказывает завершение визуального
  эффекта. `GotoClick` может запускать связанные эффекты встроенного медиа.
- Отрицательные служебные MsoClickState не преобразуются в `unsigned` и не
  публикуются как шаг; неизвестное значение остаётся `None`, а не нулём.

### Контракт и координатор

- Capability `slide_animations` (`serde(default)`) требует `slide_sync` и
  удалённого Native PowerPoint. Старые Agent её не получают.
- `PresentationStatus.click_index/click_count: Option<i32>` — совместимые поля;
  `PresentationCommand::GoToClick { operation_id, show_id, slide_number,
  click_index }` — абсолютная команда. Старые Agent продолжают получать
  `GoToSlide`.
- `ShowCoordinator` хранит `target_click`, `target_click_count`, фактические
  `current_click/current_click_count` и `inflight_click`; синхронизация
  сравнивает и слайд, и шаг для Native с capability.
- Next: если `click < count`, `GoToClick(click+1)` без `GotoSlide`; после
  последнего шага — следующий слайд с `ClickIndex=0`.
- Prev: если `click > 0`, `GoToClick(click-1)`; с начала слайда — предыдущий
  слайд через `GoToSlide` и `GoToClick(-2)` (после всех анимаций), как делает
  сам PowerPoint.
- Прямой выбор слайда/миниатюры остаётся `GoToSlide` и даёт начальное
  состояние анимаций. Raster получает только номер слайда; отсутствие шагов
  не делает его рассинхронизированным.
- Если данных COM нет, Agent старый или состав Native неоднороден, остаётся
  обычная навигация по слайдам, а оператор видит явное ограничение.
- Повторные/запоздалые команды защищены `session_id`, `operation_id`,
  `state_seq` и проверкой актуального show/SHA; шаг не перезапускается
  повторно.

### Agent, GUI и ограничения

- COM worker получил `PptEvent::Click`, `Req::GotoClickChecked` и
  `Host::goto_click_checked`; `GetClickIndex/GetClickCount` читаются после
  каждой команды и при открытии.
- Agent обновляет статус при изменении только ClickIndex, без смены слайда.
- GUI показывает «Слайд N из M · Шаг K из C» для Native, когда COM дал
  достоверные значения; для Raster — только номер слайда. Кнопки/клавиши
  Next/Prev учитывают шаги; прямой GoTo остаётся переходом по слайду.
- Reconnect принимает фактические SlideIndex/ClickIndex и не переоткрывает
  исправный показ; при несовпадении шага команда не отправляется
  автоматически, чтобы не запускать эффекты вслепую. Полная интеграция с 7.4,
  председателем и Restore 8.8 оставлена на 6.7.4.
- Не реализованы: покадровая синхронизация, собственный движок анимаций,
  Raster-анимации, сложные триггеры, автоматические эффекты по времени,
  управление встроенным видео/аудио.

### Проверки 6.7.2

- `show_coordinator::` — **175 passed**.
- `agent_show::` — **63 passed, 1 ignored**.
- `ui_operator::` — **48 passed**; `ui_fleet::` — **16 passed**.
- `fleet::protocol::` — **22 passed**.
- `pptx_analysis::` — **29 passed, 1 ignored**.
- `agent_pdf::` 8, `agent_image::` 3, `agent_raster::` 7, `ppt::` 64
  (14 ignored), `commands::flow_tests::` 266, `shutdown` 14 (1 ignored).
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS.

### Реальный smoke 6.7.2

Release Controller + один lab Agent, `anim_test.pptx`, группа Native:

- начальное состояние подтверждено: слайд 1, `ClickIndex=0`, `ClickCount=0`;
- Next: слайд 2, `0/3`; далее `GOTO_CLICK` 1, 2, 3 и фактические
  `CLICK_POSITION` 1/3, 2/3, 3/3;
- Next: слайд 3, `0/0`; Prev: слайд 2, фактический `ClickIndex=3`;
- визуально подтверждены появление только «Step 1», затем «Step 1+2», затем
  «Step 1+2+3» на слайде 2;
- прямой `GotoSlide(2)` на тестовой презентации через COM сбросил шаг в `0/3`.

SKIP:

- два Native Agent на одной lab-машине используют один экземпляр PowerPoint;
  второй показ не получил окно (`окно показа не готово`), поэтому сценарий
  «два Native Agent» не подтверждён на этом стенде;
- смешанная Native/Raster-группа в реальном GUI не проверена: для Controller
  нужен отдельный экземпляр PowerPoint, а на стенде он конфликтует с Native
  Agent. Маршрутизация Native/Raster покрыта unit-тестом;
- физические Agent/планшеты, DPI 125/150 % и длительная нагрузка — ручная
  приёмка.

### Release 6.7.2

`scripts/build_release.ps1 -SkipTests` - PASS.
`target\release\presentator.exe`: **80 009 728 байт**, SHA-256
**F49D713920D521BEA2A28D75EC8996D4DC15B154A0D1A1AC1CA9EBB0B9BDCBCD**.

## 6.7.3. Управление встроенным медиаконтентом PowerPoint

### Фактическая семантика COM Player

Проверено на тестовой презентации с двумя встроенными видео, аудио и
последовательной анимацией:

- `Player.State`: 0 — Playing, 1 — Paused, 2 — Stopped, 3 — NotStarted;
- `Play` после `Pause` продолжает с текущей позиции, а не начинает заново;
- `Stop` переводит в State=2 и CurrentPosition=0;
- `Play` после `Stop` начинает с начала;
- `Restart` безопасно реализован как `Stop` + `Play`;
- успешный вызов COM не считается подтверждением визуального Playing: статус
  берётся из последующего опроса Player;
- `MediaFormat.Volume` в активном слайд-шоу читается, но установка
  `Volume`/`Muted` завершается ошибкой «Object does not exist»; у `Player` нет
  свойств Volume/Muted. Безопасное управление громкостью во время показа не
  подтверждено, поэтому кнопки mute не добавлялись;
- `Shape.Id` стабилен при повторном открытии того же PPTX; в тестовой
  презентации на слайде 1 два видео имели Id 3 и 4, на слайде 2 — видео 3 и
  аудио 4. Сопоставление выполняется по `(slide, Shape.Id)`, не по имени или
  порядку.

### Сетевой контракт и координатор

- Capability `embedded_media` (`serde(default)`) требует Native PowerPoint и
  `slide_sync`; Raster и старые Agent её не получают.
- `PresentationStatus.media: Option<Vec<MediaObjectStatus>>`: `None` — список
  недоступен/ошибка COM, `Some(empty)` — достоверное отсутствие медиа.
- `MediaObjectStatus`: `shape_id`, имя, видео/аудио, `state: Option<_>`,
  `position/duration: Option<u32>`, координаты. Неизвестные значения остаются
  `None`, не превращаются в 0/NotStarted.
- `PresentationCommand::MediaControl { operation_id, show_id,
  presentation_sha256, slide_number, shape_id, control }`;
  `MediaControl = Play/Pause/Resume/Stop/Restart`.
- Agent проверяет сессию, show, SHA-256, фактический слайд, наличие Shape.Id в
  подтверждённом списке и монотонный `operation_id`; устаревшая команда не
  запускает объект другого слайда/презентации.
- `ShowCoordinator` отправляет команду только Native-участникам с актуальным
  материалом, слайдом и подтверждённым медиаобъектом. Raster/старые Agent
  пропускаются с предупреждением; ошибка одного Agent не блокирует остальных.
  Локальный Controller управляется существующим COM worker, только если он
  входит в группу. Независимый локальный показ не затрагивается.

### GUI и поведение

- В рабочем месте оператора появился компактный блок «Встроенные медиа слайда»:
  имя, видео/аудио, состояние, позиция/длительность, Play/Pause/Resume/Stop/
  Restart и состояния участников. Одинаковая логика во встроенном и отдельном
  окне оператора. Группового ползунка перемотки нет.
- Для Raster показывается недоступность встроенного медиа; для Native без
  подтверждённого списка — честное «недоступно или не подтверждено».
- При смене слайда старые медиаконтролы немедленно исчезают.
- Медиа не запускается автоматически из-за восстановления связи или
  наблюдения Playing на другом Agent; авторские PlayOnEntry/анимации остаются
  за PowerPoint. В синтетическом тесте автозапуск на slide entry через
  `GotoSlide` не сработал — дополнительный Play не отправлялся.
- Встроенное видео и аудио не извлекаются, libmpv/MFPlay для PPTX не
  используются; временная синхронизация и seek не реализованы.
- Председатель, 7.4 и Restore 8.8 для встроенного медиа оставлены на 6.7.4.

### Проверки 6.7.3

- `show_coordinator::` — **177 passed**.
- `agent_show::` — **64 passed, 1 ignored**.
- `ui_operator::` — **49 passed**; `ui_fleet::` — **16 passed**.
- `fleet::protocol::` — **23 passed**.
- `pptx_analysis::` — **29 passed, 1 ignored**.
- `ppt::` — **64 passed, 14 ignored**; `commands::flow_tests::` — 266.
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS.

### Реальный smoke 6.7.3

Release Controller + один Native Agent, презентация `media_test.pptx`:

- на слайде 1 обнаружены два видео (`VideoA`, `VideoB`), оба показаны
  отдельными строками;
- `Play` для `VideoA` запустил только его; `VideoB` остался NotStarted;
- через GUI подтверждены `Play`, `Pause`, `Resume`, `Stop`, `Restart`;
- на слайде 2 обнаружены видео и аудио; `Play` и `Stop` для аудио
  подтверждены фактическим `MEDIA_ACCEPTED` и состоянием Player;
- при переходе на слайд 2 старые контролы слайда 1 исчезли, появились медиа
  слайда 2; на слайде 3 медиаблок исчез;
- шаги анимаций 6.7.2 продолжают отображаться и работать;
- SHA-256 исходного PPTX: `9C3C5E5D1B426492F1F3A1A961ABD17C5A0F89A3D43752DE70E71F6CA59685A5`,
  размер и mtime не изменились после показа.

SKIP:

- два Native Agent на одной lab-машине конфликтуют за PowerPoint — повторно не
  исследовалось;
- смешанная Native/Raster-группа в реальном GUI не проверена; маршрутизация
  покрыта unit-тестами;
- акустическая проверка громкости невозможна: COM-управление Volume/Muted в
  активном slideshow не подтверждено;
- физические планшеты, DPI 125/150 % и длительная нагрузка — ручная приёмка.

### Release 6.7.3

`scripts/build_release.ps1 -SkipTests` — PASS.
`target\release\presentator.exe`: **80 134 656 байт**, SHA-256
**AAF137F7EA0ED1E4EC4DB6D2D1F70F6F8C7866872BF645CF9DADF5CAB751AFEF**.

## 6.7.4 — финальная интеграция PowerPoint, председатель и восстановление

### Политика Native/Raster

- Native — режим PowerPoint по умолчанию для новых Agent, локального Controller
  и обычной группы. Raster назначается только явным действием оператора.
- Назначение председателя больше не переводит остальных участников в Raster.
  Отзыв и смена председателя сохраняют индивидуальные режимы; кандидат при
  необходимости переключается в Native, действующий председатель в Raster
  переключён быть не может.
- Явный выбор оператора сохраняется в `next_display_modes` и применяется к
  следующей презентации; ошибка Native не меняет режим автоматически.
  При недоступном Native UI показывает причину и предлагает вручную выбрать
  «Картинки».

### Быстрая навигация по анимациям

- `animation_step_state` больше не возвращает `None` при временном расхождении
  подтверждённых шагов. Приоритет имеет `target_click` последней команды, затем
  минимальный подтверждённый шаг; отсутствие COM-данных не превращается в
  переход по слайду.
- Быстрые Next/Previous наращивают целевой шаг и не пропускают анимации.
  Участники без `slide_animations` получают только слайд с явным notice;
  смешанная Native/Raster-группа не блокирует шаги Native.

### Председатель

- `ChairmanNavigationEvent` дополнен optional `click_index/click_count`
  (serde default). Agent наблюдает изменение шага без смены слайда, Controller
  проверяет власть/session/show/SHA/epoch/sequence и применяет абсолютный
  `GoToClick` другим Native-участникам; Raster получает слайд только при его
  смене. Председателю обратная команда не отправляется.
- Внутренние гиперссылки PowerPoint поддерживаются как смена фактического
  слайда + шага. Явный `ChairmanMediaCommand` управляет выбранным встроенным
  медиа по slide/Shape.Id. Controller отправляет команду всем подходящим
  Native, включая самого председателя; председатель исполняет её через свой COM
  после получения, без предварительного локального выполнения. Raster команду
  не получает. Каждое устройство выполняет принятую команду не более одного
  раза; повторная sequence отклоняется. Оператор блокирован до перехвата
  управления.
- Штатный медиаплеер PowerPoint не превращает каждое изменение Player.State в
  групповую команду: надёжное распознавание пользовательского действия невозможно;
  поддерживаются явные команды панели председателя, а автозапуск/триггеры
  остаются авторскими.
- FIX: `media_control_inner` больше не исключает председателя из явной
  медиакоманды. `ChairmanNavigationEvent` по-прежнему обрабатывается без
  обратного GoTo председателю: навигацию он выполнил сам через PowerPoint.
  Каждое устройство получает отдельный `operation_id`, а Agent отбрасывает
  повторную/устаревшую операцию.

### Recovery и Restore 8.8

- `SavedActiveShow.click_index/click_count` сохраняются с обратной
  совместимостью; отсутствие поля не означает шаг 0. После перезапуска
  Controller сохранённый шаг не применяется автоматически: сначала
  восстанавливается слайд, затем оператор явно продолжает Next/Prev или
  «Синхронизировать». Это не даёт GotoClick непредсказуемо запустить медиа.
- Исправный Native runtime не переоткрывается; совпадающий шаг принимается.
  Restore 8.8 применяет только шаг (без полного GotoSlide), если отличается
  лишь анимация; Raster остаётся статическим. Медиакоманды не повторяются.
- Локальная медиакоманда использует generation-bound `media_checked`: проверяются
  актуальный групповой PowerPoint, поколение, слайд и Shape.Id. Независимый
  показ и заменённый материал команду не получают.

### Проверки 6.7.4

- `cargo check --all-targets` — PASS; `git diff --check` — PASS;
  `python scripts/scan_ui_symbols.py` — PASS.
- Целевые тесты: show_coordinator 184, ui_operator 49, ui_fleet 16,
  agent_show 48, protocol 25, recovery 13, commands 266, Fleet 265 — PASS.
- FIX медиакоманды председателя: `cargo test stage674` — **7 passed**, включая
  единственного Native-председателя, председателя с другим Native, Raster без
  MediaControl, повторную sequence, отзыв полномочий и устаревшие slide/Shape/SHA.
- Дополнительно два полных `cargo test` (регламентом не требовались): по
  1395 passed и одному нестабильному тесту вне изменённых подсистем — Vinteo
  `cancel_during_main_prevents_params` и PDFium
  `stage87_pdfium_cancel_allows_rename_and_reopen`; оба прошли изолированный
  повтор. Это не выдаётся за стабильный полный прогон.
- Реальный GUI smoke: см. раздел ниже; multi-device и физическая приёмка не
  выдаются за выполненные.

### Ограничения 6.7.4

- Два Native Agent на одной lab-машине конфликтуют за PowerPoint; смешанная
  Native/Raster-группа и физические планшеты — ручная приёмка.
- Автоматическое распознавание действий штатного медиаплеера PowerPoint не
  реализовано; сложные триггеры, автозапуск при GotoSlide и точная временная
  синхронизация медиа не гарантируются.
- Позиция встроенного видео/аудио не восстанавливается, Play/Resume/Restart
  автоматически не отправляются; PowerPoint может выполнить авторский автозапуск.
- DPI 125/150 %, несколько мониторов и длительная нагрузка — SKIP.

### Реальный smoke 6.7.4

Release Controller + один lab Native Agent:

- `scripts/test_fleet_lab.ps1 -Agents 1 -Port 16976` — PASS: один реальный
  Agent зарегистрирован, Controller завершился кодом 0 и закрыл только своих
  процессов.
- Полный GUI-сценарий с тремя шагами анимации, внутренней гиперссылкой и
  встроенным видео **NOT COMPLETED/SKIP**: в текущем сеансе нет надёжной
  автоматизации окна оператора и PowerPoint, а второй физический Agent
  отсутствует. Регистрация lab Agent не выдаётся за визуальный показ.
- Поэтому Native default, назначение председателя, шаги/гиперссылка,
  Play/Pause/Resume/Stop/Restart, отзыв полномочий, Raster, recovery и Restore
  на реальном экране остаются ручной приёмкой. Целевые unit/network-тесты
  перечислены выше и не заменяют её.

### Release 6.7.4

`scripts/build_release.ps1 -SkipTests` — PASS.
`target\release\presentator.exe`: **80 226 816 байт**, 03.12.2026 09:14,
SHA-256 **882E0A5B8E0CF2BD9B6F6F9392094D1176AAE81EF03E5FEEBF89086405ADD1F6**.

## 6.7.5 — интерактивное управление группой из PowerPoint Controller

### Маршрутизация событий

- Существующий `App::show_control_tick` получает уже привязанные к поколению COM
  `PptEvent::Pos` и `PptEvent::Click`. Для локального участника активного
  группового PowerPoint формируется внутреннее `LocalNavigationEvent` с
  `show_id`, SHA-256, слайдом, `click_index/click_count` и `authority_epoch`.
  Сетевые сообщения и Fleet Protocol не изменялись.
- `ShowCoordinator::on_local_navigation` сначала проверяет активный PowerPoint,
  участие локального Controller, Native, точную идентичность runtime/материала,
  диапазон позиции и epoch. Независимый локальный показ не попадает на этот путь
  через существующий `local_group_show_gen`.
- Новая цель создаётся только после ранее подтверждённой базовой позиции Shown.
  Для формирования fan-out используются прежние `change_target` и
  `change_target_click` с исключением `LOCAL_TARGET`. Поэтому Native Agent с
  `slide_animations` получает абсолютный GoToClick, старый Native и Raster при
  смене слайда — GoToSlide, а при смене только шага они не получают команд.
- `ActiveShow.target_slide/target_click/target_click_count` обновляются до
  диспетчеризации. Существующие превью, номер слайда, шаг, миниатюры, кнопки,
  переход по номеру и оба рабочих места оператора читают ту же цель. Отдельного
  GUI-режима или настройки нет; оконный и полноэкранный PowerPoint используют
  одинаковый COM-поток событий.

### Предотвращение циклов

- Первый Shown только устанавливает базовую позицию. Повтор той же пары
  слайд/шаг, обычное подтверждение текущей цели и первый достоверный ClickIndex=0
  после slide-only перехода не создают новое намерение.
- Пока у локального участника есть `pending` или `inflight`, Pos/Click считаются
  согласованием ранее отправленного `GotoChecked`/`GotoClickChecked`. Фактическое
  `GotoCompleted` освобождает операцию по существующему operation_id; фиксированные
  временные окна для определения происхождения события не используются.
- Pos с неизвестным ClickIndex на том же слайде не сбрасывает уже заданный
  `target_click`. При неоднозначном событии во время команды обновляется только
  фактическое состояние; новый циклический fan-out не создаётся.
- Локальный Controller исключён из созданного плана: `local_target`,
  `local_click` и `local_media` остаются пустыми. Его гиперссылка или шаг не
  выполняются повторно обратной командой, встроенное медиа не перезапускается.
  Автоматическое распознавание Play/Pause/Stop штатного Player не добавлялось.

### Председатель, recovery и Restore

- При действующем председателе локальные наблюдения обновляют только фактическую
  позицию участника и не меняют цель группы; полномочия не отзываются.
- `authority_epoch` отбрасывает события прежнего права. После перехвата управления
  повтор позиции, наблюдавшейся при председателе, не исполняется; следующее новое
  действие оператора в PowerPoint снова может управлять группой.
- Closing, отложенный `restore_click`, несовпадающий/устаревший runtime и активный
  Restore локального участника блокируют распространение. Первый Shown после
  recovery не становится пользовательской навигацией. Принятая новая цель затем
  сохраняется существующим `fleet_recovery_snapshot` без отдельного формата.
- Режимы Native/Raster автоматически не переключаются. Ограничения сложных
  триггеров, авторского автозапуска и фактического завершения визуальных эффектов
  6.7.2–6.7.4 сохранены.

### Изменённые исходники и тесты

- `src/show_coordinator.rs`: `LocalNavigationEvent`, текущий `authority_epoch`,
  проверка/принятие локальной навигации и 8 регрессий `stage675`.
- `src/ui_fleet.rs`: подключение существующих локальных Pos/Click к координатору
  и диспетчеризация возвращённого `NavigationPlan`.
- `cargo test stage675`: **8 passed**.
- `cargo test show_coordinator::tests`: **196 passed**, включая председателя,
  6.7.2–6.7.4, recovery 7.4/8.8 и навигацию 8.9.8.
- `cargo test agent_show::tests`: **48 passed**; `commands::flow_tests`:
  **279 passed**; `fleet::recovery::tests`: **13 passed**; `ui_operator::tests`:
  **51 passed**; `ui_fleet::tests`: **16 passed**; `material::tests`: **6 passed**.
  Всего в непересекающихся целевых группах: **609 passed, 0 failed**.
- `cargo check --all-targets`, `git diff --check`,
  `python scripts/scan_ui_symbols.py` — PASS. Полный `cargo test` не запускался;
  прежний общий PDFium FAIL не исследовался и не изменялся.

### FAIL / SKIP и ручной чек-лист

Автоматических FAIL в целевых проверках нет. Интерактивный GUI/COM smoke —
**SKIP**: условия этапа запрещают автоматизацию мыши, клавиатуры, фокуса и
полноэкранных окон без отдельного разрешения владельца. Испытания 7.6.1 не
повторялись. Для ручной приёмки на Release:

1. Включить Controller и Native Agent в одну группу. В оконном PowerPoint
   Controller выполнить внутреннюю гиперссылку на далёкий слайд и обратную;
   проверить оба устройства и отсутствие дополнительного скачка на Controller.
2. Перейти мышью и клавиатурой, затем средствами PowerPoint выбрать произвольный
   слайд вне последовательного порядка. Проверить цель, превью, номер и ленту в
   главном и отдельном окне оператора.
3. Выполнить несколько последовательных шагов анимации и возврат к предыдущему
   шагу без смены слайда. Native Agent должен повторить абсолютный шаг без
   повторного проигрывания на Controller.
4. В смешанной группе проверить, что Raster получает только новый статический
   слайд, а старый Agent без `slide_animations` не блокирует шаги новых Native.
5. Нажать Next/Previous в Presentator: переход должен быть один, подтверждение
   локального PowerPoint не должно создавать второй fan-out.
6. Открыть независимый локальный PowerPoint и сменить материал: группа не должна
   следовать его позиции; события прежнего runtime должны игнорироваться.
7. Назначить удалённого председателя: локальные действия Controller не меняют
   цель и не отзывают право. После явного перехвата управления проверить новую
   локальную навигацию и отсутствие исполнения старых событий.
8. Проверить reconnect/recovery и Restore исправного Controller: нет дополнительного
   перелистывания группы, повторной анимации или запуска встроенного медиа.
9. Повторить ключевые гиперссылку и шаги в полноэкранном PowerPoint; маршрут и
   результат должны совпадать с оконным режимом.

### Release 6.7.5

`scripts/build_release.ps1 -SkipTests` - PASS.
`target\release\presentator.exe`: **80 266 240 байт**, SHA-256
**AE4ED7015D07CA01F66EF05D6A3CCB5402708AA4A400E92840E448463FB5F7D6**.
Версия приложения 3.2.0, Fleet Protocol 4 и формат `.fleet` 2 сохранены.

## 6.7.6 HOTFIX. Визуальное воспроизведение анимаций PowerPoint

### Установленная причина

Групповая навигация по шагам использовала абсолютный `SlideShowView.GotoClick`.
COM-вызов менял `GetClickIndex`, поэтому счётчик шагов и синхронизация
обновлялись, но PowerPoint не проигрывал авторский визуальный переход так, как
при обычном `Next`. Это подтверждено реальным показом на физических Agent:
позиция менялась, эффект появления/перемещения/исчезновения не был виден.

`GotoClick` остаётся полезным для точного восстановления состояния, сброса на
начало шага и служебного `-2` («после всех анимаций»), но не является заменой
обычной последовательной навигации. Успешный COM-вызов и изменение
`ClickIndex` не доказывают визуальное воспроизведение.

### Решение

В COM worker `src/ppt.rs` добавлен детерминированный `StepPlan`:

- целевая позиция совпадает — `Noop`, без повторного эффекта;
- непосредственно следующий шаг на том же слайде — `View.Next()`;
- непосредственно предыдущий шаг — `View.Previous()`;
- несколько шагов подряд — последовательные `Next`/`Previous`, без перехода
  сразу к конечному шагу;
- другой слайд с `click=0` — существующий `GotoSlide`;
- другой слайд с ненулевым шагом — абсолютный `GotoSlide` + `GotoClick`,
  чтобы не проигрывать промежуточные эффекты и медиа; диапазон нового
  слайда проверяется после фактического перехода;
- шаг `0` — точный сброс `GotoClick(0)`;
- служебный `-2` или неизвестная позиция — абсолютный `GotoClick` с
  ограниченным риском повторного запуска эффектов/медиа;
- клик вне подтверждённого `ClickCount` не разворачивается в бесконечную
  очередь; Agent отклоняет его до COM.

`StepPlan` используется и для удалённого Agent, и для локального Controller
через существующий `GotoClickChecked`/`GotoCompleted`. Sleep и собственная
анимационная очередь не добавлялись. `ShowWithAnimation` явно включается при
запуске слайд-шоу (`soft`, если PowerPoint не подтвердил свойство).

### Совместимость и защита

- Native по умолчанию, Raster только по явному выбору; Raster получает только
  смену слайда.
- Председатель, локальная навигация 6.7.5, кнопки/клавиши, встроенные
  гиперссылки и действия PowerPoint используют один путь.
- Источник навигации (председатель или локальный Controller) не получает
  обратную команду; это обеспечивается существующими `exclude`/authority.
- `operation_id`, `session_id`, `show_id`, SHA-256, generation, authority_epoch,
  pending/inflight и подтверждение фактической позиции сохранены.
- Повторная доставка той же цели не запускает эффект (`StepPlan::Noop` и
  проверка запроса).
- Restore 8.8, recovery 7.4, медиа 6.7.3, шаги 6.7.2 и HOTFIX 8.4 не менялись.

### Проверки 6.7.6

- `step_plan_tests` — **5 passed**: adjacency использует Next/Previous, а не
  GotoClick; несколько шагов, переходы между слайдами, неизвестный ClickCount
  и защита краёв слайда.
- `click_target_tests` — **1 passed**: ClickCount предыдущего слайда не
  отклоняет корректный переход на другой слайд.
- `show_coordinator::` — **196 passed**; `agent_show::` — **68 passed, 1 ignored**.
- `ppt::` — **69 passed, 14 ignored**; `commands::flow_tests::` — **281 passed**.
- `stage672` — 7 passed; `stage675` — 8 passed; `stage898` — 5 passed;
  `stage84` — 7 passed.
- `cargo check --all-targets`, `git diff --check` — PASS.

### FIX 6.7.6. Безопасность последовательной навигации

Проверка HOTFIX выявила два недостатка:

- Agent сравнивал целевой `click_index` с `ClickCount` текущего слайда даже
  тогда, когда команда адресована другому слайду;
- серия `Next`/`Previous` выполнялась без промежуточной проверки фактического
  состояния PowerPoint.

Исправлено:

- `click_target_allowed` применяет `ClickCount` только при совпадении текущего
  и целевого слайда. Для другого слайда диапазон проверяется в COM worker
  после фактического `GotoSlide` по `ClickCount` уже нового слайда.
- Перед каждым последовательным вызовом `sequential_step_guard` проверяет
  поколение, фактический слайд (должен совпадать с целевым), известность
  `ClickIndex`, отсутствие перескока через цель, а для `Next` — известный
  `ClickCount` и `click < count`; для `Previous` — `click > 0`. Достигнутая
  цель возвращает `Reached` и прекращает серию без повторного эффекта.
- Ошибка, неизвестная позиция или неожиданная смена слайда прекращают
  исполнение. `Next` на последнем шаге не закрывает показ и не уводит на
  следующий слайд; `Previous` на нулевом шаге не уходит назад.
- `GotoSlideClick` проверяет фактический слайд и диапазон нового
  `ClickCount`; неизвестный или выходящий за диапазон абсолютный шаг не
  отправляется.
- Переход на другой слайд с ненулевым шагом остаётся абсолютным
  (`GotoSlide` + `GotoClick`), поэтому Restore не проигрывает промежуточные
  эффекты и не перезапускает пропущенные медиа. На том же слайде несколько
  шагов остаются последовательными `Next`/`Previous`.
- `Sleep`, собственная очередь и второй движок не добавлялись. `operation_id`,
  `session_id`, `show_id`, SHA-256, generation, `authority_epoch` и
  подтверждение фактической позиции сохранены.

Новые регрессии: слайд без анимаций → слайд с анимациями; большой старый
`ClickCount` → меньший новый; неизвестный `ClickCount`; последний шаг;
несколько шагов; неожиданная смена слайда; повтор текущей цели. Все проверки
выше — PASS.

### Реальная визуальная приёмка

По ограничению рабочего окружения полный экранный GUI-smoke не запускался:
запрещены перемещение курсора, имитация кликов, перехват клавиатуры и
полноэкранные окна поверх рабочего стола. Поэтому **визуальный PASS не
заявляется**; проверены программная маршрутизация, выбор COM-команд и
регрессии. `ClickIndex` не выдаётся за доказательство визуального эффекта.

Ручной чек-лист на физических Agent:

1. Открыть PPTX с плавным появлением, перемещением, исчезновением и несколькими
   объектами на одном шаге.
2. Проверить Next/Prev кнопками, стрелками, председателем и локальным
   Controller; каждый шаг должен проигрывать оригинальный эффект.
3. Проверить несколько быстрых Next: шаги не пропускаются и не повторяются.
4. Проверить первый/последний слайд и один слайд с несколькими анимациями.
5. Проверить внутренние гиперссылки и переходы между слайдами.
6. Проверить встроенное видео/аудио и отсутствие повторного запуска при
   восстановлении.
7. Повторить на Native и смешанной Native/Raster-группе; Raster — только слайд.
8. Убедиться, что видео остаётся выше фона (HOTFIX 8.4) и после Closed фон
   возвращается.

### Release 6.7.6

`scripts/build_release.ps1 -SkipTests` — PASS (включая FIX безопасной
последовательной навигации).
`target\release\presentator.exe`: **80 112 128 байт**, SHA-256
**ED72C5864149A0DBFF58B332D1B4AB93F5087A52A0708EBC2D7825A9BA618CF7**,
дата сборки 2026-12-03 21:00:07.

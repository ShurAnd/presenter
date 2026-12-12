# 33. Presentator v3.2 · операторский интерфейс №11

12 декабря 2026. Состояние для ревью. Реализованы три вкладки. Физическая приёмка и Windows-сборка PENDING.

Актуализация №11.4: переключатели локального экрана/сцены удалены; центральная область —
единый player. Видео больше не является статической миниатюрой во время показа, PDF/Image
подтверждают текущий resource через onLoad. Действующая архитектура и проверки:
[36_EMBEDDED_OPERATOR_PLAYER.md](36_EMBEDDED_OPERATOR_PLAYER.md).

## Архитектура и работа оператора

Единственный ApplicationClient и SnapshotStore живут выше вкладок. App монтирует панели один раз, обрабатывает ошибки подписки и сообщает frontend_ready после первого Snapshot. Настройки внешнего вида общие. Скрытие вкладки не меняет Runtime, не отзывает участие и не отправляет команд остановки. commands.ts типизирует используемые варианты UserCommand. Числовые Rust ID остаются строками. Отправки упорядочены по client_sequence. До шести запросов command_result уточняют судьбу Queued/Pending без повторной команды. Accepted означает принятие в обработку. Фактическое состояние читается из Snapshot. Для диагностики сохранены последний обычный ответ, операции, наблюдения, ошибки, состояния Fleet и Runtime.

Светлая тема по умолчанию. В styles.css общие переменные для двух тем, системные шрифты, адаптивная раскладка, локальные SVG. Потяните границы боковых панелей или скройте их кнопками. В localStorage записываются только тема, ширины и ввод лимитов передачи. Лимиты применяются командой оператора. На узком окне часть общей индикации скрывается. Кнопка «По ширине» освобождает центр.

Один клик выбирает файл, двойной запускает StartShow один раз. Во время показа центр получает идентичность из active_show или standalone playback. Название и выбор слева могут отличаться. До старта клик по миниатюре открывает эскиз локально. При показе действуют navigation и readiness, переход по номеру подтверждается Enter. Стрелки вправо и влево работают на вкладке презентаций, пробел управляет видео при наличии локальной телеметрии. Ввод, ползунки, списки и диалоги исключены. Масштаб меняется от вписывания до 400%, перемещение мышью или кнопками.

SlidePreview.tsx использует usePreviewResource и PreviewUrlManager для основного изображения. В полосе смонтировано видимое окно плюс небольшой запас. До трёх одновременных запросов thumbnail_resource_bytes, три повтора после ошибки. Размонтирование отменяет ожидающие задания и таймеры, освобождает URL, поздние ответы отбрасываются. PDF обслуживает существующий source fallback. Предпросмотр PPT статический. При отсутствии полного ресурса используется эскиз. Видео показывает миниатюру, ползунок фиксирует один Seek по отпусканию. Позиция основана на локальной телеметрии.

Media.tsx отображает состояние основного трека и вставки отдельно. AudioService отвечает за возврат фонового трека. Пароль Vinteo берётся из временного поля, поле очищается при отправке, при закрытии форма удаляется. Используется только submit_secret_command, прежний DPAPI, без пароля в снимке и диагностическом ответе. VinteoSnapshot и публичный DTO дополнены параметрами TLS и тайм-аутами для сохранения текущих значений. AudioDto дополнен состоянием, временем и длительностью вставки. Нативный выбор файлов дополнен фильтрами аудио и мероприятия. Исправлены два ожидания в headless probe, где StartShow опережал публикацию готовности тестового Agent. Логика показа не менялась.

## Соответствие Legacy

PASS относится только к проверенному поведению React, типов или headless API. PENDING в строках с реализованным интерфейсом означает необходимость интеграционной проверки. Все проверки реальных устройств остаются открыты.

| Функция Legacy | Реализация React | Источник состояния | Команды API | Статус |
|---|---|---|---|---|
| Мероприятие | Dialogs | event | new_event, open_event, save_event, save_event_as, close_event | PENDING |
| Материалы и подготовка | Presentations, Dialogs | materials | add_materials, move_material, rename_material, remove_material, set_material_repeat, prepare_material, retry_material_preparation, cancel_material_preparation | PENDING |
| Выбор B при активном A | Presentations, Preview | preview, active_show, playback | select_preview_material | PASS |
| Предпросмотр и эскизы | Preview | preview.resource, thumbnails | preview_resource_bytes, thumbnail_resource_bytes | PASS |
| Старт и навигация группы | Presentations, Preview | navigation, readiness, active_show | start_show, next, previous, go_to_slide, close_show | PASS |
| Локальный экран без Agent | Presentations | playback | set_local_playback_enabled, start_show, next, previous, close_show | PENDING |
| Абсолютный переход standalone | Отключён по navigation.go_to | playback | GoToSlide поддержан только для группы. Расширение движков в №13 и №15 | DEFERRED |
| Участие и восстановление | Device | participation, fleet, active_show | set_agent_show_enabled, set_all_agents_show_enabled, restore_device, restore_all | PASS |
| Режим и управление | Device, Presentations | participation, active_show | set_display_mode, set_chairman, cancel_chairman, capture_control, force_finish | PENDING |
| Реестр | Device | fleet | rename_agent, forget_agent | PENDING |
| Синхронизация отстающих | Presentations | active_show, readiness | synchronize | PENDING |
| Передача материалов | Sync | sync, materials.transfer | start_fleet, stop_fleet, start_sync, stop_sync, retry_sync, set_sync_limits | PENDING |
| Выбор файлов для сетевой передачи | Отдельного фильтра нет | sync | SyncCommand не принимает подмножество файлов. Сверка в №16 | DEFERRED |
| Raster | MaterialDialog, Device | materials, agents | prepare_raster, cancel_raster_preparation, recheck_raster первой страницы | PENDING |
| Выборочный экспорт | Sync | offline | offline_export, cancel_offline_export | PENDING |
| Видео | Video | playback.video | video_control со start, pause, resume, stop, restart, seek, set_muted | PENDING |
| Сцены и таймер | App, Timer | scene | show_scene, close_scene, set_local_scene, set_timer, run_timer, reset_timer | PENDING |
| Аудио и вставка | Player | audio | audio_add, audio_play, audio_insert, audio_end_insert | PASS |
| Плейлист и транспорт | Player, Volume | audio | audio_remove, audio_move, audio_clear, audio_toggle, audio_stop, audio_next, audio_previous, audio_seek, audio_set_mode, audio_set_volume | PENDING |
| Настройки и подключение ВКС | Credentials, Vinteo | vinteo | vinteo_set_enabled, vinteo_apply_settings, vinteo_clear_credentials, vinteo_connect, vinteo_connect_with_password, vinteo_disconnect, vinteo_check_once | PENDING |
| Вызовы | Vinteo | vinteo | vinteo_set_protocol, vinteo_call, vinteo_hang_up, vinteo_acknowledge | PENDING |
| Избранное | Vinteo | vinteo.favorites | vinteo_save_favorite, vinteo_remove_favorite | PENDING |
| Восстановление сессии | Presentations | recovery | continue_recovery, discard_recovery | PENDING |
| Настройки и диагностика | Dialogs | локальные предпочтения, operations, metrics, lifecycle | snapshot, command_result, request_shutdown | PENDING |
| Дополнительные параметры экранов, доверия, журналов и Lab | Сохранены в Legacy | нет полного контракта настроек | инвентаризация №16 | DEFERRED |

## Проверки и передача

В Linux проверены сборка frontend, selftest:store и selftest:preview, проверки TypeScript, Chromium StrictMode, смена вкладок, крупные ID, выбор материала, перемотка и безопасность формы. Скриншоты в browser относятся к синтетическим данным. Проверялись 960×600, 1280×720, 1366×768, 1600×900, 1920×1080 и 2560×1440. DPR Chromium 1,25 / 1,5 / 2 не подтверждает Windows DPI.

Для повторения браузерного теста нужны Python Playwright, путь CHROMIUM и запущенный npm run dev на 1420. Из frontend запустить python scripts/operator-check.py. Отдельно собрать cargo build --locked -p presentator-api --example operator_stdio из корня и npm run build из frontend. Раздать dist командой python -m http.server 1421 --bind 127.0.0.1 --directory dist и запустить python scripts/operator-runtime.py. Этот тест подключает production JS к Rust API через stdin/stdout с тестовыми портами. Обе подстановки исключены из production entrypoint.

Windows Tauri, автономный запуск, графические исполнители, оборудование, Legacy и одновременный реальный показ требуют приёмки по README комплекта. Известные ограничения №10 сохраняются. Возможна блокировка Open после неподтверждённого Closed видео, HWND=0 не подтверждает видимость PowerPoint, rejoin видео теряет позицию, StageHost работает в окне. Нет длительности вызова, длительности неактивных треков, фактической скорости передачи и громкости видео в текущих DTO. Импорт пакетов доступен на Agent.

Порядок после ревью остаётся прежним. №12 OOXML, №13 анимации и синхронизация, №14 интерактивность PPTX, №15 мультимедиа, №16 полная сверка Legacy, №17 удаление старого GUI после приёмки. Работы №12 не начаты.

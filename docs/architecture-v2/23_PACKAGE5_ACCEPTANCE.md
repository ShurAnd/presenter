# 23. Пакет №5 — физическая приёмка

Статус всех пунктов: **PENDING до фактической проверки владельцем**.
Headless probe, `cargo check` и Release build не заменяют физическую приёмку.
Минимальный стенд: Controller + 1 Agent. Расширенный: Controller + несколько
Agent; 24 физических устройства не требуются.

## A. Базовый запуск

- [ ] Controller запускается, окно оператора открывается.
- [ ] Agent запускается в `--mode agent`.
- [ ] Classic запускается через `--mode classic`.
- [ ] Controller подключается к Agent, Agent виден Online.
- [ ] Повторный запуск Controller восстанавливает настройки и список.
- [ ] Reconnect после кратковременного обрыва.
- [ ] Сохранённые настройки/профиль не потеряны после перезапуска.

## B. Материалы

- [ ] Добавление PPTX, PDF, видео и изображения.
- [ ] SHA-256 и подготовка материала.
- [ ] Передача на Agent, отображение прогресса.
- [ ] Cache hit без повторной передачи.
- [ ] Reconnect и повторное открытие материала.
- [ ] Selective Sync.
- [ ] Audio tracks: add/remove/repeat/volume.
- [ ] Сохранение мероприятия и повторное открытие.

## C. PPTX

- [ ] Обычные Next/Previous.
- [ ] 20 быстрых Next.
- [ ] Чередование Next/Previous.
- [ ] Нет самопроизвольного отката оператора.
- [ ] Последовательные анимации.
- [ ] Завершение активной анимации.
- [ ] Переключение между презентациями.
- [ ] Закрытие во время подготовки.
- [ ] Native и Raster.
- [ ] Chairman, CaptureControl.
- [ ] Restore.

## D. Video

- [ ] Start.
- [ ] Pause/Resume.
- [ ] Seek ползунком.
- [ ] Seek стрелками ±10 секунд.
- [ ] Mute/Unmute.
- [ ] Stop.
- [ ] Достижение конца.
- [ ] Смена Video → PPTX → Video.

## E. PDF и Image

- [ ] Быстрая навигация PDF.
- [ ] Открытие/закрытие изображений.
- [ ] Смена PDF/Image/PPTX/Video.
- [ ] Восстановление показа после сбоя.

## F. Preview и Raster

- [ ] Активный материал имеет приоритет.
- [ ] Выбор другой строки во время показа не меняет активный экран.
- [ ] Миниатюры.
- [ ] Фоновая подготовка.
- [ ] Raster export.
- [ ] Native/Raster mixed group.
- [ ] Selective Raster.

## G. Сцены

- [ ] Background.
- [ ] Timer.
- [ ] Clock.
- [ ] BlackScreen в существующем объёме.
- [ ] Timer Start/Pause/Resume/Reset.
- [ ] Изменение длительности без сброса elapsed.
- [ ] PPTX → Timer.
- [ ] PPTX → Clock.
- [ ] Возврат к фону после закрытия материала.
- [ ] Сцены на разных наборах Agent: сцена одного Agent не стирает сцену другого.
- [ ] Reconnect Agent, включая running/paused timer.
- [ ] Локальное закрытие сцены на Agent.
- [ ] Позднее подтверждение Close A не перекрывает Timer/Clock/Background.

## H. Offline

- [ ] Export Native.
- [ ] Export Native + Raster.
- [ ] Отмена Planned/Pending export.
- [ ] Отмена во время Raster подготовки.
- [ ] Import `.presentatorpack`.
- [ ] Использование импортированного кэша.
- [ ] Повторное подключение без повторной передачи готовых файлов.
- [ ] Нормализация destination с `.presentatorpack`.

## I. Vinteo

- [ ] Настройки, сохранение DPAPI.
- [ ] CheckOnce.
- [ ] Connect.
- [ ] Call.
- [ ] HangUp.
- [ ] Disconnect.
- [ ] Повторное подключение.
- [ ] Нет автоматического повторного Call/HangUp после неоднозначного ответа.
- [ ] Завершение Presentator не завершает физический разговор.

## J. Окна и завершение

- [ ] TopMost.
- [ ] Focus.
- [ ] Fullscreen.
- [ ] Несколько мониторов при наличии.
- [ ] Restore All.
- [ ] ForceFinish.
- [ ] Shutdown: отсутствие зависших workers, ShutdownReport без ложного
      подтверждения.
- [ ] Повторный запуск после Shutdown.

## Ожидаемые известные ограничения

- Мультимонитор, DPI 125/150 %, несколько физических Agent и длительная
  нагрузка требуют отдельной приёмки.
- Первоначальный фокус полноэкранного PowerPoint/сцены может требовать
  проверки на конкретном стенде.
- Анимированные GIF/APNG/WebP удалённо показывают первый кадр.
- PDF/Image подтверждаются нарисованной текстурой, без аппаратной гарантии
  отсутствия перекрытий.
- Vinteo физически не проверялся в этом пакете; DPAPI и протокол сохранены.

## Итог

- Architecture separation: PASS (по production routes и probe).
- Build: PASS (Release EXE подготовлен).
- Debug probe: PASS.
- Release probe: результат указан в отчёте пакета.
- Protocol compatibility: PASS по неизменённым форматам/Protocol 4.
- Physical acceptance: **PENDING**.

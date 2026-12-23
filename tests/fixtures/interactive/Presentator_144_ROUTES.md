# №14.4 — карта приёмки и адресных исправлений

Стартовый HEAD: `fb6ec182b6b22406b351db1da769005e6a4de356`.
В каждом блоке фиксировать номер слайда, persistent slide ID, generation,
фактическое состояние Operator, Native и PSE, semantic outcome,
ссылку на trace/screenshot. Использовать текущие EXE и раздельные test profiles.
PASS означает реальный результат, не только ACK. Не повторять весь набор после
каждого исправления: только упавший блок и соседний затронутый smoke.

## R0 — эталон PowerPoint и чистая навигация (P0)

1. Открыть основной PPTX в настольном PowerPoint, F5. Быстро сверить обычный
   Next, слайд 3, автоматический Fade 4, триггеры 5/6/7, embedded 8–11,
   ссылки 12–15. Если новое сочетание отличается от описания, записать реальные
   reference semantics. Не менять production под ошибку fixture.
2. В Presentator открыть slide 1. Next → 2, Previous → 1. Повторить с Native
   Chairman; revoke, Operator Next → 2, Close. Проверить завершение показа.
3. Проверить, что статическое preview и миниатюры соответствуют текущему слайду;
   после Close выбрать и повторно открыть материал. У старых callbacks нет права
   менять новую сессию. При необходимости использовать reference Clean Navigation.

## R1 — анимации и гиперссылка во время эффекта (P0)

1. Новый показ, MENU_ANIM на слайде 1 → 3 (обычный Next дал бы 2).
2. На слайде 3 три объекта изначально скрыты. Три Next с ожиданием эффекта:
   STEP 1, затем STEP 2, затем STEP 3. Слайд остаётся 3. Четвёртый Next → 4.
3. Проверить авто-Fade: сравнить PowerPoint. Во время 4-секундного эффекта
   нажать FADE_EXIT (slide 4 → 15), дождаться истечения эффекта, не должно быть
   возврата/позднего Next. S15_lastslideviewed → 4 (если reference подтверждает
   такой history), затем EXIT → 15 → FINAL_HOME → 1.
4. Отдельно проверить rapid Next/Previous и concurrent Operator/Chairman на
   слайде 3: не терять intents, не дублировать, обнаружить Unknown phase честно.
   Если Native/OOXML дают разные outcomes, диагностировать конкретный timing,
   не применять бесконечные компенсирующие Next/Previous.

## R2 — триггеры, visibility и известное расхождение (P0/P1)

1. MENU_TRIGGER → 5. Target A/B скрыты. TriggerA: A видим, B скрыт.
   TriggerB: оба видимы. Slide=5, главный ClickIndex не меняется. На Native
   использовать только scoped executor и фактическую visual observation; на PSE
   проверять поддерживаемый typed trigger route без выдумывания результата.
2. Повторный вход (закрыть/открыть или абсолютный переход по reference) и повтор
   A/B. Проверить назначение Chairman не отозвано Operator trigger action.
3. Отдельно на slide 5 воспроизвести known main-sequence dummy через Next.
   Сравнить timing и оба semantic outcomes; если расхождение подтверждено,
   исправлять семантику в пределах поддержки или честно фиксировать неизвестную
   фазу. Не использовать dummy для чистой проверки hotkeys.
4. Absolute GoTo 6: TriggerGroup — первый клик Appear A + Fade B, следующий
   ожидаемо Hide A (фактическую семантику сверить с PowerPoint). Проверить
   повторы и отсутствие лишней навигации. Native complex group — отдельный scope.
5. Absolute GoTo 7: на свежем входе клик по OpaqueBlocker не активирует
   CoveredTrigger; клик по месту InitiallyHiddenTrigger до появления не запускает
   HiddenTarget. Обычный Next от клика по неинтерактивной области допустим, если
   так ведёт себя reference. На новом входе явный Next раскрывает правый trigger,
   затем его реальный клик показывает правый target. Не обходить hit-test.
6. Chairman local trigger identification остаётся документированным ограничением
   при отсутствии доказанного маршрута. Не исследовать заново COM Events и не
   угадывать Shape identity. Explicit Next/Previous проверяются независимо.

## R3 — embedded media и lifecycle (P0)

1. MENU_MEDIA → 8. Видео Auto: кадры/таймер меняются, Pause останавливает,
   Resume продолжает. Stop/Restart — проверить отдельно: позиция и state, Restart
   действительно возвращает к началу. Проверить красную/зелёную/синюю фазы
   отдельным прогоном (не ждать EOF перед проверкой перехода).
2. Во время playback на 8 нажать S8_EXIT → 15. До EOF: старые media остановлены;
   нет ghost audio, нет старого callback, нет возврата назад. LastViewed → 8 —
   проверить повторный запуск по reference. Exit → 15 → Home.
3. Absolute GoTo 9. On-click video до клика не играет; реальный клик media shape
   запускает ровно видео, не Next. Pause/Resume/Stop/Restart. Exit → 15; media stop.
4. Absolute GoTo 10 и 11: аналогично Auto/Click audio. Включение подтверждать
   state/position и (когда доступно) ручным слуховым наблюдением. В №14.3 владелец
   слышал звук; это не доказывает каждый Agent. Не требовать WASAPI instrumentation.
5. При активном Native Chairman выполнить media action Operator; роль сохранена.
   Native COM Player.State/position; PSE получает media dispatch только при
   подтверждённой capability. Никакого
   требования одинакового playhead/кадра и drift correction.
6. Во время playing выполнить Close, reopen, смену материала на reference Clean
   Navigation, возврат к основному. Старые media и leases освобождены, нет replay.
7. Перезапуск Agent/late join/RestoreDevice/RestoreAll на активном media: текущий
   материал/абсолютная позиция восстанавливаются, устаревшие Play/Pause/Trigger
   не повторяются, неизвестный playhead не выдумывается.
8. Embedded mute: реализовать адресный group/per-device control, если технически
   поддерживается. Проверить независимость устройств и сохранение звука на других;
   не отключать весь Windows endpoint. Если Native Player API не даёт безопасного
   маршрута, capability/limitation честно, не бесконечно исследовать.

## R4 — hyperlinks, история, скрытая область, security (P0/P1)

1. MENU_LINKS → 12. TEXT_LINK → 13; S13_previousslide → 12; IMAGE_LINK → 1.
2. MENU_LINKS → 12; GroupedLink → 15; S15_lastslideviewed → 12; TransparentLink
   → hidden 14 (если reference допускает); HIDDEN_RETURN → 1.
3. MENU_LINKS → 12; TEXT_LINK → 13; FIRST → 1. Повторить вход 13; LAST → 15.
   NEXT на 13 должен учитывать скрытый 14 согласно фактической семантике PowerPoint.
4. На 15 FINAL_SELF остаётся 15; не должно быть лишнего Next. При необходимости
   проверить HTTPS только в OOXML Controller: явное подтверждение → Cancel;
   не открывать внешнюю ссылку в Native и не отправлять её Agent.
5. Реальная Native Chairman hyperlink: наблюдаемый переход, не replay на origin;
   Operator сохраняет право навигации. Проверить один маршрут, не всю матрицу.

## R5 — Fleet recovery и повторные циклы (P0)

Использовать один current Controller, один Native и один PSE в локальном lab,
где возможно; реальные устройства — отдельный №14.5. На 3/5/8 проверить show on/off,
reconnect и RestoreDevice/All в доступном объёме. Отключённый Agent не должен
получать активные действия. При возврате — текущая абсолютная позиция и честный
Unknown для невосстановимой визуальной фазы. Сверить роль, дедуп, очередь, анти-echo,
отсутствие stale callback, thumbnails/preview и закрытие ресурсов.

Три коротких цикла Close: чистый 1/2 с revoke; интерактивный 5; активное media 8/10.
Если прежний local_close: queued воспроизводится — исправить причину, а не timeout.
Если не воспроизводится — указать число циклов и сохранить исходный debt.
Два известных short standalone video FAIL: при наличии возможности адресно
проверить, не переписывать standalone subsystem. Reference MP4/WAV — средства
изоляции media, не замена embedded tests.

## Матрица результатов

| Route | OOXML | Native | Chairman | PSE | Evidence | Причина/фикс |
|---|---|---|---|---|---|---|
| R0 clean/Close | | | | | | |
| R1 sequence/fade | | | | | | |
| R2 trigger A/B | | | | | | |
| R2 complex/visibility | | | | | | |
| R3 embedded video/audio | | | | | | |
| R3 Stop/Restart/mute | | | | | | |
| R4 links/regions/history | | | | | | |
| R5 lifecycle/recovery | | | | | | |

Статусы: PASS / FAIL / LIMITED / UNSUPPORTED / PENDING / N/A. Не объединять
проверку capability и наличие физического аудиовыхода. Не маскировать FAIL.

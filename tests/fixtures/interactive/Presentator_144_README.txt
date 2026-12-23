PRESENTATOR / PACKAGE 14.4 — INTEGRATED TEST KIT
================================================
Цель: совместная приёмка функций №14.0–14.3, воспроизведение и адресное
исправление ошибок, без создания новых fixtures и без перебора координат.

ВНИМАНИЕ: основной PPTX проверен структурно и статически отрисован. Реальный
показ Microsoft PowerPoint и Presentator на Windows необходимо проверить первым.
Особенно сверить авто-Fade на слайде 4, скрытый слайд 14, историю, группы и
прозрачные области. Не считать статическую отрисовку подтверждением timing.

ФАЙЛЫ
Presentator_144_Integrated_Test.pptx — основной материал, 15 слайдов.
Presentator_144_coordinates.json — 42 записи: объекты, точные bounds, центры,
Shape.Id, persistent slide id, отношения hyperlinks/media, ожидаемые результаты.
Presentator_144_ROUTES.md — маршруты тестирования и критерии PASS/FAIL.
Presentator_144_PROMPT.txt — готовое задание Kimi на №14.4.
Presentator_144_preview.png — статическая обзорная отрисовка всех 15 слайдов
(на копии для отрисовки временно снят флаг hidden, а не в основном PPTX).
reference/Presentator_143_Clean_Navigation_Test.pptx — дополнительный материал
для смены презентации и изоляции Close, если основной fixture вызывает вопрос.
reference/video_test.mp4, audio_test.wav — оригинальные тестовые медиа.
tools/ — воспроизводимый генератор (Python, python-pptx, lxml) и его входы;
входные PPTX в tools/source — источники XML, НЕ новые тестовые материалы.
SHA256SUMS.txt — контрольные суммы всех файлов комплекта, кроме самого списка.

РАЗМЕЩЕНИЕ
C:\rust\presenter-v3\review_packages\package144_input\
Оригинал PPTX и JSON не менять. Если выявлена ошибка fixture — создать копию
с новым именем, обновить её SHA/карту координат и описать причину.

ГЕОМЕТРИЯ
720 x 405 pt (9144000 x 5143500 EMU), 16:9. Координаты Full HD только для
полного слайда 1920x1080 с origin (0,0). В общем случае:
    x = slide_left + normalized_x * full_rendered_slide_width
    y = slide_top  + normalized_y * full_rendered_slide_height
Не брать размеры обрезанной видимой части. Проверять актуальный slide/epoch,
фактический DOM rect, client/screen transform, DPI, HWND/PID/foreground.
Если DOM rect уже описывает реальный интерактивный объект, использовать его.
Не брать первую старую запись из журнала. Не кликать по target samples:
они предназначены для наблюдения пикселей. Для текстовой ссылки кликать по
буквам, для скрытого/перекрытого объекта — только в negative test.

СЛАЙДЫ
1 Menu: 4 абсолютных ссылки; обычный Next = слайд 2, без анимаций.
2 Clean: статический баннер и таблица, Next/Previous, recovery.
3 Sequential: 3 настоящих Appear, затем Next на слайд 4.
4 Automatic Fade: настоящий Fade, адаптирован к автостарту; ссылка на 15.
5 Independent triggers: два независимых Appear, сохранён main-sequence dummy.
6 Group trigger: Appear + Fade, повторный клик Hide (проверить Native reference).
7 Visibility: перекрытый и первоначально скрытый триггеры.
8 Video Auto / 9 Video Click / 10 Audio Auto / 11 Audio Click:
   embedded MP4 H.264/AAC и WAV PCM, 12 секунд, media Shape.Id=6 на всех четырёх.
   EXIT TO 15 — настоящая ссылка, позволяет уйти во время playback, не через Next.
12 Text + Image + Transparent + Group hyperlinks.
13 Relative actions Previous / Next / First / Last.
14 Hidden: скрыт в линейном показе; доступность direct link проверить в PowerPoint.
15 History / Return / Same slide / Optional HTTPS confirmation.

Источники timing: реальные COM-generated shared-chairman-animations (№13.4.1),
hyperlinks-animation (№14.1), Trigger Test Kit (FIX14.2.1), triggers-repeat и
triggers-visibility (№14.2), Embedded Media Test Kit (№14.3). Сохранены 8
деревьев timing без изменения семантики XML, а slide 4 адаптирован под auto Fade.
Все размеры объектов проверены. Media payload SHA-256 совпадают с №14.3.
Persistent slide IDs для media сохранены; остальные уникальны в текущем deck.

ВАЖНО
Слайд 5 содержит прежний прозрачный dummy — диагностический случай рассогласования
main sequence. Для обычной проверки Chairman использовать слайды 1/2 или
reference Clean Navigation. Native complex triggers и typed Chairman trigger/media
input могут быть Unsupported — не подменять поддержку фиктивными PASS.
PSE проверяется по фактическим capability; не выдавать Unsupported за PASS.
Владелец слышал звук при №14.3; подтверждение конкретных выходов устройств
в №14.4/14.5 выполнять отдельно. Не строить новый WASAPI subsystem ради теста.

//! Интерфейс главного окна: панели, вкладки, список презентаций, окна, справка, клавиши и общие кнопки.

use super::*;

/// Карточка раздела: поверхность, рамка и мягкая тень.
pub(crate) fn ui_card() -> egui::Frame {
    egui::Frame::new()
        .fill(ui_surface())
        .stroke(egui::Stroke::new(1.0_f32, ui_line()))
        .corner_radius(8.0)
        .inner_margin(10.0)
}


/// Значок раздела в левом меню.
#[derive(Clone, Copy)]
pub(crate) enum NavIcon {
    List,
    Play,
    /// ВКС: видеокамера.
    Vks,
    Devices,
    Sliders,
}

/// Логотип: синяя плитка с экраном и кнопкой «плей».
fn brand_mark(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 9.0, ui_accent());
    let c = rect.center();
    let outer = egui::Rect::from_center_size(c + egui::vec2(0.0, -2.0), egui::vec2(20.0, 14.0));
    p.rect_filled(outer, 2.0, Color32::WHITE);
    let inner = outer.shrink(2.0);
    p.rect_filled(inner, 1.0, ui_accent());
    p.add(egui::Shape::convex_polygon(
        vec![
            inner.center() + egui::vec2(-3.0, -4.0),
            inner.center() + egui::vec2(-3.0, 4.0),
            inner.center() + egui::vec2(4.0, 0.0),
        ],
        Color32::WHITE,
        egui::Stroke::NONE,
    ));
    p.line_segment([c + egui::vec2(0.0, 5.0), c + egui::vec2(0.0, 9.0)], egui::Stroke::new(2.0_f32, Color32::WHITE));
    p.line_segment([c + egui::vec2(-6.0, 10.0), c + egui::vec2(6.0, 10.0)], egui::Stroke::new(2.0_f32, Color32::WHITE));
}

/// Простые векторные значки: в шрифте egui нет подходящих символов.
fn nav_icon(p: &egui::Painter, r: egui::Rect, kind: NavIcon, color: Color32) {
    match kind {
        NavIcon::List => {
            for (i, w) in [0.78_f32, 0.56, 0.68].iter().enumerate() {
                let y = r.top() + 5.0 + i as f32 * 5.5;
                p.circle_filled(egui::pos2(r.left() + 1.5, y), 1.3, color);
                p.line_segment(
                    [egui::pos2(r.left() + 5.0, y), egui::pos2(r.left() + 5.0 + w * (r.width() - 7.0), y)],
                    egui::Stroke::new(1.7_f32, color),
                );
            }
        }
        NavIcon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    r.left_center() + egui::vec2(5.0, -7.0),
                    r.left_center() + egui::vec2(5.0, 7.0),
                    r.right_center() + egui::vec2(-3.0, 0.0),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        // Видеокамера: корпус, объектив и «луч» съёмки.
        NavIcon::Vks => {
            let body = egui::Rect::from_min_max(r.left_top() + egui::vec2(0.0, 4.0), r.left_top() + egui::vec2(12.0, 16.0));
            p.rect_filled(body, 3.0, color);
            p.circle_filled(body.center(), 2.8, ui_surface());
            p.add(egui::Shape::convex_polygon(
                vec![
                    body.right_center() + egui::vec2(0.0, -4.0),
                    body.right_center() + egui::vec2(0.0, 4.0),
                    r.right_center() + egui::vec2(-3.0, 0.0),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        NavIcon::Devices => {
            let screen = r.shrink2(egui::vec2(1.0, 4.0));
            p.rect_stroke(screen, 2.0, egui::Stroke::new(1.7_f32, color), egui::StrokeKind::Inside);
            p.line_segment([r.center_bottom() - egui::vec2(4.0, 1.0), r.center_bottom() + egui::vec2(4.0, -1.0)], egui::Stroke::new(1.7_f32, color));
        }
        NavIcon::Sliders => {
            for (i, x) in [0.28_f32, 0.6, 0.82].iter().enumerate() {
                let y = r.top() + 4.0 + i as f32 * 5.5;
                p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], egui::Stroke::new(1.5_f32, color));
                p.circle_filled(egui::pos2(r.left() + x * r.width(), y), 2.2, color);
            }
        }
    }
}

/// Пункт левого меню.
fn nav_item(ui: &mut egui::Ui, label: &str, icon: NavIcon, on: bool, compact: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), egui::Sense::click());
    let bg = if on {
        ui_selected()
    } else if resp.hovered() {
        ui_surface_alt()
    } else {
        Color32::TRANSPARENT
    };
    let p = ui.painter();
    p.rect_filled(rect, 9.0, bg);
    if on {
        p.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + egui::vec2(0.0, 9.0), egui::vec2(3.0, rect.height() - 18.0)),
            1.5,
            ui_accent(),
        );
    }
    let icon_rect = egui::Rect::from_center_size(if compact { rect.center() } else { rect.left_center() + egui::vec2(20.0, 0.0) }, egui::vec2(20.0, 20.0));
    nav_icon(p, icon_rect, icon, if on { ui_ink() } else { ui_muted() });
    if compact { return resp.on_hover_text(label); }
    p.text(
        rect.left_center() + egui::vec2(46.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        ui_ink(),
    );
    resp
}

/// Кнопка-переключатель «клавиатура»: значок рисуем сами, цвет показывает состояние.
fn keyboard_button(ui: &mut egui::Ui, on: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(42.0, 32.0), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, if on { GREEN } else { ui_surface_alt() });
    if resp.hovered() {
        p.rect_stroke(
            rect,
            8.0,
            egui::Stroke::new(1.5_f32, if on { Color32::WHITE } else { ui_accent() }),
            egui::StrokeKind::Inside,
        );
    }
    let body = egui::Rect::from_center_size(rect.center(), egui::vec2(26.0, 17.0));
    p.rect_filled(body, 3.0, if on { Color32::WHITE } else { ui_surface() });
    let key = if on { GREEN } else { ui_muted() };
    for row in 0..2 {
        for col in 0..5 {
            let x = body.left() + 3.0 + col as f32 * 4.4;
            let y = body.top() + 3.0 + row as f32 * 4.0;
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(2.8, 2.4)), 0.6, key);
        }
    }
    // Пробел — длинная клавиша внизу.
    p.rect_filled(
        egui::Rect::from_min_size(body.left_top() + egui::vec2(5.0, 11.8), egui::vec2(16.0, 2.4)),
        0.6,
        key,
    );
    resp.on_hover_text(tip)
}

/// Единый стиль интерфейса (оставлено для тестов и совместимости).
#[cfg(test)]
pub(crate) fn configure_operator_style(ctx: &egui::Context) {
    crate::theme::configure(ctx, false);
}

/// Справка: разделы и строки «что — как».
pub(crate) const HELP: &[(&str, &[(&str, &str)])] = &[
    ("С чего начать", &[
        ("Controller", "Основной компьютер: добавьте файлы, выберите монитор показа и запускайте презентации локально. Управляемые экраны подключаются как Agent."),
        ("Agent", "Компьютер показа или планшет: запустите Presentator Agent и подключите его к Controller по файлу .fleet на вкладке «Агенты»."),
        ("Добавить файлы", "Кнопка «Добавить» или перетащить файлы в окно. PDF, PowerPoint (pptx, ppt, ppsx, pps), картинки (png, jpg, bmp, gif, webp — открываются как презентация из одного слайда, анимированная GIF движется), видео (mp4, mov, mkv, webm, avi, wmv и др.)."),
        ("Открыть", "Двойной щелчок по файлу, кнопка «Показать» или Enter по выбранному. Shift+1…9 — файл с этим номером в списке."),
        ("Порядок", "«Вверх» / «Вниз» двигают выбранный файл, «Удалить» убирает его, «Очистить» — весь список. Список сохраняется и после перезапуска."),
    ]),
    ("Клавиши показа", &[
        ("Стрелки вправо и вниз, PageDown", "Вперёд (кликер). В PowerPoint — следующий шаг анимации."),
        ("Стрелки влево и вверх, PageUp, Backspace", "Назад."),
        ("Пробел", "Следующий шаг; у видео — старт и пауза; на экране таймера — старт и пауза таймера."),
        ("Home / End", "Первый / последний слайд. У видео Home — в начало, стрелки — перемотка на 10 с."),
        ("Цифры, затем Enter", "Перейти к слайду с этим номером (номер виден внизу окна, на экране показа — нет). Или поле «Слайд №» и «Перейти»."),
        ("Shift+0", "Закрыть показ."),
        ("Показать курсор", "Галочка внизу, рядом со «Справкой»: курсор мыши на экране показа виден, пока мышь двигают, и сам прячется через 3 с. В PowerPoint так можно щёлкнуть по видео в слайде. Работает и у клиента; после перезапуска — снова выключено."),
        ("Увеличение слайда", "Справа от превью: «+» / «-» — крупнее и мельче (до 400 %), стрелки — сдвинуть увеличенный слайд, кнопка в центре — снова весь слайд. На миниатюре «Сейчас» оранжевой рамкой — то, что видно на экране. С клавиатуры: «+» / «-», Ctrl+стрелки. Перелистнули — слайд снова целиком. PDF, картинки и PowerPoint; у PowerPoint увеличенный слайд — неподвижная картинка (анимация и видео в слайде не идут), первое увеличение слайда — через долю секунды."),
        ("Двойной Esc", "На экране показа: закрыть показ. На часах или таймере — вернуть фон. На фоне — убрать сцену. Одиночный Esc ничего не делает."),
        ("Кнопка с клавиатурой", "Зелёная — клавиши в окне программы управляют показом. Серая — не управляют (на самом экране показа клавиши работают всегда)."),
    ]),
    ("Экран Controller: фон, часы, таймер", &[
        ("Фон", "Закрыть показ и оставить на экране показа фоновую картинку."),
        ("Часы", "Крупные часы с датой на экране показа. Открытие презентации возвращает фон."),
        ("Таймер", "Таймер на экране показа; внизу окна появляется строка управления."),
        ("Режим", "«Обратный отсчёт» или «Секундомер». Смена режима сбрасывает таймер."),
        ("мин : сек", "Длительность отсчёта: впишите минуты и секунды и нажмите Enter или Tab. «-» / «+» — на минуту меньше или больше, «+» работает и на идущем отсчёте."),
        ("Старт / Пауза, Сброс", "Запустить, остановить, вернуть на начало. Пробел — то же, что «Старт / Пауза»."),
        ("Цвета", "Последняя минута — жёлтым. Время вышло — «00:00», затем перерасход красным: «+00:12»."),
    ]),
    ("Превью слайдов", &[
        ("Предыдущий / Сейчас / Далее", "Над кнопками — предыдущий, текущий (в зелёной рамке) и следующий слайд открытой презентации. И на сервере, и у клиента."),
        ("PowerPoint", "Картинки слайдов делает PowerPoint во время показа, первые — через долю секунды после открытия. При следующем показе того же файла они уже готовы."),
        ("Видео", "Для видео превью нет."),
    ]),
    ("Плеер: музыка и фанфары", &[
        ("Вкладка «Плеер»", "Свой список музыки, отдельно от презентаций. Звук идёт из компьютера показа (сервера). Музыка играет и во время показа."),
        ("Добавить", "«Добавить» или перетащить файлы в окно: mp3, wav, flac, ogg, m4a, aac, wma и др. Музыка сама попадает в плеер."),
        ("Играть", "Двойной щелчок по треку или «Старт». «Пауза» / «Продолжить», «Пред.» / «След.», перемотка — полосой позиции."),
        ("Один трек / По списку", "«Один трек» — сыграть и остановиться. «По списку» — после трека следующий, после последнего — снова первый."),
        ("Повтор", "Кнопка рядом со «Стоп»: синяя — текущий трек играет по кругу, в любом режиме."),
        ("Вставкой", "Для фанфар: выбранный трек играет один раз, музыка на это время встаёт на паузу и потом продолжается с того же места. Пока вставка звучит, кнопка называется «Стоп вставки» — оборвать вставку и вернуть музыку."),
        ("Стоп", "Звук плавно затихает за 2 секунды. Нажать ещё раз — остановить сразу. Красная кнопка справа от вкладок — то же с любой вкладки."),
        ("Громкость", "Ползунок справа вверху; запоминается на сервере."),
    ]),
    ("PowerPoint и видео", &[
        ("PowerPoint", "Показывает сам PowerPoint, с анимацией и переходами. Пока он запускается, на экране показа фон. На последнем шаге «Вперёд» показ не закрывает."),
        ("Видео внутри слайда", "Если на слайде есть видео или звук, над превью появляется список «Видео на слайде»: у каждого свой номер, состояние, время и кнопки «Старт» / «Пауза» и «Стоп» — так запускается и видео, которое в PowerPoint включается щелчком мыши. На миниатюре «Сейчас» каждое видео обведено рамкой с тем же номером (зелёная — играет): видно, какое где; щелчок по рамке — старт или пауза. Играет несколько — «Стоп всех». Работает и у клиента."),
        ("Видео", "Готовится за фоном: «готово к запуску». «Старт» или пробел — сразу на экран показа. Доиграло — снова фон, а видео остаётся готовым: пробел — показать ещё раз с начала, без загрузки. Убрать видео — «Закрыть показ»."),
        ("Повтор видео", "Значок круговой стрелки справа в строке видео: синий — видео идёт по кругу, после конца сразу начинается заново (фон не появляется). По умолчанию выключен; переключать можно и во время показа. Запоминается в списке сервера."),
        ("Закрыть показ", "Кнопка «Закрыть показ», Shift+0 или двойной Esc на экране показа. На экране показа остаётся фон."),
    ]),
    ("Fleet и Agent", &[
        ("Вкладка «Агенты»", "Запуск Fleet-сервера, файл подключения, зарегистрированные устройства, ручное подтверждение и локальный тестовый стенд. Сервер запускается только вручную."),
        ("Файл .fleet", "Экспортируется на вкладке «Агенты» и импортируется в Presentator Agent. Содержит адрес Controller, сертификат, fingerprint и приглашение."),
        ("Доверие", "После регистрации каждый Agent использует индивидуальный DPAPI-секрет. Повторное подключение не требует файла; удаление требует новой регистрации."),
        ("Удалённый показ", "В рабочем месте на вкладке «Презентации» выберите материал слева и устройства справа, затем «Запустить» в верхней панели. Центральная панель управляет группой; кнопка «Отдельное окно» открывает дополнительный режим для второго монитора."),
    ]),
    ("Настройки Controller", &[
        ("Монитор для показа", "Основной или любой из подключённых мониторов этого компьютера. Отключили выбранный — показ идёт на основном."),
        ("Фон экрана показа", "Правый щелчок по кнопке «Фон»: «Выбрать фон…» — картинка (PNG, JPG, BMP) или анимация (GIF, анимированные WebP и PNG). Новый фон заменяет прежний; «Стандартный фон» — вернуть встроенный."),
        ("Vinteo", "Сетевые настройки ВКС находятся в разделе «Видеоконференцсвязь (Vinteo)» и не связаны с Fleet."),
    ]),
];

/// Цифры, набранные без Shift (Shift+цифра открывает презентацию по номеру), и нажат ли Enter.
pub(crate) fn typed_digits(ctx: &egui::Context) -> (String, bool) {
    ctx.input(|i| {
        let digits = if i.modifiers.shift || i.modifiers.ctrl || i.modifiers.alt {
            String::new()
        } else {
            i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).flat_map(str::chars).filter(char::is_ascii_digit).collect()
        };
        (digits, i.key_pressed(egui::Key::Enter))
    })
}

/// Потребляет одно обычное нажатие Left/Right. Возвращает -1/1.
/// Модификаторы, автоповтор и текстовый ввод оставляют клавишу другим обработчикам.
pub(crate) fn consume_presentation_arrow(ctx: &egui::Context) -> Option<i8> {
    if ctx.wants_keyboard_input() || !ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
        return None;
    }
    let direction = ctx.input(|i| {
        if i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift {
            return None;
        }
        i.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key: egui::Key::ArrowLeft,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if *modifiers == egui::Modifiers::NONE => Some(-1),
            egui::Event::Key {
                key: egui::Key::ArrowRight,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if *modifiers == egui::Modifiers::NONE => Some(1),
            _ => None
        })
    });
    if direction.is_some() {
        ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
        });
    }
    direction
}

/// Клавиши управления показом — общие для главного окна и сцены. Esc обрабатывает только сцена (`esc_press`).
pub(crate) fn nav_keys(ctx: &egui::Context, view: &StateMsg, group_active: bool) -> Vec<Cmd> {
    use egui::Key;
    let mut out = Vec::new();
    ctx.input(|i| {
        let active = view.active.is_some() || group_active;
        if active {
            if i.key_pressed(Key::Space) {
                out.push(Cmd::Play);
            }
            if i.modifiers.ctrl {
                // Ctrl+стрелки — сдвиг увеличенного слайда.
                for (k, dx, dy) in [(Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0), (Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1)] {
                    if i.key_pressed(k) {
                        out.push(Cmd::Pan { dx, dy });
                    }
                }
            } else {
                if [Key::ArrowDown, Key::PageDown].iter().any(|k| i.key_pressed(*k)) {
                    out.push(Cmd::Next);
                }
                if [Key::ArrowUp, Key::PageUp, Key::Backspace].iter().any(|k| i.key_pressed(*k)) {
                    out.push(Cmd::Prev);
                }
            }
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                out.push(Cmd::Zoom { step: 1 });
            }
            if i.key_pressed(Key::Minus) {
                out.push(Cmd::Zoom { step: -1 });
            }
            if i.key_pressed(Key::Home) {
                out.push(Cmd::GoTo { page: 0 });
            }
            if i.key_pressed(Key::End) {
                out.push(Cmd::GoTo { page: usize::MAX });
            }
        } else if view.screen == Screen::Timer && i.key_pressed(Key::Space) {
            // На экране таймера пробел запускает и останавливает его.
            out.push(Cmd::TimerRun { run: !view.timer.running });
        }
        // Shift+1…9 — открыть презентацию с этим номером, Shift+0 — закрыть показ.
        if i.modifiers.shift && !i.modifiers.ctrl {
            let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
            for (n, k) in nums.iter().enumerate() {
                if i.key_pressed(*k) {
                    if let Some(it) = view.items.get(n).filter(|it| it.ready) {
                        out.push(Cmd::Open { id: it.id });
                    }
                }
            }
            if i.key_pressed(Key::Num0) && active {
                out.push(Cmd::Close);
            }
        }
    });
    out
}

/// «01:23 / 03:45» (длительность, если известна).
pub(crate) fn audio_time(pos: u32, dur: u32) -> String {
    let t = |s: u32| format!("{:02}:{:02}", s / 60, s % 60);
    if dur > 0 { format!("{} / {}", t(pos), t(dur)) } else { t(pos) }
}

/// Что играет плеер — для строки вкладок (None — тишина).
pub(crate) fn now_playing(a: &AudioInfo) -> Option<(String, Color32)> {
    let name = |id: Option<u64>| id.and_then(|id| a.tracks.iter().find(|t| t.id == id)).map(|t| t.name.clone()).unwrap_or_default();
    if a.insert.is_some() && a.insert_state != AudioState::Stopped {
        return Some((format!("Вставка: {} {}", name(a.insert), audio_time(a.insert_pos, a.insert_dur)), INSERT));
    }
    match a.state {
        AudioState::Playing => Some((format!("Музыка: {} {}", name(a.current), audio_time(a.pos, a.dur)), GREEN)),
        AudioState::Paused => Some((format!("Музыка на паузе: {}", name(a.current)), BLUE)),
        AudioState::Stopping => Some(("Музыка затихает…".into(), GRAY)),
        AudioState::Stopped => None,
    }
}

/// Single-line row text with ellipsis and a strict clipping boundary.
pub(crate) fn row_label(painter: &egui::Painter, rect: egui::Rect, text: &str, size: f32, color: Color32, right: bool) {
    if rect.width() <= 0.0 { return; }
    let mut job = egui::text::LayoutJob::simple(text.into(), egui::FontId::proportional(size), color, rect.width());
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let x = if right { rect.right() - galley.size().x } else { rect.left() };
    let position = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
    painter.with_clip_rect(painter.clip_rect().intersect(rect)).galley(position, galley, color);
}

/// Состояние видео для строки списка и нижней панели.
pub(crate) fn video_label(v: &VideoInfo) -> (String, Color32) {
    let t = |s: u32| format!("{:02}:{:02}", s / 60, s % 60);
    match v.state {
        VideoState::Loading => ("видео загружается…".into(), GRAY),
        VideoState::Armed => ("готово к запуску".into(), GREEN),
        VideoState::Playing => (format!("▶ {} / {}", t(v.pos), t(v.dur)), GREEN),
        VideoState::Paused => (format!("пауза {} / {}", t(v.pos), t(v.dur)), BLUE),
    }
}

#[allow(dead_code)] // Используется старыми сетевыми окнами, скрытыми в новой архитектуре.
pub(crate) fn level_color(level: health::Level) -> Color32 {
    match level {
        health::Level::Ok => GREEN,
        health::Level::Warn => Color32::from_rgb(0xe0, 0x9a, 0x00),
        health::Level::Bad => RED,
    }
}

/// Значок повтора (круговая стрелка) — рисуем сами: символов «🔁 ↻» в шрифте egui нет.
/// Включён — белая стрелка на синем, выключен — серая на светлом.
pub(crate) fn repeat_icon(p: &egui::Painter, r: egui::Rect, on: bool, hovered: bool) {
    let (bg, fg) = match (on, hovered) {
        (true, _) => (BLUE, Color32::WHITE),
        (false, true) => (ui_selected(), ui_ink()),
        (false, false) => (ui_surface_alt(), ui_muted()),
    };
    p.rect_filled(r, 4.0, bg);
    let c = r.center();
    let rad = 6.0;
    let stroke = egui::Stroke::new(1.8_f32, fg);
    // Дуга почти по кругу (разрыв справа сверху) и наконечник стрелки на её конце.
    let (a0, a1) = (-0.35_f32, 4.9_f32);
    let pts: Vec<egui::Pos2> = (0..=24).map(|k| {
        let a = a0 + (a1 - a0) * k as f32 / 24.0;
        c + egui::vec2(a.cos(), -a.sin()) * rad
    }).collect();
    p.add(egui::Shape::line(pts, stroke));
    let end = c + egui::vec2(a1.cos(), -a1.sin()) * rad;
    // Касательная в конце дуги — направление движения стрелки.
    let dir = egui::vec2(-a1.sin(), -a1.cos());
    let side = egui::vec2(-dir.y, dir.x);
    p.add(egui::Shape::convex_polygon(vec![end + dir * 3.5, end - dir * 1.5 + side * 3.5, end - dir * 1.5 - side * 3.5], fg, egui::Stroke::NONE));
}

pub(crate) fn cbutton(text: &str, color: Color32) -> egui::Button<'static> {
    let (fill, ink) = if color == GRAY {
        (ui_surface_alt(), ui_ink())
    } else if color == RED {
        (
            theme::tone(Color32::from_rgb(250, 231, 231),Color32::from_rgb(0x3a, 0x1f, 0x22)),
            theme::tone(Color32::from_rgb(155, 44, 44),Color32::from_rgb(0xff, 0x9a, 0x94)),
        )
    } else if color == INSERT {
        (
            theme::tone(Color32::from_rgb(252, 240, 216),Color32::from_rgb(0x3a, 0x2a, 0x12)),
            theme::tone(Color32::from_rgb(130, 78, 4),Color32::from_rgb(0xff, 0xc4, 0x6b)),
        )
    } else if color == BLUE {
        (ui_accent(), Color32::WHITE)
    } else {
        (color, Color32::WHITE)
    };
    egui::Button::new(RichText::new(text.to_owned()).color(ink)).fill(fill).corner_radius(8.0)
}

pub(crate) fn btn(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    ui.add(cbutton(text, color))
}

pub(crate) fn indicator(ui: &mut egui::Ui, color: Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 6.0, color);
    ui.label(RichText::new(text).size(11.0).color(GRAY));
}

impl App {
    /// Красная полоса под верхней панелью, пока у сервера проблема.
    #[allow(dead_code)] // Старый сетевой баннер: код сохранён, из UI не вызывается.
    pub(crate) fn alarm_bar(&mut self, ctx: &egui::Context) {
        let problems: Vec<String> = if let (false, Some(reason)) = (self.net.connected, &self.net.lost) {
            // Общую причину «соединение потеряно» не повторяем, конкретную (например, «не отвечает») — показываем.
            let mut text = if reason.contains("потеряно") { "связь с сервером потеряна".to_string() } else { format!("связь с сервером потеряна: {reason}") };
            match self.net.reconnect {
                Some((n, _)) => text += &format!(" — переподключаюсь (попытка {} из {RECONNECT_TRIES})", n.max(1)),
                None => text += " — автоматически переподключиться не удалось",
            }
            vec![text]
        } else if self.net.connected {
            let (level, rows) = self.health_rows();
            if level != health::Level::Bad {
                return;
            }
            rows.iter().filter(|r| r.level == health::Level::Bad).map(|r| format!("{}: {}", r.name, r.value)).collect()
        } else {
            return;
        };
        let lost = !self.net.connected;
        let reserve = self.reserve_server();
        let frame = egui::Frame::new().fill(RED).inner_margin(egui::Margin::symmetric(10, 6));
        egui::TopBottomPanel::top("alarm").frame(frame).show(ctx, |ui| {
            // Две строки: полный текст проблемы, под ним кнопки — ничего не перекрывается.
            let text = format!("Проблема на сервере — {}", problems.join("; "));
            ui.label(RichText::new(&text).color(Color32::WHITE).strong());
            ui.horizontal(|ui| {
                if let Some(r) = &reserve {
                    let name = if r.name.trim().is_empty() { r.key() } else { r.name.trim().to_string() };
                    if btn(ui, &format!("Переключиться на резерв «{name}»"), GREEN).on_hover_text(r.label()).clicked() {
                        self.switch_to_reserve();
                    }
                }
                if lost {
                    if self.net.reconnect.is_none() && btn(ui, "Переподключиться", BLUE).clicked() {
                        self.net.lost = None;
                        let ctx = self.ctx.clone();
                        self.toggle_client(&ctx);
                    }
                    if btn(ui, "Скрыть", GRAY).clicked() {
                        self.net.lost = None;
                        self.net.reconnect = None;
                    }
                } else if btn(ui, "Показатели", GRAY).clicked() {
                    self.ui.health_open = true;
                }
            });
        });
    }

    /// Окно с показателями сервера.
    #[allow(dead_code)] // Старое окно диагностики сервера.
    pub(crate) fn health_window(&mut self, ctx: &egui::Context) {
        if !self.ui.health_open {
            return;
        }
        if !(self.net.connected || self.net.server_online) {
            self.ui.health_open = false;
            return;
        }
        if !self.net.connected {
            // Своё окно показателей на сервере обновляем вслед за замерами.
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        let (level, rows) = self.health_rows();
        let reserve = self.reserve_server();
        let mut open = true;
        let mut switch = false;
        let title = if self.net.connected { "Состояние сервера" } else { "Состояние этого сервера" };
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).default_width(520.0).show(ctx, |ui| {
            if rows.is_empty() {
                ui.label(if self.net.connected {
                    "Сервер не присылает показатели — вероятно, на нём старая версия Presentator (до 1.0.4)."
                } else {
                    "Показатели появятся через пару секунд."
                });
                return;
            }
            let summary = match level {
                health::Level::Ok => "Всё в норме",
                health::Level::Warn => "Есть показатели на грани — присмотритесь",
                health::Level::Bad => "Проблема — возможно, пора переключиться на резерв",
            };
            ui.label(RichText::new(summary).strong().size(15.0).color(level_color(level)));
            ui.add_space(6.0);
            egui::Grid::new("health").num_columns(2).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                for r in &rows {
                    ui.label(r.name);
                    ui.label(RichText::new(&r.value).color(if r.level == health::Level::Ok { ui_ink() } else { level_color(r.level) }).strong());
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Обновляется каждые 2 с. Жёлтый — на грани, красный — проблема.").size(11.5).color(GRAY));
            if self.net.connected {
                ui.add_space(4.0);
                match &reserve {
                    Some(r) => {
                        if btn(ui, &format!("Переключиться на резерв «{}»", r.label()), GREEN).clicked() {
                            switch = true;
                        }
                    }
                    None => {
                        ui.label(RichText::new("Резервный сервер не выбран — его можно указать на панели «Сеть».").size(11.5).color(GRAY));
                    }
                }
            }
        });
        self.ui.health_open = open;
        if switch {
            self.switch_to_reserve();
        }
    }

    /// Окно ввода резервного сервера — те же поля, что у основного.
    pub(crate) fn reserve_window(&mut self, ctx: &egui::Context) {
        let Some(mut srv) = self.ui.reserve_form.take() else { return };
        let (mut open, mut save, mut cancel) = (true, false, false);
        let port_ok = srv.port.trim().parse::<u16>().is_ok_and(|p| p > 0);
        let ip_ok = !srv.ip.trim().is_empty();
        let main_key = format!("{}:{}", self.cfg.ip.trim(), self.cfg.port.trim());
        egui::Window::new("Резервный сервер")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Grid::new("reserve_form").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                    ui.label("Название (необязательно):");
                    ui.add(egui::TextEdit::singleline(&mut srv.name).hint_text("Например: Зал 2").desired_width(220.0));
                    ui.end_row();
                    ui.label("IP адрес сервера:");
                    ui.add(egui::TextEdit::singleline(&mut srv.ip).hint_text("Например: 192.168.1.101").desired_width(220.0));
                    ui.end_row();
                    ui.label("Порт:");
                    ui.add(egui::TextEdit::singleline(&mut srv.port).hint_text("14999").desired_width(90.0));
                    ui.end_row();
                    ui.label("Пароль доступа:");
                    ui.add(egui::TextEdit::singleline(&mut srv.password).password(true).desired_width(220.0));
                    ui.end_row();
                });
                if !port_ok && !srv.port.trim().is_empty() {
                    ui.label(RichText::new("Порт — число от 1 до 65535").color(RED));
                }
                if ip_ok && srv.key() == main_key {
                    ui.label(RichText::new("Это адрес основного сервера — резервным должен быть другой компьютер").color(RED));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ok = ip_ok && port_ok;
                    if ui.add_enabled(ok, cbutton("Сохранить", GREEN)).on_hover_text("Запомнить сервер и выбрать его резервным").clicked() {
                        save = true;
                    }
                    if btn(ui, "Отмена", GRAY).clicked() {
                        cancel = true;
                    }
                });
            });
        if save {
            self.save_reserve(srv);
        } else if open && !cancel {
            self.ui.reserve_form = Some(srv);
        }
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            brand_mark(ui);
            ui.strong("Presentator");
            ui.small(env!("CARGO_PKG_VERSION"));
            ui.separator();
            indicator(ui, if self.fleet.controller.handle.is_some() { GREEN } else { GRAY }, &self.fleet.controller.status);
            ui.label(format!("Агенты: {}", self.fleet.registry.online_count()));
            // Переключатель «управление с клавиатуры»: зелёный — клавиши в этом окне управляют показом.
            let tip = if self.cfg.keyboard {
                "Клавиатура включена: стрелки и PageUp/PageDown листают слайды, пробел — следующий шаг или старт/пауза видео, цифры + Enter — переход к слайду. Нажмите, чтобы выключить."
            } else {
                "Клавиатура выключена: клавиши в этом окне показом не управляют. Нажмите, чтобы включить."
            };
            let keyboard = keyboard_button(ui, self.cfg.keyboard, tip);
            if keyboard.clicked() {
                self.cfg.keyboard = !self.cfg.keyboard;
                self.ui.goto_buf.clear();
                self.save_cfg();
                ui.memory_mut(|memory| memory.surrender_focus(keyboard.id));
            }
        });

    }

    /// Статус и команда восстановления фокуса видны оператору для удалённого показа.
    pub(crate) fn ppt_focus_bar(&mut self, ctx: &egui::Context, view: &StateMsg) {
        if view.active.is_none() {
            return;
        }
        // «Всё в порядке» — компактная зелёная строка; Unknown при открытии
        // материала не выдаём за успешную активацию.
        if matches!(view.ppt_focus, PptFocus::Unknown) { return; }
        let (notice, window, can_restore, color) = {
            match &view.ppt_focus {
                PptFocus::Lost { window } => ("Фокус сменился", Some(window.as_str()), true, theme::tone(Color32::from_rgb(250, 231, 231),Color32::from_rgb(0x3a, 0x1f, 0x22))),
                PptFocus::Restoring { window } => ("Возвращаем фокус…", Some(window.as_str()), false, theme::tone(Color32::from_rgb(252, 240, 216),Color32::from_rgb(0x3a, 0x2e, 0x14))),
                PptFocus::RestoreFailed { window } => ("Фокус не восстановлен", Some(window.as_str()), true, theme::tone(Color32::from_rgb(250, 231, 231),Color32::from_rgb(0x3a, 0x1f, 0x22))),
                PptFocus::Ok => ("С фокусом всё в порядке", None, false, theme::tone(Color32::from_rgb(225, 242, 231),Color32::from_rgb(0x17, 0x30, 0x1c))),
                PptFocus::Unknown => ("Фокус пока не определён", None, false, ui_surface_alt()),
            }
        };
        egui::TopBottomPanel::top("ppt_focus_status")
            .exact_height(30.0)
            .frame(egui::Frame::new().fill(color).inner_margin(egui::Margin::symmetric(8, 2)))
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center)
                    .with_main_align(egui::Align::Center), |ui| {
                    let response = ui.label(notice);
                    response.on_hover_text(window.map_or_else(
                        || "Состояние фокуса на презентационном компьютере".to_owned(),
                        |title| format!("Активное окно на презентационном компьютере: {title}")));
                    if can_restore || matches!(view.ppt_focus, PptFocus::Restoring { .. }) {
                        if ui.add_enabled(can_restore, cbutton("Фокус", BLUE)).clicked() {
                            self.act(Cmd::RestoreFocus);
                        }
                    }
                });
            });
    }

    pub(crate) fn bottom_bar(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let active = view.active.is_some() || self.show_control.active().is_some();
        let local_image = view.active.and_then(|id| view.items.iter().find(|item| item.id == id)).is_some_and(|item| item.kind == KIND_IMAGE);
        let single_image = self.show_control.active().map_or_else(
            || local_image,
            |group| group.kind == Some(material::MaterialKind::Image),
        );
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Экран").color(ui_muted()));
            for (screen, _command, label, tip) in [
                (Screen::Background, Cmd::Background, "Фон", "Закрыть показ и вывести фон. Правый щелчок — выбрать картинку или анимацию фона"),
                (Screen::Clock, Cmd::Clock, "Часы", "Закрыть показ и вывести часы на весь экран"),
                (Screen::Timer, Cmd::Timer, "Таймер", "Закрыть показ и вывести таймер; управление — в нижней панели"),
            ] {
                let scene_kind = match screen {
                    Screen::Background => fleet::protocol::SceneKind::Background,
                    Screen::Clock => fleet::protocol::SceneKind::Clock,
                    Screen::Timer => fleet::protocol::SceneKind::Timer,
                };
                let selected = self
                    .remote_scene_kind()
                    .map_or(!active && view.screen == screen, |kind| kind == scene_kind);
                let response = btn(ui, label, if selected { BLUE } else { GRAY })
                    .on_hover_text(tip);
                if response.clicked() {
                    match screen {
                        Screen::Background => self.scene_background(),
                        Screen::Clock => self.scene_clock(),
                        Screen::Timer => self.scene_timer(),
                    }
                }
                if screen == Screen::Background {
                    response.context_menu(|ui| self.background_menu(ui, &view.background));
                }
            }
            if active && view.video.is_none() && !single_image && (self.ui.tab != Tab::List || self.show_control.active().is_none()) {
                ui.horizontal(|ui| {
                    ui.label("Слайд №");
                    let field = ui.add(egui::TextEdit::singleline(&mut self.ui.goto_field).hint_text("№").desired_width(44.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    self.ui.goto_field.retain(|c| c.is_ascii_digit());
                    if btn(ui, "Перейти", BLUE).clicked() || enter {
                        let number = std::mem::take(&mut self.ui.goto_field);
                        self.goto_number(&number, view);
                    }
                });
            }
            let mut cursor = view.cursor;
            if ui.checkbox(&mut cursor, "Показать курсор")
                .on_hover_text("Показывать курсор при движении мыши на экране показа")
                .changed() {
                self.act(Cmd::Cursor { on: cursor });
            }
            if btn(ui, "Окно оператора", GRAY).clicked() { self.operator_open(); }
            if btn(ui, "Справка", GRAY).clicked() { self.ui.help_open = !self.ui.help_open; }
        });
        if self.remote_scene_kind() == Some(fleet::protocol::SceneKind::Timer)
            || (!active && view.screen == Screen::Timer)
        {
            self.timer_bar(ui, view);
        }
        if self.ui.tab != Tab::List && view.video.is_none() && !self.operator.local_controls_open {
            if ui.button("Управление показом").clicked() { self.operator.local_controls_open = true; }
            if !self.ui.status.is_empty() {
                ui.add(egui::Label::new(&self.ui.status).truncate()).on_hover_text(&self.ui.status);
            }
            return;
        }
        let group = self.show_control.active().map(|active| {
            (active.material.name.clone(), active.kind, active.target_slide, active.total_slides, active.closing)
        });
        let group_active = group.is_some();

        let local_independent = group_active
            && self.session.show.is_some()
            && !self.fleet_group_takes_input();
        if group_active && self.ui.tab == Tab::List {
            let (name, kind, target, total, closing) = group.as_ref().unwrap();
            let summary = if *kind == Some(material::MaterialKind::Image) {
                format!("{} «{name}» · изображение", if *closing { "Закрытие группы" } else { "Группа" })
            } else if *kind == Some(material::MaterialKind::Video) {
                format!("{} «{name}» · видео", if *closing { "Закрытие группы" } else { "Группа" })
            } else {
                format!(
                    "{} «{name}» · {} {target} / {}",
                    if *closing { "Закрытие группы" } else { "Группа" },
                    if *kind == Some(material::MaterialKind::Pdf) { "страница" } else { "слайд" },
                    total.map_or_else(|| "?".into(), |total| total.to_string())
                )
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(summary).color(ui_ink()));
                if local_independent {
                    ui.separator();
                    ui.label(RichText::new("Независимый локальный показ").size(11.0).color(ui_muted()));
                    if ui.add(cbutton("Закрыть локальный", RED)).clicked() {
                        self.act(Cmd::Close);
                    }
                }
            });
            if !self.ui.status.is_empty() {
                ui.add(egui::Label::new(RichText::new(&self.ui.status).size(11.0).color(ui_muted())).truncate())
                    .on_hover_text(&self.ui.status);
            }
            return;
        }
        if self.ui.tab == Tab::List && view.video.is_none() && !self.operator.local_controls_open {
            let active = view.active.is_some();
            let selected = self.ui.selected.and_then(|id| view.items.iter().find(|item| item.id == id)).filter(|item| item.ready);
            ui.horizontal_wrapped(|ui| {
                let summary = view.active.and_then(|id| view.items.iter().find(|item| item.id == id))
                    .map(|item| if item.kind == KIND_IMAGE { item.name.clone() } else {
                        format!("Локальный показ: {} · {} / {}", item.name, view.page + 1, view.pages)
                    }).unwrap_or_else(|| "Показ не запущен".into());
                ui.add(egui::Label::new(RichText::new(summary).color(if active { ui_ink() } else { ui_muted() })).truncate());
                if selected.is_some() && ui.add(cbutton("Показать локально", BLUE)).clicked() {
                    let id = selected.unwrap().id;
                    self.launch_material_from_list(id);
                }
                if active {
                    if ui.add(cbutton("Закрыть локальный", RED)).clicked() {
                        self.act(Cmd::Close);
                    }
                }
                if ui.add(cbutton("Дополнительно", GRAY)).clicked() {
                    self.operator.local_controls_open = true;
                }
            });
            if !self.ui.status.is_empty() {
                ui.add(egui::Label::new(RichText::new(&self.ui.status).size(11.0).color(ui_muted())).truncate())
                    .on_hover_text(&self.ui.status);
            }
            return;
        }
        if self.operator.local_controls_open && ui.add(cbutton("Скрыть дополнительные действия", GRAY)).clicked() {
            self.operator.local_controls_open = false;
        }
        let active = view.active.is_some() || group_active;
        // Статус — отдельная строка на всю ширину: не наезжает на кнопки обратным ростом.
        let (summary, color) = if let Some((name, kind, target, total, closing)) = group {
            let pdf = kind == Some(material::MaterialKind::Pdf);
            let image = kind == Some(material::MaterialKind::Image);
            if image {
                let prefix = if closing { format!("Закрытие группы «{name}»") } else { format!("Группа «{name}»") };
                (format!("{prefix} · изображение"), ui_ink())
            } else if !self.ui.goto_buf.is_empty() {
                (format!("К {} {} — Enter", if pdf { "странице" } else { "слайду" }, self.ui.goto_buf), GREEN)
            } else {
                let total = total.map(|total| total.to_string()).unwrap_or_else(|| "?".into());
                let prefix = if closing { format!("Закрытие группы «{name}»") } else { format!("Группа «{name}»") };
                (format!("{prefix} · {} {target} / {total}", if pdf { "Страница" } else { "Слайд" }), ui_ink())
            }
        } else if let Some(video) = &view.video {
            let (text, color) = video_label(video);
            (format!("Видео · {text}"), color)
        } else if view.active.and_then(|id| view.items.iter().find(|item| item.id == id))
            .is_some_and(|item| item.kind == KIND_IMAGE) {
            ("Изображение на экране".into(), GREEN)
        } else if active {
            if !self.ui.goto_buf.is_empty() {
                (format!("К слайду {} — Enter", self.ui.goto_buf), GREEN)
            } else {
                let zoom = if view.zoom > 1.0 { format!(" · {:.0} %", view.zoom * 100.0) } else { String::new() };
                (format!("Слайд {} из {}{zoom}", view.page + 1, view.pages), ui_ink())
            }
        } else {
            ("Показ не запущен".into(), GRAY)
        };
        ui.add(egui::Label::new(RichText::new(&summary).color(color)).truncate())
            .on_hover_text(format!("{summary}\nПробел — старт или пауза видео; стрелки — управление показом."));
        if let Some(video) = &view.video {
            if video.dur > 0 && matches!(video.state, VideoState::Playing | VideoState::Paused) {
                ui.add(egui::ProgressBar::new((video.pos as f32 / video.dur as f32).clamp(0.0, 1.0))
                    .desired_height(4.0).fill(ui_accent()));
            }
        }
        ui.horizontal_wrapped(|ui| {
            let chairman_active = matches!(
                self.show_control.control_source(),
                crate::show_coordinator::ControlSource::Chairman(_)
            );
            if !single_image && ui.add_enabled(active, cbutton("◀ Назад", GRAY)).clicked() {
                self.act(Cmd::Prev);
            }
            if !single_image && ui.add_enabled(active, cbutton("Вперёд ▶", GRAY)).clicked() {
                self.act(Cmd::Next);
            }
            if local_independent {
                ui.separator();
                ui.label(RichText::new("Группа").color(ui_muted()));
                if ui.add_enabled(group_active && !chairman_active, cbutton("◀", GRAY)).on_hover_text("Предыдущий слайд группы").clicked() {
                    self.show_prev();
                }
                if ui.add_enabled(group_active && !chairman_active, cbutton("▶", GRAY)).on_hover_text("Следующий слайд группы").clicked() {
                    self.show_next();
                }
                let corrections = self.show_control.sync_correction_count();
                let sync_label = if corrections > 0 {
                    format!("Синхр. ({corrections})")
                } else {
                    "Синхр.".into()
                };
                if ui
                    .add_enabled(group_active && corrections > 0, cbutton(&sync_label, BLUE))
                    .on_hover_text(if corrections > 0 {
                        "Синхронизировать только отстающих участников"
                    } else {
                        "Все доступные участники уже на целевой позиции"
                    })
                    .clicked()
                {
                    self.show_synchronize();
                }
            }
            let sel = self.ui.selected.and_then(|id| view.items.iter().find(|i| i.id == id)).filter(|i| i.ready);
            if ui.add_enabled(sel.is_some(), cbutton("▶ Показать", if sel.is_some() { BLUE } else { GRAY })).clicked() {
                let id = sel.unwrap().id;
                self.launch_material_from_list(id);
            }
            if let Some(v) = &view.video {
                let (t, c) = match v.state {
                    VideoState::Loading => ("Подготовка…", GRAY),
                    VideoState::Armed => ("▶ Старт видео", GREEN),
                    VideoState::Playing => ("Пауза видео", BLUE),
                    VideoState::Paused => ("▶ Продолжить видео", GREEN),
                };
                if ui.add_enabled(v.state != VideoState::Loading, cbutton(t, c)).on_hover_text("Пробел").clicked() {
                    self.act(Cmd::Play);
                }
            }
            if ui.add_enabled(active, cbutton("■ Закрыть показ", if active { RED } else { GRAY })).clicked() {
                self.act(Cmd::Close);
            }
            if ui.add_enabled(self.ui.selected.is_some(), cbutton("Удалить", GRAY)).clicked() {
                if let Some(id) = self.ui.selected {
                    let name = view.items.iter().find(|i| i.id == id).map(|i| i.name.clone()).unwrap_or_default();
                    self.ui.confirm = Some((format!("Удалить «{name}» из списка?"), "Удалить", Cmd::Remove { id }));
                }
            }
            let remote_selected = self.ui.selected.and_then(|id| view.items.iter().find(|i| i.id == id)).is_some_and(|i| {
                i.ready && material::MaterialKind::from_name(&i.name).is_some_and(material::MaterialKind::has_remote_runtime)
            });
            if ui.add_enabled(remote_selected, cbutton("Запустить группу", BLUE)).clicked() {
                self.fleet_open_selected_presentation();
            }
            let remote_active = group_active || self.show_control.retired().next().is_some();
            if ui.add_enabled(remote_active, cbutton("Закрыть группу", GRAY)).clicked() {
                self.scene_close();
            }
        });
        if let Some(summary) = self.fleet_presentation_summary() {
            ui.label(RichText::new(summary).size(11.0).color(ui_muted()));
        }
        // Ошибки сервера и прогресс передачи — отдельной строкой, не сжимая кнопки.
        if !self.ui.status.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.ui.status).size(11.5).color(ui_muted())).truncate())
                .on_hover_text(&self.ui.status);
        }

    }

    /// Управление таймером — пока на экране сервера таймер.
    pub(crate) fn timer_bar(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let t = view.timer.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Таймер:").strong());
            if ui.selectable_label(t.countdown, "Обратный отсчёт").clicked() && !t.countdown {
                self.act(Cmd::TimerSet { countdown: true, secs: t.total });
            }
            if ui.selectable_label(!t.countdown, "Секундомер").clicked() && t.countdown {
                self.act(Cmd::TimerSet { countdown: false, secs: t.total });
            }
            if t.countdown {
                ui.add_space(6.0);
                if ui.add_enabled(t.total > 60, egui::Button::new(" - ")).on_hover_text("На минуту меньше").clicked() {
                    self.act(Cmd::TimerSet { countdown: true, secs: t.total - 60 });
                }
                // Поля показывают значение сервера, пока их не редактируют. Длительность задаётся,
                // когда поле теряет фокус (Enter, Tab или щелчок мимо).
                let field = |ui: &mut egui::Ui, text: &mut String, salt: &str, value: String, hint: &str| {
                    let id = ui.make_persistent_id(salt);
                    if !ui.memory(|m| m.has_focus(id)) {
                        *text = value;
                    }
                    let r = ui.add(egui::TextEdit::singleline(text).id(id).desired_width(30.0).horizontal_align(egui::Align::Center)).on_hover_text(hint);
                    text.retain(|c| c.is_ascii_digit());
                    text.truncate(4);
                    r.lost_focus()
                };
                let done_min = field(ui, &mut self.stage.timer_min, "timer_min", (t.total / 60).to_string(), "Минуты");
                ui.label(":");
                let done_sec = field(ui, &mut self.stage.timer_sec, "timer_sec", format!("{:02}", t.total % 60), "Секунды");
                if done_min || done_sec {
                    let m: u32 = self.stage.timer_min.parse().unwrap_or(0);
                    let sec: u32 = self.stage.timer_sec.parse().unwrap_or(0);
                    let secs = m * 60 + sec;
                    if secs >= 1 && secs != t.total {
                        self.act(Cmd::TimerSet { countdown: true, secs });
                    }
                }
                if ui.button(" + ").on_hover_text("На минуту больше (и для идущего отсчёта)").clicked() {
                    self.act(Cmd::TimerSet { countdown: true, secs: t.total + 60 });
                }
                ui.label("мин : сек");
            }
            ui.add_space(6.0);
            let (label, color) = if t.running { ("Пауза", BLUE) } else { ("▶ Старт", GREEN) };
            if btn(ui, label, color).on_hover_text("Пробел").clicked() {
                self.act(Cmd::TimerRun { run: !t.running });
            }
            if btn(ui, "Сброс", GRAY).clicked() {
                self.act(Cmd::TimerReset);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, phase) = screen::timer_text(&t, self.timer_extra());
                let color = if phase == screen::Phase::Normal { ui_ink() } else { screen::phase_color(phase).gamma_multiply(0.85) };
                ui.label(RichText::new(text).strong().size(18.0).color(color));
            });
        });
    }

    /// Сколько мс назад снято состояние таймера: у клиента — с прихода состояния сервера.
    pub(crate) fn timer_extra(&self) -> u64 {
        if self.net.connected { self.stage.remote_at.elapsed().as_millis() as u64 } else { 0 }
    }

    /// Кнопки «Выбрать…» и «Стандартный» (во вкладке «Сеть» и в меню кнопки «Фон»).
    pub(crate) fn background_menu(&mut self, ui: &mut egui::Ui, current: &str) {
        if ui.button("Выбрать фон…").clicked() {
            ui.close_menu();
            self.pick_background();
        }
        if ui.add_enabled(!current.is_empty(), egui::Button::new("Стандартный фон")).clicked() {
            ui.close_menu();
            self.act(Cmd::BackgroundReset);
        }
    }

    /// Окно справки: что где нажимать.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.ui.help_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Справка").open(&mut open).collapsible(false).default_width(600.0).default_height(470.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (n, (title, rows)) in HELP.iter().enumerate() {
                    egui::CollapsingHeader::new(RichText::new(*title).strong().size(14.0)).default_open(n == 0).show(ui, |ui| {
                        egui::Grid::new(("help", n)).num_columns(2).spacing([14.0, 5.0]).striped(true).show(ui, |ui| {
                            for (key, text) in rows.iter() {
                                ui.label(RichText::new(*key).strong());
                                ui.add(egui::Label::new(*text).wrap());
                                ui.end_row();
                            }
                        });
                    });
                }
            });
        });
        self.ui.help_open = open;
    }

    /// Левое меню: разделы окна, что играет плеер и состояние сервера.
    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui, compact: bool) {
        if ui.button(if compact { "»" } else { "« Свернуть" }).on_hover_text("Ширина навигации").clicked() {
            self.ui.nav_compact = Some(!compact);
        }
        ui.separator();
        let items: Vec<(Tab, &str, NavIcon)> = vec![
            (Tab::List, "Презентации", NavIcon::List),
            (Tab::Player, "Плеер", NavIcon::Play),
            (Tab::Vinteo, "ВКС", NavIcon::Vks),
            (Tab::Agents, "Агенты", NavIcon::Devices),
            (Tab::Settings, "Настройки", NavIcon::Sliders),
        ];
        for (tab, label, icon) in items {
            if nav_item(ui, label, icon, self.ui.tab == tab, compact).clicked() && self.ui.tab != tab {
                self.ui.tab = tab;
            }
            ui.add_space(2.0);
        }
    }

    /// Заголовок раздела: место прежних вкладок (сами вкладки — в левом меню).
    pub(crate) fn tab_row(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let (title, subtitle) = match self.ui.tab {
            Tab::List => (
                "Презентации",
                format!("{} · локальный список", view.items.len()),
            ),
            Tab::Player => ("Плеер", format!("{} трек(ов) · локальный звук", view.audio.tracks.len())),
            Tab::Vinteo => ("ВКС", "вызовы абонентов через кодек Vinteo".into()),
            Tab::Agents => ("Агенты", "подключённые экраны показа и диагностика".into()),
            Tab::Settings => ("Настройки", "экран показа, управление и журнал".into()),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(18.0).strong().color(ui_ink()));
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(subtitle).size(11.5).color(ui_muted())).truncate());
            if let Some((text, color)) = now_playing(&view.audio) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(cbutton("■", RED)).on_hover_text("Остановить музыку (плавно)").clicked() {
                        self.act(Cmd::AudioStop);
                    }
                    ui.add(egui::Label::new(RichText::new(text).color(color).strong()).truncate());
                });
            }
        });
        ui.add_space(4.0);
    }

    /// Диалог «Добавить» — общий для верхней панели и пустого списка.
    pub(crate) fn add_dialog(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Презентации, картинки, видео и музыка",
                &[&["pdf", "pptx", "ppt", "ppsx", "pps"][..], &background::EXTS[..], &VIDEO_EXTS[..], &AUDIO_EXTS[..]].concat(),
            )
            .add_filter("Картинки", &background::EXTS)
            .add_filter("Музыка", &AUDIO_EXTS)
            .pick_files()
        {
            self.add_files(files, ctx);
        }
    }

    pub(crate) fn list(&mut self, ui: &mut egui::Ui, view: &StateMsg) {
        let sync_view = self.fleet.controller.sync.as_ref().map(|h| h.snapshot());
        let group = self.show_control.active().map(|active| {
            (
                active.material.sha256.clone(),
                active.kind,
                active.target_slide,
                active.total_slides,
            )
        });
        let group_material_id = self.active_material_item_id();
        egui::Frame::new()
            .fill(ui_surface())
            .stroke(egui::Stroke::new(1.0_f32, ui_line()))
            .corner_radius(8.0)
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if view.items.is_empty() {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.empty_list(ui));
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for it in view.items.iter() {
                        let is_local_active = view.active == Some(it.id);
                        let is_group_active = group_material_id == Some(it.id);
                        let is_active = is_local_active || is_group_active;
                        let is_sel = self.ui.selected == Some(it.id);
                        let readiness = self.operator_material_readiness_with_snapshot(it.id, sync_view.as_ref());
                        let (slot, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
                        let rect = slot.shrink2(egui::vec2(2.0, 2.0));
                        let bg = if is_active {
                            ui_live()
                        } else if is_sel {
                            ui_selected()
                        } else if resp.hovered() {
                            ui_surface_alt()
                        } else {
                            ui_surface()
                        };
                        let p = ui.painter();
                        p.rect_filled(rect, 3.0, bg);
                        if is_active || is_sel {
                            p.rect_filled(
                                egui::Rect::from_min_size(
                                    rect.left_top() + egui::vec2(0.0, 8.0),
                                    egui::vec2(4.0, rect.height() - 16.0),
                                ),
                                2.0,
                                if is_active { GREEN } else { ui_accent() },
                            );
                        }
                        let is_video = it.kind == "ВИДЕО";
                        let y = rect.center().y;
                        let kind = match it.kind.as_str() {
                            "ВИДЕО" => "VID", KIND_IMAGE => "IMG", "PPTX" => "PPT", "PDF" => "PDF", _ => "FILE",
                        };
                        let kind_rect = egui::Rect::from_center_size(egui::pos2(rect.left()+19.0,y),egui::vec2(29.0,20.0));
                        p.rect_filled(kind_rect, 3.0, ui_surface_alt());
                        p.text(kind_rect.center(), egui::Align2::CENTER_CENTER, kind, egui::FontId::proportional(10.0), ui_ink());
                        let menu_rect = egui::Rect::from_center_size(rect.right_center()-egui::vec2(11.0,0.0),egui::vec2(22.0,24.0));
                        dashboard::Lamp::Menu.paint(p, menu_rect.center(), ui_muted());
                        let menu = ui.interact(menu_rect,ui.id().with(("details",it.id)),egui::Sense::click()).on_hover_text("Сведения и действия");
                        if menu.clicked() {
                            self.operator.material_details = if self.operator.material_details == Some(it.id) { None } else { Some(it.id) };
                        }
                        let mut right = menu_rect.left() - if is_video { 25.0 } else { 0.0 };
                        let count = if it.pages > 0 && !is_video && it.kind != KIND_IMAGE {
                            it.pages.to_string()
                        } else if let Some(video) = view.video.as_ref().filter(|video| is_video && is_local_active && video.dur > 0) {
                            format!("{}:{:02}",video.dur/60,video.dur%60)
                        } else { String::new() };
                        if !count.is_empty() {
                            let text = p.text(egui::pos2(right-2.0,y),egui::Align2::RIGHT_CENTER,count,egui::FontId::proportional(11.0),ui_muted());
                            right = text.left()-3.0;
                        }
                        if let Some(pptx_analysis_app::AnalysisStatus::Ready(analysis)) = self.pptx_analysis.status(it.id) {
                            use pptx_analysis::MediaKind;
                            for (lamp,present) in [
                                (dashboard::Lamp::External,!analysis.external_dependencies.is_empty()),
                                (dashboard::Lamp::Video,analysis.media_objects.iter().any(|o| o.embedded && o.kind == MediaKind::Video)),
                                (dashboard::Lamp::Sound,analysis.media_objects.iter().any(|o| o.embedded && o.kind == MediaKind::Audio)),
                                (dashboard::Lamp::Steps,!analysis.animation_slides.is_empty()),
                            ] {
                                if present && right - rect.left() > 116.0 {
                                    right -= 15.0;
                                    lamp.paint(p,egui::pos2(right+7.0,y),ui_accent());
                                }
                            }
                        }
                        let (mut info, mut col) = if !it.status.is_empty() {
                            (it.status.clone(), if it.ready || it.status.starts_with("обработка") { ui_muted() } else { RED })
                        } else if let Some(v) = view.video.as_ref().filter(|_| is_local_active) {
                            let (t, c) = video_label(v);
                            (format!("{} · {t}", it.kind), c)
                        } else if is_group_active {
                            let (_, kind, target, total) = group.as_ref().unwrap();
                            if *kind == Some(material::MaterialKind::Image) {
                                (format!("{} · изображение в группе", it.kind), GREEN)
                            } else {
                                let total = total.map_or_else(|| "?".into(), |total| total.to_string());
                                let word = if *kind == Some(material::MaterialKind::Pdf) { "страница" } else { "слайд" };
                                (format!("{} · группа: {word} {target} / {total}", it.kind), GREEN)
                            }
                        } else if is_local_active {
                            (format!("{} · слайд {}/{}", it.kind, view.page + 1, view.pages), GREEN)
                        } else if it.pages == 0 || it.kind == KIND_IMAGE {
                            (it.kind.clone(), ui_muted())
                        } else {
                            (format!("{} · {} стр.", it.kind, it.pages), ui_muted())
                        };
                        if !it.linked.is_empty() && it.status.is_empty() {
                            info = format!("{info} · видео по ссылке: {}", it.linked.len());
                            col = INSERT;
                        }
                        match sync_view
                            .as_ref()
                            .and_then(|s| s.files.get(&format!("i:{}", it.id)))
                            .filter(|s| s.total > 0 || s.local_error)
                        {
                            Some(st) if st.local_error => {
                                info = format!("{info} · ошибка источника");
                                col = RED;
                            }
                            Some(st) if st.failed > 0 => {
                                info = format!("{info} · ошибка {}/{}", st.ready, st.total);
                                col = RED;
                            }
                            Some(st) if st.active => {
                                info = format!(
                                    "{info} · передача {}% · получено {}/{}",
                                    st.percent, st.known, st.total
                                );
                                col = ui_accent();
                            }
                            Some(st) if st.hashing => info = format!("{info} · подготовка"),
                            Some(st) if st.recheck > 0 => {
                                info = format!(
                                    "{info} · проверка {}/{} · готово {}/{}",
                                    st.recheck, st.total, st.ready, st.total
                                );
                                col = INSERT;
                            }
                            Some(st) => {
                                info = if st.known != st.ready || st.online < st.total {
                                    format!(
                                        "{info} · Fleet получено {}/{} · готово {}/{}",
                                        st.known, st.total, st.ready, st.total
                                    )
                                } else {
                                    format!("{info} · Fleet {}/{}", st.ready, st.total)
                                }
                            }
                            None => {}
                        }
                        if let Some(readiness) = readiness.as_ref().filter(|readiness| readiness.total > 0) {
                            info = format!("{info} · цели {}/{}", readiness.ready, readiness.total);
                            if readiness.ready < readiness.total {
                                info = format!("{info} · пропуск {}", readiness.total - readiness.ready);
                                if col != RED {
                                    col = INSERT;
                                }
                            }
                        }
                        if let Some((analysis, analysis_color, _)) = self.pptx_analysis_indicator(it.id) {
                            info = format!("{info} · {analysis}");
                            if col == ui_muted() {
                                col = analysis_color;
                            }
                        }
                        if let Some(prep) = self.thumbnail_prep_status(it.id) {
                            info = format!("{info} · {}", prep.label());
                            if !prep.complete && col == ui_muted() {
                                col = INSERT;
                            }
                        }
                        let state_label = if is_active && is_sel {
                            "Текущий показ · Выбрано · "
                        } else if is_active {
                            "Текущий показ · "
                        } else if is_sel {
                            "Выбрано · "
                        } else {
                            ""
                        };
                        let lamp = if col == RED { Some(dashboard::Lamp::Error) }
                            else if sync_view.as_ref().and_then(|s| s.files.get(&format!("i:{}",it.id))).is_some_and(|s| s.active || s.hashing) { Some(dashboard::Lamp::Transfer) }
                            else if is_active { Some(dashboard::Lamp::Show) }
                            else { None };
                        if let Some(lamp) = lamp {
                            right -= 16.0;
                            lamp.paint(p,egui::pos2(right+8.0,y),col);
                        }
                        if rect.width() >= 500.0 {
                            let status_rect = egui::Rect::from_min_max(egui::pos2(right-175.0,rect.top()), egui::pos2(right,rect.bottom()));
                            row_label(p,status_rect,&format!("{state_label}{info}"),11.0,col,false);
                            right = status_rect.left()-4.0;
                        }
                        let type_w = if rect.width() >= 320.0 {
                            dashboard::Lamp::File.paint(p,egui::pos2(rect.left()+43.0,y),ui_muted());
                            54.0
                        } else { 37.0 };
                        let title_rect = egui::Rect::from_min_max(rect.left_top()+egui::vec2(type_w,0.0),egui::pos2(right,rect.bottom()));
                        row_label(p,title_rect,&it.name,12.5,ui_ink(),false);
                        if is_video {
                            let r = egui::Rect::from_center_size(menu_rect.left_center() - egui::vec2(12.0, 0.0), egui::vec2(24.0, 22.0));
                            let icon = ui.interact(r, ui.id().with(("repeat", it.id)), egui::Sense::click());
                            repeat_icon(ui.painter(), r, it.repeat, icon.hovered());
                            let tip = if it.repeat {
                                "Повтор включён: видео по окончании начнётся заново. Щёлкните, чтобы выключить"
                            } else {
                                "Повтор выключен: по окончании — фон. Щёлкните, чтобы видео шло по кругу"
                            };
                            if icon.on_hover_text(tip).clicked() {
                                self.act(Cmd::VideoRepeat { id: it.id, on: !it.repeat });
                            }
                        }
                        let mut tooltip = format!("{}\n{state_label}{info}",it.name);
                        if !it.status.is_empty() {
                            tooltip = format!("{tooltip}\n{}", it.status);
                        }
                        if let Some(readiness) = readiness.as_ref().filter(|readiness| !readiness.reasons.is_empty()) {
                            tooltip = format!("{tooltip}\nГотовность на выбранных устройствах:\n{}", readiness.reasons.join("\n"));
                        }
                        if let Some(error) = sync_view
                            .as_ref()
                            .and_then(|s| s.files.get(&format!("i:{}", it.id)))
                            .and_then(|s| s.last_error.clone())
                        {
                            tooltip = format!("{tooltip}\nПередача файла: {error}");
                        }
                        if !it.linked.is_empty() {
                            tooltip = format!("{tooltip}\nВидео по ссылке отсутствуют на сервере и не будут показаны:\n{}", it.linked.join("\n"));
                        }
                        if let Some((_, _, analysis)) = self.pptx_analysis_indicator(it.id) {
                            tooltip = format!("{tooltip}\nАнализ PowerPoint:\n{analysis}");
                        }
                        if let Some(prep) = self.thumbnail_prep_status(it.id) {
                            tooltip = format!(
                                "{tooltip}\nПодготовка миниатюр: {} (готово {}/{})",
                                prep.label(),
                                prep.completed,
                                prep.expected
                            );
                        }
                        if self.operator.material_details == Some(it.id) {
                            ui.push_id(("material-actions",it.id), |ui| {
                                ui.label(tooltip.as_str());
                                if is_video {
                                    if let Some(size) = sync_view.as_ref()
                                        .and_then(|s| s.materials.get(&format!("i:{}", it.id)))
                                        .and_then(|m| m.file.as_ref()).map(|file| file.size) {
                                        ui.label(format!("Размер видео: {:.1} МиБ", size as f64 / 1_048_576.0));
                                    }
                                }
                                self.pptx_analysis_details(ui,it.id);
                                ui.horizontal_wrapped(|ui| {
                                    if ui.add_enabled(it.ready,cbutton("Открыть",BLUE)).clicked() { self.act(Cmd::Open { id: it.id }); }
                                    if ui.button("Вверх").clicked() { self.act(Cmd::Move { id:it.id, up:true }); }
                                    if ui.button("Вниз").clicked() { self.act(Cmd::Move { id:it.id, up:false }); }
                                    if ui.button("Удалить").clicked() {
                                        self.ui.confirm = Some((format!("Удалить «{}» из списка?",it.name),"Удалить",Cmd::Remove { id:it.id }));
                                    }
                                });
                            });
                        }
                        let resp = resp.on_hover_text(tooltip);
                        if resp.clicked() {
                            self.ui.selected = Some(it.id);
                        }
                        if resp.double_clicked() && it.ready {
                            self.launch_material_from_list(it.id);
                        }
                        if resp.clicked() || resp.double_clicked() {
                            // Фокус обычной кнопки/строки не должен блокировать
                            // последующие Left/Right.
                            ui.memory_mut(|memory| memory.surrender_focus(resp.id));
                        }
                    }
                });
            });
    }

    /// Пустой список: подсказка и кнопка добавления по центру.
    fn empty_list(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(20.0));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(92.0, 72.0), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, 16.0, ui_surface_alt());
            let screen = egui::Rect::from_center_size(rect.center() + egui::vec2(0.0, -4.0), egui::vec2(48.0, 32.0));
            p.rect_filled(screen, 7.0, ui_surface());
            for (i, w) in [0.8_f32, 0.55, 0.68].iter().enumerate() {
                let y = screen.top() + 9.0 + i as f32 * 6.0;
                p.line_segment(
                    [
                        egui::pos2(screen.left() + 9.0, y),
                        egui::pos2(screen.left() + 9.0 + w * (screen.width() - 18.0), y),
                    ],
                    egui::Stroke::new(1.6_f32, ui_muted()),
                );
            }
            p.line_segment([rect.center() + egui::vec2(0.0, 12.0), rect.center() + egui::vec2(0.0, 20.0)], egui::Stroke::new(2.5_f32, ui_muted()));
            p.line_segment([rect.center() + egui::vec2(-8.0, 21.0), rect.center() + egui::vec2(8.0, 21.0)], egui::Stroke::new(2.5_f32, ui_muted()));
            ui.add_space(14.0);
            ui.label(RichText::new("Список пуст").size(19.0).strong().color(ui_ink()));
            ui.add_space(4.0);
            let hint = if self.net.connected {
                "Перетащите файлы сюда или нажмите «Добавить» — они уйдут на сервер."
            } else {
                "Перетащите файлы сюда или нажмите «Добавить»: PDF, PowerPoint, видео, изображения и музыка."
            };
            ui.label(RichText::new(hint).size(13.0).color(ui_muted()));
            ui.add_space(14.0);
            if btn(ui, "Добавить файлы", BLUE).clicked() {
                let ctx = ui.ctx().clone();
                self.add_dialog(&ctx);
            }
        });
    }

    /// Общая обработка Left/Right для всех окон: одна клавиша — одна команда.
    /// Текстовый ввод, модификаторы и автоповтор не перехватываются.
    pub(crate) fn handle_presentation_arrows(&mut self, ctx: &egui::Context) -> bool {
        if self.show_control.active().is_none()
            && self.session.show.is_none()
            && !self.operator_runtime.standalone
        {
            return false;
        }
        let Some(direction) = consume_presentation_arrow(ctx) else { return false };
        if direction < 0 {
            self.presentation_prev();
        } else {
            self.presentation_next();
        }
        true
    }

    pub(crate) fn keys(&mut self, ctx: &egui::Context, view: &StateMsg) {
        if self.ui.confirm.is_some() {
            return;
        }
        // Вкладка ВКС — ввод в полях (адрес абонента, логин, пароль, избранное):
        // цифры не листают слайды, Enter не открывает презентацию, стрелки не
        // управляют показом. Незавершённый номер слайда сбрасываем.
        if self.ui.tab == Tab::Vinteo {
            self.ui.goto_buf.clear();
            self.ui.goto_at = None;
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let (digits, enter) = typed_digits(ctx);
        if self.cfg.keyboard {
            // Кнопка, нажатая мышью, остаётся в фокусе, и пробел или Enter «нажали» бы её снова, —
            // в режиме управления с клавиатуры они должны уходить в показ.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            let group_active = self.fleet_group_takes_input()
                && self.show_control.active().is_none_or(|active| {
                    active.kind.is_some_and(material::MaterialKind::supports_navigation)
                });
            if self.show_control.active().is_none()
                && self.operator_runtime.standalone
                && self.operator_runtime.video.is_some()
            {
                let direction = ctx.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                        -1
                    } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                        1
                    } else {
                        0
                    }
                });
                if direction != 0 {
                    self.operator_video_seek_intent(direction * 10, "controller");
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                    self.operator_video_space_intent("controller");
                }
            }
            self.handle_presentation_arrows(ctx);
            for cmd in nav_keys(ctx, view, group_active) {
                match cmd {
                    Cmd::Open { id } if self.mode == crate::fleet::AppMode::Controller => {
                        self.ui.selected = Some(id);
                        self.fleet_open_selected_presentation();
                    }
                    _ => self.act(cmd),
                }
            }
        }
        let digits = if self.cfg.keyboard { digits } else { String::new() };
        if !self.goto_typed(&digits, enter, view) && enter {
            if let Some(id) = self.ui.selected {
                self.launch_material_from_list(id);
            }
        }
    }

    /// Номер слайда с клавиатуры, как в PowerPoint: цифры, затем Enter. Работает в главном окне
    /// и на экране показа. Возвращает true, если Enter ушёл на переход к слайду.
    pub(crate) fn goto_typed(&mut self, digits: &str, enter: bool, view: &StateMsg) -> bool {
        let group_active = self.fleet_group_takes_input();
        let navigation_active = view.active.is_some() || group_active;
        if !navigation_active || (view.video.is_some() && !group_active) || self.ui.goto_at.is_some_and(|t| t.elapsed() > GOTO_TIMEOUT) {
            self.ui.goto_buf.clear();
            self.ui.goto_at = None;
        }
        if navigation_active && (view.video.is_none() || group_active) && !digits.is_empty() {
            self.ui.goto_buf.push_str(digits);
            self.ui.goto_buf.truncate(4);
            self.ui.goto_at = Some(Instant::now());
        }
        if !enter || self.ui.goto_buf.is_empty() {
            return false;
        }
        let n = std::mem::take(&mut self.ui.goto_buf);
        self.goto_number(&n, view);
        true
    }

    /// Перейти к слайду с номером `n` (с единицы).
    pub(crate) fn goto_number(&mut self, n: &str, view: &StateMsg) {
        if self.show_control.active().is_some_and(|active| active.kind == Some(material::MaterialKind::Image)) {
            self.ui.status = "Для одиночного изображения переход по номеру недоступен".into();
            return;
        }
        if self.fleet_group_takes_input() {
            let total = self.show_control.active().and_then(|active| active.total_slides);
            let pdf = self.show_control.active().is_some_and(|active| active.kind == Some(material::MaterialKind::Pdf));
            match n.parse::<u32>() {
                Ok(number) if number >= 1 && total.is_none_or(|total| number <= total) => self.show_go_to(number),
                _ if n.is_empty() => {}
                _ => self.ui.status = match total {
                    Some(total) if pdf => format!("Нет страницы {n}: в PDF {total} страниц"),
                    Some(total) => format!("Нет слайда {n}: в презентации {total} слайдов"),
                    None if pdf => format!("Некорректный номер страницы: {n}"),
                    None => format!("Некорректный номер слайда: {n}"),
                },
            }
            return;
        }
        match n.parse::<usize>() {
            Ok(n) if n >= 1 && n <= view.pages => self.act(Cmd::GoTo { page: n - 1 }),
            _ if n.is_empty() => {}
            _ => self.ui.status = format!("Нет слайда {n}: в презентации {} слайдов", view.pages),
        }
    }

    /// Окно подтверждения («Удалить «…»?», «Очистить список?»): «Да» выполняет команду.
    pub(crate) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some((text, yes, _)) = &self.ui.confirm else { return };
        let (text, yes) = (text.clone(), *yes);
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new("Подтвердите").strong().size(16.0));
            ui.add_space(6.0);
            ui.label(RichText::new(text).size(14.0));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if btn(ui, yes, RED).clicked() {
                    answer = Some(true);
                }
                if btn(ui, "Отмена", GRAY).clicked() {
                    answer = Some(false);
                }
            });
        });
        // Esc или щелчок мимо окна — отмена.
        if answer.is_none() && modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                if let Some((_, _, cmd)) = self.ui.confirm.take() {
                    if let Cmd::Remove { .. } = cmd {
                        self.ui.selected = None;
                    }
                    if let Cmd::AudioRemove { .. } = cmd {
                        self.player.selected = None;
                    }
                    self.act(cmd);
                }
            }
            Some(false) => self.ui.confirm = None,
            None => {}
        }
    }

    /// 7.6.3: подтверждение принудительного завершения. Не блокирует рабочие
    /// панели полноэкранно: компактное модальное окно поверх текущего вида.
    pub(crate) fn force_finish_window(&mut self, ctx: &egui::Context) {
        if !self.ui.force_finish_confirm {
            return;
        }
        let summary = self.show_control.close_summary();
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("force-finish-show")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(RichText::new("Принудительно завершить показ?").strong().size(16.0));
            ui.add_space(6.0);
            if let Some(summary) = summary {
                ui.label(
                    RichText::new(format!(
                        "Подтвердили закрытие: {} из {} · ещё закрываются: {} · недоступны: {} · ошибки: {}",
                        summary.confirmed,
                        summary.total,
                        summary.closing,
                        summary.offline,
                        summary.failed
                    ))
                    .size(12.5),
                );
            }
            ui.label(
                RichText::new(
                    "Мероприятие будет освобождено, и можно будет подготовить следующее. \
                     Незакрытые окна останутся в списке прежних показов для последующей очистки; \
                     процесс PowerPoint или Presentator принудительно не завершается."
                )
                .size(11.5)
                .color(ui_muted()),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if btn(ui, "Принудительно завершить", RED).clicked() {
                    answer = Some(true);
                }
                if btn(ui, "Отмена", GRAY).clicked() {
                    answer = Some(false);
                }
            });
        });
        if answer.is_none() && modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.ui.force_finish_confirm = false;
                self.fleet_force_finish_presentations();
            }
            Some(false) => self.ui.force_finish_confirm = false,
            None => {}
        }
    }

    /// Жёлтая полоса у клиента: версия программы на сервере другая — часть кнопок может не работать.
    #[allow(dead_code)] // Предупреждение о версии удалённого сервера.
    pub(crate) fn version_bar(&mut self, ctx: &egui::Context) {
        let ours = env!("CARGO_PKG_VERSION");
        if !self.net.connected || !self.ui.got_state || self.ui.version_hidden || self.net.remote.version == ours {
            return;
        }
        let theirs = self.net.remote.version.clone();
        let text = match version_cmp(&theirs, ours) {
            std::cmp::Ordering::Less => format!(
                "На сервере {} программы, у вас {ours} — новые кнопки на нём не сработают. Обновите программу на сервере.",
                if theirs.is_empty() { "старая версия".to_string() } else { format!("версия {theirs}") }
            ),
            _ => format!("На сервере версия {theirs}, у вас {ours} — обновите программу на этом компьютере."),
        };
        let frame = egui::Frame::new().fill(theme::tone(Color32::from_rgb(251, 240, 218),Color32::from_rgb(64, 46, 22))).inner_margin(egui::Margin::symmetric(10, 6));
        egui::TopBottomPanel::top("version").frame(frame).show(ctx, |ui| {
            // Кнопка справа, текст — в оставшееся место с переносом строк.
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "Скрыть", GRAY).clicked() {
                        self.ui.version_hidden = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(text).color(ui_ink()).strong()).wrap());
                    });
                });
            });
        });
    }

    /// Журнал: строка состояния и сетевой статус (только перемены), уровень состояния сервера,
    /// запрет сна, пока работает сервер или на экране сцена.
    pub(crate) fn journal_tick(&mut self) {
        // Ход передачи файла («Отправка «…»: 37%») в журнал не пишем — только итог.
        if self.ui.status != self.ui.logged_status {
            if !self.ui.status.is_empty() && !self.ui.status.starts_with("Отправка «") {
                jlog!("Сообщение: {}", self.ui.status);
            }
            self.ui.logged_status = self.ui.status.clone();
        }
        if self.ui.net_status != self.ui.logged_net {
            if !self.ui.net_status.is_empty() {
                jlog!("Сеть: {}", self.ui.net_status);
            }
            self.ui.logged_net = self.ui.net_status.clone();
        }
        if self.net.connected || self.net.server_online {
            let (level, rows) = self.health_rows();
            let level = (!rows.is_empty()).then_some(level);
            if level != self.ui.logged_level {
                if let Some(l) = level {
                    let bad: Vec<String> = rows.iter().filter(|r| r.level != health::Level::Ok).map(|r| format!("{}: {}", r.name, r.value)).collect();
                    jlog!("Состояние сервера: {:?}{}", l, if bad.is_empty() { String::new() } else { format!(" — {}", bad.join("; ")) });
                }
                self.ui.logged_level = level;
            }
        }
        let awake = self.net.server_online || self.stage.visible;
        if awake != self.ui.awake {
            keep_awake(awake);
            jlog!("{}", if awake { "Экран и сон: не гасить (идёт показ или работает сервер)" } else { "Экран и сон: как в настройках Windows" });
            self.ui.awake = awake;
        }
    }
}

/// Сравнение версий «2.2.6» по числам (пустая — самая старая).
pub(crate) fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let p = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    p(a).cmp(&p(b))
}

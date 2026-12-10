//! Экраны сцены без показа: часы и таймер (обратный отсчёт или секундомер).

use std::time::Duration;

use eframe::egui::{self, Color32};

use crate::network::net::TimerInfo;
pub(crate) use presentator_core::{timer_text, timer_tick, Phase, Timer};


pub fn phase_color(phase: Phase) -> Color32 {
    match phase {
        Phase::Normal => Color32::WHITE,
        Phase::Warn => Color32::from_rgb(0xff, 0xc1, 0x07),
        Phase::Over => Color32::from_rgb(0xff, 0x4d, 0x4d),
    }
}

pub(crate) use presentator_core::LocalTime;

pub fn local_time() -> LocalTime {
    presentator_platform_windows::local_time()
}

const WEEKDAYS: [&str; 7] = ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница", "суббота"];
const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// «суббота, 10 октября 2026»
pub fn date_text(t: &LocalTime) -> String {
    let wd = WEEKDAYS.get(t.dow as usize).copied().unwrap_or("");
    let mon = MONTHS.get(t.month.saturating_sub(1) as usize).copied().unwrap_or("");
    format!("{wd}, {} {mon} {}", t.day, t.year)
}

/// Экран часов: крупно время, под ним дата. Возвращает, через сколько перерисовать.
pub fn draw_clock(p: &egui::Painter, rect: egui::Rect) -> Duration {
    let t = local_time();
    dim(p, rect);
    let time = format!("{:02}:{:02}:{:02}", t.h, t.m, t.s);
    let size = fit_size(p, rect, &time, 0.34);
    let center = rect.center() - egui::vec2(0.0, size * 0.18);
    draw_digits(p, center, &time, size, Color32::WHITE);
    let date = date_text(&t);
    let font = egui::FontId::proportional(size * 0.22);
    let pos = center + egui::vec2(0.0, size * 0.75);
    p.text(pos + egui::vec2(0.0, size * 0.012), egui::Align2::CENTER_CENTER, &date, font.clone(), Color32::from_black_alpha(110));
    p.text(pos, egui::Align2::CENTER_CENTER, &date, font, Color32::from_white_alpha(230));
    Duration::from_millis((1000 - t.ms.min(999)) as u64 + 5)
}

/// Экран таймера. Возвращает, через сколько перерисовать (None — таймер стоит).
pub fn draw_timer(p: &egui::Painter, rect: egui::Rect, info: &TimerInfo) -> Option<Duration> {
    dim(p, rect);
    let (text, phase) = timer_text(info, 0);
    // Размер шрифта — по самому длинному виду текста, чтобы цифры не прыгали при смене «59:59» → «1:00:00».
    let widest = if text.len() > 6 { "+00:00:00" } else { "+00:00" };
    let size = fit_size(p, rect, widest, 0.42);
    draw_digits(p, rect.center(), &text, size, phase_color(phase));
    info.running.then(|| timer_tick(info, 0))
}

/// Затемнение фона под крупными цифрами — чтобы они читались на любой картинке.
fn dim(p: &egui::Painter, rect: egui::Rect) {
    p.rect_filled(rect, 0.0, Color32::from_black_alpha(120));
}

/// Размер шрифта, при котором `text` займёт не больше 85 % ширины и `part` высоты экрана.
fn fit_size(p: &egui::Painter, rect: egui::Rect, text: &str, part: f32) -> f32 {
    let w100 = digits_width(p, text, 100.0);
    (rect.height() * part).min(rect.width() * 0.85 / w100.max(1.0) * 100.0).max(8.0)
}

/// Ширина ячейки каждого символа: цифры — одинаковой ширины (по «0»), чтобы текст не дрожал.
fn cells(p: &egui::Painter, text: &str, size: f32) -> Vec<f32> {
    let font = egui::FontId::proportional(size);
    let w = |s: String| p.layout_no_wrap(s, font.clone(), Color32::WHITE).size().x;
    let digit = w("0".into());
    text.chars().map(|c| if c.is_ascii_digit() { digit } else { w(c.to_string()) }).collect()
}

fn digits_width(p: &egui::Painter, text: &str, size: f32) -> f32 {
    cells(p, text, size).iter().sum()
}

/// Цифры по центру `center`, каждая в своей ячейке, с лёгкой тенью.
fn draw_digits(p: &egui::Painter, center: egui::Pos2, text: &str, size: f32, color: Color32) {
    let font = egui::FontId::proportional(size);
    let cells = cells(p, text, size);
    let mut x = center.x - cells.iter().sum::<f32>() / 2.0;
    let shadow = egui::vec2(0.0, size * 0.02);
    for (c, w) in text.chars().zip(cells) {
        let pos = egui::pos2(x + w / 2.0, center.y);
        p.text(pos + shadow, egui::Align2::CENTER_CENTER, c, font.clone(), Color32::from_black_alpha(110));
        p.text(pos, egui::Align2::CENTER_CENTER, c, font.clone(), color);
        x += w;
    }
}

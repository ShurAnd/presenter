//! Общая палитра и метрики интерфейсов Controller и Agent.
use eframe::egui::{self, Color32};

pub(crate) const fn ui_bg() -> Color32 {
    Color32::from_rgb(15, 23, 42)
}

pub(crate) const fn ui_nav() -> Color32 {
    Color32::from_rgb(17, 28, 45)
}

pub(crate) const fn ui_surface() -> Color32 {
    Color32::from_rgb(22, 34, 51)
}

pub(crate) const fn ui_surface_alt() -> Color32 {
    Color32::from_rgb(32, 45, 64)
}

pub(crate) const fn ui_ink() -> Color32 {
    Color32::from_rgb(241, 245, 249)
}

pub(crate) const fn ui_muted() -> Color32 {
    Color32::from_rgb(148, 163, 184)
}

pub(crate) const fn ui_line() -> Color32 {
    Color32::from_rgb(51, 65, 85)
}

pub(crate) const fn ui_accent() -> Color32 {
    Color32::from_rgb(37, 99, 235)
}

pub(crate) const fn ui_selected() -> Color32 {
    Color32::from_rgb(37, 62, 102)
}

pub(crate) const fn ui_live() -> Color32 {
    Color32::from_rgb(23, 58, 50)
}

/// Тень карточек и всплывающих окон.
pub(crate) fn ui_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(60),
    }
}

/// Тёмный заголовок окна Windows. Без него тёмная тема выглядит светлой рамкой.
#[cfg(windows)]
pub(crate) fn apply_titlebar(hwnd: isize, dark: bool) {
    if hwnd == 0 {
        return;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    let value: i32 = if dark { 1 } else { 0 };
    let size = std::mem::size_of::<i32>() as u32;
    unsafe {
        // 20 — Windows 10 2004 и новее, 19 — более ранние сборки.
        let _ = DwmSetWindowAttribute(hwnd, 20, &value, size);
        let _ = DwmSetWindowAttribute(hwnd, 19, &value, size);
        // Заголовок перерисовывается не сразу — просим DWM обновить рамку.
        const SWP: u32 = 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020; // NOSIZE|NOMOVE|NOZORDER|NOACTIVATE|FRAMECHANGED
        let _ = SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP);
    }
}

#[cfg(not(windows))]
pub(crate) fn apply_titlebar(_hwnd: isize, _dark: bool) {}

/// Единый стиль интерфейса. Вызывается при запуске и при смене темы.
pub(crate) fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|s| {
        s.spacing.button_padding = egui::vec2(10.0, 6.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size = egui::vec2(36.0, 30.0);
        for (kind, size) in [
            (egui::TextStyle::Body, 14.5),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 21.0),
        ] {
            s.text_styles.insert(kind, egui::FontId::proportional(size));
        }
        s.visuals.override_text_color = Some(ui_ink());
        s.visuals.panel_fill = ui_bg();
        s.visuals.window_fill = ui_surface();
        s.visuals.extreme_bg_color = ui_bg();
        s.visuals.faint_bg_color = ui_bg();
        s.visuals.window_shadow = ui_shadow();
        s.visuals.popup_shadow = ui_shadow();
        s.visuals.window_corner_radius = egui::CornerRadius::same(8);
        s.visuals.menu_corner_radius = egui::CornerRadius::same(10);
        s.visuals.selection.bg_fill = ui_selected();
        s.visuals.selection.stroke = egui::Stroke::new(1.0_f32, ui_accent());
        let widgets = &mut s.visuals.widgets;
        for w in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            w.corner_radius = egui::CornerRadius::same(8);
        }
        // Разделители панелей не должны рисоваться чёрной линией по умолчанию.
        widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, ui_line());
        widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, ui_ink());
        widgets.inactive.bg_fill = ui_surface_alt();
        widgets.inactive.weak_bg_fill = ui_surface_alt();
        widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, ui_line());
        widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, ui_ink());
        widgets.hovered.bg_fill = ui_selected();
        widgets.hovered.weak_bg_fill = ui_selected();
        widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, ui_accent());
        widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, ui_ink());
        widgets.active.bg_fill = ui_selected();
        widgets.active.weak_bg_fill = ui_selected();
        widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ui_accent());
        widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, ui_ink());
    });
}

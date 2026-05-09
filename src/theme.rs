use egui::{Color32, CornerRadius, Margin, Stroke, Visuals};
use std::cell::Cell;

thread_local! {
    static IS_DARK: Cell<bool> = Cell::new(true);
}

pub fn is_dark() -> bool {
    IS_DARK.with(|c| c.get())
}

pub fn set_dark(dark: bool) {
    IS_DARK.with(|c| c.set(dark));
}

const D_BG: Color32 = Color32::from_rgb(15, 23, 42);
const D_SURFACE: Color32 = Color32::from_rgb(30, 41, 59);
const D_SURFACE2: Color32 = Color32::from_rgb(22, 32, 50);
const D_BORDER: Color32 = Color32::from_rgb(51, 65, 85);
const D_BORDER_LIGHT: Color32 = Color32::from_rgb(71, 85, 105);
const D_TEXT: Color32 = Color32::from_rgb(248, 250, 252);
const D_TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
const D_TEXT_DIM: Color32 = Color32::from_rgb(100, 116, 139);

const L_BG: Color32 = Color32::from_rgb(248, 250, 252);
const L_SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
const L_SURFACE2: Color32 = Color32::from_rgb(241, 245, 249);
const L_BORDER: Color32 = Color32::from_rgb(226, 232, 240);
const L_BORDER_LIGHT: Color32 = Color32::from_rgb(203, 213, 225);
const L_TEXT: Color32 = Color32::from_rgb(15, 23, 42);
const L_TEXT_MUTED: Color32 = Color32::from_rgb(71, 85, 105);
const L_TEXT_DIM: Color32 = Color32::from_rgb(100, 116, 139);

pub const BRAND: Color32 = Color32::from_rgb(34, 197, 94);
pub const BRAND_LIGHT: Color32 = Color32::from_rgb(74, 222, 128);
pub const ON_BRAND: Color32 = Color32::from_rgb(15, 23, 42);

pub const ERROR: Color32 = Color32::from_rgb(239, 68, 68);
pub const WARN: Color32 = Color32::from_rgb(245, 158, 11);
pub const INFO: Color32 = Color32::from_rgb(99, 179, 237);

pub fn bg() -> Color32 {
    if is_dark() { D_BG } else { L_BG }
}

pub fn surface() -> Color32 {
    if is_dark() { D_SURFACE } else { L_SURFACE }
}

pub fn surface2() -> Color32 {
    if is_dark() { D_SURFACE2 } else { L_SURFACE2 }
}

pub fn surface_hover() -> Color32 {
    if is_dark() {
        Color32::from_rgb(38, 52, 74)
    } else {
        Color32::from_rgb(226, 232, 240)
    }
}

pub fn border() -> Color32 {
    if is_dark() { D_BORDER } else { L_BORDER }
}

pub fn border_light() -> Color32 {
    if is_dark() { D_BORDER_LIGHT } else { L_BORDER_LIGHT }
}

pub fn text() -> Color32 {
    if is_dark() { D_TEXT } else { L_TEXT }
}

pub fn text_muted() -> Color32 {
    if is_dark() { D_TEXT_MUTED } else { L_TEXT_MUTED }
}

pub fn text_dim() -> Color32 {
    if is_dark() { D_TEXT_DIM } else { L_TEXT_DIM }
}

pub fn rendrift_visuals() -> Visuals {
    let dark = is_dark();
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };

    v.panel_fill = bg();
    v.window_fill = surface();
    v.faint_bg_color = surface2();
    v.extreme_bg_color = if dark {
        Color32::from_rgb(8, 14, 26)
    } else {
        Color32::from_rgb(255, 255, 255)
    };
    v.code_bg_color = if dark { surface() } else { surface2() };
    v.override_text_color = Some(text());
    v.window_stroke = Stroke::new(1.0, border());
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(34, 197, 94, 55);
    v.selection.stroke = Stroke::new(1.0, BRAND);
    v.hyperlink_color = BRAND;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = bg();
    w.noninteractive.weak_bg_fill = bg();
    w.noninteractive.bg_stroke = Stroke::new(1.0, border());
    w.noninteractive.fg_stroke = Stroke::new(1.0, text_muted());
    w.noninteractive.corner_radius = CornerRadius::same(6);

    w.inactive.bg_fill = surface();
    w.inactive.weak_bg_fill = surface2();
    w.inactive.bg_stroke = Stroke::new(1.0, border());
    w.inactive.fg_stroke = Stroke::new(1.0, text());
    w.inactive.corner_radius = CornerRadius::same(6);

    w.hovered.bg_fill = surface_hover();
    w.hovered.weak_bg_fill = if dark {
        Color32::from_rgb(35, 48, 70)
    } else {
        L_SURFACE2
    };
    w.hovered.bg_stroke = Stroke::new(1.0, border_light());
    w.hovered.fg_stroke = Stroke::new(1.5, text());
    w.hovered.corner_radius = CornerRadius::same(6);

    w.active.bg_fill = BRAND;
    w.active.weak_bg_fill = BRAND;
    w.active.bg_stroke = Stroke::new(1.0, BRAND_LIGHT);
    w.active.fg_stroke = Stroke::new(2.0, ON_BRAND);
    w.active.corner_radius = CornerRadius::same(6);

    w.open.bg_fill = surface();
    w.open.weak_bg_fill = surface2();
    w.open.bg_stroke = Stroke::new(1.0, BRAND);
    w.open.fg_stroke = Stroke::new(1.0, text());
    w.open.corner_radius = CornerRadius::same(6);

    v
}

pub fn section_heading(ui: &mut egui::Ui, label: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, BRAND);
        ui.add_space(5.0);
        ui.label(egui::RichText::new(label).strong().size(12.5).color(text()));
    });
    ui.add_space(4.0);
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .fill(color.linear_multiply(0.15))
        .stroke(egui::Stroke::new(1.0, color.linear_multiply(0.6)))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().color(color));
        });
}

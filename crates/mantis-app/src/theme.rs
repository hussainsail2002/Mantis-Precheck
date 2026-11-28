//! Scheme 1 (Light) from the approved mockup.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF4);
pub const PANEL: Color32 = Color32::WHITE;
pub const PANEL2: Color32 = Color32::from_rgb(0xF5, 0xF7, 0xF9);
pub const BORDER: Color32 = Color32::from_rgb(0xD3, 0xDA, 0xE1);
pub const TEXT: Color32 = Color32::from_rgb(0x17, 0x20, 0x2A);
pub const MUTED: Color32 = Color32::from_rgb(0x55, 0x62, 0x6E);
pub const ACCENT: Color32 = Color32::from_rgb(0x1F, 0x5F, 0xBF);
pub const TRAVEL: Color32 = Color32::from_rgb(0xC2, 0x41, 0x0C);
pub const LAYER: Color32 = Color32::from_rgb(0xB3, 0xBD, 0xC7);
pub const GRID: Color32 = Color32::from_rgb(0xE1, 0xE6, 0xEB);
pub const VIEWER: Color32 = Color32::from_rgb(0xFA, 0xFB, 0xFC);
pub const OK: Color32 = Color32::from_rgb(0x1E, 0x7B, 0x4F);
pub const WARN: Color32 = Color32::from_rgb(0x7A, 0x4B, 0x00);
pub const WARN_BG: Color32 = Color32::from_rgb(0xFF, 0xF2, 0xD1);
pub const WARN_DOT: Color32 = Color32::from_rgb(0xD9, 0x91, 0x00);
pub const ERR: Color32 = Color32::from_rgb(0xB4, 0x23, 0x18);
pub const MODEL: Color32 = Color32::from_rgb(0x8F, 0xA3, 0xB8);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::light();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::WHITE;
    v.faint_bg_color = PANEL2;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.window_stroke = Stroke::new(1.0, BORDER);
    let r = CornerRadius::same(6);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.bg_fill = PANEL2;
    v.widgets.inactive.weak_bg_fill = PANEL2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0xE8, 0xEE, 0xF6);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xE8, 0xEE, 0xF6);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_fill = Color32::from_rgb(0xD6, 0xE2, 0xF4);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0xD6, 0xE2, 0xF4);
    style.visuals = v;

    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 240.0;
    style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace));
    ctx.set_global_style(style);
}

/// Small uppercase section label, e.g. "1 · MODEL".
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).size(11.5).strong().color(MUTED));
}

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).size(12.5).color(MUTED)
}

pub fn mono(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text.into()).family(FontFamily::Monospace).size(size)
}

/// A rounded card with a light fill and border.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(PANEL2)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Coloured dot + text, for the checks list.
pub fn check_row(ui: &mut egui::Ui, color: Color32, text: impl Into<String>) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 4.5, color);
        ui.label(egui::RichText::new(text.into()).size(13.0));
    });
}

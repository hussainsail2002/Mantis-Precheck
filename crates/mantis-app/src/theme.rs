//! "Night shift" theme: red and black, Barlow fonts (approved 2026-12-07).
//!
//! Red is the main colour (print speed, current layer, slider, links, main
//! button). Warnings are amber and OK is green, so red is not read as an
//! error. Travel moves are cyan so they stand out against the red layer.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use std::sync::Arc;

// Surfaces
pub const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1E);
/// Inputs, cards and result tiles.
pub const PANEL2: Color32 = Color32::from_rgb(0x0F, 0x0F, 0x10);
pub const BORDER: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x31);
pub const CONTROL: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3E);
pub const CONTROL_SOFT: Color32 = Color32::from_rgb(0x2A, 0x2A, 0x2D);
pub const STRIP: Color32 = Color32::from_rgb(0x19, 0x19, 0x1B);

// Text
pub const TEXT: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0xA3, 0xA8);

// Red accent
pub const ACCENT: Color32 = Color32::from_rgb(0xE5, 0x34, 0x3D);
pub const ACCENT_HI: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x72);
/// Main button fill: a deeper red so white text reads well.
pub const BUTTON: Color32 = Color32::from_rgb(0xC8, 0x1E, 0x28);

// Viewer
pub const TRAVEL: Color32 = Color32::from_rgb(0x4F, 0xC3, 0xD9);
pub const LAYER: Color32 = Color32::from_rgb(0x5A, 0x5A, 0x5F);
pub const GRID: Color32 = Color32::from_rgb(0x26, 0x26, 0x29);
pub const VIEWER: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const MODEL: Color32 = Color32::from_rgb(0x9A, 0x9A, 0xA0);

// Status
pub const OK: Color32 = Color32::from_rgb(0x5C, 0xC0, 0x8A);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xD9, 0xA0);
pub const WARN_BG: Color32 = Color32::from_rgb(0x2B, 0x22, 0x14);
pub const WARN_DOT: Color32 = Color32::from_rgb(0xF5, 0xA6, 0x23);
/// Real problems (gaps in the model, silo too small). A lighter red than the
/// accent, and always shown with words that say what is wrong.
pub const ERR: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x7A);
pub const ERR_BG: Color32 = Color32::from_rgb(0x2E, 0x16, 0x18);

/// Barlow SemiBold, for labels that need weight (buttons, headings).
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Barlow Semi Condensed Bold, for titles and the big numbers.
pub fn title() -> FontFamily {
    FontFamily::Name("title".into())
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "barlow", include_bytes!("../../../assets/fonts/Barlow-Regular.ttf"));
    add(&mut fonts, "barlow-semibold", include_bytes!("../../../assets/fonts/Barlow-SemiBold.ttf"));
    add(&mut fonts, "barlow-sc-bold", include_bytes!("../../../assets/fonts/BarlowSemiCondensed-Bold.ttf"));

    // egui's own fonts stay behind Barlow as fallbacks (symbols, emoji).
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &str| {
        let mut v = vec![first.to_owned()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, with("barlow"));
    fonts.families.insert(semibold(), with("barlow-semibold"));
    fonts.families.insert(title(), with("barlow-sc-bold"));
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = PANEL2;
    v.text_edit_bg_color = Some(PANEL2);
    v.faint_bg_color = STRIP;
    v.code_bg_color = PANEL2;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARN_DOT;
    v.error_fg_color = ERR;
    v.selection.bg_fill = Color32::from_rgb(0xA8, 0x22, 0x2A);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    v.window_stroke = Stroke::new(1.0, BORDER);
    let r = CornerRadius::same(4);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
        w.fg_stroke.color = TEXT;
    }
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.weak_bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke.color = MUTED;
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.inactive.weak_bg_fill = CONTROL_SOFT;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, CONTROL);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x46, 0x46, 0x4B);
    v.widgets.hovered.weak_bg_fill = CONTROL;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_fill = Color32::from_rgb(0x52, 0x52, 0x57);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x46, 0x46, 0x4B);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.open.weak_bg_fill = CONTROL;
    // Slider rail fill and checkbox ticks in red.
    v.slider_trailing_fill = true;
    style.visuals = v;

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size.y = 32.0;
    style.spacing.slider_width = 220.0;
    style.text_styles.insert(TextStyle::Body, FontId::new(15.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.5, semibold()));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, FontId::new(20.0, title()));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace));
    ctx.set_global_style(style);
}

/// Section label, e.g. "Bead". Semibold, muted.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).family(semibold()).size(13.0).color(MUTED));
}

/// Panel title in the condensed face, e.g. "Set on the machine".
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).family(title()).size(20.0).color(TEXT));
}

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).size(13.0).color(MUTED)
}

/// Numbers. Large sizes use the condensed bold face (the "set on the
/// machine" numbers); small sizes use regular Barlow.
pub fn num(text: impl Into<String>, size: f32) -> egui::RichText {
    let fam = if size >= 18.0 { title() } else { FontFamily::Proportional };
    egui::RichText::new(text.into()).family(fam).size(size)
}

/// A dark tile with a thin border.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(PANEL2)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Status mark + text, for the checks list: a tick for OK, a triangle for
/// warnings, a cross for problems, a dot for "nothing to check".
pub fn check_row(ui: &mut egui::Ui, color: Color32, text: impl Into<String>) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::hover());
        let p = ui.painter();
        let c = r.center();
        let s = Stroke::new(2.0, color);
        if color == OK {
            p.line_segment([c + egui::vec2(-5.0, 0.5), c + egui::vec2(-1.5, 4.0)], s);
            p.line_segment([c + egui::vec2(-1.5, 4.0), c + egui::vec2(5.5, -3.5)], s);
        } else if color == WARN_DOT {
            let s = Stroke::new(1.6, color);
            let pts = vec![c + egui::vec2(0.0, -6.0), c + egui::vec2(6.5, 5.5), c + egui::vec2(-6.5, 5.5), c + egui::vec2(0.0, -6.0)];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([c + egui::vec2(0.0, -1.5), c + egui::vec2(0.0, 2.0)], s);
            p.circle_filled(c + egui::vec2(0.0, 3.9), 0.9, color);
        } else if color == ERR {
            p.line_segment([c + egui::vec2(-4.5, -4.5), c + egui::vec2(4.5, 4.5)], s);
            p.line_segment([c + egui::vec2(-4.5, 4.5), c + egui::vec2(4.5, -4.5)], s);
        } else {
            p.circle_filled(c, 3.5, color);
        }
        let txt = egui::RichText::new(text.into()).size(14.0);
        ui.label(if color == WARN_DOT { txt.color(WARN) } else if color == ERR { txt.color(ERR) } else { txt });
    });
}

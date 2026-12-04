//! The dark theme (docs/design/rust-app/README.md): warm Factorio-orange as the only accent, every colour one `Visuals`
//! field, no theme choice in the first version. Contrast: body text on panels above 12:1, muted text above 6:1.
use eframe::egui::{self, Color32, CornerRadius, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x17, 0x16, 0x15);
pub const PANEL: Color32 = Color32::from_rgb(0x21, 0x1f, 0x1d);
pub const RAISED: Color32 = Color32::from_rgb(0x2b, 0x28, 0x25);
pub const BORDER: Color32 = Color32::from_rgb(0x40, 0x3b, 0x36);
pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xe6, 0xdc);
pub const MUTED: Color32 = Color32::from_rgb(0xa3, 0x9b, 0x90);
pub const ACCENT: Color32 = Color32::from_rgb(0xf0, 0xa0, 0x30);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x1a, 0x12, 0x06);
pub const OK: Color32 = Color32::from_rgb(0x78, 0xc4, 0x7c);
pub const WARN: Color32 = Color32::from_rgb(0xeb, 0xc3, 0x4f);
pub const ERROR: Color32 = Color32::from_rgb(0xee, 0x6a, 0x5e);
pub const FOCUS: Color32 = Color32::from_rgb(0xff, 0xd9, 0x8a);
/// Placeholder text: dimmer than values, still readable.
pub const DIM: Color32 = Color32::from_rgb(0x7d, 0x76, 0x6c);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xf7, 0xb8, 0x5a);
pub const ACCENT_PRESS: Color32 = Color32::from_rgb(0xc9, 0x82, 0x1c);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(0x3a, 0x1f, 0x1c);
pub const DANGER_PRESS: Color32 = Color32::from_rgb(0x24, 0x10, 0x0e);
pub const HOVER_FILL: Color32 = Color32::from_rgb(0x36, 0x32, 0x2e);
/// A disabled button: a plain grey fill with the muted text (a dimmed amber with dark text was unreadable).
pub const DISABLED_FILL: Color32 = Color32::from_rgb(0x2f, 0x2c, 0x29);
pub const ACCENT_BG: Color32 = Color32::from_rgb(0x3a, 0x2a, 0x12);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = PANEL;
    v.code_bg_color = BG;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.selection.bg_fill = ACCENT_BG;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    let radius = CornerRadius::same(6);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.bg_fill = RAISED;
    v.widgets.inactive.weak_bg_fill = RAISED;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.bg_fill = HOVER_FILL;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x36, 0x32, 0x2e);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    v.widgets.active.bg_fill = ACCENT_BG;
    v.widgets.active.weak_bg_fill = ACCENT_BG;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, TEXT);
    // The keyboard focus ring: 2 px, light.
    v.selection.stroke = Stroke::new(2.0_f32, FOCUS);
    // egui's own disabled widgets (`add_enabled_ui`) fade less than the default half, so their text stays readable.
    v.disabled_alpha = 0.75;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        // Scrollbars that stay on screen when content overflows (not the fading overlay ones).
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
        s.text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        s.text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
        s.text_styles
            .insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
        s.text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    });
}

//! The few widgets the design needs that egui doesn't have: cards, a toggle switch, a segmented choice, the accent and
//! danger buttons, a state dot. Each says what it is to assistive technology, and shows keyboard focus.
use crate::theme::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Margin, Response, RichText, Sense, Stroke, Ui, Vec2,
    WidgetInfo, WidgetType,
};

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn banner<R>(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgb(0x2a, 0x1b, 0x19))
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

pub fn label_small(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).small());
}

/// A filled circle in `color`; the state is always also said in words beside it.
pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

pub fn accent_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ON_ACCENT).strong())
            .fill(ACCENT)
            .min_size(Vec2::new(90.0, 36.0)),
    )
}

/// Outlined red: Stop can't be hit by accident while still being easy to find.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ERROR).strong())
            .fill(BG)
            .stroke(Stroke::new(1.5_f32, ERROR))
            .min_size(Vec2::new(90.0, 36.0)),
    )
}

/// A text field the height and padding of the dropdowns, its placeholder dimmer than what is typed.
pub fn field<'t>(text: &'t mut String, hint: &str, width: f32) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .margin(Margin::symmetric(8, 7))
        .hint_text(RichText::new(hint).color(DIM))
        .desired_width(width)
}

/// A small pill: a state dot and a word (the "Detected" row).
pub fn chip(ui: &mut Ui, color: Color32, text: &str) {
    egui::Frame::new()
        .fill(RAISED)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                dot(ui, color);
                ui.label(RichText::new(text).small());
            });
        });
}

/// A check mark drawn with two lines (the fonts have no glyph for it).
pub fn check_mark(ui: &Ui, rect: egui::Rect, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(2.0_f32, color);
    ui.painter()
        .line_segment([c + Vec2::new(-5.0, 0.0), c + Vec2::new(-1.5, 4.0)], s);
    ui.painter()
        .line_segment([c + Vec2::new(-1.5, 4.0), c + Vec2::new(5.5, -4.5)], s);
}

pub fn button(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(text).min_size(Vec2::new(0.0, 30.0)))
}

pub fn link(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Label::new(RichText::new(text).color(ACCENT)).sense(Sense::click()))
}

/// An on/off switch with its label and an optional explanation under it.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) -> Response {
    let response = ui
        .horizontal(|ui| {
            let size = Vec2::new(40.0, 22.0);
            let (rect, mut r) = ui.allocate_exact_size(size, Sense::click());
            if r.clicked() {
                *on = !*on;
                r.mark_changed();
            }
            r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
            let t = ui.ctx().animate_bool_responsive(r.id, *on);
            let fill = if *on { ACCENT } else { RAISED };
            ui.painter().rect(
                rect,
                CornerRadius::same(11),
                fill,
                Stroke::new(1.0_f32, if *on { ACCENT } else { BORDER }),
                egui::StrokeKind::Inside,
            );
            let knob = egui::pos2(rect.left() + 11.0 + t * (size.x - 22.0), rect.center().y);
            ui.painter()
                .circle_filled(knob, 8.0, if *on { ON_ACCENT } else { MUTED });
            if r.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same(13),
                    Stroke::new(2.0_f32, FOCUS),
                    egui::StrokeKind::Outside,
                );
            }
            ui.vertical(|ui| {
                // (The explanation wraps instead of running past the window.)
                ui.set_max_width(ui.available_width());
                ui.label(label);
                if !hint.is_empty() {
                    label_small(ui, hint);
                }
            });
            r
        })
        .inner;
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
    response
}

/// A choice among a few fixed values, as joined buttons. Returns whether it changed.
pub fn segmented(ui: &mut Ui, current: &mut usize, labels: &[&str]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, text) in labels.iter().enumerate() {
            let on = *current == i;
            let b = egui::Button::new(
                RichText::new(*text)
                    .color(if on { ON_ACCENT } else { TEXT })
                    .strong(),
            )
            .fill(if on { ACCENT } else { RAISED })
            .stroke(Stroke::new(1.0_f32, if on { ACCENT } else { BORDER }))
            .corner_radius(CornerRadius::same(0))
            .min_size(Vec2::new(86.0, 32.0));
            let r = ui.add(b);
            r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, *text));
            if r.clicked() && !on {
                *current = i;
                changed = true;
            }
        }
    });
    changed
}

/// A big choice card with a radio mark (the wizard's "who should play your engineer").
pub fn choice(ui: &mut Ui, selected: bool, title: &str, detail: &str) -> Response {
    let fill = if selected { ACCENT_BG } else { PANEL };
    let stroke = Stroke::new(
        if selected { 1.5_f32 } else { 1.0_f32 },
        if selected { ACCENT } else { BORDER },
    );
    let inner = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                ui.painter().circle_stroke(
                    rect.center(),
                    8.0,
                    Stroke::new(1.5_f32, if selected { ACCENT } else { MUTED }),
                );
                if selected {
                    ui.painter().circle_filled(rect.center(), 4.5, ACCENT);
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).strong());
                    label_small(ui, detail);
                });
            });
        });
    let r = ui.interact(
        inner.response.rect,
        inner.response.id.with("choice"),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, title));
    if r.has_focus() {
        ui.painter().rect_stroke(
            inner.response.rect.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, FOCUS),
            egui::StrokeKind::Outside,
        );
    }
    r
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).heading().strong());
    ui.add_space(4.0);
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(15.0));
}

pub fn centered_text(ui: &mut Ui, rect: egui::Rect, text: &str, color: Color32) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        color,
    );
}

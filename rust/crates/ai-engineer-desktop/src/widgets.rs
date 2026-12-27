//! The few widgets the design needs that egui doesn't have: cards, a toggle switch, a segmented choice, the accent and
//! danger buttons, a state dot. Each says what it is to assistive technology, and shows keyboard focus.
use crate::model::{Action, ModelsTarget};
use crate::theme::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Margin, Response, RichText, Sense, Stroke, Ui, Vec2,
    WidgetInfo, WidgetType,
};
use engineer_core::config::{LocalApi, context_problem, trim_url, url_problem};
use engineer_core::settings::EffortChoice;

pub fn local_api_picker(ui: &mut Ui, api: &mut Option<LocalApi>) {
    label_small(ui, "Server API");
    egui::ComboBox::from_id_salt("local-server-api")
        .selected_text(api.map_or("Automatic", LocalApi::label))
        .show_ui(ui, |ui| {
            for choice in [
                None,
                Some(LocalApi::Messages),
                Some(LocalApi::ChatCompletions),
            ] {
                if ui
                    .selectable_label(*api == choice, choice.map_or("Automatic", LocalApi::label))
                    .hand()
                    .clicked()
                {
                    *api = choice;
                }
            }
        });
}

/// The API and address a list of models was asked of, and what came back.
type Reply = (Option<LocalApi>, String, Result<Vec<String>, String>);

/// The reply belongs to the requested address and API, even if the form has since changed.
#[derive(Clone, Default)]
pub struct LocalModels {
    loading: bool,
    reply: Option<Reply>,
}

impl LocalModels {
    pub fn got(&mut self, api: Option<LocalApi>, url: String, result: Result<Vec<String>, String>) {
        self.loading = false;
        self.reply = Some((api, url, result));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        url: &str,
        key: &str,
        model: &mut String,
        target: ModelsTarget,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        let url = trim_url(url);
        let api = match target {
            ModelsTarget::LocalPage(api) | ModelsTarget::LocalWizard(api) => api,
            _ => unreachable!("Local model list requires a local form"),
        };
        if self
            .reply
            .as_ref()
            .is_some_and(|(a, u, _)| *a != api || *u != url)
        {
            self.reply = None;
        }
        label_small(ui, "Model");
        let width = width.min((ui.available_width() - 136.0).max(90.0));
        ui.horizontal(|ui| {
            let mut manual = false;
            if let Some((_, _, Ok(models))) = &self.reply
                && !models.is_empty()
            {
                egui::ComboBox::from_id_salt("local-server-model")
                    .width(width)
                    .selected_text(if model.is_empty() {
                        "Choose a model"
                    } else {
                        model.as_str()
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(false, "Enter a model manually")
                            .hand()
                            .clicked()
                        {
                            manual = true;
                        }
                        for name in models {
                            if ui.selectable_label(model == name, name).hand().clicked() {
                                model.clone_from(name);
                            }
                        }
                    });
            } else {
                ui.add(field(model, "e.g. local-model", width));
            }
            if manual {
                self.reply = None;
            }
            let enabled = !self.loading && url_problem(&url).is_none();
            let label = if self.loading {
                "Asking…"
            } else {
                "Load models"
            };
            if ui
                .add_enabled_ui(enabled, |ui| button(ui, label))
                .inner
                .clicked()
            {
                self.loading = true;
                self.reply = None;
                actions.push(Action::ListModels {
                    url,
                    key: Some(key.trim().to_string()).filter(|k| !k.is_empty()),
                    target,
                });
            }
        });
        match self.reply.as_ref().map(|(_, _, reply)| reply) {
            Some(Ok(models)) if models.is_empty() => label_small(ui, "The server lists no models."),
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(WARN));
            }
            _ => {}
        }
    }
}

/// The pointing-hand cursor over something clickable that is enabled (a disabled one keeps the arrow).
pub trait Hand {
    fn hand(self) -> Self;
}

impl Hand for Response {
    fn hand(self) -> Self {
        if self.enabled() {
            self.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            self
        }
    }
}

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

/// Under a context length field: what a context the engineer needs more of than it has leaves it (accepted all the same), in the
/// words of the warning at start.
pub fn context_note(ui: &mut Ui, context: &str, think: bool) {
    if let Some(w) = context
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|c| context_problem(*c).is_none())
        .and_then(|c| engineer_core::room::form_warning(c, think))
    {
        ui.label(RichText::new(w).color(WARN).small());
    }
}

/// A filled circle in `color`; the state is always also said in words beside it.
pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

/// How one of our own buttons looks in its states.
pub struct Look {
    pub fill: Color32,
    pub hover: Color32,
    pub press: Color32,
    pub edge: Color32,
    pub edge_hover: Color32,
    pub edge_width: f32,
    pub text: Color32,
    pub radius: u8,
    /// Text at the left edge (the sidebar's items) instead of centred.
    pub left: bool,
}

/// A button drawn here (egui's own can't change its fill on hover once a fill is set): lighter fill and accent edge on
/// hover, darker on press, the pointing hand, the focus ring. A disabled one is dimmed, with no hover and no hand.
pub fn styled_button(ui: &mut Ui, text: &str, min: Vec2, look: &Look) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(13.5),
        Color32::WHITE,
    );
    let pad = ui.spacing().button_padding;
    let size = Vec2::new(
        (galley.size().x + 2.0 * pad.x).max(min.x),
        (galley.size().y + 2.0 * pad.y).max(min.y),
    );
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    let enabled = ui.is_enabled();
    let down = enabled && r.is_pointer_button_down_on();
    let hot = enabled && r.hovered();
    let (fill, edge, text_color) = if !enabled {
        // (Not the button's own colours dimmed: the same plain grey for every kind, its text readable.)
        (DISABLED_FILL, BORDER, MUTED)
    } else if down {
        (look.press, look.edge_hover, look.text)
    } else if hot {
        (look.hover, look.edge_hover, look.text)
    } else {
        (look.fill, look.edge, look.text)
    };
    let radius = CornerRadius::same(look.radius);
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(look.edge_width, edge),
        egui::StrokeKind::Inside,
    );
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(13.5),
        text_color,
    );
    let at = if look.left {
        egui::pos2(
            rect.left() + ui.spacing().button_padding.x + 4.0,
            rect.center().y - galley.size().y / 2.0,
        )
    } else {
        rect.center() - galley.size() / 2.0
    };
    ui.painter().galley(at, galley, text_color);
    if r.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(look.radius.saturating_add(2)),
            Stroke::new(2.0_f32, FOCUS),
            egui::StrokeKind::Outside,
        );
    }
    r.hand()
}

pub fn accent_look() -> Look {
    Look {
        fill: ACCENT,
        hover: ACCENT_HOVER,
        press: ACCENT_PRESS,
        edge: ACCENT,
        edge_hover: FOCUS,
        edge_width: 1.0,
        text: ON_ACCENT,
        radius: 6,
        left: false,
    }
}

pub fn accent_button(ui: &mut Ui, text: &str) -> Response {
    styled_button(ui, text, Vec2::new(90.0, 36.0), &accent_look())
}

/// Outlined red: Stop can't be hit by accident while still being easy to find.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let look = Look {
        fill: BG,
        hover: DANGER_HOVER,
        press: DANGER_PRESS,
        edge: ERROR,
        edge_hover: ERROR,
        edge_width: 1.5,
        text: ERROR,
        radius: 6,
        left: false,
    };
    styled_button(ui, text, Vec2::new(90.0, 36.0), &look)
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
        .hand()
}

pub fn link(ui: &mut Ui, text: &str) -> Response {
    let r = ui.add(egui::Label::new(RichText::new(text).color(ACCENT)).sense(Sense::click()));
    if r.hovered() || r.is_pointer_button_down_on() {
        let y = r.rect.bottom() - 1.0;
        ui.painter().hline(
            r.rect.x_range(),
            y,
            Stroke::new(
                1.0_f32,
                if r.is_pointer_button_down_on() {
                    WARN
                } else {
                    ACCENT
                },
            ),
        );
    }
    r.hand()
}

/// An on/off switch with its label and an optional explanation under it.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) -> Response {
    let response = ui
        .horizontal(|ui| {
            let size = Vec2::new(40.0, 22.0);
            let (rect, mut r) = ui.allocate_exact_size(size, Sense::click());
            r = r.hand();
            if r.clicked() {
                *on = !*on;
                r.mark_changed();
            }
            r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
            let t = ui.ctx().animate_bool_responsive(r.id, *on);
            let lift = r.is_pointer_button_down_on();
            let fill = match (*on, r.hovered(), lift) {
                (true, _, true) => ACCENT_PRESS,
                (true, true, _) => ACCENT_HOVER,
                (true, _, _) => ACCENT,
                (false, _, true) => PANEL,
                (false, true, _) => HOVER_FILL,
                _ => RAISED,
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(11),
                fill,
                Stroke::new(1.0_f32, if *on || r.hovered() { ACCENT } else { BORDER }),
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
            let look = Look {
                fill: if on { ACCENT } else { RAISED },
                hover: if on { ACCENT } else { HOVER_FILL },
                press: if on { ACCENT } else { PANEL },
                edge: if on { ACCENT } else { BORDER },
                edge_hover: ACCENT,
                edge_width: 1.0,
                text: if on { ON_ACCENT } else { TEXT },
                radius: 0,
                left: false,
            };
            let r = styled_button(ui, text, Vec2::new(86.0, 32.0), &look);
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
    let r = r.hand();
    if r.hovered() {
        let (w, c) = if r.is_pointer_button_down_on() {
            (1.5_f32, WARN)
        } else {
            (1.5_f32, ACCENT)
        };
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(w, c),
            egui::StrokeKind::Inside,
        );
    }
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

/// The colour of an engineer's tag in the logs and the rows, by its number (the first is the accent; the rest keep to the
/// warm theme's contrast on the panels).
pub fn engineer_color(number: i64) -> Color32 {
    const COLORS: [Color32; 4] = [
        Color32::from_rgb(0xf0, 0xa0, 0x30),
        Color32::from_rgb(0x6f, 0xc3, 0xe0),
        Color32::from_rgb(0xc4, 0xa4, 0xee),
        Color32::from_rgb(0x8f, 0xd6, 0x8f),
    ];
    COLORS[(number - 1).rem_euclid(4) as usize]
}

/// One line of the log: its time dim, its engineer's `#n name (id n):` tag in that engineer's colour, then the line. One label, not three in a
/// row: a long word with no space in it (a tool call's JSON) that doesn't fit beside the time would be drawn to the left of the panel.
pub fn log_line(ui: &mut Ui, line: &str) {
    let p = crate::model::parts_of(line);
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: RichText| {
        text.monospace().small().append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    };
    if !p.stamp.is_empty() {
        add(RichText::new(p.stamp).color(DIM));
    }
    if let Some((number, _, _)) = p.engineer {
        add(RichText::new(p.label)
            .strong()
            .color(engineer_color(number)));
    }
    add(RichText::new(p.rest));
    ui.add(egui::Label::new(job).wrap());
}

/// What is wrong with a form's context field. (Text that isn't a number is below any minimum.)
pub fn context_field_problem(context: &str) -> Option<String> {
    context_problem(context.trim().parse().unwrap_or(0))
}

/// An engineer as the pages name it.
pub fn engineer_label(number: i64, name: &str, id: i64) -> String {
    format!("#{number} {name} (id {id})")
}

/// A word as a button says it: "sonnet" is "Sonnet".
pub fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters)
        .collect()
}

/// The switch for the cheat tools of the model in use or being set up.
pub fn cheats_toggle(ui: &mut Ui, on: bool, label: &str, actions: &mut Vec<Action>) {
    let mut cheats = on;
    let hint = "Lets the engineer run any Lua. The map must also allow cheats. Per model.";
    if toggle(ui, &mut cheats, label, hint).changed() {
        actions.push(Action::SetCheats(cheats));
    }
}

/// The one choice of a model's reasoning effort, wherever a model is chosen: the levels are the model's own, in its
/// program's order. Returns what was picked ("default": nothing is sent). A model with nothing to choose shows nothing,
/// or the line that says why.
pub fn effort_picker(
    ui: &mut Ui,
    salt: impl std::hash::Hash,
    choice: &EffortChoice,
) -> Option<String> {
    let mut picked = None;
    ui.vertical(|ui| {
        if !choice.levels.is_empty() {
            label_small(ui, "Effort");
            let default = match &choice.default {
                Some(d) => format!("Default ({})", capitalized(d)),
                None => "Default (the model's own)".into(),
            };
            let own = choice
                .own
                .as_ref()
                .filter(|o| choice.levels.iter().any(|l| l.id == **o));
            egui::ComboBox::from_id_salt(("effort", salt))
                .width(190.0)
                .selected_text(own.map_or_else(|| default.clone(), |o| capitalized(o)))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(own.is_none(), &default)
                        .hand()
                        .clicked()
                        && choice.own.is_some()
                    {
                        picked = Some("default".to_string());
                    }
                    for l in &choice.levels {
                        let here = own == Some(&l.id);
                        let mut r = ui.selectable_label(here, capitalized(&l.id)).hand();
                        if let Some(hint) = &l.hint {
                            r = r.on_hover_text(hint);
                        }
                        if r.clicked() && !here {
                            picked = Some(l.id.clone());
                        }
                    }
                })
                .response
                .hand();
        }
    });
    picked
}

/// What goes under a row with an effort choice: what it costs, and why a saved level isn't used.
pub fn effort_note(ui: &mut Ui, choice: &EffortChoice) {
    if !choice.levels.is_empty() {
        label_small(ui, "More effort is slower and uses more of your plan.");
    }
    if let Some(line) = &choice.line {
        label_small(ui, line);
    }
}

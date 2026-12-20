//! The window: sidebar (Status, Model & keys, Settings, Logs), the status pill, and the pages. `show` draws one frame
//! from a `ViewState` and returns what the owner asked (`Action`s); it holds no logic of its own beyond what is typed.
use crate::model::*;
use crate::openai::OpenaiForm;
use crate::theme::*;
use crate::widgets::*;
use crate::wizard::{self, Wizard};
use ai_engineer::commands::{KeyState, ProviderView, ServerInput};
use eframe::egui::{self, Color32, CornerRadius, Key, Margin, RichText, Stroke, Ui, Vec2};
use engineer_core::config::{Backend, HUMOR_LABELS, LocalApi};
use engineer_core::credentials::Slot;
use engineer_core::settings::UpdatePolicy;

#[derive(Default, Clone)]
pub struct ServerForm {
    pub url: String,
    pub model: String,
    pub context: String,
    pub key: String,
    pub local_api: Option<LocalApi>,
    pub models: LocalModels,
}

#[derive(Default, Clone)]
pub struct GameForm {
    pub host: String,
    pub port: String,
    pub password: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Confirm {
    RemoveKey(Slot),
}

pub struct UiState {
    pub page: Page,
    pub activity_open: bool,
    pub wizard: Option<Wizard>,
    /// The provider picked in the dropdowns (its models are the other dropdown's).
    pub provider: String,
    pub server: ServerForm,
    pub openai: OpenaiForm,
    pub game: GameForm,
    pub claude_key: String,
    pub claude_key_open: bool,
    pub confirm: Option<Confirm>,
    /// OpenCode's provider picked for a key, and the key typed (never kept past Connect).
    pub oc_provider: String,
    pub oc_key: String,
    /// The Logs page's engineer selector.
    pub log_filter: LogFilter,
    /// For fixtures and captures: scroll an anchor into view once (`openai-actions`), open a dropdown once (`provider`).
    pub scroll_to: Option<String>,
    pub open_dropdown: Option<String>,
    /// What the forms were last filled from: they refill when the saved settings change underneath.
    synced_for: String,
    pub copied: bool,
    /// How far the page's content ran past the window's width last frame (tests: it never should).
    pub overflow_x: f32,
    pub overflow_y: f32,
}

impl UiState {
    pub fn new() -> UiState {
        UiState {
            page: Page::Status,
            activity_open: false,
            wizard: None,
            provider: String::new(),
            server: ServerForm::default(),
            openai: OpenaiForm::default(),
            game: GameForm::default(),
            claude_key: String::new(),
            claude_key_open: false,
            confirm: None,
            oc_provider: String::new(),
            oc_key: String::new(),
            log_filter: LogFilter::All,
            scroll_to: None,
            open_dropdown: None,
            synced_for: String::new(),
            copied: false,
            overflow_x: 0.0,
            overflow_y: 0.0,
        }
    }

    fn sync(&mut self, view: &ViewState) {
        let o = &view.overview;
        let signature = format!(
            "{:?}{:?}{:?}{}",
            o.server, o.openai, o.game, o.active_provider_id
        );
        if signature == self.synced_for {
            return;
        }
        // (The first look keeps a provider that was already picked, as a fixture does.)
        let first = self.synced_for.is_empty() && !self.provider.is_empty();
        self.synced_for = signature;
        if let Some(s) = &o.server {
            let same_address = engineer_core::config::trim_url(&self.server.url) == s.url;
            let local_api = self.server.local_api.filter(|_| same_address);
            let models = if same_address {
                std::mem::take(&mut self.server.models)
            } else {
                LocalModels::default()
            };
            self.server = ServerForm {
                url: s.url.clone(),
                model: s.model.clone(),
                context: s.context.to_string(),
                key: String::new(),
                local_api,
                models,
            };
        }
        if let Some(s) = &o.openai {
            let mut f = OpenaiForm::from_view(s);
            // (The list stays while the address is the same one it was asked at.)
            if f.url == self.openai.url {
                f.models = std::mem::take(&mut self.openai.models);
            }
            self.openai = f;
        }
        if let Some((h, p)) = &o.game {
            self.game = GameForm {
                host: h.clone(),
                port: p.to_string(),
                password: String::new(),
            };
        }
        if !first {
            self.provider = o.active_provider_id.clone();
        }
    }
}

impl Default for UiState {
    fn default() -> Self {
        UiState::new()
    }
}

pub fn show(ctx: &egui::Context, st: &mut UiState, view: &ViewState) -> Vec<Action> {
    let mut actions = vec![];
    st.sync(view);
    if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Q)) {
        actions.push(Action::Quit);
    }
    if ctx.input(|i| i.key_pressed(Key::F5)) {
        actions.push(Action::RefreshModels);
    }
    if st.wizard.is_some() {
        wizard::show(ctx, st, view, &mut actions);
        return actions;
    }
    egui::SidePanel::left("nav")
        .exact_width(176.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(Margin::same(12))
                .stroke(Stroke::new(1.0_f32, BORDER)),
        )
        .show(ctx, |ui| sidebar(ui, st, view));
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(24, 14)),
        )
        .show(ctx, |ui| {
            let out = egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| match st.page {
                    Page::Status => status_page(ui, st, view, &mut actions),
                    Page::Model => model_page(ui, st, view, &mut actions),
                    Page::Settings => settings_page(ui, st, view, &mut actions),
                    Page::Logs => logs_page(ui, st, view, &mut actions),
                });
            st.overflow_x = out.content_size.x - out.inner_rect.width();
            st.overflow_y = out.content_size.y - out.inner_rect.height();
        });
    actions
}

fn state_color(view: &ViewState) -> Color32 {
    match view.run {
        RunState::Stopped => MUTED,
        RunState::Starting => WARN,
        RunState::Running => OK,
    }
}

fn sidebar(ui: &mut Ui, st: &mut UiState, view: &ViewState) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), ACCENT);
        centered_text(ui, rect, "A", ON_ACCENT);
        ui.label(RichText::new("AI Engineer").strong().size(15.0));
    });
    ui.add_space(14.0);
    for (page, label) in [
        (Page::Status, "Status"),
        (Page::Model, "Model & keys"),
        (Page::Settings, "Settings"),
        (Page::Logs, "Logs"),
    ] {
        let on = st.page == page;
        let look = Look {
            fill: if on { ACCENT_BG } else { PANEL },
            hover: if on { ACCENT_BG } else { HOVER_FILL },
            press: if on { ACCENT_BG } else { BG },
            edge: if on { ACCENT } else { PANEL },
            edge_hover: ACCENT,
            edge_width: 1.0,
            text: if on { TEXT } else { MUTED },
            radius: 6,
            left: true,
        };
        let r = styled_button(ui, label, Vec2::new(ui.available_width(), 34.0), &look);
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, label)
        });
        if r.clicked() {
            st.page = page;
        }
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        label_small(ui, &format!("v{}", view.version));
        // (Bottom-up: what is added first is lowest, so the pending choice sits under the model in use.)
        if let Some(p) = view.pending_choice(&st.provider) {
            ui.add(
                egui::Label::new(RichText::new(format!(">> {p}")).small().color(WARN)).truncate(),
            );
        }
        ui.add(egui::Label::new(muted(view.sidebar_model_line()).small()).wrap());
        ui.horizontal(|ui| {
            dot(ui, state_color(view));
            ui.label(RichText::new(view.state_word()).strong());
        });
        ui.separator();
    });
}

fn status_page(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    heading(ui, "Status");
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    dot(ui, state_color(view));
                    ui.label(RichText::new(view.state_word()).heading().strong());
                });
                ui.label(muted(view.next_step()));
            });
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::TOP),
                |ui| match view.run {
                    RunState::Stopped => {
                        let ready = view.blocked().is_none();
                        if ui
                            .add_enabled_ui(ready, |ui| accent_button(ui, "Start"))
                            .inner
                            .clicked()
                        {
                            if view.overview.needs_setup {
                                actions.push(Action::DetectGame);
                                st.wizard = Some(Wizard::new(view));
                            } else {
                                actions.push(Action::Start);
                            }
                        }
                    }
                    _ => {
                        if danger_button(ui, "Stop").clicked() {
                            actions.push(Action::Stop);
                        }
                    }
                },
            );
        });
        ui.separator();
        egui::Grid::new("facts")
            .num_columns(2)
            .min_col_width(200.0)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                let game = match &view.game {
                    GameLink::Connected { host, port } => {
                        ("Connected", format!("{host}:{port}"), OK)
                    }
                    GameLink::Waiting => ("Waiting", "for Factorio".into(), WARN),
                    GameLink::Disconnected => ("Not connected", String::new(), MUTED),
                };
                ui.vertical(|ui| {
                    label_small(ui, "Game");
                    ui.horizontal(|ui| {
                        dot(ui, game.2);
                        ui.label(
                            RichText::new(format!("{} {}", game.0, game.1).trim().to_string())
                                .color(game.2),
                        );
                    });
                });
                ui.vertical(|ui| {
                    label_small(ui, "Paired player");
                    ui.label(view.paired.clone().unwrap_or_else(|| "Nobody yet".into()));
                });
                ui.end_row();
                ui.vertical(|ui| {
                    label_small(ui, "Provider · model");
                    ui.add(
                        egui::Label::new(view.model_line()).wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
                ui.vertical(|ui| {
                    label_small(ui, "Doing now");
                    ui.label(view.doing.clone().unwrap_or_else(|| "Nothing".into()));
                });
                ui.end_row();
            });
    });
    if let Some(m) = view.mod_status.as_ref().filter(|m| m.mismatch()) {
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "The Factorio mod installed is {}, this app is {}: protocol mismatch likely. Install the matching mod in Settings > Factorio mod.",
                m.installed_version().unwrap_or("unknown"),
                m.app
            ))
            .color(WARN),
        );
    }
    // Several engineers: each one's own state (busy, waiting for the model server's slot, idle), by number, name and id.
    if view.engineers.len() > 1 {
        ui.add_space(8.0);
        for row in &view.engineers {
            let (state, color) = match row.state {
                ai_engineer::events::EngineerState::Idle => ("idle", MUTED),
                ai_engineer::events::EngineerState::Busy => ("busy", ACCENT),
                ai_engineer::events::EngineerState::Waiting => ("waiting for the model", WARN),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("#{} {} (id {})", row.number, row.name, row.id))
                        .strong()
                        .color(engineer_color(row.number)),
                );
                ui.label(RichText::new(state).color(color));
                ui.label(
                    RichText::new(format!(
                        "· {}{}",
                        row.model_label,
                        if row.own_model { "" } else { " (default)" }
                    ))
                    .small()
                    .color(MUTED),
                );
                if !row.doing.is_empty() && row.state != ai_engineer::events::EngineerState::Idle {
                    ui.label(RichText::new(row.doing.clone()).small().color(MUTED));
                }
            });
        }
    }
    if let Some(b) = &view.error {
        ui.add_space(8.0);
        banner(ui, ERROR, |ui| {
            // The text takes the full width; the buttons have a row of their own (no collision at any width).
            ui.label(
                RichText::new(format!("Last error · {}", b.time))
                    .color(ERROR)
                    .strong(),
            );
            ui.label(&b.text);
            ui.horizontal(|ui| {
                if button(ui, "Open log").clicked() {
                    st.page = Page::Logs;
                }
                if button(ui, "Dismiss").clicked() {
                    actions.push(Action::DismissError);
                }
            });
        });
    }
    ui.add_space(8.0);
    card(ui, |ui| {
        section_title(ui, "Pairing");
        match (&view.pairing_code, &view.paired) {
            (Some(code), _) => {
                ui.label(muted("Type this in the game chat to pair:"));
                ui.horizontal(|ui| {
                    let text = format!("/ai-pair {code}");
                    ui.label(RichText::new(&text).monospace().size(18.0).color(ACCENT));
                    if button(ui, if st.copied { "Copied" } else { "Copy" }).clicked() {
                        ui.ctx().copy_text(text);
                        st.copied = true;
                    }
                });
            }
            (None, Some(owner)) => {
                ui.label(muted(format!(
                    "Paired with {owner}: their engineer plays with this app's models."
                )));
                if button(ui, "Unpair").clicked() {
                    actions.push(Action::Unpair);
                }
                ui.label(muted("Unpair lets them go (their engineers stay in the game) and gives a new code to type."));
            }
            (None, None) => {
                ui.label(muted("When the app is running and connected, the code to type in the game appears here."));
            }
        }
    });
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section_title(ui, "Model");
            ui.label(muted("Changes apply after the current turn ends."));
        });
        provider_model_pickers(ui, st, view, actions);
        if link(ui, "Need another key or server? Model & keys >>").clicked() {
            st.page = Page::Model;
        }
    });
    ui.add_space(8.0);
    // Recent activity: the last five actions, closed unless opened.
    let header = egui::CollapsingHeader::new(RichText::new("Recent activity").strong())
        .open(Some(st.activity_open));
    let r = header.show(ui, |ui| {
        let recent = view.recent();
        if recent.is_empty() {
            ui.label(muted("Nothing yet in this run."));
        }
        for line in recent {
            log_line(ui, line);
        }
        if link(ui, "See all >>").clicked() {
            st.page = Page::Logs;
        }
    });
    r.header_response.clone().hand();
    if r.header_response.clicked() {
        st.activity_open = !st.activity_open;
    }
}

fn provider_label(p: &ProviderView) -> String {
    match &p.unavailable {
        Some(why) => format!("{} ({why})", p.label),
        None => p.label.clone(),
    }
}

/// The two dropdowns, provider then its models: choosing a model applies it at once.
fn provider_model_pickers(
    ui: &mut Ui,
    st: &mut UiState,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
    let o = &view.overview;
    if st.provider.is_empty() {
        st.provider = o
            .providers
            .iter()
            .find(|p| p.unavailable.is_none())
            .map(|p| p.id.clone())
            .unwrap_or_default();
    }
    let selected = o.providers.iter().find(|p| p.id == st.provider);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            label_small(ui, "Provider");
            // (A fixture can ask for the list open: the id has to be made in the ui the ComboBox is in.)
            // (The ComboBox's own id: its salt is an `Id`, which hashes differently from the same text.)
            if st.open_dropdown.as_deref() == Some("provider") {
                let id = ui
                    .make_persistent_id(egui::Id::new("provider"))
                    .with("popup");
                if !egui::Popup::is_id_open(ui.ctx(), id) {
                    egui::Popup::open_id(ui.ctx(), id);
                    ui.ctx().request_repaint();
                }
            }
            egui::ComboBox::from_id_salt("provider")
                .width(220.0)
                .selected_text(
                    selected
                        .map(provider_label)
                        .unwrap_or_else(|| "Choose a provider".into()),
                )
                .show_ui(ui, |ui| {
                    for p in &o.providers {
                        let r = ui
                            .add_enabled(
                                p.unavailable.is_none(),
                                egui::Button::selectable(st.provider == p.id, provider_label(p)),
                            )
                            .hand();
                        if r.clicked() {
                            st.provider = p.id.clone();
                        }
                    }
                })
                .response
                .hand();
        });
        ui.vertical(|ui| {
            label_small(ui, "Model");
            let current =
                selected.and_then(|p| p.models.iter().find(|m| m.name == o.active_profile));
            egui::ComboBox::from_id_salt("model")
                .width(220.0)
                .selected_text(
                    current
                        .map(|m| m.label.clone())
                        .unwrap_or_else(|| match selected {
                            Some(p) if p.unavailable.is_some() => "Needs a key first".into(),
                            _ => "Choose a model".into(),
                        }),
                )
                .show_ui(ui, |ui| {
                    for m in selected.map(|p| p.models.as_slice()).unwrap_or(&[]) {
                        let in_use = m.name == o.active_profile;
                        let text = if in_use {
                            format!("{}   (in use)", m.label)
                        } else if !m.saved {
                            format!("{}   (new)", m.label)
                        } else {
                            m.label.clone()
                        };
                        if ui.selectable_label(in_use, text).hand().clicked() && !in_use {
                            actions.push(Action::ChooseModel(m.name.clone()));
                        }
                    }
                    ui.separator();
                    if link(ui, "↻ Refresh list").clicked() {
                        actions.push(Action::RefreshModels);
                    }
                })
                .response
                .hand();
        });
    });
    if let Some(p) = selected
        && p.models.is_empty()
        && p.unavailable.is_none()
    {
        ui.label(muted("No models found for this provider yet."));
    }
}

/// Each engineer's own model: one drop-down per engineer (a model of its own, or the default again). Only while the app is running
/// with engineers (the app switches it at the engineer's next turn boundary).
fn engineer_models(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
    if view.engineers.is_empty() {
        return;
    }
    ui.add_space(8.0);
    label_small(ui, "Engineers (each can have a model of its own):");
    for row in &view.engineers {
        ui.horizontal(|ui| {
            ui.label(format!("#{} {} (id {})", row.number, row.name, row.id));
            let shown = match &row.switching {
                Some(n) => format!("-> {n}"),
                None if row.own_model => row.model_label.clone(),
                None => format!("{} (default)", row.model_label),
            };
            egui::ComboBox::from_id_salt(("engineer-model", row.id))
                .width(260.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(!row.own_model, "Follow the default")
                        .hand()
                        .clicked()
                        && row.own_model
                    {
                        actions.push(Action::SetEngineerModel {
                            engineer: row.id,
                            name: None,
                        });
                    }
                    ui.separator();
                    for p in &view.overview.providers {
                        for m in &p.models {
                            let here = row.own_model && m.name == row.model;
                            if p.unavailable.is_none()
                                && ui
                                    .selectable_label(here, format!("{} · {}", p.label, m.label))
                                    .hand()
                                    .clicked()
                                && !here
                            {
                                actions.push(Action::SetEngineerModel {
                                    engineer: row.id,
                                    name: Some(m.name.clone()),
                                });
                            }
                        }
                    }
                })
                .response
                .hand();
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn key_row(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    state: KeyState,
    slot: Slot,
    input: &mut String,
    open: &mut bool,
    st_confirm: &mut Option<Confirm>,
    urgent: bool,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(label).strong());
    label_small(ui, hint);
    let (text, color) = match state {
        KeyState::Saved => (
            "Set (stored in your system's credential store; never shown)",
            OK,
        ),
        KeyState::FromEnvironment => ("Set from an environment variable (never shown)", OK),
        KeyState::NotSet if urgent => ("Not set: needed to use this model", WARN),
        KeyState::NotSet => ("Not set", MUTED),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).color(color));
        if state != KeyState::FromEnvironment {
            let label = if state == KeyState::NotSet {
                "Set key…"
            } else {
                "Replace…"
            };
            let r = if urgent {
                accent_button(ui, label)
            } else {
                button(ui, label)
            };
            if r.clicked() {
                *open = true;
            }
            if state == KeyState::Saved && slot != Slot::Rcon && button(ui, "Remove").clicked() {
                *st_confirm = Some(Confirm::RemoveKey(slot));
            }
        }
    });
    if *open {
        ui.horizontal(|ui| {
            let edit = ui.add(field(input, "Paste the key", 200.0).password(true));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (accent_button(ui, "Save key").clicked() || enter) && !input.trim().is_empty() {
                actions.push(Action::SetKey {
                    slot,
                    value: Some(std::mem::take(input)),
                });
                *open = false;
            }
            if button(ui, "Cancel").clicked() {
                input.clear();
                *open = false;
            }
        });
    }
}

fn confirm_remove(ui: &mut Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    let Some(Confirm::RemoveKey(slot)) = st.confirm else {
        return;
    };
    banner(ui, WARN, |ui| {
        ui.label("Remove this key? The model that uses it stops working until you set one again.");
        ui.horizontal(|ui| {
            if danger_button(ui, "Remove").clicked() {
                actions.push(Action::SetKey { slot, value: None });
                st.confirm = None;
            }
            if button(ui, "Keep it").clicked() {
                st.confirm = None;
            }
        });
    });
}

fn model_page(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    let o = &view.overview;
    heading(ui, "Model & keys");
    label_small(
        ui,
        "Default model: new engineers start with it, and so does every engineer without a model of its own.",
    );
    provider_model_pickers(ui, st, view, actions);
    engineer_models(ui, view, actions);
    ui.horizontal(|ui| {
        label_small(ui, "Detected on this computer:");
        if link(ui, "Refresh").clicked() {
            actions.push(Action::RefreshModels);
        }
    });
    // One row while the pills fit, then the next (a pill is a layout of its own and doesn't wrap by itself, so the
    // rows are cut here by measuring each).
    let texts: Vec<(String, bool)> = view
        .found
        .iter()
        .map(|f| {
            (
                format!(
                    "{} {}",
                    f.label,
                    if f.present { "found" } else { "not found" }
                ),
                f.present,
            )
        })
        .collect();
    let room = ui.available_width();
    let widths: Vec<f32> = texts
        .iter()
        .map(|(t, _)| {
            let galley = ui.ctx().fonts_mut(|f| {
                f.layout_no_wrap(t.clone(), egui::TextStyle::Small.resolve(ui.style()), TEXT)
            });
            // text + dot + inner margins + borders + the gap between pills
            galley.size().x + 10.0 + 5.0 + 16.0 + 2.0 + 8.0
        })
        .collect();
    let mut i = 0;
    while i < texts.len() {
        let mut j = i;
        let mut used = 0.0;
        while j < texts.len() && (j == i || used + widths[j] <= room) {
            used += widths[j];
            j += 1;
        }
        ui.horizontal(|ui| {
            for (t, present) in &texts[i..j] {
                chip(ui, if *present { OK } else { MUTED }, t);
            }
        });
        i = j;
    }
    if let Some(p) = o
        .providers
        .iter()
        .find(|p| p.unavailable.is_some() && p.id == "claude")
    {
        ui.label(
            RichText::new(format!(
                "{} {}: set its key below before it can be chosen.",
                p.label,
                p.unavailable.clone().unwrap_or_default()
            ))
            .color(WARN),
        );
    }
    ui.add_space(6.0);
    confirm_remove(ui, st, actions);
    let key_of = |slot: Slot| {
        o.keys
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, k)| *k)
            .unwrap_or(KeyState::NotSet)
    };
    // Claude: its key.
    let claude_needs_key = key_of(Slot::Anthropic) == KeyState::NotSet
        && o.providers
            .iter()
            .any(|p| p.id == "claude" && p.unavailable.is_some())
        && (st.provider == "claude" || o.active_provider_id == "claude");
    card(ui, |ui| {
        section_title(ui, "Claude API");
        let mut open = st.claude_key_open;
        let mut input = std::mem::take(&mut st.claude_key);
        let mut confirm = st.confirm;
        key_row(
            ui,
            "API key",
            "Created at console.anthropic.com. Usage is billed to your account.",
            key_of(Slot::Anthropic),
            Slot::Anthropic,
            &mut input,
            &mut open,
            &mut confirm,
            claude_needs_key,
            actions,
        );
        (st.claude_key_open, st.claude_key, st.confirm) = (open, input, confirm);
    });
    ui.add_space(8.0);
    // The OpenAI-compatible API: set up here, then chosen from the provider list like any other.
    card(ui, |ui| {
        section_title(ui, "OpenAI-compatible API");
        label_small(
            ui,
            "OpenAI, OpenRouter or any server with the Chat Completions API. Usage is billed to the key you give.",
        );
        let key = key_of(Slot::Openai);
        let saved_url = o.openai.as_ref().map(|s| s.url.clone());
        st.openai.show(
            ui,
            key,
            saved_url.as_deref(),
            ModelsTarget::Page,
            "page",
            None,
            actions,
        );
        let actions_row = ui.horizontal(|ui| {
            if accent_button(ui, "Use this API").clicked() {
                match st.openai.problem() {
                    Some(p) => st.openai.error = Some(p),
                    None => {
                        actions.push(Action::SaveServer(st.openai.input()));
                        st.openai.key.clear();
                    }
                }
            }
            if key == KeyState::Saved && button(ui, "Remove key").clicked() {
                st.confirm = Some(Confirm::RemoveKey(Slot::Openai));
            }
        });
        if st.scroll_to.as_deref() == Some("openai-actions") {
            st.scroll_to = None;
            // At once and before anything is painted: no animation, and the pass is run again with the new offset.
            ui.scroll_to_rect_animation(
                actions_row.response.rect,
                Some(egui::Align::BOTTOM),
                egui::style::ScrollAnimation::none(),
            );
            ui.ctx().request_discard("fixture scroll");
        }
    });
    ui.add_space(8.0);
    // OpenCode, apart from the owner's own: its free models share a small quota; a provider signed in to adds its own.
    if view.opencode.installed {
        let oc = &view.opencode;
        let rect = card(ui, |ui| {
            section_title(ui, "OpenCode");
            label_small(
                ui,
                "OpenCode runs in a space of its own inside this app and uses the API keys you saved in your own OpenCode (read only; your OpenCode is never changed). For a sign-in account (OAuth) it asks you to sign in once for the app.",
            );
            label_small(
                ui,
                "Its free models share a small quota that can run out. Sign in to a provider to use your own account, or use OpenCode with your local server.",
            );
            if oc.signed.is_empty() {
                ui.label(muted("Signed in to: no provider yet"));
            }
            for (id, name) in &oc.signed {
                ui.horizontal(|ui| {
                    ui.label(format!("Signed in to {name}"));
                    if button(ui, "Sign out").clicked() {
                        actions.push(Action::OpenCodeSignOut {
                            integration: id.clone(),
                        });
                    }
                });
            }
            ui.add_space(4.0);
            label_small(ui, "Sign in to a provider with an API key");
            if oc.integrations.is_empty() {
                if button(ui, "Load the provider list").clicked() {
                    actions.push(Action::OpenCodeLoadProviders);
                }
                label_small(ui, "OpenCode takes a few seconds to list its providers.");
            } else {
                if !oc.integrations.iter().any(|i| i.id == st.oc_provider) {
                    st.oc_provider = oc.integrations[0].id.clone();
                }
                let picked = oc.integrations.iter().find(|i| i.id == st.oc_provider);
                {
                    egui::ComboBox::from_id_salt("oc-provider")
                        .width(200.0)
                        .selected_text(picked.map(|p| p.name.clone()).unwrap_or_default())
                        .show_ui(ui, |ui| {
                            for i in &oc.integrations {
                                let text = if i.key_ok {
                                    i.name.clone()
                                } else {
                                    format!("{} (terminal)", i.name)
                                };
                                if ui
                                    .selectable_label(st.oc_provider == i.id, text)
                                    .hand()
                                    .clicked()
                                {
                                    st.oc_provider = i.id.clone();
                                }
                            }
                        })
                        .response
                        .hand();
                    if picked.is_some_and(|p| p.key_ok) {
                        ui.horizontal(|ui| {
                            ui.add(field(&mut st.oc_key, "API key", 240.0).password(true));
                            let ready = !st.oc_key.trim().is_empty();
                            if ui
                                .add_enabled_ui(ready, |ui| accent_button(ui, "Connect"))
                                .inner
                                .clicked()
                            {
                                actions.push(Action::OpenCodeConnect {
                                    integration: st.oc_provider.clone(),
                                    key: Secret(std::mem::take(&mut st.oc_key)),
                                });
                            }
                        });
                    }
                }
                if picked.is_some_and(|p| !p.key_ok) {
                    label_small(
                        ui,
                        "This one signs in with an account or more than a key: use the terminal button below.",
                    );
                }
                label_small(
                    ui,
                    "The key goes straight to OpenCode in its own space and is never shown again.",
                );
            }
            ui.add_space(4.0);
            let row = ui.horizontal(|ui| {
                if button(ui, "Sign in with a terminal…").clicked() {
                    actions.push(Action::OpenCodeLogin);
                }
                if button(ui, "Refresh").clicked() {
                    actions.push(Action::OpenCodeRefresh);
                }
            });
            if !oc.has_terminal {
                label_small(
                    ui,
                    "No terminal program was found to open: in a terminal, run `ai-engineer opencode login`.",
                );
            } else {
                label_small(
                    ui,
                    "For account sign-ins (OpenCode's own, GitHub…): a terminal opens; this page updates when you are done.",
                );
            }
            let _ = row;
            ui.min_rect()
        });
        if st.scroll_to.as_deref() == Some("opencode") {
            st.scroll_to = None;
            ui.scroll_to_rect_animation(
                rect,
                Some(egui::Align::BOTTOM),
                egui::style::ScrollAnimation::none(),
            );
            ui.ctx().request_discard("fixture scroll");
        }
        ui.add_space(8.0);
    }
    // The local server in use.
    if let Some(server) = o.server.as_ref().filter(|s| s.backend == Backend::Local) {
        let (title, slot) = match server.backend {
            Backend::Local => ("Local server", Slot::Local),
            Backend::Openai => ("OpenAI-compatible server", Slot::Openai),
        };
        card(ui, |ui| {
            section_title(ui, title);
            label_small(ui, "Server address");
            ui.add(field(&mut st.server.url, "", 340.0));
            local_api_picker(ui, &mut st.server.local_api);
            st.server.models.show(
                ui,
                &st.server.url,
                &st.server.key,
                &mut st.server.model,
                ModelsTarget::LocalPage(st.server.local_api),
                330.0,
                actions,
            );
            label_small(ui, engineer_core::config::LOCAL_CONTEXT_LABEL);
            ui.add(field(&mut st.server.context, "", 100.0));
            crate::widgets::context_note(ui, &st.server.context, server.think);
            ui.label(
                RichText::new(format!(
                    "Server key: {}",
                    match key_of(slot) {
                        KeyState::Saved => "set (never shown)",
                        KeyState::FromEnvironment => "from an environment variable",
                        KeyState::NotSet => "not set (most local servers ask for none)",
                    }
                ))
                .small(),
            );
            ui.add(
                field(
                    &mut st.server.key,
                    "New key (empty keeps the saved one)",
                    340.0,
                )
                .password(true),
            );
            let mut think = server.think;
            if toggle(
                ui,
                &mut think,
                "Let the model think",
                "Fewer mistakes, but each action can take a minute.",
            )
            .changed()
            {
                actions.push(Action::SetThink(think));
            }
            let mut cheats = o.cheats.unwrap_or(false);
            if toggle(
                ui,
                &mut cheats,
                "Offer cheats to this model",
                "Lets the engineer run any Lua. The map must also allow cheats. Per model.",
            )
            .changed()
            {
                actions.push(Action::SetCheats(cheats));
            }
            if accent_button(ui, "Save server").clicked() {
                let key = Some(std::mem::take(&mut st.server.key)).filter(|k| !k.trim().is_empty());
                actions.push(Action::SaveServer(ServerInput {
                    backend: server.backend,
                    local_api: st.server.local_api,
                    url: st.server.url.clone(),
                    model: st.server.model.clone(),
                    context: st.server.context.trim().parse().unwrap_or(0),
                    think: server.think,
                    key,
                    effort: None,
                }));
            }
        });
    } else if o.active_provider_id == "claude"
        || o.active_provider_id.starts_with("claude-")
        || o.active_provider_id == "codex"
        || o.active_provider_id == "opencode"
        || o.active_provider_id.starts_with("openai")
    {
        card(ui, |ui| {
            let mut cheats = o.cheats.unwrap_or(false);
            if toggle(
                ui,
                &mut cheats,
                "Offer cheats to this model",
                "Lets the engineer run any Lua. The map must also allow cheats. Per model.",
            )
            .changed()
            {
                actions.push(Action::SetCheats(cheats));
            }
        });
    }
    notice_line(ui, view);
}

fn notice_line(ui: &mut Ui, view: &ViewState) {
    if let Some(busy) = &view.busy {
        ui.label(muted(format!("{busy}…")));
    }
    if let Some(n) = &view.notice {
        ui.label(RichText::new(&n.text).color(if n.ok { OK } else { ERROR }));
    }
}

fn settings_page(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    let o = &view.overview;
    heading(ui, "Settings");
    let game_summary = match &view.game {
        GameLink::Connected { .. } => "Connected".to_string(),
        _ => "Not connected".to_string(),
    };
    egui::CollapsingHeader::new(
        RichText::new(format!("Game connection   {game_summary}")).strong(),
    )
    .default_open(!matches!(view.game, GameLink::Connected { .. }))
    .show(ui, |ui| {
        if let Some(f) = &view.factorio {
            card(ui, |ui| {
                ui.label(RichText::new(format!("Factorio settings found ({})", f.source)).strong());
                label_small(ui, &f.path);
                ui.label(format!("RCON is on at {}:{}", f.host, f.port));
                label_small(ui, engineer_core::rcon::RESTART_HINT);
                ui.horizontal(|ui| {
                    if button(ui, "Use these").clicked() {
                        st.game.host = f.host.clone();
                        st.game.port = f.port.to_string();
                        actions.push(Action::SaveGame {
                            host: f.host.clone(),
                            port: f.port,
                            password: Some(f.password.clone()),
                        });
                    }
                    if button(ui, "Detect again").clicked() {
                        actions.push(Action::DetectGame);
                    }
                });
            });
        } else if button(ui, "Detect Factorio's settings").clicked() {
            actions.push(Action::DetectGame);
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                label_small(ui, "Host");
                ui.add(field(&mut st.game.host, "", 140.0));
            });
            ui.vertical(|ui| {
                label_small(ui, "Port");
                ui.add(field(&mut st.game.port, "", 70.0));
            });
            ui.vertical(|ui| {
                label_small(ui, "RCON password");
                ui.add(
                    field(&mut st.game.password, "empty keeps the saved one", 190.0).password(true),
                );
            });
        });
        if accent_button(ui, "Save connection").clicked() {
            let port = st.game.port.trim().parse::<i64>().unwrap_or(0);
            actions.push(Action::SaveGame {
                host: st.game.host.clone(),
                port,
                password: Some(std::mem::take(&mut st.game.password))
                    .filter(|p| !p.trim().is_empty()),
            });
        }
    })
    .header_response
    .hand();
    ui.add_space(6.0);
    let summary = format!(
        "Humor: {} · Effort: {}",
        HUMOR_LABELS[o.humor as usize]
            .split(':')
            .next()
            .unwrap_or(""),
        o.effort
    );
    egui::CollapsingHeader::new(RichText::new(format!("Engineer   {summary}")).strong()).default_open(false).show(ui, |ui| {
        label_small(ui, "Its name is set in game with /ai name <name>; it answers to it from its next turn.");
        label_small(ui, "Humor");
        let mut h = o.humor as usize;
        if segmented(ui, &mut h, &["None", "Dry", "Witty", "Banter"]) {
            actions.push(Action::SetHumor(h as i64));
        }
        label_small(ui, "Effort (Claude models and coding CLIs)");
        let mut e = ["low", "medium", "high"].iter().position(|x| *x == o.effort).unwrap_or(1);
        if segmented(ui, &mut e, &["Low", "Medium", "High"]) {
            actions.push(Action::SetEffort(["low", "medium", "high"][e].into()));
        }
        if let Some(c) = o.cheats {
            let mut cheats = c;
            if toggle(ui, &mut cheats, "Offer cheats to the active model", "Lets the engineer run any Lua. The map must also allow cheats. Per model.").changed() {
                actions.push(Action::SetCheats(cheats));
            }
        }
        if let Some(t) = o.think {
            let mut think = t;
            if toggle(ui, &mut think, "Let the active model think", "Fewer mistakes, but each action can take a minute.").changed() {
                actions.push(Action::SetThink(think));
            }
        }
    }).header_response.hand();
    ui.add_space(6.0);
    mod_card(ui, view, actions);
    ui.add_space(6.0);
    egui::CollapsingHeader::new(RichText::new("App & updates").strong()).default_open(true).show(ui, |ui| {
        label_small(ui, if view.tray_host { "Closing the window keeps the app running in the tray (Quit is in the tray menu)." } else { "No tray was found here: closing the window minimizes it instead." });
        let mut on = o.start_with_os;
        if toggle(ui, &mut on, "Start with my computer", "Adds the app to your login.").changed() {
            actions.push(Action::SetStartWithOs(on));
        }
        label_small(ui, "Updates");
        let mut p = match o.updates {
            UpdatePolicy::Auto => 0,
            UpdatePolicy::Notify => 1,
            UpdatePolicy::Off => 2,
        };
        if segmented(ui, &mut p, &["Automatic", "Tell me", "Off"]) {
            actions.push(Action::SetUpdatePolicy([UpdatePolicy::Auto, UpdatePolicy::Notify, UpdatePolicy::Off][p]));
        }
        ui.horizontal(|ui| {
            ui.label(muted(format!("Version {} · {}", view.version, view.checked_text())));
            if button(ui, "Check now").clicked() {
                actions.push(Action::CheckUpdates);
            }
        });
        if let Some(u) = &view.update {
            ui.label(u);
        }
        update_controls(ui, view, actions);
        ui.separator();
        if button(ui, "Run setup again…").clicked() {
            actions.push(Action::DetectGame);
            st.wizard = Some(Wizard::new(view));
        }
    }).header_response.hand();
    notice_line(ui, view);
}

/// Settings > Factorio mod: what is installed against what this app ships, and the two buttons.
fn mod_card(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
    let status = view.mod_status.as_ref();
    let summary = match status {
        Some(m) if m.mismatch() => "needs updating",
        Some(m) if m.installed.is_empty() => "not installed",
        Some(_) => "up to date",
        None => "",
    };
    egui::CollapsingHeader::new(RichText::new(format!("Factorio mod   {summary}")).strong())
        .default_open(status.is_some_and(|m| m.mismatch() || m.installed.is_empty()))
        .show(ui, |ui| {
            let Some(m) = status else {
                label_small(ui, "Looking for Factorio's mods folder…");
                return;
            };
            ui.label(format!(
                "Installed: {}",
                m.installed_version().unwrap_or("not installed")
            ));
            ui.label(format!("This app: {}", m.app));
            label_small(
                ui,
                &format!(
                    "Mods folder: {}{}",
                    m.dir.display(),
                    if m.dir_exists { "" } else { " (not found)" }
                ),
            );
            if m.mismatch() {
                ui.label(
                    RichText::new("The installed mod differs from this app's: protocol mismatch likely.")
                        .color(WARN),
                );
            } else if !m.installed.is_empty() {
                ui.label(RichText::new("The installed mod matches this app.").color(OK));
            }
            ui.horizontal(|ui| {
                let label = if m.installed.is_empty() { "Install mod" } else { "Install/Update mod" };
                if ui
                    .add_enabled_ui(m.dir_exists, |ui| accent_button(ui, label))
                    .inner
                    .clicked()
                {
                    actions.push(Action::InstallMod);
                }
                if button(ui, "Save zip for friends…").clicked() {
                    actions.push(Action::SaveModZip);
                }
            });
            label_small(ui, "Restart Factorio after installing. Everyone in a multiplayer game needs the same zip; it is saved to your Downloads folder.");
        })
        .header_response
        .hand();
    notice_line(ui, view);
}

fn logs_page(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    heading(ui, "Logs");
    let engineers = view.log_engineers();
    // The selector: everything, the app's own lines, or one engineer's (a choice that no longer exists falls back to All).
    if let LogFilter::Engineer(id) = st.log_filter
        && !engineers.iter().any(|(i, _, _)| *i == id)
    {
        st.log_filter = LogFilter::All;
    }
    let shown = |f: LogFilter| match f {
        LogFilter::All => "All".to_string(),
        LogFilter::General => "General (the app's own)".to_string(),
        LogFilter::Engineer(id) => engineers
            .iter()
            .find(|(i, _, _)| *i == id)
            .map(|(i, n, name)| format!("#{n} {name} (id {i})"))
            .unwrap_or_else(|| "All".into()),
    };
    let lines = view.filtered_logs(st.log_filter);
    ui.horizontal_wrapped(|ui| {
        label_small(ui, "Show");
        egui::ComboBox::from_id_salt("log-filter")
            .width(260.0)
            .selected_text(shown(st.log_filter))
            .show_ui(ui, |ui| {
                let mut options = vec![LogFilter::All];
                if !engineers.is_empty() {
                    options.push(LogFilter::General);
                }
                options.extend(engineers.iter().map(|(id, _, _)| LogFilter::Engineer(*id)));
                for f in options {
                    if ui
                        .selectable_label(st.log_filter == f, shown(f))
                        .hand()
                        .clicked()
                    {
                        st.log_filter = f;
                    }
                }
            })
            .response
            .hand();
        if button(ui, "Copy").clicked() {
            ui.ctx().copy_text(
                lines
                    .iter()
                    .map(|l| l.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        if button(ui, "Open folder").clicked() {
            actions.push(Action::OpenLogFolder);
        }
    });
    label_small(
        ui,
        "The last lines of the app's log. Each engineer's lines carry its number and name.",
    );
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            if lines.is_empty() {
                ui.label(muted(if view.logs.is_empty() {
                    "Nothing logged yet."
                } else {
                    "Nothing logged for this selection yet."
                }));
            }
            for line in lines {
                log_line(ui, line);
            }
        });
}

/// Install / roll back, as far as this copy can update itself (else the reason, in words).
fn update_controls(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
    let su = &view.self_update;
    if let Some(v) = &su.available {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Version {v} is available.")).color(ACCENT));
            let can = su.off.is_none() && su.staged.is_none() && su.restart.is_none();
            if ui
                .add_enabled_ui(can, |ui| accent_button(ui, "Install update"))
                .inner
                .clicked()
            {
                actions.push(Action::InstallUpdate);
            }
        });
    }
    if let Some(s) = &su.staged {
        ui.label(
            RichText::new(format!("Ready: {s} is installed when you quit the app.")).color(OK),
        );
    }
    if let Some(path) = &su.restart {
        ui.horizontal(|ui| {
            ui.label(RichText::new("The new version is saved and verified.").color(OK));
            if accent_button(ui, "Restart now").clicked() {
                actions.push(Action::RestartIntoUpdate);
            }
        });
        label_small(ui, &path.display().to_string());
    }
    if su.interrupted {
        ui.label(
            RichText::new(
                "An update was interrupted. Quit the app and run `ai-engineer update repair`.",
            )
            .color(WARN),
        );
    }
    if let Some(why) = &su.off {
        label_small(ui, &format!("This copy doesn't update itself: {why}"));
    }
    if let Some(p) = &su.previous {
        ui.horizontal(|ui| {
            label_small(ui, &format!("The previous version ({p}) is kept."));
            if su.staged.is_none() && button(ui, "Roll back").clicked() {
                actions.push(Action::Rollback);
            }
        });
    }
}

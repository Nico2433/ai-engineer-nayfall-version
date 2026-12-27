//! The window: sidebar (Status, Model & keys, Settings, Logs), the status pill, and the pages. `show` draws one frame
//! from a `ViewState` and returns what the owner asked (`Action`s); it holds no logic of its own beyond what is typed.
use crate::model::*;
use crate::openai::OpenaiForm;
use crate::theme::*;
use crate::widgets::*;
use crate::wizard::{self, Wizard};
use ai_engineer::commands::{KeyState, ModelView, Overview, ProviderView, ServerInput, ServerView};
use eframe::egui::{self, Color32, CornerRadius, Key, Margin, RichText, Stroke, Ui, Vec2};
use engineer_core::config::{Backend, HUMOR_LABELS, HUMOR_NAMES, LocalApi};
use engineer_core::credentials::Slot;
use engineer_core::settings::UpdatePolicy;

mod games;
mod logs;
mod model;
mod settings;
mod status;
use logs::*;
use model::*;
use settings::*;
use status::*;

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
    /// What it is called (shown from two saved games on).
    pub name: String,
    pub host: String,
    pub port: String,
    pub password: String,
}

#[derive(Clone, PartialEq)]
pub enum Confirm {
    RemoveKey(Slot),
    /// Move to another saved game while a turn is under way.
    SwitchGame(String),
    RemoveGame(String),
}

pub struct UiState {
    pub page: Page,
    pub activity_open: bool,
    pub wizard: Option<Wizard>,
    /// The provider picked in the dropdowns (its models are the other dropdown's).
    pub provider: String,
    /// The model just picked on the status page: its effort is offered there.
    pub just_picked: Option<String>,
    pub server: ServerForm,
    pub openai: OpenaiForm,
    pub game: GameForm,
    /// The form that adds a saved game, while open.
    pub add_game: Option<GameForm>,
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
    synced: Synced,
    /// The pairing code last copied.
    pub copied: Option<String>,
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
            just_picked: None,
            server: ServerForm::default(),
            openai: OpenaiForm::default(),
            game: GameForm::default(),
            add_game: None,
            claude_key: String::new(),
            claude_key_open: false,
            confirm: None,
            oc_provider: String::new(),
            oc_key: String::new(),
            log_filter: LogFilter::All,
            scroll_to: None,
            open_dropdown: None,
            synced: Synced::default(),
            copied: None,
            overflow_x: 0.0,
            overflow_y: 0.0,
        }
    }

    /// Fills each form again when the settings it shows were changed: only that form, so what is typed in the others stays.
    fn sync(&mut self, view: &ViewState) {
        let o = &view.overview;
        // (A server's switches are saved as they are moved, and are no field of its form.)
        let fields = |s: &ServerView| ServerView {
            think: false,
            ..s.clone()
        };
        if let Some(s) = &o.server
            && changed(&mut self.synced.server, fields(s))
        {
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
        if let Some(s) = &o.openai
            && changed(&mut self.synced.openai, fields(s))
        {
            let mut f = OpenaiForm::from_view(s);
            // (The list stays while the address is the same one it was asked at.)
            if f.url == self.openai.url {
                f.models = std::mem::take(&mut self.openai.models);
            }
            self.openai = f;
        }
        let name = o
            .games
            .iter()
            .find(|g| g.chosen)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        // (The form that adds one closes once it is saved: a refused one keeps what was typed.)
        if let Some(f) = &self.add_game {
            let address = format!("{}:{}", f.host.trim(), f.port.trim());
            if o.games.iter().any(|g| g.address == address) {
                self.add_game = None;
            }
        }
        if let Some((h, p)) = &o.game
            && changed(&mut self.synced.game, (h.clone(), *p, name.clone()))
        {
            self.game = GameForm {
                name,
                host: h.clone(),
                port: p.to_string(),
                password: String::new(),
            };
        }
        // (The first look keeps a provider that was already picked, as a fixture does.)
        let first = self.synced.provider.is_none() && !self.provider.is_empty();
        if changed(&mut self.synced.provider, o.active_provider_id.clone()) && !first {
            self.provider = o.active_provider_id.clone();
        }
    }
}

/// The settings each form was last filled from.
#[derive(Default)]
struct Synced {
    server: Option<ServerView>,
    openai: Option<ServerView>,
    game: Option<(String, i64, String)>,
    provider: Option<String>,
}

/// Notes `now` as what was last seen; true when it is something else than before.
fn changed<T: PartialEq>(seen: &mut Option<T>, now: T) -> bool {
    let new = seen.as_ref() != Some(&now);
    *seen = Some(now);
    new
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

/// Opens the setup wizard; the action that goes with it looks for the game.
pub fn open_wizard(st: &mut UiState, view: &ViewState) -> Action {
    st.wizard = Some(Wizard::new(view));
    Action::DetectGame
}

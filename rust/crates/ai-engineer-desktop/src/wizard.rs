//! The 4-step first-run wizard (while no model is set up): Game → Engineer's brain → Style → Start. It collects answers; the
//! core's `wizard_finish` validates and writes them the way `--setup` would. What can be checked as you go (the address, the
//! key's shape, the context) uses the core's own checks, so the button says why it's disabled.
use crate::model::*;
use crate::openai::OpenaiForm;
use crate::theme::*;
use crate::ui::UiState;
use crate::widgets::*;
use ai_engineer::commands::{Brain, ServerInput, WizardInput};
use eframe::egui::{self, Key, Margin, RichText, Stroke, Vec2};
use engineer_core::config::{
    Backend, CLI_KINDS, CliKind, HUMOR_LABELS, HUMOR_NAMES, LOCAL_CONTEXT, LOCAL_CONTEXT_LABEL,
    LOCAL_URL, LocalApi, MODEL_KEYS, RCON_HOST, RCON_PORT, anthropic_key_shape, model_info,
    url_problem,
};
use engineer_core::settings::EffortChoice;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrainKind {
    Local,
    Claude,
    Openai,
    Cli,
}

pub const STEPS: [&str; 4] = ["Game", "Engineer's brain", "Name", "Start"];

#[derive(Clone)]
pub struct Wizard {
    pub step: usize,
    pub host: String,
    pub port: String,
    pub password: String,
    pub brain: BrainKind,
    pub url: String,
    pub model: String,
    pub context: String,
    pub think: bool,
    pub local_api: Option<LocalApi>,
    pub local_key: String,
    pub local_models: LocalModels,
    pub advanced: bool,
    pub claude_key: String,
    pub claude_model: usize,
    pub openai: OpenaiForm,
    pub cli_kind: usize,
    pub cli_model: String,
    /// The effort picked for the model being set up ("default": none); None: left as it is.
    pub effort: Option<String>,
    pub humor: usize,
    /// What the core said to the last attempt to finish.
    pub error: Option<String>,
}

impl Wizard {
    pub fn new(view: &ViewState) -> Wizard {
        let o = &view.overview;
        let (host, port) = o
            .game
            .clone()
            .unwrap_or((RCON_HOST.into(), RCON_PORT.into()));
        let brain = if o.providers.iter().any(|p| {
            CliKind::parse(&p.id).is_some() && p.unavailable.is_none() && !p.models.is_empty()
        }) && !o
            .providers
            .iter()
            .any(|p| p.id == "local" && !p.models.is_empty())
        {
            BrainKind::Cli
        } else {
            BrainKind::Local
        };
        Wizard {
            step: 0,
            host,
            port: port.to_string(),
            password: String::new(),
            brain,
            url: o
                .server
                .as_ref()
                .map(|s| s.url.clone())
                .unwrap_or_else(|| LOCAL_URL.into()),
            model: o
                .server
                .as_ref()
                .map(|s| s.model.clone())
                .unwrap_or_default(),
            context: o
                .server
                .as_ref()
                .map(|s| s.context)
                .unwrap_or(LOCAL_CONTEXT)
                .to_string(),
            think: o.server.as_ref().is_none_or(|s| s.think),
            local_api: None,
            local_key: String::new(),
            local_models: LocalModels::default(),
            advanced: false,
            claude_key: String::new(),
            claude_model: 0,
            openai: o
                .openai
                .as_ref()
                .map(OpenaiForm::from_view)
                .unwrap_or_default(),
            cli_kind: 0,
            cli_model: String::new(),
            effort: None,
            humor: o.manner.level(),
            error: None,
        }
    }

    /// What is wrong with the answers of `step` (None: it can go on).
    pub fn problem(&self, step: usize) -> Option<String> {
        match step {
            0 => {
                if self.host.trim().is_empty() {
                    return Some("Give the game's address (127.0.0.1 for this computer).".into());
                }
                if !self
                    .port
                    .trim()
                    .parse::<i64>()
                    .is_ok_and(|p| (1..=65535).contains(&p))
                {
                    return Some("The port is a number from 1 to 65535.".into());
                }
                if self.password.trim().is_empty() {
                    return Some("Give the RCON password (Factorio's, from its settings).".into());
                }
                None
            }
            1 => match self.brain {
                BrainKind::Claude => (!anthropic_key_shape(self.claude_key.trim()))
                    .then(|| "Paste an Anthropic API key (it starts with sk-ant-).".into()),
                BrainKind::Local => {
                    if let Some(p) = url_problem(self.url.trim().trim_end_matches('/')) {
                        return Some(format!("The server address can't be used: {p}."));
                    }
                    if self.model.trim().is_empty() {
                        return Some("Say which model the server runs.".into());
                    }
                    context_field_problem(&self.context)
                }
                BrainKind::Openai => self.openai.problem(),
                BrainKind::Cli => None,
            },
            _ => None,
        }
    }

    /// The model list the core asked of the OpenAI-compatible API.
    pub fn got_models(&mut self, result: Result<Vec<String>, String>) {
        self.openai.got_models(result);
    }

    /// The answers as the core takes them.
    pub fn input(&self) -> Result<WizardInput, String> {
        for step in 0..3 {
            if let Some(p) = self.problem(step) {
                return Err(p);
            }
        }
        let brain = match self.brain {
            BrainKind::Claude => Brain::Claude {
                key: self.claude_key.trim().into(),
                model: MODEL_KEYS[self.claude_model].into(),
            },
            BrainKind::Local => Brain::Server(ServerInput {
                backend: Backend::Local,
                local_api: self.local_api,
                url: self.url.trim().trim_end_matches('/').into(),
                model: self.model.trim().into(),
                context: self.context.trim().parse().unwrap_or(0),
                think: Some(self.think),
                key: Some(self.local_key.trim().to_string()).filter(|k| !k.is_empty()),
                effort: None,
            }),
            BrainKind::Openai => Brain::Server(self.openai.input()),
            BrainKind::Cli => Brain::Cli {
                kind: CLI_KINDS[self.cli_kind],
                model: Some(self.cli_model.trim().to_string()).filter(|m| !m.is_empty()),
            },
        };
        Ok(WizardInput {
            brain,
            host: self.host.trim().into(),
            port: self.port.trim().parse().unwrap_or(0),
            password: self.password.trim().into(),
            humor: self.humor as i64,
            effort: self.effort.clone(),
        })
    }
}

fn stepper(ui: &mut egui::Ui, current: usize) {
    ui.horizontal(|ui| {
        for (i, name) in STEPS.iter().enumerate() {
            let done = i < current;
            let on = i == current;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
            let fill = if done || on { ACCENT } else { RAISED };
            ui.painter().circle_filled(rect.center(), 12.0, fill);
            if done {
                check_mark(ui, rect, ON_ACCENT);
            } else {
                centered_text(
                    ui,
                    rect,
                    &(i + 1).to_string(),
                    if on { ON_ACCENT } else { MUTED },
                );
            }
            ui.label(
                RichText::new(*name)
                    .color(if on { TEXT } else { MUTED })
                    .strong(),
            );
            if i + 1 < STEPS.len() {
                let (line, _) = ui.allocate_exact_size(Vec2::new(20.0, 24.0), egui::Sense::hover());
                ui.painter().line_segment(
                    [line.left_center(), line.right_center()],
                    Stroke::new(2.0_f32, if done { ACCENT } else { BORDER }),
                );
            }
        }
    });
}

pub fn show(ctx: &egui::Context, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    let Some(mut w) = st.wizard.take() else {
        return;
    };
    let mut leave = false;
    let mut finish = false;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(40, 20)),
        )
        .show(ctx, |ui| {
            // (No bar rail while nothing overflows: a sub-pixel overshoot would draw an empty one.)
            let vis = if st.overflow_y <= 1.0 {
                egui::scroll_area::ScrollBarVisibility::AlwaysHidden
            } else {
                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
            };
            let out = egui::ScrollArea::vertical()
                .scroll_bar_visibility(vis)
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(ui.available_width().min(680.0));
                        stepper(ui, w.step);
                    });
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(ui.available_width().min(680.0));
                        card(ui, |ui| {
                            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                match w.step {
                                    0 => step_game(ui, &mut w, view, actions),
                                    1 => step_brain(ui, &mut w, view, actions),
                                    2 => step_style(ui, &mut w),
                                    _ => step_start(ui, &w, view),
                                }
                                if let Some(p) = w.problem(w.step) {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(p).color(WARN));
                                }
                                if let Some(e) = &w.error {
                                    ui.label(RichText::new(e).color(ERROR));
                                }
                                if let Some(n) = &view.notice
                                    && !n.ok
                                {
                                    ui.label(RichText::new(&n.text).color(ERROR));
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if button(ui, if w.step == 0 { "Cancel" } else { "Back" })
                                        .clicked()
                                    {
                                        if w.step == 0 {
                                            leave = true
                                        } else {
                                            w.step -= 1
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let ok = w.problem(w.step).is_none();
                                            let last = w.step == STEPS.len() - 1;
                                            let label =
                                                if last { "Save and start" } else { "Next" };
                                            if ui
                                                .add_enabled_ui(ok, |ui| {
                                                    styled_button(
                                                        ui,
                                                        label,
                                                        Vec2::new(110.0, 32.0),
                                                        &accent_look(),
                                                    )
                                                })
                                                .inner
                                                .clicked()
                                            {
                                                if last {
                                                    finish = true
                                                } else {
                                                    w.step += 1;
                                                    w.error = None;
                                                }
                                            }
                                        },
                                    );
                                });
                            });
                        });
                        ui.add_space(8.0);
                        label_small(
                            ui,
                            &format!("Step {} of 4 · Enter = Next · Esc = Back", w.step + 1),
                        );
                    });
                });
            st.overflow_x = out.content_size.x - out.inner_rect.width();
            st.overflow_y = out.content_size.y - out.inner_rect.height();
        });
    let (enter, esc) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if enter && w.problem(w.step).is_none() {
        if w.step == STEPS.len() - 1 {
            finish = true
        } else {
            w.step += 1;
            w.error = None;
        }
    }
    if esc {
        if w.step == 0 {
            leave = true
        } else {
            w.step -= 1
        }
    }
    if finish {
        match w.input() {
            Ok(input) => {
                w.error = None;
                actions.push(Action::Wizard { input, start: true });
            }
            Err(e) => w.error = Some(e),
        }
    }
    if !leave {
        st.wizard = Some(w);
    }
}

fn step_game(ui: &mut egui::Ui, w: &mut Wizard, view: &ViewState, actions: &mut Vec<Action>) {
    ui.label(RichText::new("Where is your game?").heading().strong());
    ui.label(muted("The app talks to Factorio over RCON, which Factorio opens when you host a multiplayer game."));
    if let Some(f) = &view.factorio {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            dot(ui, OK);
            ui.label(
                RichText::new(format!(
                    "Factorio settings found ({}): RCON on at {}:{}",
                    f.source, f.host, f.port
                ))
                .color(OK),
            );
        });
        if button(ui, "Use these").clicked() {
            w.host = f.host.clone();
            w.port = f.port.to_string();
            w.password = f.password.clone();
        }
    } else if link(ui, "Detect Factorio's settings").clicked() {
        actions.push(Action::DetectGame);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            label_small(ui, "Host");
            ui.add(field(&mut w.host, "", 180.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "Port");
            ui.add(field(&mut w.port, "", 80.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "Password");
            ui.add(field(&mut w.password, "", 220.0).password(true));
        });
    });
}

fn step_brain(ui: &mut egui::Ui, w: &mut Wizard, view: &ViewState, actions: &mut Vec<Action>) {
    ui.label(
        RichText::new("Who should play your engineer?")
            .heading()
            .strong(),
    );
    ui.label(muted(
        "You can change this any time. Pick what's on your computer, or use a key.",
    ));
    let o = &view.overview;
    let found = |kind: BrainKind| {
        let names: Vec<String> = view
            .found
            .iter()
            .filter(|f| f.present && f.kind == kind)
            .map(|f| f.label.clone())
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!(" Found: {}.", names.join(", "))
        }
    };
    let cards = [
        (
            BrainKind::Local,
            "Local model",
            format!("Free, runs on your PC.{}", found(BrainKind::Local)),
        ),
        (
            BrainKind::Claude,
            "Claude API",
            "Most capable. Needs an API key.".to_string(),
        ),
        (
            BrainKind::Openai,
            "OpenAI-compatible API",
            "OpenAI, OpenRouter or any /v1 server. Needs a key unless it's your own.".to_string(),
        ),
        (
            BrainKind::Cli,
            "Claude Code / Codex / OpenCode",
            format!(
                "Use the subscription you already have.{}",
                found(BrainKind::Cli)
            ),
        ),
    ];
    // Two columns keep the whole step on one screen: the servers on the left, the keys and subscriptions on the right.
    let order = [0usize, 2, 1, 3];
    ui.columns(2, |cols| {
        for (n, i) in order.iter().enumerate() {
            let (kind, title, detail) = &cards[*i];
            if choice(&mut cols[n / 2], w.brain == *kind, title, detail).clicked() {
                w.brain = *kind;
            }
        }
    });
    ui.separator();
    match w.brain {
        BrainKind::Local => {
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                let width = ui.available_width().min(260.0);
                label_small(ui, "Server address");
                ui.add(field(&mut w.url, "", width));
                w.local_models.show(
                    ui,
                    &w.url,
                    &w.local_key,
                    &mut w.model,
                    ModelsTarget::LocalWizard(w.local_api),
                    (width - 120.0).max(90.0),
                    actions,
                );
                let ui = &mut cols[1];
                let width = ui.available_width().min(260.0);
                local_api_picker(ui, &mut w.local_api);
                label_small(ui, "Server key (optional)");
                ui.add(field(&mut w.local_key, "Empty keeps the saved key", width).password(true));
            });
            toggle(
                ui,
                &mut w.think,
                "Let the model think",
                "Fewer mistakes, but each action can take a minute.",
            );
            if ui
                .add(
                    egui::Label::new(
                        RichText::new(if w.advanced {
                            "Advanced options (hide)"
                        } else {
                            "Advanced options (show)"
                        })
                        .color(ACCENT),
                    )
                    .sense(egui::Sense::click()),
                )
                .hand()
                .clicked()
            {
                w.advanced = !w.advanced;
            }
            if w.advanced {
                label_small(ui, LOCAL_CONTEXT_LABEL);
                ui.add(field(&mut w.context, "", 100.0));
                crate::widgets::context_note(ui, &w.context, w.think);
            }
        }
        BrainKind::Claude => {
            label_small(
                ui,
                "Anthropic API key (stored in your system's credential store, never shown)",
            );
            ui.add(field(&mut w.claude_key, "sk-ant-...", 360.0).password(true));
            label_small(ui, "Model");
            let names = MODEL_KEYS.map(capitalized);
            let before = w.claude_model;
            segmented(
                ui,
                &mut w.claude_model,
                &names.each_ref().map(String::as_str),
            );
            if before != w.claude_model {
                w.effort = None;
            }
            let key = MODEL_KEYS[w.claude_model];
            wizard_effort(
                ui,
                w,
                view,
                engineer_core::effort::CLAUDE_API,
                model_info(key).id,
                &format!("claude-{key}"),
            );
        }
        BrainKind::Openai => {
            let key = o
                .keys
                .iter()
                .find(|(s, _)| *s == engineer_core::credentials::Slot::Openai)
                .map(|(_, k)| *k)
                .unwrap_or(ai_engineer::commands::KeyState::NotSet);
            let saved = o.openai.as_ref().map(|s| s.url.clone());
            w.openai.show(
                ui,
                key,
                saved.as_deref(),
                ModelsTarget::Wizard,
                "wizard",
                Some(&mut w.advanced),
                actions,
            );
        }
        BrainKind::Cli => {
            label_small(ui, "Program");
            egui::ComboBox::from_id_salt("wiz-cli")
                .width(260.0)
                .selected_text(CLI_KINDS[w.cli_kind].label())
                .show_ui(ui, |ui| {
                    for (i, k) in CLI_KINDS.iter().enumerate() {
                        if ui
                            .selectable_label(w.cli_kind == i, k.label())
                            .hand()
                            .clicked()
                        {
                            w.cli_kind = i;
                            w.effort = None;
                        }
                    }
                })
                .response
                .hand();
            label_small(
                ui,
                if CLI_KINDS[w.cli_kind] == CliKind::OpenCode {
                    "Model (provider/model)"
                } else {
                    "Model (empty: the program's own default)"
                },
            );
            if ui.add(field(&mut w.cli_model, "", 260.0)).changed() {
                w.effort = None;
            }
            let kind = CLI_KINDS[w.cli_kind];
            let model = w.cli_model.trim().to_string();
            let saved = view
                .overview
                .providers
                .iter()
                .filter(|p| p.id == kind.as_str())
                .flat_map(|p| &p.models)
                .find(|m| {
                    if model.is_empty() {
                        m.name == kind.as_str()
                    } else {
                        m.model == model
                    }
                })
                .map(|m| m.name.clone())
                .unwrap_or_default();
            wizard_effort(ui, w, view, kind.as_str(), &model, &saved);
        }
    }
}

/// The effort choice of the model the wizard is setting up, where its program says one. `saved`: the name it already has.
fn wizard_effort(
    ui: &mut egui::Ui,
    w: &mut Wizard,
    view: &ViewState,
    backend: &str,
    model: &str,
    saved: &str,
) {
    let listed = engineer_core::effort::levels(backend, model).unwrap_or_default();
    let own = w.effort.clone().or_else(|| {
        view.overview
            .providers
            .iter()
            .flat_map(|p| &p.models)
            .find(|m| m.name == saved)
            .and_then(|m| m.effort.own.clone())
    });
    let choice = EffortChoice {
        levels: listed.levels,
        default: listed.default,
        own: own.filter(|o| o != "default"),
        line: None,
    };
    if let Some(value) = effort_picker(ui, "wizard", &choice) {
        w.effort = Some(value);
    }
    effort_note(ui, &choice);
}

fn step_style(ui: &mut egui::Ui, w: &mut Wizard) {
    ui.label(
        RichText::new("What is your engineer like?")
            .heading()
            .strong(),
    );
    ui.label(muted("Its name is yours to give: in game, type /ai name <name> (it answers to it from its next turn). Here you choose its sense of humor."));
    segmented(ui, &mut w.humor, &HUMOR_NAMES);
    ui.label(muted(HUMOR_LABELS[w.humor.min(3)]));
}

fn step_start(ui: &mut egui::Ui, w: &Wizard, view: &ViewState) {
    ui.label(RichText::new("Ready").heading().strong());
    ui.label(muted(
        "This is what will be saved. You can change any of it later in Settings.",
    ));
    let brain = match w.brain {
        BrainKind::Local => format!("Local model {} at {}", w.model, w.url),
        BrainKind::Claude => format!("Claude {}", MODEL_KEYS[w.claude_model]),
        BrainKind::Openai => format!(
            "OpenAI-compatible API: {} at {}",
            w.openai.model.trim(),
            w.openai.trimmed_url()
        ),
        BrainKind::Cli => format!("{} (coding CLI)", CLI_KINDS[w.cli_kind].label()),
    };
    ui.label(format!("Game: {}:{}", w.host, w.port));
    ui.label(format!("Engineer: {brain}"));
    ui.label(format!("Humor: {}", HUMOR_NAMES[w.humor.min(3)]));
    let _ = view;
}

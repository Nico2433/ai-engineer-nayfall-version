//! The 4-step first-run wizard (while no model is set up): Game → Engineer's brain → Style → Start. It collects answers; the
//! core's `wizard_finish` validates and writes them the way `--setup` would. What can be checked as you go (the address, the
//! key's shape, the context) uses the core's own checks, so the button says why it's disabled.
use crate::model::*;
use crate::theme::*;
use crate::ui::UiState;
use crate::widgets::*;
use ai_engineer::commands::{Brain, ServerInput, WizardInput, anthropic_key_shape};
use eframe::egui::{self, Key, Margin, RichText, Stroke, Vec2};
use engineer_core::config::{Backend, CliKind, DEFAULT_HUMOR, LOCAL_URL, url_problem};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrainKind {
    Local,
    Claude,
    Cli,
}

pub const STEPS: [&str; 4] = ["Game", "Engineer's brain", "Style", "Start"];

#[derive(Clone, Debug)]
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
    pub advanced: bool,
    pub claude_key: String,
    pub claude_model: usize,
    pub cli_kind: usize,
    pub cli_model: String,
    pub humor: usize,
    /// What the core said to the last attempt to finish.
    pub error: Option<String>,
}

const CLAUDE_MODELS: [&str; 3] = ["sonnet", "haiku", "opus"];

impl Wizard {
    pub fn new(view: &ViewState) -> Wizard {
        let o = &view.overview;
        let (host, port) = o.game.clone().unwrap_or(("127.0.0.1".into(), 27015));
        let brain = if o.providers.iter().any(|p| {
            matches!(p.id.as_str(), "claude-code" | "codex" | "opencode")
                && p.unavailable.is_none()
                && !p.models.is_empty()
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
                .unwrap_or(16384)
                .to_string(),
            think: o.server.as_ref().is_none_or(|s| s.think),
            advanced: false,
            claude_key: String::new(),
            claude_model: 0,
            cli_kind: 0,
            cli_model: String::new(),
            humor: o.humor.clamp(0, 3) as usize,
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
                    if !self.context.trim().parse::<i64>().is_ok_and(|c| c >= 8192) {
                        return Some("The context length is at least 8192 tokens.".into());
                    }
                    None
                }
                BrainKind::Cli => None,
            },
            _ => None,
        }
    }

    pub fn cli_kinds() -> [CliKind; 3] {
        [CliKind::ClaudeCode, CliKind::Codex, CliKind::OpenCode]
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
                model: CLAUDE_MODELS[self.claude_model].into(),
            },
            BrainKind::Local => Brain::Server(ServerInput {
                backend: Backend::Local,
                url: self.url.trim().trim_end_matches('/').into(),
                model: self.model.trim().into(),
                context: self.context.trim().parse().unwrap_or(0),
                think: self.think,
                key: None,
            }),
            BrainKind::Cli => Brain::Cli {
                kind: Self::cli_kinds()[self.cli_kind],
                model: Some(self.cli_model.trim().to_string()).filter(|m| !m.is_empty()),
            },
        };
        Ok(WizardInput {
            brain,
            host: self.host.trim().into(),
            port: self.port.trim().parse().unwrap_or(0),
            password: self.password.trim().into(),
            humor: self.humor as i64,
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
            centered_text(
                ui,
                rect,
                &if done {
                    "✓".to_string()
                } else {
                    (i + 1).to_string()
                },
                if done || on { ON_ACCENT } else { MUTED },
            );
            ui.label(
                RichText::new(*name)
                    .color(if on { TEXT } else { MUTED })
                    .strong(),
            );
            if i + 1 < STEPS.len() {
                let (line, _) = ui.allocate_exact_size(Vec2::new(40.0, 24.0), egui::Sense::hover());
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
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(680.0);
                        stepper(ui, w.step);
                    });
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(680.0);
                        card(ui, |ui| {
                            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                match w.step {
                                    0 => step_game(ui, &mut w, view, actions),
                                    1 => step_brain(ui, &mut w, view),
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
                                                .add_enabled(
                                                    ok,
                                                    egui::Button::new(
                                                        RichText::new(label)
                                                            .color(ON_ACCENT)
                                                            .strong(),
                                                    )
                                                    .fill(ACCENT)
                                                    .min_size(Vec2::new(110.0, 32.0)),
                                                )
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
            ui.add(egui::TextEdit::singleline(&mut w.host).desired_width(180.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "Port");
            ui.add(egui::TextEdit::singleline(&mut w.port).desired_width(80.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "Password");
            ui.add(
                egui::TextEdit::singleline(&mut w.password)
                    .password(true)
                    .desired_width(220.0),
            );
        });
    });
}

fn step_brain(ui: &mut egui::Ui, w: &mut Wizard, view: &ViewState) {
    ui.label(
        RichText::new("Who should play your engineer?")
            .heading()
            .strong(),
    );
    ui.label(muted(
        "You can change this any time. Pick what's on your computer, or use a key.",
    ));
    let o = &view.overview;
    let found = |ids: &[&str]| {
        let names: Vec<String> = view
            .found
            .iter()
            .filter(|f| f.present && ids.iter().any(|i| f.label.to_lowercase().contains(i)))
            .map(|f| f.label.clone())
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!(" Found: {}.", names.join(", "))
        }
    };
    for (kind, title, detail) in [
        (
            BrainKind::Local,
            "Local model",
            format!("Free, runs on your PC.{}", found(&["ollama", "llama"])),
        ),
        (
            BrainKind::Claude,
            "Claude API",
            "Most capable. Needs an API key.".to_string(),
        ),
        (
            BrainKind::Cli,
            "Claude Code / Codex / OpenCode",
            format!(
                "Use the subscription you already have.{}",
                found(&["claude code", "codex", "opencode"])
            ),
        ),
    ] {
        if choice(ui, w.brain == kind, title, &detail).clicked() {
            w.brain = kind;
        }
    }
    ui.separator();
    match w.brain {
        BrainKind::Local => {
            label_small(ui, "Server address");
            ui.add(egui::TextEdit::singleline(&mut w.url).desired_width(360.0));
            label_small(ui, "Model");
            let models: Vec<String> = o
                .providers
                .iter()
                .filter(|p| p.id == "local")
                .flat_map(|p| p.models.iter().map(|m| m.model.clone()))
                .collect();
            if models.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut w.model)
                        .hint_text("e.g. qwen3:4b")
                        .desired_width(260.0),
                );
            } else {
                egui::ComboBox::from_id_salt("wiz-model")
                    .width(260.0)
                    .selected_text(if w.model.is_empty() {
                        "Choose a model".to_string()
                    } else {
                        w.model.clone()
                    })
                    .show_ui(ui, |ui| {
                        for m in &models {
                            if ui.selectable_label(&w.model == m, m).clicked() {
                                w.model = m.clone();
                            }
                        }
                    });
            }
            if ui
                .add(
                    egui::Label::new(
                        RichText::new(if w.advanced {
                            "Advanced (context length, thinking) ▴"
                        } else {
                            "Advanced (context length, thinking) ▾"
                        })
                        .color(ACCENT),
                    )
                    .sense(egui::Sense::click()),
                )
                .clicked()
            {
                w.advanced = !w.advanced;
            }
            if w.advanced {
                label_small(ui, "Context length (tokens, at least 8192)");
                ui.add(egui::TextEdit::singleline(&mut w.context).desired_width(100.0));
                toggle(
                    ui,
                    &mut w.think,
                    "Let the model think",
                    "Fewer mistakes, but each action can take a minute.",
                );
            }
        }
        BrainKind::Claude => {
            label_small(
                ui,
                "Anthropic API key (stored in your system's credential store, never shown)",
            );
            ui.add(
                egui::TextEdit::singleline(&mut w.claude_key)
                    .password(true)
                    .hint_text("sk-ant-…")
                    .desired_width(360.0),
            );
            label_small(ui, "Model");
            segmented(ui, &mut w.claude_model, &["Sonnet", "Haiku", "Opus"]);
        }
        BrainKind::Cli => {
            label_small(ui, "Program");
            egui::ComboBox::from_id_salt("wiz-cli")
                .width(260.0)
                .selected_text(Wizard::cli_kinds()[w.cli_kind].label())
                .show_ui(ui, |ui| {
                    for (i, k) in Wizard::cli_kinds().iter().enumerate() {
                        if ui.selectable_label(w.cli_kind == i, k.label()).clicked() {
                            w.cli_kind = i;
                        }
                    }
                });
            label_small(
                ui,
                if Wizard::cli_kinds()[w.cli_kind] == CliKind::OpenCode {
                    "Model (provider/model)"
                } else {
                    "Model (empty: the program's own default)"
                },
            );
            ui.add(egui::TextEdit::singleline(&mut w.cli_model).desired_width(260.0));
        }
    }
}

fn step_style(ui: &mut egui::Ui, w: &mut Wizard) {
    ui.label(RichText::new("How should it talk?").heading().strong());
    ui.label(muted("Its name is yours to give, in game, with /ai name <name>. Here you choose its sense of humor."));
    segmented(ui, &mut w.humor, &["None", "Dry", "Witty", "Banter"]);
    ui.label(muted(engineer_core::config::HUMOR_LABELS[w.humor.min(3)]));
    let _ = DEFAULT_HUMOR;
}

fn step_start(ui: &mut egui::Ui, w: &Wizard, view: &ViewState) {
    ui.label(RichText::new("Ready").heading().strong());
    ui.label(muted(
        "This is what will be saved. You can change any of it later in Settings.",
    ));
    let brain = match w.brain {
        BrainKind::Local => format!("Local model {} at {}", w.model, w.url),
        BrainKind::Claude => format!("Claude {}", CLAUDE_MODELS[w.claude_model]),
        BrainKind::Cli => format!("{} (coding CLI)", Wizard::cli_kinds()[w.cli_kind].label()),
    };
    ui.label(format!("Game: {}:{}", w.host, w.port));
    ui.label(format!("Engineer: {brain}"));
    ui.label(format!(
        "Humor: {}",
        ["None", "Dry", "Witty", "Banter"][w.humor.min(3)]
    ));
    let _ = view;
}

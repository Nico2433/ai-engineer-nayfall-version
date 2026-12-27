//! The form for an OpenAI-compatible API (OpenAI, OpenRouter, any `/v1` Chat Completions server), shared by the wizard's
//! "brain" step and Model & keys: the address (with presets), the key (bound to the address, optional), the model (a list
//! asked of the API with that key, or typed), the context length and the reasoning effort. The core's own checks decide what
//! is acceptable (`url_problem`, the least context); nothing is saved from here, the caller sends `input()`.
use crate::model::*;
use crate::theme::*;
use crate::widgets::*;
use ai_engineer::commands::{KeyState, ServerInput, ServerView};
use eframe::egui::{self, RichText, Ui};
use engineer_core::config::{
    Backend, EFFORTS, MIN_CONTEXT, OPENAI_CONTEXT, OPENAI_MODEL, OPENAI_URL, url_problem,
};

pub const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1";
/// "none" sends nothing.
const CHOICES: [&str; 4] = ["none", EFFORTS[0], EFFORTS[1], EFFORTS[2]];

#[derive(Clone, Debug)]
pub struct OpenaiForm {
    pub url: String,
    /// A key typed now (never filled from what is saved).
    pub key: String,
    pub model: String,
    pub context: String,
    /// Index into none / low / medium / high.
    pub effort: usize,
    /// The models the API listed (empty until asked).
    pub models: Vec<String>,
    pub error: Option<String>,
    /// What was held back when the list was asked (the variable's key).
    pub note: Option<String>,
    pub loading: bool,
}

impl Default for OpenaiForm {
    fn default() -> Self {
        OpenaiForm {
            url: OPENAI_URL.into(),
            key: String::new(),
            model: OPENAI_MODEL.into(),
            context: OPENAI_CONTEXT.to_string(),
            effort: 0,
            models: vec![],
            error: None,
            note: None,
            loading: false,
        }
    }
}

impl OpenaiForm {
    pub fn from_view(s: &ServerView) -> OpenaiForm {
        OpenaiForm {
            url: s.url.clone(),
            model: s.model.clone(),
            context: s.context.to_string(),
            effort: s
                .effort
                .as_deref()
                .and_then(|e| CHOICES.iter().position(|x| *x == e))
                .unwrap_or(0),
            ..Default::default()
        }
    }

    pub fn trimmed_url(&self) -> String {
        self.url.trim().trim_end_matches('/').to_string()
    }

    /// What is wrong with the answers (None: they can be saved). The key is optional.
    pub fn problem(&self) -> Option<String> {
        if let Some(p) = url_problem(&self.trimmed_url()) {
            return Some(format!("The API address can't be used: {p}."));
        }
        if self.model.trim().is_empty() {
            return Some("Say which model to use.".into());
        }
        context_field_problem(&self.context)
    }

    pub fn input(&self) -> ServerInput {
        ServerInput {
            backend: Backend::Openai,
            local_api: Default::default(),
            url: self.trimmed_url(),
            model: self.model.trim().into(),
            context: self.context.trim().parse().unwrap_or(0),
            // (The form has no switch of its own: what is saved for the model stays.)
            think: None,
            key: Some(self.key.trim().to_string()).filter(|k| !k.is_empty()),
            effort: (self.effort > 0).then(|| CHOICES[self.effort.min(3)].to_string()),
        }
    }

    /// The core's answer to `Action::ListModels`.
    pub fn got_models(&mut self, result: Result<Vec<String>, String>) {
        self.loading = false;
        match result {
            Ok(mut list) => {
                list.sort();
                self.error = None;
                if !list.contains(&self.model) {
                    self.model = list.first().cloned().unwrap_or_default();
                }
                self.models = list;
            }
            Err(e) => {
                self.models.clear();
                self.error = Some(format!("{e} Type the model's name instead."));
            }
        }
    }

    /// Draws the form. `saved_url`: the address the saved key (if any) is bound to. `advanced`: Some for the wizard, where
    /// the context length and the effort sit behind an "Advanced options" link to keep the step on one screen.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        key: KeyState,
        saved_url: Option<&str>,
        target: ModelsTarget,
        id: &str,
        advanced: Option<&mut bool>,
        actions: &mut Vec<Action>,
    ) {
        let before = self.url.clone();
        let same = saved_url.is_some_and(|u| u == self.trimmed_url());
        let note = match key {
            KeyState::Saved if same => "A key is saved for this address: empty keeps it.",
            KeyState::FromEnvironment if same => "The key comes from an environment variable.",
            _ => {
                "Stored in your credential store, never shown. Empty if your own server asks for none."
            }
        };
        let compact = advanced.is_some();
        // (In the wizard's grid the controls never wrap: they would run under the next row at the narrowest window.)
        // The address row also holds the two presets (about 190 px): the field takes what is left, so they never wrap at the
        // narrowest window. (The wizard's grid has a label column too.)
        let w = if compact {
            270.0
        } else {
            (ui.available_width() - 200.0).clamp(150.0, 330.0)
        };
        // (The wizard has to stay on one screen: a grid of label and control. The page stacks them, for its narrower card.)
        let rows = |ui: &mut Ui, me: &mut OpenaiForm, actions: &mut Vec<Action>| {
            let row = |ui: &mut Ui, label: &str, hint: &str| {
                if compact {
                    let r = ui.label(RichText::new(label).color(MUTED));
                    if !hint.is_empty() {
                        r.on_hover_text(hint);
                    }
                } else if hint.is_empty() {
                    label_small(ui, label);
                } else {
                    label_small(ui, &format!("{label}. {hint}"));
                }
            };
            row(ui, "API address", "Includes /v1.");
            let line = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
                ui.horizontal(|ui| add(ui));
            };
            line(ui, &mut |ui| {
                ui.add(field(&mut me.url, OPENAI_URL, w));
                if button(ui, "OpenAI").clicked() {
                    me.url = OPENAI_URL.into();
                }
                if button(ui, "OpenRouter").clicked() {
                    me.url = OPENROUTER_URL.into();
                }
            });
            if compact {
                ui.end_row();
            }
            row(ui, "API key", note);
            ui.add(field(&mut me.key, "", w).password(true));
            if compact {
                ui.end_row();
            }
            row(ui, "Model", "");
            line(ui, &mut |ui| {
                if me.models.is_empty() {
                    ui.add(field(&mut me.model, "e.g. gpt-6-luna", w));
                } else {
                    egui::ComboBox::from_id_salt(format!("openai-model-{id}"))
                        .width(w)
                        .selected_text(if me.model.is_empty() {
                            "Choose a model".to_string()
                        } else {
                            me.model.clone()
                        })
                        .show_ui(ui, |ui| {
                            for m in me.models.clone() {
                                if ui.selectable_label(me.model == m, &m).hand().clicked() {
                                    me.model = m;
                                }
                            }
                        })
                        .response
                        .hand();
                }
                let ready = url_problem(&me.trimmed_url()).is_none() && !me.loading;
                let r = ui
                    .add_enabled_ui(ready, |ui| {
                        button(
                            ui,
                            if me.loading {
                                "Asking…"
                            } else {
                                "Load models"
                            },
                        )
                    })
                    .inner;
                if r.clicked() {
                    me.loading = true;
                    me.error = None;
                    me.note = None;
                    actions.push(Action::ListModels {
                        url: me.trimmed_url(),
                        key: Some(me.key.trim().to_string()).filter(|k| !k.is_empty()),
                        target,
                    });
                }
            });
            if compact {
                ui.end_row();
            }
        };
        if compact {
            egui::Grid::new(format!("openai-grid-{id}"))
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| rows(ui, self, actions));
        } else {
            rows(ui, self, actions);
        }
        if self.url != before {
            // A list belongs to the address it was asked at.
            self.models.clear();
            self.error = None;
            self.note = None;
        }
        if let Some(note) = &self.note {
            ui.label(RichText::new(note).color(WARN));
        }
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(WARN));
        } else if !self.models.is_empty() {
            label_small(
                ui,
                &format!("{} models listed by the API.", self.models.len()),
            );
        }
        let show_more = match advanced {
            Some(open) => {
                if link(
                    ui,
                    if *open {
                        "Advanced options (hide)"
                    } else {
                        "Advanced options (show)"
                    },
                )
                .clicked()
                {
                    *open = !*open;
                }
                *open
            }
            None => true,
        };
        if show_more {
            label_small(
                ui,
                &format!("Context length (tokens, at least {MIN_CONTEXT})"),
            );
            ui.add(field(&mut self.context, "", 110.0));
            crate::widgets::context_note(ui, &self.context, false);
            let url = self.url.trim();
            if engineer_core::openai::runs_without_reasoning(url, self.model.trim()) {
                label_small(
                    ui,
                    "No reasoning effort to choose: tools run without it here.",
                );
            } else {
                label_small(ui, "Reasoning effort (none sends nothing)");
                segmented(
                    ui,
                    &mut self.effort,
                    &CHOICES.map(capitalized).each_ref().map(String::as_str),
                );
            }
        }
    }
}

//! The Status page, and the model pickers it shares with Model & keys.
use super::*;

pub(super) fn status_page(
    ui: &mut Ui,
    st: &mut UiState,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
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

pub(super) fn provider_label(p: &ProviderView) -> String {
    match &p.unavailable {
        Some(why) => format!("{} ({why})", p.label),
        None => p.label.clone(),
    }
}

/// The two dropdowns, provider then its models: choosing a model applies it at once.
pub(super) fn provider_model_pickers(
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
pub(super) fn engineer_models(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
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

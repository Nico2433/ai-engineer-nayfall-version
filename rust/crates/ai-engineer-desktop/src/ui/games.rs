//! Settings: the saved games. With one, the page is as it was, plus a way to add another; the rest shows from two on.
use super::*;
use engineer_core::connections::{PASSWORD_LINE, is_this_pc, port_warning};

fn several(view: &ViewState) -> bool {
    view.overview.games.len() > 1
}

fn turn_under_way(view: &ViewState) -> bool {
    view.engineers
        .iter()
        .any(|e| e.state != ai_engineer::events::EngineerState::Idle)
}

/// Which game is played on: at the top of the page, one click to another.
pub(super) fn picker(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    if !several(view) {
        return;
    }
    let games = &view.overview.games;
    let shown = games
        .iter()
        .find(|g| g.chosen)
        .map(|g| format!("{}  ({})", g.name, g.address))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("Game");
        egui::ComboBox::from_id_salt("game")
            .width(320.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for g in games {
                    let text = format!("{}  ({})", g.name, g.address);
                    if ui.selectable_label(g.chosen, text).hand().clicked() && !g.chosen {
                        if turn_under_way(view) {
                            st.confirm = Some(Confirm::SwitchGame(g.name.clone()));
                        } else {
                            actions.push(Action::Games(GameOp::Choose(g.name.clone())));
                        }
                    }
                }
            });
    });
    if let Some(Confirm::SwitchGame(name)) = st.confirm.clone() {
        banner(ui, WARN, |ui| {
            ui.label(format!(
                "A turn is under way: moving to \"{name}\" cuts it, as Stop does."
            ));
            ui.horizontal(|ui| {
                if accent_button(ui, "Switch").clicked() {
                    actions.push(Action::Games(GameOp::Choose(name.clone())));
                    st.confirm = None;
                }
                if button(ui, "Stay here").clicked() {
                    st.confirm = None;
                }
            });
        });
    }
    ui.add_space(6.0);
}

/// Under the chosen game's fields: the others (to remove) and the form that adds one.
pub(super) fn others(ui: &mut Ui, st: &mut UiState, view: &ViewState, actions: &mut Vec<Action>) {
    ui.add_space(4.0);
    for g in view.overview.games.iter().filter(|g| !g.chosen) {
        ui.horizontal(|ui| {
            label_small(ui, &format!("{}  ({})", g.name, g.address));
            if st.confirm == Some(Confirm::RemoveGame(g.name.clone())) {
                if danger_button(ui, "Remove it and its password").clicked() {
                    actions.push(Action::Games(GameOp::Remove(g.name.clone())));
                    st.confirm = None;
                }
                if button(ui, "Keep it").clicked() {
                    st.confirm = None;
                }
            } else if button(ui, "Remove…").clicked() {
                st.confirm = Some(Confirm::RemoveGame(g.name.clone()));
            }
        });
    }
    let Some(form) = &mut st.add_game else {
        if button(ui, "Add another game…").clicked() {
            st.add_game = Some(GameForm {
                port: engineer_core::config::RCON_PORT.to_string(),
                ..Default::default()
            });
        }
        return;
    };
    let mut close = false;
    card(ui, |ui| {
        ui.label(RichText::new("Another game").strong());
        fields(ui, form, true, "the game's RCON password");
        if !is_this_pc(form.host.trim()) {
            label_small(ui, PASSWORD_LINE);
        }
        ui.horizontal(|ui| {
            if accent_button(ui, "Add").clicked() {
                actions.push(Action::Games(GameOp::Add {
                    name: form.name.clone(),
                    host: form.host.clone(),
                    port: form.port.trim().parse().unwrap_or(0),
                    password: form.password.clone(),
                }));
            }
            close = button(ui, "Cancel").clicked();
        });
    });
    if close {
        st.add_game = None;
    }
}

/// Name (from two games on), host, port and password.
pub(super) fn fields(ui: &mut Ui, form: &mut GameForm, named: bool, hint: &str) {
    ui.horizontal_wrapped(|ui| {
        if named {
            ui.vertical(|ui| {
                label_small(ui, "Name");
                ui.add(field(&mut form.name, "optional", 130.0));
            });
        }
        ui.vertical(|ui| {
            label_small(ui, "Host");
            ui.add(field(&mut form.host, "", 140.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "Port");
            ui.add(field(&mut form.port, "", 70.0));
        });
        ui.vertical(|ui| {
            label_small(ui, "RCON password");
            ui.add(field(&mut form.password, hint, 190.0).password(true));
        });
    });
    if let Some(line) = form.port.trim().parse().ok().and_then(port_warning) {
        ui.label(RichText::new(line).color(WARN));
    }
}

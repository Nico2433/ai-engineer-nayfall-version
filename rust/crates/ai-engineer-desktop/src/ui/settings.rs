//! The Settings page.
use super::*;

pub(super) fn settings_page(
    ui: &mut Ui,
    st: &mut UiState,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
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
pub(super) fn mod_card(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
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

/// Install / roll back, as far as this copy can update itself (else the reason, in words).
pub(super) fn update_controls(ui: &mut Ui, view: &ViewState, actions: &mut Vec<Action>) {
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

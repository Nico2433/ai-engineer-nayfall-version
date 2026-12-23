//! The Model & keys page.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn key_row(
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

pub(super) fn confirm_remove(ui: &mut Ui, st: &mut UiState, actions: &mut Vec<Action>) {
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

pub(super) fn model_page(
    ui: &mut Ui,
    st: &mut UiState,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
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

pub(super) fn notice_line(ui: &mut Ui, view: &ViewState) {
    if let Some(busy) = &view.busy {
        ui.label(muted(format!("{busy}…")));
    }
    if let Some(n) = &view.notice {
        ui.label(RichText::new(&n.text).color(if n.ok { OK } else { ERROR }));
    }
}

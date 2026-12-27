//! Every button of the window, clicked where it is drawn: what it asks of the core.
use super::*;
use engineer_core::config::{Backend, LocalApi};
use engineer_core::credentials::Slot;
use engineer_core::settings::UpdatePolicy;

/// A window with room for a whole page, clicked by the words it shows.
struct Clicked {
    ctx: egui::Context,
    st: UiState,
    view: ViewState,
    texts: Vec<(String, Rect)>,
}

fn open(name: &str) -> Clicked {
    let (view, st) = fixture(name).unwrap();
    let mut c = Clicked {
        ctx: egui::Context::default(),
        st,
        view,
        texts: vec![],
    };
    c.settle();
    c
}

impl Clicked {
    fn draw(&mut self, events: Vec<Ev>) -> Vec<Action> {
        let size = vec2(1000.0, 4000.0);
        let (actions, out) = drawn(
            &self.ctx,
            &mut self.st,
            &self.view,
            size,
            events,
            Modifiers::NONE,
        );
        fn texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().into(), t.visual_bounding_rect()))
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        self.texts.clear();
        for s in &out.shapes {
            texts(&s.shape, &mut self.texts);
        }
        actions
    }

    /// Frames until the page (or a list just opened) has its place.
    fn settle(&mut self) {
        for _ in 0..3 {
            self.draw(vec![]);
        }
    }

    /// Where the `n`th text is that reads `label`.
    fn place(&self, label: &str, n: usize) -> Rect {
        let mut at = self.texts.iter().filter(|(t, _)| t == label);
        let all = || self.texts.iter().map(|(t, _)| t).collect::<Vec<_>>();
        at.nth(n)
            .unwrap_or_else(|| panic!("no {label:?} ({n}) in {:?}", all()))
            .1
    }

    fn click_at(&mut self, pos: egui::Pos2) -> Vec<Action> {
        let button = |pressed| Ev::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut actions = self.draw(vec![Ev::PointerMoved(pos), button(true)]);
        actions.extend(self.draw(vec![button(false)]));
        self.settle();
        actions
    }

    fn nth(&mut self, label: &str, n: usize) -> Vec<Action> {
        // (What the test changed may have moved it.)
        self.settle();
        let at = self.place(label, n).center();
        self.click_at(at)
    }

    fn click(&mut self, label: &str) -> Vec<Action> {
        self.nth(label, 0)
    }

    /// The switch to the left of its label.
    fn switch(&mut self, label: &str) -> Vec<Action> {
        self.settle();
        let words = self.place(label, 0);
        let mut last = vec![];
        for down in [0.0, 8.0, 16.0] {
            last = self.click_at(pos2(words.left() - 28.0, words.center().y + down));
            if !last.is_empty() {
                break;
            }
        }
        last
    }
}

#[test]
fn the_buttons_of_the_status_page_and_the_sidebar() {
    assert_eq!(open("stopped").click("Start"), [Action::Start]);
    assert_eq!(open("model-missing-key").click("Status"), []);
    assert_eq!(open("running").click("Stop"), [Action::Stop]);
    assert_eq!(open("running").click("Unpair"), [Action::Unpair]);
    // Without settings Start opens the setup, which looks for the game.
    let mut w = open("stopped");
    w.view.overview.needs_setup = true;
    assert_eq!(w.click("Start"), [Action::DetectGame]);
    assert!(w.st.wizard.is_some());
    // The model in use has no key: Start is off.
    let mut w = open("model-missing-key");
    w.click("Status");
    assert_eq!((w.st.page, w.click("Start")), (Page::Status, vec![]));
    let mut w = open("error");
    assert_eq!(w.click("Dismiss"), [Action::DismissError]);
    assert_eq!((w.click("Open log"), w.st.page), (vec![], Page::Logs));
    for (label, page) in [
        ("Model & keys", Page::Model),
        ("Settings", Page::Settings),
        ("Logs", Page::Logs),
        ("Status", Page::Status),
    ] {
        assert_eq!((w.click(label), w.st.page), (vec![], page));
    }
    let mut w = open("unpaired");
    w.click("Copy");
    assert!(w.st.copied.is_some());
    let mut w = open("activity");
    assert_eq!((w.click("See all >>"), w.st.page), (vec![], Page::Logs));
    let mut w = open("running");
    w.click("Need another key or server? Model & keys >>");
    assert_eq!(w.st.page, Page::Model);
}

#[test]
fn a_model_is_chosen_from_the_list_of_the_provider_that_is_picked() {
    let mut w = open("running");
    w.click("qwen3:4b");
    assert_eq!(w.click("↻ Refresh list"), [Action::RefreshModels]);
    let mut w = open("running");
    w.click("qwen3:4b");
    let chosen = w.click("qwen3:8b   (new)");
    assert_eq!(chosen, [Action::ChooseModel("local-qwen3-8b".into())]);
    let mut w = open("running");
    w.click("Local server");
    assert_eq!(
        (w.click("Codex"), w.st.provider.as_str()),
        (vec![], "codex")
    );
    w.click("Choose a model");
    let chosen = w.click("default   (new)");
    assert_eq!(chosen, [Action::ChooseModel("codex".into())]);
}

#[test]
fn an_engineers_own_model_and_back_to_the_default() {
    let own = |engineer: i64, name: Option<&str>| {
        vec![Action::SetEngineerModel {
            engineer,
            name: name.map(String::from),
        }]
    };
    let mut w = open("engineers-models");
    w.click("Claude Sonnet");
    assert_eq!(w.click("Follow the default"), own(2, None));
    let mut w = open("engineers-models");
    w.click("qwen3:4b (default)");
    let chosen = w.click("Local server · qwen3:8b");
    assert_eq!(chosen, own(1, Some("local-qwen3-8b")));
}

#[test]
fn the_buttons_that_set_replace_and_remove_a_key() {
    let mut w = open("model");
    w.click("Set key…");
    assert!(w.st.claude_key_open);
    assert_eq!(w.click("Save key"), [], "nothing was typed");
    w.st.claude_key = "typed".into();
    let set = |slot, value: Option<&str>| {
        vec![Action::SetKey {
            slot,
            value: value.map(String::from),
        }]
    };
    assert_eq!(w.click("Save key"), set(Slot::Anthropic, Some("typed")));
    assert!(!w.st.claude_key_open && w.st.claude_key.is_empty());
    w.click("Set key…");
    w.st.claude_key = "typed".into();
    assert_eq!(w.click("Cancel"), []);
    assert!(!w.st.claude_key_open && w.st.claude_key.is_empty());
    // Removing asks first.
    w.view.overview.keys[0].1 = ai_engineer::commands::KeyState::Saved;
    assert_eq!(w.click("Remove"), []);
    assert_eq!(w.click("Keep it"), []);
    w.click("Remove");
    assert_eq!(w.click("Remove"), set(Slot::Anthropic, None));
    let mut w = open("model-openai");
    assert_eq!(w.click("Remove key"), []);
    assert_eq!(w.click("Remove"), set(Slot::Openai, None));
}

#[test]
fn the_buttons_of_the_two_server_forms() {
    let mut w = open("model");
    assert_eq!(w.click("Refresh"), [Action::RefreshModels]);
    // The API's form first, the local server's below it.
    w.click("OpenRouter");
    assert_eq!(w.st.openai.url, crate::openai::OPENROUTER_URL);
    w.click("OpenAI");
    assert_eq!(w.st.openai.url, engineer_core::config::OPENAI_URL);
    w.st.openai.url = "http://127.0.0.1:9/v1".into();
    w.st.openai.key = "typed".into();
    let asked = w.click("Load models");
    let list = |url: &str, key: Option<&str>, target| {
        vec![Action::ListModels {
            url: url.into(),
            key: key.map(String::from),
            target,
        }]
    };
    let page = ModelsTarget::Page;
    assert_eq!(asked, list("http://127.0.0.1:9/v1", Some("typed"), page));
    w.st.openai.model = "m".into();
    let saved = w.click("Use this API");
    assert!(
        matches!(&saved[..], [Action::SaveServer(s)] if s.backend == Backend::Openai
            && s.url == "http://127.0.0.1:9/v1" && s.model == "m" && s.key.as_deref() == Some("typed")),
        "{saved:?}"
    );
    // (The first form's button says "Asking…" by now.)
    w.st.server.local_api = Some(LocalApi::Messages);
    let local = ModelsTarget::LocalPage(Some(LocalApi::Messages));
    let asked = w.click("Load models");
    assert_eq!(asked, list("http://127.0.0.1:11434", None, local));
    w.st.server.key = "typed too".into();
    w.st.server.context = "32768".into();
    let saved = w.click("Save server");
    assert!(
        matches!(&saved[..], [Action::SaveServer(s)] if s.backend == Backend::Local && s.model == "qwen3:4b"
            && s.context == 32768 && s.think.is_none() && s.key.as_deref() == Some("typed too")),
        "{saved:?}"
    );
    let think = w.switch("Let the model think");
    assert_eq!(think, [Action::SetThink(false)]);
    let cheats = w.switch("Offer cheats to this model");
    assert_eq!(cheats, [Action::SetCheats(true)]);
}

#[test]
fn the_buttons_of_opencodes_card() {
    let mut w = open("model-opencode");
    let out = Action::OpenCodeSignOut {
        integration: "openrouter".into(),
    };
    assert_eq!(w.click("Sign out"), [out]);
    assert_eq!(w.click("Connect"), [], "no key was typed");
    w.st.oc_key = "typed".into();
    let connect = Action::OpenCodeConnect {
        integration: "opencode-go".into(),
        key: Secret("typed".into()),
    };
    assert_eq!(w.click("Connect"), [connect]);
    let terminal = w.click("Sign in with a terminal…");
    assert_eq!(terminal, [Action::OpenCodeLogin]);
    assert_eq!(w.nth("Refresh", 1), [Action::OpenCodeRefresh]);
    w.view.opencode.integrations.clear();
    let load = w.click("Load the provider list");
    assert_eq!(load, [Action::OpenCodeLoadProviders]);
}

#[test]
fn one_saved_game_shows_no_list_and_several_are_chosen_added_and_removed() {
    let add = [Action::Games(GameOp::Add {
        name: "Ana".into(),
        host: "10.0.0.12".into(),
        port: 27015,
        password: "typed".into(),
    })];
    let mut w = open("settings");
    w.view.game = GameLink::Disconnected;
    w.ctx = egui::Context::default();
    assert_eq!(w.click("Add another game…"), []);
    let form = w.st.add_game.as_mut().unwrap();
    (form.name, form.host, form.password) = ("Ana".into(), "10.0.0.12".into(), "typed".into());
    assert_eq!(w.click("Add"), add);
    // The password is never drawn, and the players' port is said to be the wrong one while it is typed.
    let line = engineer_core::connections::port_warning(34197).unwrap();
    assert!(
        !w.texts
            .iter()
            .any(|(t, _)| t.contains("typed") || *t == line)
    );
    w.st.add_game.as_mut().unwrap().port = "34197".into();
    w.settle();
    assert!(w.texts.iter().any(|(t, _)| *t == line));
    assert!(!format!("{:?}", add).contains("typed"));
    assert_eq!(w.click("Cancel"), []);
    assert!(w.st.add_game.is_none());

    let mut w = open("games");
    assert_eq!(w.click("Remove…"), []);
    assert_eq!(
        w.click("Remove it and its password"),
        [Action::Games(GameOp::Remove("This PC".into()))]
    );
    w.st.game.name = "Ana's".into();
    let saved = w.click("Save connection");
    assert_eq!(
        saved[0],
        Action::Games(GameOp::Rename {
            name: "Ana's game".into(),
            new: "Ana's".into()
        })
    );
    w.st.confirm = Some(crate::ui::Confirm::SwitchGame("Server".into()));
    assert_eq!(
        w.click("Switch"),
        [Action::Games(GameOp::Choose("Server".into()))]
    );
}

#[test]
fn the_buttons_of_the_settings_page() {
    let game = |port, password: Option<&str>| {
        vec![Action::SaveGame {
            host: "127.0.0.1".into(),
            port,
            password: password.map(String::from),
        }]
    };
    let mut w = open("settings");
    w.view.game = GameLink::Disconnected;
    w.ctx = egui::Context::default();
    assert_eq!(
        w.click("Use these"),
        [Action::Games(GameOp::UseFactorio {
            host: "127.0.0.1".into(),
            port: 27015,
            password: "fixture".into(),
        })]
    );
    assert_eq!(w.click("Detect again"), [Action::DetectGame]);
    w.st.game.port = "27016".into();
    assert_eq!(w.click("Save connection"), game(27016, None));
    w.st.game.password = "typed".into();
    assert_eq!(w.click("Save connection"), game(27016, Some("typed")));
    w.view.factorio = None;
    let detect = w.click("Detect Factorio's settings");
    assert_eq!(detect, [Action::DetectGame]);
    let header = format!("Engineer   Humor: {}", {
        let label = engineer_core::config::HUMOR_LABELS[2];
        label.split(':').next().unwrap()
    });
    w.click(&header);
    for _ in 0..30 {
        w.settle();
    }
    let humor = w.click(engineer_core::config::HUMOR_NAMES[3]);
    assert_eq!(humor, [Action::SetHumor(3)]);
    let cheats = w.switch("Offer cheats to the active model");
    assert_eq!(cheats, [Action::SetCheats(true)]);
    let think = w.switch("Let the active model think");
    assert_eq!(think, [Action::SetThink(false)]);
    let start = w.switch("Start with my computer");
    assert_eq!(start, [Action::SetStartWithOs(true)]);
    for (label, policy) in [
        ("Automatic", UpdatePolicy::Auto),
        ("Off", UpdatePolicy::Off),
    ] {
        assert_eq!(w.click(label), [Action::SetUpdatePolicy(policy)]);
    }
    w.view.overview.updates = UpdatePolicy::Off;
    let tell = w.click("Tell me");
    assert_eq!(tell, [Action::SetUpdatePolicy(UpdatePolicy::Notify)]);
    assert_eq!(w.click("Check now"), [Action::CheckUpdates]);
    assert_eq!(w.click("Run setup again…"), [Action::DetectGame]);
    assert!(w.st.wizard.is_some());
}

#[test]
fn the_buttons_for_the_mod_and_the_updates() {
    let mut w = open("mod");
    assert_eq!(w.click("Install/Update mod"), [Action::InstallMod]);
    assert_eq!(w.click("Save zip for friends…"), [Action::SaveModZip]);
    let mut w = open("update");
    assert_eq!(w.click("Install update"), [Action::InstallUpdate]);
    // Saved already: not downloaded twice.
    assert_eq!(open("update-ready").click("Install update"), []);
    w.view.self_update.restart = Some("/new/file".into());
    assert_eq!(w.click("Restart now"), [Action::RestartIntoUpdate]);
}

#[test]
fn a_folder_install_is_offered_no_button_only_why() {
    let why = ai_engineer::updating::NOT_SINGLE;
    let mut w = open("update");
    w.view.self_update.off = Some(why.into());
    w.settle();
    w.place(why, 0);
    assert!(w.texts.iter().all(|(t, _)| t != "Install update"));
}

#[test]
fn the_buttons_of_the_logs_page() {
    let mut w = open("engineers-logs");
    assert_eq!(w.click("Open folder"), [Action::OpenLogFolder]);
    w.click("#2 Beta (id 2)");
    w.click("General (the app's own)");
    assert_eq!(w.st.log_filter, LogFilter::General);
    let at = w.place("Copy", 0).center();
    let press = |pressed| Ev::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.draw(vec![Ev::PointerMoved(at), press(true)]);
    let size = vec2(1000.0, 4000.0);
    let none = Modifiers::NONE;
    let (_, out) = drawn(&w.ctx, &mut w.st, &w.view, size, vec![press(false)], none);
    let copied = w.view.filtered_logs(LogFilter::General);
    let copied: Vec<&str> = copied.iter().map(|l| l.as_str()).collect();
    let copied = egui::OutputCommand::CopyText(copied.join("\n"));
    assert_eq!(out.platform_output.commands, [copied]);
}

#[test]
fn the_buttons_of_the_wizard() {
    let mut w = open("wizard1");
    let step = |w: &Clicked| w.st.wizard.as_ref().map(|z| z.step);
    w.st.wizard.as_mut().unwrap().password.clear();
    w.settle();
    assert_eq!(
        (w.click("Next"), step(&w)),
        (vec![], Some(0)),
        "no password"
    );
    w.click("Use these");
    let taken = w.st.wizard.as_ref().unwrap().password.clone();
    assert_eq!(taken, "fixture-password");
    w.click("Next");
    assert_eq!(step(&w), Some(1));
    let asked = w.click("Load models");
    assert!(
        matches!(
            &asked[..],
            [Action::ListModels {
                target: ModelsTarget::LocalWizard(_),
                ..
            }]
        ),
        "{asked:?}"
    );
    for (title, brain) in [
        ("Claude API", BrainKind::Claude),
        ("OpenAI-compatible API", BrainKind::Openai),
        ("Claude Code / Codex / OpenCode", BrainKind::Cli),
        ("Local model", BrainKind::Local),
    ] {
        w.click(title);
        assert!(w.st.wizard.as_ref().unwrap().brain == brain, "{title}");
    }
    w.click("Next");
    w.click(engineer_core::config::HUMOR_NAMES[1]);
    w.click("Next");
    w.click("Back");
    w.click("Next");
    assert_eq!(step(&w), Some(3));
    let done = w.click("Save and start");
    assert!(
        matches!(&done[..], [Action::Wizard { start: true, input }] if input.humor == 1),
        "{done:?}"
    );
    let mut w = open("wizard1");
    w.view.factorio = None;
    let detect = w.click("Detect Factorio's settings");
    assert_eq!(detect, [Action::DetectGame]);
    w.click("Cancel");
    assert_eq!(step(&w), None);
    let mut w = open("wizard-openai");
    let asked = w.click("Load models");
    assert!(
        matches!(
            &asked[..],
            [Action::ListModels {
                target: ModelsTarget::Wizard,
                ..
            }]
        ),
        "{asked:?}"
    );
}

#[test]
fn whatever_plays_has_its_cheats_switch_once() {
    let ids = engineer_core::config::CLI_KINDS.map(|k| k.as_str());
    for id in ["claude", "openai", "local"].into_iter().chain(ids) {
        let mut w = open("model");
        w.view.overview.active_provider_id = id.into();
        // (A local server's switch is in its own card.)
        if id != "local" {
            w.view.overview.server = None;
        }
        w.settle();
        let shown = (w.texts.iter())
            .filter(|(t, _)| t == "Offer cheats to this model")
            .count();
        assert_eq!(shown, 1, "{id}");
    }
}

#[test]
fn the_status_page_shows_each_engineers_state_and_model() {
    let c = open("engineers");
    let texts: Vec<&str> = c.texts.iter().map(|(t, _)| t.as_str()).collect();
    // A row reads: who, its state, its model, and what it is at while it isn't idle.
    for row in [
        &[
            "#1 Nayfall's engineer (id 1)",
            "busy",
            "· qwen3:4b (default)",
            "Mining gold-stromatolite near (44, 87)",
        ][..],
        &[
            "#2 Beta (id 2)",
            "waiting for the model",
            "· Claude Sonnet",
            "Placing a stone furnace",
        ],
        &["#3 Gamma (id 3)", "idle", "· qwen3:4b (default)"],
    ] {
        assert!(
            texts.windows(row.len()).any(|w| w == row),
            "no row {row:?} in {texts:?}"
        );
    }
}

#[test]
fn copied_is_said_only_beside_the_code_that_was_copied() {
    let mut w = open("unpaired");
    w.click("Copy");
    assert!(w.texts.iter().any(|(t, _)| t == "Copied"));
    w.view.apply(&Event::Unpaired, "10:00");
    w.view.apply(&Event::PairingCode("999111".into()), "10:01");
    w.settle();
    assert!(w.texts.iter().any(|(t, _)| t == "Copy"));
    assert!(!w.texts.iter().any(|(t, _)| t == "Copied"));
}

#[test]
fn a_notice_is_drawn_once_on_the_settings_page() {
    let mut w = open("settings");
    w.view.notice = Some(Notice {
        ok: true,
        text: "Humor saved.".into(),
    });
    w.settle();
    let drawn = w.texts.iter().filter(|(t, _)| t == "Humor saved.").count();
    assert_eq!(drawn, 1);
}

/// The chips the core sends (worker.rs `push_overview`), asked by kind and not by their words.
#[test]
fn the_wizard_says_it_found_a_local_server() {
    let mut w = open("wizard2");
    w.view.found = vec![Found {
        kind: crate::wizard::BrainKind::Local,
        label: "Local server".into(),
        present: true,
    }];
    w.settle();
    let cards: Vec<&String> = w.texts.iter().map(|(t, _)| t).collect();
    assert!(
        cards.iter().any(|t| t.contains("Found: Local server")),
        "{cards:?}"
    );
}

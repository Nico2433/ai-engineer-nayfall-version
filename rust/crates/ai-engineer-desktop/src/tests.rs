//! The window without a window: every fixture draws at both sizes without a panic, the state rules, and the keyboard.
use crate::fixtures::*;
use crate::model::*;
use crate::ui::{self, UiState};
use crate::wizard::{BrainKind, Wizard};
use ai_engineer::events::Event;
use eframe::egui::{self, Event as Ev, Key, Modifiers, RawInput, Rect, pos2, vec2};

mod click_tests;
mod truth_tests;

/// One frame of the window at `size`, with `events` as input; the actions it asked for.
fn frame(
    ctx: &egui::Context,
    st: &mut UiState,
    view: &ViewState,
    size: egui::Vec2,
    events: Vec<Ev>,
) -> Vec<Action> {
    frame_with(ctx, st, view, size, events, Modifiers::NONE)
}

fn frame_with(
    ctx: &egui::Context,
    st: &mut UiState,
    view: &ViewState,
    size: egui::Vec2,
    events: Vec<Ev>,
    modifiers: Modifiers,
) -> Vec<Action> {
    drawn(ctx, st, view, size, events, modifiers).0
}

/// A frame's actions, and what it drew.
fn drawn(
    ctx: &egui::Context,
    st: &mut UiState,
    view: &ViewState,
    size: egui::Vec2,
    events: Vec<Ev>,
    modifiers: Modifiers,
) -> (Vec<Action>, egui::FullOutput) {
    let mut actions = vec![];
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
        events,
        modifiers,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        crate::theme::apply(ctx);
        actions = ui::show(ctx, st, view);
    });
    (actions, out)
}

fn key(k: Key) -> Vec<Ev> {
    vec![Ev::Key {
        key: k,
        physical_key: Some(k),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]
}

#[test]
fn every_fixture_draws_at_the_minimum_and_the_default_size() {
    for name in SCENARIOS {
        let (view, mut st) = fixture(name).unwrap_or_else(|| panic!("{name}: no such scenario"));
        let ctx = egui::Context::default();
        for size in [vec2(720.0, 480.0), vec2(900.0, 600.0)] {
            // Two frames: the second lays out what the first measured.
            frame(&ctx, &mut st, &view, size, vec![]);
            frame(&ctx, &mut st, &view, size, vec![]);
            if name.starts_with("wizard") && size.y > 500.0 {
                assert!(
                    st.overflow_y <= 0.5,
                    "{name}: the wizard scrolls by {} px at {size:?}",
                    st.overflow_y
                );
            }
            assert!(
                st.overflow_x <= 1.0,
                "{name} at {size:?}: content runs {} px past the window's width",
                st.overflow_x
            );
        }
    }
    assert!(fixture("no-such-scenario").is_none());
}

#[test]
fn the_banner_about_a_game_without_the_mod_stays_through_the_retries_and_goes_when_the_app_is_paired()
 {
    let (mut v, _) = fixture("stopped").unwrap();
    let connected = Event::Connected {
        host: "127.0.0.1".into(),
        port: 27015,
    };
    // (Told by what it is, whatever its words are.)
    let no_mod = Event::Disconnected {
        why: "no mod here".into(),
        no_mod: true,
    };
    // The app connects, finds no mod, and does it again every few seconds: the banner never flickers off.
    for _ in 0..3 {
        v.apply(&connected, "10:00");
        let kept = v.error.clone();
        v.apply(&no_mod, "10:00");
        assert!(
            v.error
                .as_ref()
                .is_some_and(|b| b.text.starts_with("Connected to Factorio, but "))
        );
        assert!(
            kept.is_none()
                || kept.is_some_and(|b| b.text.starts_with("Connected to Factorio, but "))
        );
    }
    // Another kind of error is still cleared by a connection, and a pairing clears the banner.
    v.apply(
        &Event::Disconnected {
            why: "the socket closed".into(),
            no_mod: false,
        },
        "10:01",
    );
    v.apply(&connected, "10:01");
    assert!(v.error.is_none());
    v.apply(&no_mod, "10:02");
    v.apply(&connected, "10:02");
    assert!(v.error.is_some());
    // A pairing code is only given by a game that has the mod: the banner goes with it.
    v.apply(&Event::PairingCode("123456".into()), "10:02");
    assert!(v.error.is_none());
    v.apply(&no_mod, "10:03");
    v.apply(&connected, "10:03");
    assert!(v.error.is_some());
    v.apply(
        &Event::Paired {
            owner: "Alex".into(),
            save: "s".into(),
        },
        "10:02",
    );
    assert!(v.error.is_none());
}

#[test]
fn a_context_under_what_the_engineer_needs_is_accepted_and_said_in_the_words_of_the_start_warning()
{
    let said = engineer_core::room::form_warning(16384, true).expect("small");
    assert!(
        said.contains("are left for the conversation")
            && said.contains("Raising the context length")
    );
    // The same entry is still valid for the form (only the 8192 floor refuses).
    let mut f = crate::openai::OpenaiForm::default();
    f.url = "http://127.0.0.1:1/v1".into();
    f.model = "m".into();
    f.context = "16384".into();
    assert!(f.problem().is_none());
    assert_eq!(engineer_core::room::form_warning(32768, true), None);
}

#[test]
fn events_move_the_state_and_the_status_says_what_to_do_next() {
    let (mut v, _) = fixture("stopped").unwrap();
    assert_eq!((v.state_word(), v.run), ("Stopped", RunState::Stopped));
    assert!(v.next_step().contains("Press Start"));
    v.apply(&Event::Connecting, "10:00");
    assert_eq!(v.run, RunState::Starting);
    assert!(v.next_step().contains("Waiting for Factorio"));
    v.apply(
        &Event::Connected {
            host: "127.0.0.1".into(),
            port: 27015,
        },
        "10:00",
    );
    assert!(v.next_step().contains("Getting a pairing code"));
    assert!(v.waiting.is_none(), "connected: nothing is waited for");
    v.apply(&Event::PairingCode("123456".into()), "10:00");
    assert!(v.next_step().contains("/ai-pair 123456"));
    v.apply(
        &Event::Paired {
            owner: "Alex".into(),
            save: "s".into(),
        },
        "10:01",
    );
    assert_eq!(
        (v.run, v.pairing_code.clone(), v.paired.clone()),
        (RunState::Running, None, Some("Alex".into()))
    );
    assert!(v.next_step().contains("playing in your game"));
    v.apply(&Event::Doing("Mining coal".into()), "10:02");
    assert_eq!(v.doing.as_deref(), Some("Mining coal"));
    v.apply(&Event::Doing(String::new()), "10:02");
    assert_eq!(v.doing, None);
    // Let go by the game or by the Unpair button: no owner, no engineers, no error, and the new code shows by itself.
    v.apply(&Event::Unpaired, "10:02");
    assert!(v.paired.is_none() && v.pairing_code.is_none() && v.error.is_none());
    assert!(v.next_step().contains("Getting a pairing code"));
    v.apply(&Event::PairingCode("654321".into()), "10:02");
    assert_eq!(v.pairing_code.as_deref(), Some("654321"));
    assert!(v.next_step().contains("/ai-pair 654321"));
    v.apply(
        &Event::Paired {
            owner: "Alex".into(),
            save: "s".into(),
        },
        "10:02",
    );
    // A lost connection says so, un-pairs and waits; a fatal one stops the run with its reason.
    v.apply(
        &Event::Disconnected {
            why: "broken pipe".into(),
            no_mod: false,
        },
        "10:03",
    );
    assert!(
        v.error.as_ref().unwrap().text.contains("broken pipe")
            && v.paired.is_none()
            && v.game == GameLink::Waiting
    );
    v.apply(
        &Event::Connected {
            host: "h".into(),
            port: 1,
        },
        "10:04",
    );
    assert!(v.error.is_none(), "a reconnect clears the banner");
    v.apply(
        &Event::Fatal("Factorio rejected the RCON password.".into()),
        "10:05",
    );
    assert_eq!(v.run, RunState::Stopped);
    assert!(v.error.as_ref().unwrap().text.contains("RCON password"));
}

#[test]
fn recent_activity_keeps_actions_not_chatter_and_shows_the_last_five_newest_first() {
    let (mut v, _) = fixture("stopped").unwrap();
    for line in [
        "Connected to Factorio at h:1",
        "Waiting for Factorio... x",
        "  turn took 2s",
        "[t] a1",
        "a2",
        "a3",
        "a4",
        "a5",
        "a6",
        "a7",
    ] {
        v.apply(&Event::Log(line.into()), "t");
    }
    assert_eq!(v.recent(), ["a7", "a6", "a5", "a4", "a3"]);
    assert_eq!(v.activity.len(), 7, "chatter isn't an action");
    v.apply(
        &Event::Log("error: the model server didn't answer".into()),
        "11:00",
    );
    assert_eq!(
        v.error.as_ref().map(|b| b.text.as_str()),
        Some("the model server didn't answer")
    );
}

#[test]
fn the_wizard_checks_what_it_can_as_you_go_and_hands_the_core_whole_answers() {
    let (view, _) = fixture("wizard1").unwrap();
    let mut w = Wizard::new(&view);
    w.password.clear();
    assert!(w.problem(0).unwrap().contains("password"));
    w.password = "pw".into();
    w.port = "99999".into();
    assert!(w.problem(0).unwrap().contains("port"));
    w.port = "27015".into();
    assert!(w.problem(0).is_none());
    w.brain = BrainKind::Claude;
    assert!(w.problem(1).unwrap().contains("sk-ant-"));
    w.claude_key = concat!("sk", "-ant-api03-abcdefghijklmnopqrstuvwxyz").into();
    assert!(w.problem(1).is_none());
    w.brain = BrainKind::Local;
    w.url = "http://user:pw@host".into();
    assert!(w.problem(1).unwrap().contains("user name or password"));
    w.url = "http://127.0.0.1:11434/".into();
    w.model = "qwen3:4b".into();
    w.context = "4096".into();
    assert!(w.problem(1).unwrap().contains("8192"));
    w.context = "16384".into();
    assert!(w.problem(1).is_none());
    let input = w.input().unwrap();
    assert_eq!(
        (input.host.as_str(), input.port, input.humor),
        ("127.0.0.1", 27015, 2)
    );
    assert!(
        matches!(&input.brain, ai_engineer::commands::Brain::Server(s) if s.url == "http://127.0.0.1:11434" && s.context == 16384)
    );
    w.password.clear();
    assert!(w.input().is_err());
}

#[test]
fn enter_goes_on_and_escape_goes_back_in_the_wizard() {
    let (view, mut st) = fixture("wizard1").unwrap();
    let ctx = egui::Context::default();
    assert_eq!(st.wizard.as_ref().unwrap().step, 0);
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::Enter));
    assert_eq!(st.wizard.as_ref().unwrap().step, 1, "Enter = Next");
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::Escape));
    assert_eq!(st.wizard.as_ref().unwrap().step, 0, "Esc = Back");
    // With a missing answer, Enter doesn't go on.
    st.wizard.as_mut().unwrap().password.clear();
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::Enter));
    assert_eq!(st.wizard.as_ref().unwrap().step, 0);
    // Esc on the first step leaves the wizard.
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::Escape));
    assert!(st.wizard.is_none());
}

#[test]
fn the_last_step_hands_the_core_the_answers_and_a_refusal_comes_back_as_a_message() {
    let (view, mut st) = fixture("wizard4").unwrap();
    st.wizard.as_mut().unwrap().model = "qwen3:4b".into();
    let ctx = egui::Context::default();
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    let actions = frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::Enter));
    let sent: Vec<&Action> = actions
        .iter()
        .filter(|a| matches!(a, Action::Wizard { .. }))
        .collect();
    assert_eq!(sent.len(), 1, "{actions:?}");
    assert!(
        matches!(sent[0], Action::Wizard { start: true, input } if input.host == "127.0.0.1" && input.password == "fixture-password")
    );
}

#[test]
fn quit_and_refresh_are_keyboard_shortcuts() {
    let (view, mut st) = fixture("running").unwrap();
    let ctx = egui::Context::default();
    let ctrl_q = vec![Ev::Key {
        key: Key::Q,
        physical_key: Some(Key::Q),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }];
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    assert!(
        frame_with(
            &ctx,
            &mut st,
            &view,
            vec2(900.0, 600.0),
            ctrl_q,
            Modifiers::COMMAND
        )
        .contains(&Action::Quit)
    );
    assert!(
        frame(&ctx, &mut st, &view, vec2(900.0, 600.0), key(Key::F5))
            .contains(&Action::RefreshModels)
    );
}

#[test]
fn the_window_title_is_stable() {
    assert_eq!(crate::TITLE, "AI Engineer");
}

/// Every non-ASCII character the UI's code can show has a glyph in the fonts the window loads (egui's defaults lack
/// some arrows and marks and draw a box instead).
#[test]
fn every_symbol_in_the_ui_strings_has_a_glyph() {
    let ctx = egui::Context::default();
    let _ = ctx.run(RawInput::default(), |_| {});
    let sources = [
        include_str!("ui.rs"),
        include_str!("wizard.rs"),
        include_str!("model.rs"),
        include_str!("widgets.rs"),
        include_str!("fixtures.rs"),
        include_str!("worker.rs"),
        include_str!("main.rs"),
    ];
    let mut missing = std::collections::BTreeSet::new();
    for src in sources {
        for line in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
            for c in line.chars().filter(|c| !c.is_ascii()) {
                for font in [
                    egui::FontId::proportional(14.0),
                    egui::FontId::monospace(14.0),
                ] {
                    if !ctx.fonts_mut(|f| f.has_glyph(&font, c)) {
                        missing.insert(c);
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "no glyph for: {missing:?}");
}

#[test]
fn a_model_that_needs_its_key_blocks_start_and_says_so() {
    let (blocked, st) = fixture("model-missing-key").unwrap();
    let (plain, _) = fixture("model").unwrap();
    assert!(blocked.blocked().unwrap().contains("needs an API key"));
    assert!(blocked.next_step().contains("Model & keys"));
    assert!(plain.blocked().is_none());
    assert_eq!(
        st.provider, "claude",
        "the fixture's provider survives the first sync"
    );
    // Same page, different pixels: the two are no longer the same state.
    let (_, st_plain) = fixture("model").unwrap();
    assert_ne!(st.provider, st_plain.provider);
}

#[test]
fn the_update_line_says_when_it_was_last_checked() {
    let (v, _) = fixture("settings").unwrap();
    assert_eq!(v.checked_text(), "checked 12 min ago");
    let mut v = v;
    v.update_checked = None;
    assert_eq!(v.checked_text(), "not checked yet");
}

#[test]
fn the_pending_line_fits_the_sidebar_on_one_line() {
    let (v, st) = fixture("claude-key").unwrap();
    let text = format!(">> {}", v.pending_choice(&st.provider).unwrap());
    let ctx = egui::Context::default();
    let _ = ctx.run(RawInput::default(), |_| {});
    let w = ctx.fonts_mut(|f| {
        f.layout_no_wrap(
            text.clone(),
            egui::FontId::proportional(12.0),
            egui::Color32::WHITE,
        )
        .size()
        .x
    });
    assert!(w <= 150.0, "{text:?} is {w} px wide (the sidebar has 152)");
}

#[test]
fn the_close_button_goes_to_the_tray_only_where_there_is_one() {
    use crate::{CloseRequest::*, close_request};
    // A fixture just closes; no tray host minimizes; with a host the native window really closes (on Windows too: a hidden window
    // gets no frames, so the tray's clicks would never be read).
    assert_eq!(close_request(true, true), Proceed);
    assert_eq!(close_request(false, false), Minimize);
    assert_eq!(close_request(false, true), ToTray);
}

#[test]
fn a_fixture_can_have_the_provider_list_open_from_the_first_frame() {
    let (view, mut st) = fixture("model-providers-open").unwrap();
    let ctx = egui::Context::default();
    for n in 0..4 {
        frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "the list is open after frame {n}"
        );
    }
}

/// WCAG contrast ratio of two opaque colours.
fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let l = |c: egui::Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (l(a), l(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn a_disabled_button_is_plain_grey_with_readable_text_whatever_its_kind() {
    use crate::theme::*;
    // The label on the grey fill reads (at least 4.5:1), and the fill is not the amber of the enabled accent button.
    assert!(
        contrast(MUTED, DISABLED_FILL) >= 4.5,
        "{}",
        contrast(MUTED, DISABLED_FILL)
    );
    assert_ne!(DISABLED_FILL, ACCENT);
    // And a frame draws one without hover or pointer: no panic, the look is the same for the three kinds.
    let ctx = egui::Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        crate::theme::apply(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(false, |ui| {
                let a = crate::widgets::accent_button(ui, "Connect");
                let d = crate::widgets::danger_button(ui, "Stop");
                assert!(!a.enabled() && !d.enabled());
                assert!(!a.hovered() && !a.is_pointer_button_down_on());
            });
        });
    });
}

#[test]
fn several_engineers_show_their_own_state_and_their_labelled_lines_are_read_like_any_other() {
    use ai_engineer::events::{EngineerRow, EngineerState};
    let (mut v, _) = fixture("stopped").unwrap();
    let rows = vec![
        EngineerRow {
            id: 11,
            number: 1,
            name: "Alpha".into(),
            state: EngineerState::Busy,
            doing: "mining".into(),
            model: "small".into(),
            model_label: "small".into(),
            own_model: false,
            switching: None,
        },
        EngineerRow {
            id: 12,
            number: 2,
            name: "Beta".into(),
            state: EngineerState::Waiting,
            doing: String::new(),
            model: "big".into(),
            model_label: "big".into(),
            own_model: true,
            switching: Some("small".into()),
        },
    ];
    v.apply(&Event::Engineers(rows.clone()), "t");
    assert_eq!(v.engineers, rows);
    // The chatter of an engineer with siblings is chatter too; its actions keep their label in the activity; its error is the banner.
    v.apply(&Event::Log("#2 Beta (id 12):   turn took 3s".into()), "t");
    v.apply(
        &Event::Log("#1 Alpha (id 11): walked to the iron".into()),
        "t",
    );
    assert_eq!(v.recent(), ["#1 Alpha (id 11): walked to the iron"]);
    v.apply(
        &Event::Log("#2 Beta (id 12): error: the model server didn't answer".into()),
        "11:00",
    );
    assert_eq!(
        v.error.as_ref().map(|b| b.text.as_str()),
        Some("the model server didn't answer")
    );
    // A lost connection ends the list.
    v.apply(
        &Event::Disconnected {
            why: "gone".into(),
            no_mod: false,
        },
        "t",
    );
    assert!(v.engineers.is_empty());
}

#[test]
fn the_mod_card_fixtures_differ_in_whether_the_installed_mod_matches_the_app() {
    let (old, st) = fixture("mod").unwrap();
    assert_eq!(st.page, Page::Settings);
    assert!(old.mod_status.as_ref().unwrap().mismatch());
    let (same, _) = fixture("mod-current").unwrap();
    assert!(!same.mod_status.as_ref().unwrap().mismatch());
    // Status shows the warning only for a mismatch (a fresh view has none and draws fine).
    let ctx = egui::Context::default();
    let mut st = UiState::new();
    for view in [
        old,
        same,
        ViewState::new("0.0.0", ai_engineer::commands::Overview::empty()),
    ] {
        frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    }
}

#[test]
fn every_fixture_shows_the_real_version_and_never_an_old_made_up_one() {
    for name in SCENARIOS {
        let (view, _) = fixture(name).unwrap();
        assert_eq!(view.version, engineer_core::VERSION, "{name}");
        if let Some(u) = &view.update {
            assert!(u.contains(engineer_core::VERSION), "{name}: {u}");
        }
        if let Some(a) = &view.self_update.available {
            assert_ne!(
                a,
                engineer_core::VERSION,
                "{name}: an update offered is a newer one"
            );
        }
    }
    let (view, _) = fixture("update").unwrap();
    assert!(view.self_update.available.is_some() && view.self_update.previous.is_some());
}

#[test]
fn a_log_line_is_taken_apart_into_its_time_its_engineers_tag_and_the_rest() {
    let p = crate::model::parts_of("[10:15:38] #1 Nayfall's engineer (id 1):   job_failed: x");
    assert_eq!(p.stamp, "[10:15:38] ");
    assert_eq!(p.label, "#1 Nayfall's engineer (id 1): ");
    assert_eq!(p.engineer, Some((1, 1, "Nayfall's engineer")));
    assert_eq!(p.rest, "  job_failed: x");
    let g = crate::model::parts_of("[10:17:08] model: big chosen in game");
    assert_eq!((g.stamp, g.label, g.engineer), ("[10:17:08] ", "", None));
    assert_eq!(g.rest, "model: big chosen in game");
    // No stamp (the activity's lines), and text that only looks like a tag.
    let a = crate::model::parts_of("#2 Beta (id 21): woken");
    assert_eq!((a.stamp, a.engineer), ("", Some((2, 21, "Beta"))));
    for odd in [
        "#hash tag",
        "# 3 x",
        "[not a time] #1 x (id 1): y",
        "#2 Beta (id x): z",
    ] {
        assert_eq!(crate::model::parts_of(odd).engineer, None, "{odd}");
    }
}

/// A tool call's JSON has no spaces: beside the time it must wrap inside the panel, never start to the left of it (a player's screenshot).
#[test]
fn a_long_log_line_stays_inside_its_panel() {
    let steps = r#"{"action":"pick_up","x":217.5,"y":-453.5},"#.repeat(20);
    for line in [
        format!(r#"[17:10:12]   tool queue {{"action":"add","args":{{"steps":[{steps}"#),
        format!("[17:10:12] #1 Nayfall's engineer (id 1):   tool queue {steps}"),
        "x".repeat(900),
    ] {
        for width in [420.0_f32, 1200.0] {
            let ctx = egui::Context::default();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 900.0))),
                ..Default::default()
            };
            let mut panel = Rect::NOTHING;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.indent("in", |ui| {
                        panel = ui.max_rect();
                        crate::widgets::log_line(ui, &line);
                    });
                });
            });
            let mut rows = 0;
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    for row in &t.galley.rows {
                        let r = row.rect_without_leading_space().translate(t.pos.to_vec2());
                        rows += 1;
                        assert!(
                            r.left() >= panel.left() - 1.0 && r.right() <= panel.right() + 1.0,
                            "{r:?} leaves {panel:?} at width {width}"
                        );
                    }
                }
            }
            assert!(rows >= 2, "the line wraps ({rows} rows at {width})");
        }
    }
}

#[test]
fn the_log_selector_shows_everything_the_apps_own_lines_or_one_engineers() {
    use crate::model::LogFilter::*;
    let (view, _) = fixture("engineers").unwrap();
    let all = view.filtered_logs(All).len();
    let general = view.filtered_logs(General);
    let beta = view.filtered_logs(Engineer(2));
    assert_eq!(all, view.logs.len());
    assert!(
        general
            .iter()
            .all(|l| crate::model::parts_of(l).engineer.is_none())
    );
    assert!(
        general.iter().any(|l| l.contains("chosen in game"))
            && general.iter().any(|l| l.contains("Paired with"))
    );
    assert!(beta.iter().all(|l| l.contains("#2 Beta (id 2)")) && !beta.is_empty());
    assert!(
        view.filtered_logs(Engineer(1))
            .iter()
            .all(|l| l.contains("#1 "))
    );
    // Every line is in exactly one of: the app's own, #1, #2, #3.
    let sum = general.len()
        + view.filtered_logs(Engineer(1)).len()
        + view.filtered_logs(Engineer(2)).len()
        + view.filtered_logs(Engineer(3)).len();
    assert_eq!(sum, all);
    let who: Vec<(i64, i64, String)> = view.log_engineers();
    assert_eq!(
        who.iter().map(|(_, n, _)| *n).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let mut stopped = view.clone();
    stopped.engineers.clear();
    assert_eq!(
        stopped.log_engineers().len(),
        3,
        "from the lines alone when none is hosted"
    );
}

#[test]
fn the_logs_page_draws_for_each_selection_without_running_past_the_window() {
    use crate::model::LogFilter;
    let (view, mut st) = fixture("engineers-logs").unwrap();
    assert_eq!(st.log_filter, LogFilter::Engineer(2));
    let ctx = egui::Context::default();
    for filter in [
        LogFilter::All,
        LogFilter::General,
        LogFilter::Engineer(1),
        LogFilter::Engineer(2),
    ] {
        st.log_filter = filter;
        for size in [vec2(720.0, 480.0), vec2(900.0, 600.0)] {
            frame(&ctx, &mut st, &view, size, vec![]);
            frame(&ctx, &mut st, &view, size, vec![]);
            assert!(
                st.overflow_x <= 1.0,
                "{filter:?} at {size:?}: {} px",
                st.overflow_x
            );
        }
    }
    // An engineer that isn't in the log any more falls back to All.
    st.log_filter = LogFilter::Engineer(99);
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    assert_eq!(st.log_filter, LogFilter::All);
}

#[test]
fn waiting_for_the_game_names_the_address_tried_and_the_restart_hint_or_the_precise_cause() {
    let (mut v, _) = fixture("stopped").unwrap();
    v.apply(&Event::Connecting, "10:00");
    v.apply(
        &Event::Waiting {
            target: "10.1.2.3:27015".into(),
            stale: None,
        },
        "10:00",
    );
    let say = v.next_step();
    assert!(
        say.contains("10.1.2.3:27015") && say.contains("restart Factorio"),
        "{say}"
    );
    v.apply(
        &Event::Waiting {
            target: "10.1.2.3:27015".into(),
            stale: Some("Factorio is still listening on 127.0.0.1:27015, not on 10.1.2.3:27015: restart it so it reads the new address.".into()),
        },
        "10:00",
    );
    assert!(v.next_step().contains("still listening on 127.0.0.1:27015"));
    v.apply(
        &Event::Connected {
            host: "10.1.2.3".into(),
            port: 27015,
        },
        "10:01",
    );
    assert!(v.waiting.is_none());
}

#[test]
fn a_stop_asked_by_another_copy_quits_the_window() {
    use engineer_core::instance::{Claim, claim_instance_with, request_stop};
    let Claim::Held(guard) = claim_instance_with(0, Some("token".into())) else {
        panic!("no claim")
    };
    let shared = std::sync::Arc::new(crate::tray::Shared::default());
    crate::quit_when_asked(&guard, shared.clone());
    assert_eq!(request_stop(guard.port(), "token"), Ok(true));
    let start = std::time::Instant::now();
    while !shared.quit.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(start.elapsed().as_secs() < 10, "the window goes on");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_core_that_is_gone_is_said_and_the_window_no_longer_says_running() {
    let (mut view, _) = fixture("running").unwrap();
    assert_eq!(view.run, RunState::Running);
    view.core_gone();
    assert_eq!(view.run, RunState::Stopped);
    assert!(view.error.unwrap().text.contains("start it again"));
}

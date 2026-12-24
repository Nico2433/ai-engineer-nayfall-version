//! The window tells the truth: what was typed stays, what ended isn't shown, and no made-up settings are.
use super::*;
use engineer_core::config::ConfigOptions;

fn look(st: &mut UiState, view: &ViewState) {
    let ctx = egui::Context::default();
    frame(&ctx, st, view, vec2(900.0, 600.0), vec![]);
}

#[test]
fn what_is_typed_in_a_form_stays_until_the_settings_that_form_shows_change() {
    let (mut view, mut st) = fixture("model").unwrap();
    look(&mut st, &view);
    st.server.url = "http://10.0.0.9:8080".into();
    st.openai.url = "https://my.server/v1".into();
    st.openai.key = "typed".into();
    st.game.password = "typed".into();
    // "Let the model think" is saved at once, and so is another model in use, set up for the other form.
    view.overview.server.as_mut().unwrap().think = false;
    look(&mut st, &view);
    assert_eq!(st.server.url, "http://10.0.0.9:8080");
    assert_eq!(st.openai.key, "typed");
    let (openai, _) = fixture("model-openai").unwrap();
    view.overview.openai = openai.overview.openai;
    look(&mut st, &view);
    assert_eq!(st.openai.url, "https://openrouter.ai/api/v1");
    assert_eq!(st.server.url, "http://10.0.0.9:8080");
    assert_eq!(st.game.password, "typed");
    view.overview.game = Some(("10.0.0.2".into(), 27016));
    look(&mut st, &view);
    assert_eq!(
        (st.game.host.as_str(), st.game.password.as_str()),
        ("10.0.0.2", "")
    );
    assert_eq!(st.server.url, "http://10.0.0.9:8080");
    view.overview.server.as_mut().unwrap().model = "qwen3:8b".into();
    look(&mut st, &view);
    assert_eq!(st.server.url, "http://127.0.0.1:11434");
    assert_eq!(st.server.model, "qwen3:8b");
}

/// A way a session ends: its name, and what the view is told.
type End<'a> = (&'a str, &'a dyn Fn(&mut ViewState));

#[test]
fn nothing_of_a_session_is_shown_once_it_is_over() {
    let lost = Event::Disconnected {
        why: "broken pipe".into(),
        no_mod: false,
    };
    let ends: [End; 4] = [
        ("Stop", &|v| v.stopped()),
        ("a lost connection", &|v| v.apply(&lost, "t")),
        // (The game's address was changed: the app connects there without having lost the other.)
        ("another game", &|v| v.apply(&Event::Connecting, "t")),
        ("an unpairing", &|v| v.apply(&Event::Unpaired, "t")),
    ];
    for (what, end) in ends {
        let (mut v, _) = fixture("engineers").unwrap();
        v.pairing_code = Some("123456".into());
        end(&mut v);
        assert!(v.engineers.is_empty(), "{what}");
        assert_eq!(
            (v.doing, v.paired, v.pairing_code),
            (None, None, None),
            "{what}"
        );
    }
}

#[test]
fn settings_that_cant_be_read_open_an_empty_window_not_the_test_data_nor_a_first_run() {
    let dir = std::env::temp_dir().join(format!("aie-first-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.json"), "{ nope").unwrap();
    let opts = ConfigOptions {
        data_dir: Some(dir.clone()),
        os_home: Some(dir.clone()),
        env: Some(Default::default()),
        ..Default::default()
    };
    let o = crate::first_view(&opts).overview;
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!o.needs_setup && !o.configured);
    assert!(!format!("{o:?}").contains("fixture"), "{o:?}");
    assert_eq!((o.game, o.providers.len()), (None, 0));
}

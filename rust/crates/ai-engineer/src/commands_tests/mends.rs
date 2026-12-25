//! A server's key and a model's own switches, as the window saves and reads them.
use super::*;
use engineer_core::settings::{Flag, set_profile_flag};
use std::io::{Read, Write};
use std::sync::Mutex;

const OWNERS: &str = "test-owners-key";

fn with_variable(fx: &Fx) -> ConfigOptions {
    let mut opts = fx.opts();
    opts.env = Some(Env::default().with("AI_ENGINEER_OPENAI_API_KEY", OWNERS));
    opts
}

/// A server on this machine that lists one model and notes the Authorization header it was sent.
fn seen_keys() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/v1", l.local_addr().unwrap().port());
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut b = [0u8; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let head = String::from_utf8_lossy(&b[..n]).into_owned();
            let auth = head
                .lines()
                .filter(|l| l.to_lowercase().starts_with("authorization"));
            s2.lock().unwrap().push(auth.collect::<Vec<_>>().join(";"));
            let body = r#"{"data":[{"id":"m"}]}"#;
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes());
        }
    });
    (url, seen)
}

fn hosted(url: &str, model: &str, think: Option<bool>) -> ServerInput {
    ServerInput {
        backend: Backend::Openai,
        local_api: None,
        url: url.into(),
        model: model.into(),
        context: 64000,
        think,
        key: Some("test-k".into()),
        effort: None,
    }
}

const URL: &str = "https://api.example.com/v1";

fn flag(opts: &ConfigOptions, f: Flag) {
    edit_config(opts, |c, e| {
        let name = engineer_core::profiles::active_name(c);
        set_profile_flag(c, e, &name, f)
    })
    .unwrap();
}

#[test]
fn listing_models_keeps_the_variables_key_from_an_address_it_isnt_for() {
    let fx = Fx::new("list-key");
    set_up(&fx);
    let (url, seen) = seen_keys();
    let opts = with_variable(&fx);
    assert_eq!(list_openai_models(&opts, &url, None).unwrap(), ["m"]);
    assert_eq!(*seen.lock().unwrap(), [""]);
    let said = env_key_withheld(&opts, &url, None).unwrap();
    assert!(said.contains("AI_ENGINEER_OPENAI_API_KEY") && said.contains("ai-engineer setup"));
    assert!(!said.contains(OWNERS));
    // A typed key goes as typed, and the variable's own address needs no asking.
    list_openai_models(&opts, &url, Some("test-typed")).unwrap();
    assert!(seen.lock().unwrap()[1].contains("test-typed"));
    assert_eq!(env_key_withheld(&opts, &url, Some("test-typed")), None);
    let default = engineer_core::config::default_endpoint(Slot::Openai);
    assert_eq!(env_key_withheld(&opts, &default, None), None);
}

#[test]
fn a_removed_key_isnt_shown_as_the_variables() {
    let fx = Fx::new("removed-key");
    set_up(&fx);
    let opts = with_variable(&fx);
    save_server(&opts, &hosted(URL, "m", None), false).unwrap();
    set_key(&opts, Slot::Openai, None, false).unwrap();
    let o = overview(&opts, &Detection::default()).unwrap();
    let shown = o.keys.iter().find(|(s, _)| *s == Slot::Openai).unwrap().1;
    assert_eq!(shown, KeyState::NotSet);
}

#[test]
fn a_models_cheats_are_its_own() {
    let fx = Fx::new("own-cheats");
    set_up(&fx);
    let opts = fx.opts();
    let save = |model| save_server(&opts, &hosted(URL, model, None), false).unwrap();
    let cheats = || overview(&opts, &Detection::default()).unwrap().cheats;
    save("small");
    flag(&opts, Flag::Cheats(false));
    save("trusted");
    flag(&opts, Flag::Cheats(true));
    save("small");
    assert_eq!(cheats(), Some(false));
    save("never-seen");
    assert_eq!(cheats(), Some(false));
    save("trusted");
    assert_eq!(cheats(), Some(true));
}

#[test]
fn saving_the_form_leaves_the_models_reasoning_switch() {
    let fx = Fx::new("own-think");
    set_up(&fx);
    let opts = fx.opts();
    let save = |model| save_server(&opts, &hosted(URL, model, None), false).unwrap();
    let think = || fx.disk()["openai"]["think"].as_bool();
    save("m");
    assert_eq!(think(), Some(false));
    flag(&opts, Flag::Think(true));
    save("m");
    assert_eq!(think(), Some(true));
    save("other");
    assert_eq!(think(), Some(false));
    save("m");
    assert_eq!(think(), Some(true));
}

/// The console setup asks about cheats with the chosen model's own answer as its default.
#[test]
fn the_console_setup_doesnt_hand_the_last_models_cheats_to_another() {
    let fx = Fx::new("console-cheats");
    set_up(&fx);
    flag(&fx.opts(), Flag::Cheats(true));
    let previous = load_plain(&fx.opts()).unwrap();
    // Provider and address as they are, then the second model.
    let mut host = Scripted {
        answers: ["", "", "2"].map(String::from).into(),
    };
    let options = SaveOptions {
        config: fx.opts(),
        ..Default::default()
    };
    let config = run_setup(&mut host, previous.as_ref(), &options).unwrap();
    let local = config.local.unwrap();
    assert_eq!(local.model.as_deref(), Some("llama3"));
    assert_ne!(local.cheats, Some(true));
}

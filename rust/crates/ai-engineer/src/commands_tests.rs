//! The window's commands: the overview, key/server/game operations, and the wizard's result against the console setup's.
use crate::commands::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot};
use engineer_core::detect::Detection;
use engineer_core::setup::{Host, KeyCheck, ModelsError, run_setup};
use engineer_core::store::MemStore;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

mod mends;
mod servers_and_keys;

const KEY: &str = concat!("sk", "-ant-api03-abcdefghijklmnopqrstuvwxyz");

struct Fx {
    dir: PathBuf,
    store: Arc<MemStore>,
}

impl Fx {
    fn new(tag: &str) -> Fx {
        let dir = std::env::temp_dir().join(format!("aie-cmds-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Fx {
            dir,
            store: Arc::new(MemStore::default()),
        }
    }
    fn opts(&self) -> ConfigOptions {
        ConfigOptions {
            store: Some(self.store.clone()),
            env: Some(Env::default()),
            warn: Some(Arc::new(|_| {})),
            data_dir: Some(self.dir.clone()),
            os_home: Some(self.dir.join("home")),
            ..Default::default()
        }
    }
    fn disk(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("config.json")).unwrap())
            .unwrap()
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The console setup's host, answering from a script (a copy of the one in the core's setup tests).
struct Scripted {
    answers: VecDeque<String>,
}

impl Host for Scripted {
    fn read_line(&mut self, _: &str) -> String {
        self.answers.pop_front().unwrap_or_default()
    }
    fn say(&mut self, _: &str) {}
    fn which(&self, _: &str) -> Option<String> {
        None
    }
    fn factorio_config_path(&self) -> Option<PathBuf> {
        None
    }
    fn factorio_running(&self) -> bool {
        false
    }
    fn exists(&self, _: &str) -> bool {
        false
    }
    fn check_anthropic_key(&self, _: &str) -> Result<(), KeyCheck> {
        Ok(())
    }
    fn local_models(&self, _: &str, _: Option<&str>) -> Result<Vec<String>, ModelsError> {
        Ok(vec!["qwen3:4b".into(), "llama3".into()])
    }
    fn openai_models(&self, _: &str, _: Option<&str>) -> Result<Vec<String>, String> {
        Ok(vec![])
    }
}

/// config.json without what differs by construction (the install's random id and credential generations).
fn normalized(mut v: Value) -> Value {
    v.as_object_mut().unwrap().remove("appId");
    if let Some(c) = v.get_mut("credentials").and_then(Value::as_object_mut) {
        for b in c.values_mut() {
            b.as_object_mut().unwrap().remove("id");
        }
    }
    v
}

fn via_setup(tag: &str, answers: &[&str]) -> (Value, Vec<String>) {
    let fx = Fx::new(tag);
    let mut host = Scripted {
        answers: answers.iter().map(|s| s.to_string()).collect(),
    };
    run_setup(
        &mut host,
        None,
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap();
    let mut stored: Vec<String> = fx
        .store
        .names()
        .iter()
        .filter_map(|n| fx.store.value(n))
        .collect();
    stored.sort();
    (normalized(fx.disk()), stored)
}

fn via_window(tag: &str, brain: Brain) -> (Value, Vec<String>) {
    let fx = Fx::new(tag);
    wizard_finish(
        &fx.opts(),
        &WizardInput {
            brain,
            host: "127.0.0.1".into(),
            port: 27015,
            password: "pw".into(),
            humor: 2,
            effort: None,
        },
        None,
        false,
    )
    .unwrap();
    let mut stored: Vec<String> = fx
        .store
        .names()
        .iter()
        .filter_map(|n| fx.store.value(n))
        .collect();
    stored.sort();
    (normalized(fx.disk()), stored)
}

#[test]
fn the_wizard_writes_what_the_console_setup_writes_for_a_local_model() {
    // Provider, URL, model, API, context, thinking, cheats, humor, host, port, password.
    let (console, console_secrets) = via_setup(
        "parity-local",
        &["2", "", "1", "2", "", "", "", "", "", "", "pw"],
    );
    let server = ServerInput {
        backend: Backend::Local,
        local_api: Some(LocalApi::ChatCompletions),
        url: LOCAL_URL.into(),
        model: "qwen3:4b".into(),
        context: LOCAL_CONTEXT,
        think: Some(true),
        key: None,
        effort: None,
    };
    let (window, window_secrets) = via_window("parity-local-w", Brain::Server(server));
    assert_eq!(window, console);
    assert_eq!(window_secrets, console_secrets);
}

#[test]
fn the_wizard_writes_what_the_console_setup_writes_for_an_openai_compatible_api() {
    // provider 3 (OpenAI-compatible), address Enter (OpenAI's), key, model, context Enter, cheats Enter, effort, humor Enter,
    // host, port Enter, password.
    let (console, console_secrets) = via_setup(
        "parity-openai",
        &[
            "3",
            "",
            "sk-test-openai",
            "gpt-x",
            "",
            "",
            "medium",
            "",
            "",
            "",
            "pw",
        ],
    );
    let server = ServerInput {
        backend: Backend::Openai,
        local_api: None,
        url: OPENAI_URL.into(),
        model: "gpt-x".into(),
        context: OPENAI_CONTEXT,
        think: Some(false),
        key: Some("sk-test-openai".into()),
        effort: Some("medium".into()),
    };
    let (window, window_secrets) = via_window("parity-openai-w", Brain::Server(server));
    assert_eq!(window, console);
    assert_eq!(window_secrets, console_secrets);
}

#[test]
fn an_openai_compatible_api_is_a_provider_with_its_models_and_a_key_that_belongs_to_its_address() {
    let fx = Fx::new("openai-provider");
    let server = |url: &str, key: Option<&str>, effort: Option<&str>| ServerInput {
        backend: Backend::Openai,
        local_api: None,
        url: url.into(),
        model: "gpt-x".into(),
        context: 64000,
        think: Some(false),
        key: key.map(String::from),
        effort: effort.map(String::from),
    };
    let input = |brain| WizardInput {
        brain,
        host: "127.0.0.1".into(),
        port: 27015,
        password: "pw".into(),
        humor: 2,
        effort: None,
    };
    // The same checks as every address: a user name in it, no scheme, a query.
    for bad in ["http://u:p@h/v1", "api.openai.com/v1", "https://h/v1?key=1"] {
        let e = wizard_finish(
            &fx.opts(),
            &input(Brain::Server(server(bad, Some("sk-a"), None))),
            None,
            false,
        )
        .unwrap_err();
        assert!(e.contains("can't be used"), "{bad}: {e}");
    }
    assert!(
        wizard_finish(
            &fx.opts(),
            &input(Brain::Server(server("https://h/v1", None, Some("huge")))),
            None,
            false
        )
        .unwrap_err()
        .contains("effort")
    );
    wizard_finish(
        &fx.opts(),
        &input(Brain::Server(server(
            "https://openrouter.ai/api/v1/",
            Some("sk-or-1"),
            Some("low"),
        ))),
        None,
        false,
    )
    .unwrap();
    let mut found = Detection::default();
    found.endpoints.insert(
        endpoint_key(Backend::Openai, "https://openrouter.ai/api/v1"),
        vec!["gpt-x".into(), "other/model".into()],
    );
    let o = overview(&fx.opts(), &found).unwrap();
    let p = o
        .providers
        .iter()
        .find(|p| p.id == "openai")
        .expect("openai provider");
    assert_eq!(p.label, "OpenAI-compatible API");
    assert!(p.unavailable.is_none());
    assert!(p.models.iter().any(|m| m.model == "gpt-x" && m.saved));
    assert_eq!(
        p.models.iter().filter(|m| !m.saved).count(),
        1,
        "{:?}",
        p.models
    );
    assert_eq!(o.active_provider_id, "openai");
    let view = o.openai.as_ref().unwrap();
    assert_eq!(
        (view.url.as_str(), view.effort.as_deref(), view.context),
        ("https://openrouter.ai/api/v1", Some("low"), 64000)
    );
    assert_eq!(
        o.keys.iter().find(|(s, _)| *s == Slot::Openai).unwrap().1,
        KeyState::Saved
    );
    // A new address never gets the old key; the same address keeps it.
    save_server(
        &fx.opts(),
        &server("https://openrouter.ai/api/v1", None, None),
        false,
    )
    .unwrap();
    assert_eq!(
        fx.store.names().len(),
        2,
        "the key is kept (and the RCON one)"
    );
    save_server(
        &fx.opts(),
        &server("https://api.openai.com/v1", None, None),
        false,
    )
    .unwrap();
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert_eq!(
        o.keys.iter().find(|(s, _)| *s == Slot::Openai).unwrap().1,
        KeyState::NotSet
    );
    // Listing models checks the address first, before anything is asked.
    assert!(
        list_openai_models(&fx.opts(), "http://u:p@h/v1", None)
            .unwrap_err()
            .contains("can't be used")
    );
}

#[test]
fn the_wizard_writes_what_the_console_setup_writes_for_claude() {
    // provider Enter (Claude), key, model, cheats, effort, humor Enter, host, port Enter, password.
    let (console, console_secrets) =
        via_setup("parity-claude", &["", KEY, "", "", "", "", "", "", "pw"]);
    let (window, window_secrets) = via_window(
        "parity-claude-w",
        Brain::Claude {
            key: KEY.into(),
            model: DEFAULT_MODEL.into(),
        },
    );
    assert_eq!(window, console);
    assert_eq!(window_secrets, console_secrets);
}

#[test]
fn the_wizard_refuses_what_setup_refuses_and_writes_nothing() {
    let fx = Fx::new("refuse");
    let input = |brain| WizardInput {
        brain,
        host: "127.0.0.1".into(),
        port: 27015,
        password: "pw".into(),
        humor: 2,
        effort: None,
    };
    let e = wizard_finish(
        &fx.opts(),
        &input(Brain::Claude {
            key: "not-a-key".into(),
            model: "sonnet".into(),
        }),
        None,
        false,
    )
    .unwrap_err();
    assert!(e.contains("sk-ant-"), "{e}");
    let bad = |url: &str, context: i64| {
        Brain::Server(ServerInput {
            backend: Backend::Local,
            local_api: Some(LocalApi::Messages),
            url: url.into(),
            model: "m".into(),
            context,
            think: Some(true),
            key: None,
            effort: None,
        })
    };
    assert!(
        wizard_finish(
            &fx.opts(),
            &input(bad("http://user:pw@h/", 16384)),
            None,
            false
        )
        .unwrap_err()
        .contains("user name or password")
    );
    assert!(wizard_finish(&fx.opts(), &input(bad("ftp://h", 16384)), None, false).is_err());
    assert!(
        wizard_finish(&fx.opts(), &input(bad(LOCAL_URL, 4096)), None, false)
            .unwrap_err()
            .contains("8192")
    );
    let mut wrong = input(bad(LOCAL_URL, 16384));
    wrong.port = 0;
    assert!(wizard_finish(&fx.opts(), &wrong, None, false).is_err());
    wrong.port = 27015;
    wrong.password.clear();
    assert!(
        wizard_finish(&fx.opts(), &wrong, None, false)
            .unwrap_err()
            .contains("password")
    );
    wrong.password = "pw".into();
    wrong.humor = 7;
    assert!(wizard_finish(&fx.opts(), &wrong, None, false).is_err());
    assert!(
        !fx.dir.join("config.json").exists(),
        "a refused wizard wrote settings"
    );
    assert!(
        fx.store.names().is_empty(),
        "a refused wizard stored a credential"
    );
}

#[test]
fn a_coding_cli_through_the_wizard_is_a_profile_without_a_key() {
    let fx = Fx::new("cli");
    let config = wizard_finish(
        &fx.opts(),
        &WizardInput {
            brain: Brain::Cli {
                kind: CliKind::Codex,
                model: Some("gpt-x".into()),
            },
            host: "127.0.0.1".into(),
            port: 27015,
            password: "pw".into(),
            humor: 1,
            effort: None,
        },
        None,
        false,
    )
    .unwrap();
    assert_eq!(config.active_profile.as_deref(), Some("codex"));
    let disk = fx.disk();
    assert_eq!(
        disk["cliProfiles"],
        json!([{"name": "codex", "backend": "codex", "model": "gpt-x"}])
    );
    assert!(
        disk.get("credentials")
            .is_some_and(|c| c.get("anthropic").is_none())
    );
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert!(!o.needs_setup && o.active_profile == "codex" && o.active_provider == "Codex");
}

fn set_up(fx: &Fx) {
    let server = ServerInput {
        backend: Backend::Local,
        local_api: Some(LocalApi::Messages),
        url: LOCAL_URL.into(),
        model: "qwen3:4b".into(),
        context: 16384,
        think: Some(true),
        key: None,
        effort: None,
    };
    wizard_finish(
        &fx.opts(),
        &WizardInput {
            brain: Brain::Server(server),
            host: "127.0.0.1".into(),
            port: 27015,
            password: "pw".into(),
            humor: 2,
            effort: None,
        },
        None,
        false,
    )
    .unwrap();
}

#[test]
fn the_overview_says_what_each_page_shows_and_never_a_secret() {
    let fx = Fx::new("overview");
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert!(!o.configured && o.needs_setup);
    set_up(&fx);
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert!(o.configured && !o.needs_setup);
    assert_eq!(
        (o.active_provider.as_str(), o.active_model.as_str()),
        ("Local server", "qwen3:4b")
    );
    assert_eq!(o.game, Some(("127.0.0.1".into(), 27015)));
    assert_eq!(
        o.server.as_ref().map(|s| (s.context, s.think)),
        Some((16384, true))
    );
    // Claude is on the list, greyed for want of a key; the keys are only said to be set or not.
    let claude = o.providers.iter().find(|p| p.id == "claude").unwrap();
    assert_eq!(claude.unavailable.as_deref(), Some("needs an API key"));
    assert!(
        o.keys.contains(&(Slot::Rcon, KeyState::Saved))
            && o.keys.contains(&(Slot::Anthropic, KeyState::NotSet))
    );
    assert!(!format!("{o:?}").contains("pw\""));
    // Detection adds models and tells why a CLI isn't offered.
    let mut found = Detection::default();
    found.endpoints.insert(
        endpoint_key(Backend::Local, LOCAL_URL),
        vec!["qwen3:4b".into(), "llama3".into()],
    );
    found.unavailable.insert(
        "opencode".into(),
        "OpenCode 1.0.0 is older than the ones tested (2.4.x): update it.".into(),
    );
    let o = overview(&fx.opts(), &found).unwrap();
    let local = o.providers.iter().find(|p| p.id == "local").unwrap();
    assert_eq!(
        local
            .models
            .iter()
            .map(|m| (m.model.as_str(), m.saved))
            .collect::<Vec<_>>(),
        [("qwen3:4b", true), ("llama3", false)]
    );
    assert!(
        o.providers
            .iter()
            .find(|p| p.id == "opencode")
            .unwrap()
            .unavailable
            .as_ref()
            .unwrap()
            .contains("older")
    );
}

#[test]
fn choosing_a_model_edits_behaviour_and_the_overview_follows() {
    let fx = Fx::new("choose");
    set_up(&fx);
    let mut found = Detection::default();
    found.endpoints.insert(
        endpoint_key(Backend::Local, LOCAL_URL),
        vec!["qwen3:4b".into(), "llama3".into()],
    );
    let src: std::rc::Rc<dyn engineer_core::detect::DetectionSource> =
        std::rc::Rc::new(found.clone());
    assert!(choose_model(&fx.opts(), src.clone(), "nope").is_err());
    // The name carries the server's identity; take it from the error's own list of choices.
    let err = choose_model(&fx.opts(), src.clone(), "nope").unwrap_err();
    let name = err
        .split([' ', ',', '.'])
        .find(|w| w.starts_with("local-llama3--"))
        .unwrap_or_else(|| panic!("{err}"))
        .to_string();
    assert!(choose_model(&fx.opts(), src, &name).is_ok());
    let o = overview(&fx.opts(), &found).unwrap();
    assert_eq!(o.active_profile, name);
    edit_config(&fx.opts(), |c, _| {
        engineer_core::settings::set_humor(c, 3).map(|_| "ok".into())
    })
    .unwrap();
    assert_eq!(overview(&fx.opts(), &found).unwrap().manner.level(), 3);
    assert!(
        edit_config(&fx.opts(), |c, _| engineer_core::settings::set_humor(c, 9)
            .map(|_| "ok".into()))
        .is_err()
    );
    assert_eq!(overview(&fx.opts(), &found).unwrap().manner.level(), 3);
}

/// Settings with something in every field, one the app doesn't know among them.
fn everything() -> Config {
    serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": "http://127.0.0.1:9999", "model": "qwen3:4b", "context": 32768, "think": true},
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt-9", "context": 65536, "think": true},
        "cliProfiles": [{"name": "codex", "backend": "codex"}],
        "profileCheats": {"claude-haiku": true},
        "apiKey": "", "model": "haiku", "effort": "high", "humor": 3,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "pw"},
        "appId": "app-before",
        "futureSetting": {"kept": [1, 2]}
    }))
    .unwrap()
}

/// Every setting of `everything` that neither path was asked to change is still in the saved file.
fn nothing_is_lost(saved: &Value) {
    for field in ["provider", "apiKey", "model", "effort", "appId"] {
        let before = serde_json::to_value(everything()).unwrap();
        if field != "apiKey" {
            assert_eq!(saved[field], before[field], "{field}: {saved}");
        }
    }
    assert_eq!(saved["futureSetting"], json!({"kept": [1, 2]}), "{saved}");
    assert_eq!(saved["local"]["url"], "http://127.0.0.1:9999", "{saved}");
    assert_eq!(saved["local"]["model"], "qwen3:4b", "{saved}");
    assert_eq!(saved["openai"]["model"], "gpt-9", "{saved}");
    assert_eq!(saved["cliProfiles"][0]["name"], "codex", "{saved}");
    assert_eq!(saved["profileCheats"]["claude-haiku"], true, "{saved}");
    let profiles = saved["profiles"].to_string();
    assert!(
        profiles.contains("qwen3:4b") && profiles.contains("gpt-9"),
        "{saved}"
    );
}

#[test]
fn neither_the_window_nor_the_console_setup_loses_a_setting_it_wasnt_asked_to_change() {
    let fx = Fx::new("keeps-window");
    wizard_finish(
        &fx.opts(),
        &WizardInput {
            brain: Brain::Cli {
                kind: CliKind::Codex,
                model: None,
            },
            host: "127.0.0.1".into(),
            port: 27015,
            password: "pw".into(),
            humor: 3,
            effort: None,
        },
        Some(&everything()),
        false,
    )
    .unwrap();
    nothing_is_lost(&fx.disk());

    let fx = Fx::new("keeps-console");
    // (Enter through every question keeps what was there.)
    let mut host = Scripted {
        answers: VecDeque::new(),
    };
    run_setup(
        &mut host,
        Some(&everything()),
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap();
    nothing_is_lost(&fx.disk());
}

/// What the window lists and says of each API provider, word for word.
#[test]
fn the_windows_entries_and_key_messages_read_as_before() {
    let fx = Fx::new("golden");
    let entries = |fx: &Fx| {
        let o = overview(&fx.opts(), &Detection::default()).unwrap();
        let shown = |p: ProviderView| format!("{}|{}|{:?}", p.id, p.label, p.unavailable);
        o.providers.into_iter().map(shown).collect::<Vec<_>>()
    };
    assert_eq!(entries(&fx), Vec::<String>::new(), "no settings");
    set_up(&fx);
    for (slot, said) in [
        (Slot::Anthropic, "Claude"),
        (Slot::Openai, "OpenAI-compatible"),
        (Slot::Local, "local server"),
    ] {
        let removed = set_key(&fx.opts(), slot, None, false).unwrap();
        assert_eq!(removed, format!("The {said} key was removed."));
    }
    assert_eq!(
        entries(&fx),
        [
            "claude|Claude API|Some(\"needs an API key\")",
            "openai|OpenAI-compatible API|Some(\"set it up below\")",
            "local|Local server|None",
        ]
    );
}

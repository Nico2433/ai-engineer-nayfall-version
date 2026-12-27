//! Ports of the profile tests that need the catalog (profiles.test.ts) and of detect.test.ts' parts that work on saved
//! settings (choices, pick, listing, what the game is sent). Detection of providers on the machine is not ported yet.
mod common;
use common::*;
use engineer_core::catalog::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::profiles::{active_name, attach, detach, materialize};
use serde_json::{Value, json};
use std::sync::Arc;

const APP2: &str = "app-1";
const LOCAL: &str = "http://127.0.0.1:9999";
const OTHER: &str = "http://127.0.0.1:9998";
const OPENAI: &str = "https://api.openai.com/v1";

/// Settings as loadConfig gives them: the active backend's key in memory, every slot bound to generation g0.
fn settings() -> Config {
    serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": LOCAL, "model": "qwen3:4b", "context": 32768, "think": true, "apiKey": "SENTINEL-local"},
        "openai": {"url": OPENAI, "model": "gpt-5-mini", "context": 128000, "think": false},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "SENTINEL-rcon"},
        "appId": APP2,
        "credentials": {
            "anthropic": {"endpoint": ANTHROPIC_ENDPOINT, "source": "saved", "id": "g0", "envAllowed": true},
            "local": {"endpoint": LOCAL, "source": "saved", "id": "g0"},
            "openai": {"endpoint": OPENAI, "source": "saved", "id": "g0", "envAllowed": true},
            "rcon": {"endpoint": "127.0.0.1:27015", "source": "saved", "id": "g0", "envAllowed": true},
        }
    }))
    .unwrap()
}

fn filled(fx: &Fx) {
    fx.store.put(
        &credential_name(APP2, Slot::Anthropic, ANTHROPIC_ENDPOINT, Some("g0")),
        "SENTINEL-claude",
    );
    fx.store.put(
        &credential_name(APP2, Slot::Local, LOCAL, Some("g0")),
        "SENTINEL-local",
    );
    fx.store.put(
        &credential_name(APP2, Slot::Openai, OPENAI, Some("g0")),
        "SENTINEL-openai",
    );
    fx.store.put(
        &credential_name(APP2, Slot::Rcon, "127.0.0.1:27015", Some("g0")),
        "SENTINEL-rcon",
    );
}

fn no_env() -> Env {
    Env::default()
}

fn names(list: &[Profile]) -> Vec<String> {
    list.iter().map(|p| p.name().to_string()).collect()
}

fn stored(
    name: &str,
    backend: Backend,
    url: &str,
    model: &str,
    context: i64,
    think: bool,
) -> StoredProfile {
    StoredProfile {
        name: name.into(),
        backend,
        local_api: LocalApi::Messages,
        url: url.into(),
        model: model.into(),
        context,
        think,
        cheats: None,
        effort: None,
        credential: None,
    }
}

#[test]
fn the_legacy_selection_is_a_profile_and_stays_active_claude_models_are_listed_when_keyed() {
    let mut config = settings();
    assert_eq!(
        names(&list_profiles(&config, &no_env())),
        vec![
            "claude-sonnet",
            "claude-haiku",
            "claude-opus",
            "local-qwen3-4b",
            "openai-gpt-5-mini"
        ]
    );
    assert_eq!(active_name(&config), "local-qwen3-4b");
    // Listing changes nothing and reads no key.
    assert!(config.profiles.is_none());
    config.provider = Some("anthropic".into());
    config.model = "haiku".into();
    assert_eq!(active_name(&config), "claude-haiku");
}

#[test]
fn no_claude_key_no_claude_profiles_and_claude_cant_be_built_without_one() {
    let mut config = settings();
    config
        .credentials
        .as_mut()
        .unwrap()
        .shift_remove(&Slot::Anthropic);
    let claude = |env: &Env, c: &Config| {
        list_profiles(c, env)
            .iter()
            .any(|p| matches!(p, Profile::Claude { .. }))
    };
    assert!(!claude(&no_env(), &config));
    // Its variable counts as a key for the default endpoint.
    assert!(claude(
        &Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "x"),
        &config
    ));
    // A removed key isn't a key.
    config.credentials.as_mut().unwrap().insert(
        Slot::Anthropic,
        Binding::new(ANTHROPIC_ENDPOINT, Source::None),
    );
    assert!(!claude(
        &Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "x"),
        &config
    ));
    let p = Profile::Claude {
        name: "claude-sonnet".into(),
        label: "Claude".into(),
        model: "sonnet".into(),
        cheats: None,
        effort: None,
    };
    assert!(create_backend(&p, None, &config).is_err());
}

#[test]
fn the_public_projection_is_the_name_and_label_only() {
    let mut config = settings();
    let mut p = stored(
        "openai-other",
        Backend::Openai,
        "https://user.example/v1",
        "m",
        8192,
        false,
    );
    p.credential = Some(Binding {
        id: Some("g9".into()),
        ..Binding::new("https://user.example/v1", Source::Saved)
    });
    config.profiles = Some(vec![p]);
    let payload: Vec<(String, String)> = list_profiles(&config, &no_env())
        .iter()
        .map(|p| (p.name().to_string(), p.label().to_string()))
        .collect();
    assert_eq!(
        payload,
        vec![
            ("claude-sonnet".to_string(), "Claude Sonnet 5.6".to_string()),
            ("claude-haiku".into(), "Claude Haiku 5.5".into()),
            ("claude-opus".into(), "Claude Opus 5.6".into()),
            ("openai-other".into(), "m (OpenAI-compatible API)".into()),
            ("local-qwen3-4b".into(), "qwen3:4b (local)".into()),
            (
                "openai-gpt-5-mini".into(),
                "gpt-5-mini (OpenAI-compatible API)".into()
            ),
        ]
    );
    let json = format!("{payload:?}");
    for secret in ["http", "example", "g9", "SENTINEL", "127.0.0.1"] {
        assert!(!json.contains(secret), "{secret}");
    }
}

#[test]
fn each_backend_gets_its_adapter_with_paid_free_context_effort_and_cheats() {
    let base = Config {
        manner: engineer_core::config::Manner::new("high", Some(1)),
        model: "sonnet".into(),
        ..Default::default()
    };
    let claude = create_backend(
        &Profile::Claude {
            name: "claude-opus".into(),
            label: "Claude Opus 5.6".into(),
            model: "opus".into(),
            cheats: None,
            effort: None,
        },
        Some("SENTINEL-claude"),
        &base,
    )
    .unwrap();
    assert_eq!(claude.family, engineer_core::agent::Format::Claude);
    assert_eq!(
        (
            claude.settings.provider.as_deref(),
            claude.settings.model.as_str(),
            claude.settings.manner.effort.as_str(),
            claude.settings.manner.humor
        ),
        (Some("anthropic"), "opus", "high", Some(1))
    );

    let mut lp = stored(
        "local-q",
        Backend::Local,
        &format!("{LOCAL}/"),
        "q",
        32768,
        false,
    );
    lp.cheats = Some(true);
    let local = create_backend(
        &Profile::Stored {
            profile: lp,
            label: "q".into(),
        },
        None,
        &base,
    )
    .unwrap();
    assert_eq!(local.family, engineer_core::agent::Format::Plain);
    let block = local.settings.local.clone().unwrap();
    assert_eq!(
        (
            block.url.as_deref(),
            block.model.as_deref(),
            block.context,
            block.think,
            block.cheats,
            block.api_key
        ),
        (
            Some(LOCAL),
            Some("q"),
            Some(32768),
            Some(false),
            Some(true),
            None
        )
    );
    assert_eq!(
        (
            local.settings.provider.as_deref(),
            local.settings.model.as_str()
        ),
        (Some("local"), "sonnet")
    );

    let op = stored("openai-m", Backend::Openai, OPENAI, "m", 128000, false);
    let openai = create_backend(
        &Profile::Stored {
            profile: op,
            label: "m".into(),
        },
        Some("SENTINEL-openai"),
        &base,
    )
    .unwrap();
    let block = openai.settings.openai.unwrap();
    assert_eq!(
        (block.url.as_deref(), block.api_key.as_deref()),
        (Some(OPENAI), Some("SENTINEL-openai"))
    );
}

fn profiles(config: Config, fx: &Fx) -> std::rc::Rc<Profiles> {
    Profiles::new(config, fx.opts())
}

#[test]
fn an_inactive_profiles_key_is_read_only_when_its_prepared_a_keyed_one_never_runs_keyless() {
    let fx = Fx::new();
    filled(&fx);
    let p = profiles(settings(), &fx);
    p.list();
    assert!(fx.store.touched.lock().unwrap().is_empty());
    let openai = p.prepare_sync("openai-gpt-5-mini").unwrap();
    assert_eq!(
        openai.settings.openai.unwrap().api_key.as_deref(),
        Some("SENTINEL-openai")
    );
    assert_eq!(
        *fx.store.touched.lock().unwrap(),
        vec![credential_name(APP2, Slot::Openai, OPENAI, Some("g0"))]
    );
    // The active one's key is already in memory.
    assert_eq!(
        p.prepare_sync("local-qwen3-4b")
            .unwrap()
            .settings
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("SENTINEL-local")
    );
    assert_eq!(fx.store.touched.lock().unwrap().len(), 1);
    // The key went missing from the store: an error, not a free model.
    fx.store
        .items
        .lock()
        .unwrap()
        .remove(&credential_name(APP2, Slot::Openai, OPENAI, Some("g0")));
    assert!(
        p.prepare_sync("openai-gpt-5-mini")
            .unwrap_err()
            .contains("needs its key")
    );
    assert!(
        p.prepare_sync("nope")
            .unwrap_err()
            .contains("no model called \"nope\"")
    );
}

#[test]
fn a_keyless_local_server_needs_no_credential() {
    let fx = Fx::new();
    filled(&fx);
    let mut config = settings();
    config.profiles = Some(vec![stored(
        "local-free",
        Backend::Local,
        OTHER,
        "free",
        32768,
        true,
    )]);
    let backend = profiles(config, &fx).prepare_sync("local-free").unwrap();
    assert_eq!(backend.settings.local.unwrap().api_key, None);
}

#[test]
fn switching_saves_the_active_profile_without_secrets_the_old_model_keeps_its_own_key_binding() {
    let fx = Fx::new();
    filled(&fx);
    let p = profiles(settings(), &fx);
    let commit = |name: &str| p.commit_sync(&p.prepare_sync(name).unwrap()).unwrap();
    commit("openai-gpt-5-mini");
    let disk = fx.on_disk();
    assert!(!disk.contains("SENTINEL"));
    let saved: Value = serde_json::from_str(&disk).unwrap();
    assert_eq!(
        (saved["activeProfile"].as_str(), saved["provider"].as_str()),
        (Some("openai-gpt-5-mini"), Some("openai"))
    );
    assert_eq!(saved["local"]["url"], LOCAL); // the local block stays: its endpoint and binding didn't change
    assert_eq!(
        p.config
            .borrow()
            .openai
            .as_ref()
            .unwrap()
            .api_key
            .as_deref(),
        Some("SENTINEL-openai")
    );
    assert_eq!(p.active(), "openai-gpt-5-mini");

    // Now a local model on another server: the first one's binding moves onto its profile.
    p.config
        .borrow_mut()
        .profiles
        .as_mut()
        .unwrap()
        .push(stored(
            "local-other",
            Backend::Local,
            OTHER,
            "other",
            16384,
            true,
        ));
    // (The owner's Save: the file holds the profile too, since the app only writes over what it has merged from the file.)
    let mut written = p.config.borrow().clone();
    save_config(
        &mut written,
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap();
    commit("local-other");
    assert_eq!(
        p.config.borrow().local.as_ref().unwrap().url.as_deref(),
        Some(OTHER)
    );
    assert!(
        p.config
            .borrow()
            .credentials
            .as_ref()
            .is_none_or(|c| !c.contains_key(&Slot::Local))
    );
    let first = p
        .config
        .borrow()
        .profiles
        .as_ref()
        .unwrap()
        .iter()
        .find(|x| x.name == "local-qwen3-4b")
        .unwrap()
        .credential
        .clone();
    assert_eq!(
        first,
        Some(Binding {
            id: Some("g0".into()),
            ..Binding::new(LOCAL, Source::Saved)
        })
    );
    // And back: its key read from the store again, its binding back in use.
    commit("local-qwen3-4b");
    let l = p.config.borrow().local.clone().unwrap();
    assert_eq!(
        (
            l.url.as_deref(),
            l.model.as_deref(),
            l.context,
            l.think,
            l.api_key.as_deref()
        ),
        (
            Some(LOCAL),
            Some("qwen3:4b"),
            Some(32768),
            Some(true),
            Some("SENTINEL-local")
        )
    );
    assert_eq!(
        p.config
            .borrow()
            .credentials
            .as_ref()
            .unwrap()
            .get(&Slot::Local),
        Some(&Binding {
            id: Some("g0".into()),
            ..Binding::new(LOCAL, Source::Saved)
        })
    );
    assert!(
        p.config
            .borrow()
            .profiles
            .as_ref()
            .unwrap()
            .iter()
            .find(|x| x.name == "local-qwen3-4b")
            .unwrap()
            .credential
            .is_none()
    );
    assert!(!fx.on_disk().contains("SENTINEL"));
}

#[test]
fn setup_adds_a_model_on_a_new_server_without_dropping_the_old_one_or_its_key() {
    let fx = Fx::new();
    filled(&fx);
    fx.write(&json!({"appId": APP2}));
    let previous = settings();
    let mut kept = previous.clone();
    detach(&mut kept);
    let mut config = Config {
        local: Some(LocalModel {
            url: Some(OTHER.into()),
            model: Some("new".into()),
            context: Some(32768),
            think: Some(true),
            ..Default::default()
        }),
        profiles: kept.profiles.clone(),
        ..previous.clone()
    };
    materialize(&mut config);
    attach(&mut config);
    let opts = SaveOptions {
        config: fx.opts(),
        previous: Some(previous),
        changes: [(Slot::Local, Change::Value("SENTINEL-new".into()))].into(),
        generation: Some(Arc::new(|| "g1".to_string())),
        ..Default::default()
    };
    // (The data folder has a config.json with no settings of its own yet, as a first save would find.)
    std::fs::remove_file(fx.config_file()).unwrap();
    save_config(&mut config, &opts).unwrap();
    assert_eq!(
        config
            .profiles
            .iter()
            .flatten()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        vec!["local-qwen3-4b", "openai-gpt-5-mini", "local-new"]
    );
    assert_eq!(
        config.profiles.as_ref().unwrap()[0].credential,
        Some(Binding {
            id: Some("g0".into()),
            ..Binding::new(LOCAL, Source::Saved)
        })
    );
    // The old server's key is still there for its profile; the new one is bound to the new address.
    assert_eq!(
        fx.store
            .value(&credential_name(APP2, Slot::Local, LOCAL, Some("g0")))
            .as_deref(),
        Some("SENTINEL-local")
    );
    assert_eq!(
        config.credentials.as_ref().unwrap().get(&Slot::Local),
        Some(&Binding {
            id: Some("g1".into()),
            ..Binding::new(OTHER, Source::Saved)
        })
    );
    let p = profiles(config, &fx);
    assert_eq!(
        p.prepare_sync("local-qwen3-4b")
            .unwrap()
            .settings
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("SENTINEL-local")
    );
}

// ---------- detect.test.ts, on saved settings ----------

#[test]
fn nothing_detected_just_the_saved_models_grouped_under_their_providers_in_a_stable_order() {
    let mut config = settings();
    config
        .credentials
        .as_mut()
        .unwrap()
        .shift_remove(&Slot::Anthropic); // no Claude key here
    let list = choices(&config, &no_env());
    assert_eq!(
        list.iter()
            .map(|c| (c.provider.as_str(), c.profile.name(), c.saved))
            .collect::<Vec<_>>(),
        vec![
            ("local", "local-qwen3-4b", true),
            ("openai", "openai-gpt-5-mini", true)
        ]
    );
    assert_eq!(
        providers_of(&list)[0],
        ("local".to_string(), "Local server".to_string())
    );
}

#[test]
fn a_claude_key_lists_the_claude_models_under_claude_api() {
    let list = choices(
        &settings(),
        &Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "x"),
    );
    let claude: Vec<&Choice> = list.iter().filter(|c| c.provider == "claude").collect();
    assert_eq!(
        claude.iter().map(|c| c.profile.name()).collect::<Vec<_>>(),
        vec!["claude-sonnet", "claude-haiku", "claude-opus"]
    );
    assert_eq!(claude[0].provider_label, "Claude API");
    assert_eq!(
        providers_of(&list)
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        vec!["claude", "local", "openai"]
    );
}

#[test]
fn two_servers_are_told_apart_the_one_in_use_comes_first() {
    let mut config = settings();
    config.profiles = Some(vec![stored(
        "far",
        Backend::Local,
        "http://other:1",
        "m1",
        4096,
        false,
    )]);
    let list = choices(&config, &no_env());
    let ids: Vec<(String, String)> = providers_of(&list)
        .into_iter()
        .filter(|(id, _)| id.starts_with("local"))
        .collect();
    assert_eq!(
        ids,
        vec![
            ("local".to_string(), "Local server".to_string()),
            ("local-2".to_string(), "Local server 2".to_string())
        ]
    );
    assert_eq!(
        list.iter().find(|c| c.model == "m1").unwrap().provider,
        "local-2"
    );
    assert_eq!(
        list.iter()
            .find(|c| c.model == "qwen3:4b")
            .unwrap()
            .provider,
        "local"
    );
}

#[test]
fn nothing_the_game_gets_holds_an_address_or_key() {
    let mut config = settings();
    config.profiles = Some(vec![stored(
        "secret",
        Backend::Local,
        "http://user:pw@10.1.2.3:8080/path",
        "http://10.1.2.3:8080/models/big.gguf",
        8192,
        false,
    )]);
    let wire = format!(
        "{:?}",
        choices(&config, &no_env())
            .iter()
            .map(public_choice)
            .collect::<Vec<_>>()
    );
    for bad in ["http", "10.1.2.3", "pw", "SENTINEL", "://"] {
        assert!(!wire.contains(bad), "{bad}: {wire}");
    }
}

#[test]
fn pick_a_name_a_provider_alone_a_provider_and_model_and_the_ways_it_fails() {
    let list = choices(
        &settings(),
        &Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "x"),
    );
    assert!(
        matches!(pick(&list, &["codex"]), Picked::Problem(m) if m.contains("no provider or model called"))
    );
    assert_eq!(
        pick(&list, &["claude-sonnet"]),
        Picked::Name("claude-sonnet".into())
    );
    assert_eq!(
        pick(&list, &["CLAUDE", "Claude Haiku 5.5"]),
        Picked::Name("claude-haiku".into())
    );
    assert_eq!(
        pick(&list, &["local"]),
        Picked::Name("local-qwen3-4b".into())
    ); // one model: chosen
    let many = pick(&list, &["claude"]);
    assert!(
        matches!(&many, Picked::Models { models, .. } if models.iter().map(|c| c.model.as_str()).collect::<Vec<_>>() == ["sonnet", "haiku", "opus"])
    );
    assert!(
        matches!(pick(&list, &["claude", "nope"]), Picked::Problem(m) if m.contains("Its models: sonnet, haiku, opus"))
    );
    assert!(matches!(pick(&list, &[]), Picked::Problem(_)));
}

#[test]
fn listing_grouped_the_active_and_pending_marked() {
    let lines = listing(
        &choices(
            &settings(),
            &Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "x"),
        ),
        "local-qwen3-4b",
        Some("claude-haiku"),
    );
    assert_eq!(lines[0], "Claude API  (model claude <model>)");
    assert!(
        lines
            .iter()
            .any(|l| regex::Regex::new(r"^ {2}\* qwen3:4b").unwrap().is_match(l))
    );
    assert!(lines.iter().any(|l| {
        regex::Regex::new(r"haiku.*\(switching to it\)")
            .unwrap()
            .is_match(l)
    }));
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Local server  (model local <model>)"))
    );
}

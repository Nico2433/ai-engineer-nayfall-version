//! Detected models listed and chosen.
use super::*;

#[test]
fn detected_clis_and_their_models_appear_unsaved_named_as_saving_them_would_saved_ones_arent_doubled()
 {
    let mut config = settings();
    config.cli_profiles = Some(vec![cli_profile(
        json!({"name": "my-codex", "backend": "codex", "model": "gpt-x"}),
    )]);
    let d = found(|d| {
        d.cli.insert("claude-code".into(), ids(&["sonnet", "opus"]));
        d.cli.insert("codex".into(), ids(&["gpt-x", "gpt-y"]));
        d.cli
            .insert("opencode".into(), ids(&["opencode/big-pickle"]));
    });
    let list = choices_found(&config, &no_env(), &d);
    let n = names(&list);
    // (An id that is not already its own slug, like opencode/big-pickle, is named with a short hash of its exact identity.)
    let hashed = regex::Regex::new(r"^opencode-opencode-big-pickle--[0-9a-f]{8}$").unwrap();
    assert_eq!(n.len(), 8, "{n:?}");
    assert_eq!(
        [&n[..6], &n[7..]].concat(),
        [
            "claude-code",
            "claude-code-sonnet",
            "claude-code-opus",
            "my-codex",
            "codex",
            "codex-gpt-y",
            "local-qwen3-4b"
        ]
    );
    assert!(hashed.is_match(&n[6]), "{}", n[6]);
    assert!(
        list.iter()
            .find(|c| c.profile.name() == "my-codex")
            .unwrap()
            .saved
    );
    assert!(
        !list
            .iter()
            .find(|c| c.profile.name() == "codex-gpt-y")
            .unwrap()
            .saved
    );
    let cc = list
        .iter()
        .find(|c| c.profile.name() == "claude-code")
        .unwrap();
    assert_eq!(
        (
            cc.provider.as_str(),
            cc.model.as_str(),
            cc.provider_label.as_str()
        ),
        ("claude-code", "default", "Claude Code")
    );
    // The names the same detection gives again are the same (a name never changes between looks).
    assert_eq!(names(&choices_found(&config, &no_env(), &d)), n);
}

#[test]
fn opencode_also_offers_the_configured_local_servers_models_through_its_local_provider() {
    let d = found(|d| {
        d.cli.insert("opencode".into(), ids(&["opencode/free-one"]));
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let oc: Vec<&Choice> = list.iter().filter(|c| c.provider == "opencode").collect();
    let on: Vec<&str> = oc.iter().map(|c| c.profile.name()).collect();
    let hashed = |base: &str| {
        regex::Regex::new(&format!(r"^{}--[0-9a-f]{{8}}$", regex::escape(base))).unwrap()
    };
    assert!(
        hashed("opencode-opencode-free-one").is_match(on[0]),
        "{on:?}"
    );
    assert!(hashed("opencode-local-qwen3-4b").is_match(on[1]), "{on:?}");
    assert!(
        hashed("opencode-local-llama3").is_match(on[2]),
        "an endpoint-backed model is named by identity even for a plain id: {on:?}"
    );
    assert_eq!(on.len(), 3);
    let Profile::Cli { profile, .. } = &oc[1].profile else {
        panic!("not a CLI profile")
    };
    assert_eq!(
        (
            profile.backend,
            profile.model.as_deref(),
            profile.opencode_local.as_ref().map(|l| l.url.clone())
        ),
        (
            CliKind::OpenCode,
            Some("local/qwen3:4b"),
            Some(format!("{LOCAL}/v1"))
        )
    );
    // The server's own models are listed too: the saved one once, the other unsaved.
    let server: Vec<(&str, bool)> = list
        .iter()
        .filter(|c| c.provider == "local")
        .map(|c| (c.profile.name(), c.saved))
        .collect();
    assert_eq!(
        server,
        [("local-qwen3-4b", true), ("local-llama3--e26aa154", false)]
    );
}

pub(super) fn real_profiles(config: Config, fx: &Fx, d: Detection) -> Rc<Profiles> {
    Profiles::with_detection(config, fx.opts(), Rc::new(d))
}

#[test]
fn choosing_an_unsaved_coding_cli_model_saves_its_profile_the_name_stays_on_the_next_look() {
    let fx = Fx::new();
    let config = settings();
    let d = found(|d| {
        d.cli.insert("codex".into(), ids(&["gpt-x"]));
    });
    let profiles = real_profiles(config.clone(), &fx, d.clone());
    let p = profiles.find("codex-gpt-x").unwrap();
    let Profile::Cli { profile, .. } = &p else {
        panic!("not a CLI profile")
    };
    assert_eq!(
        (profile.backend, profile.model.as_deref()),
        (CliKind::Codex, Some("gpt-x"))
    );
    assert!(config.cli_profiles.is_none());
    let mut next = config.clone();
    activate(&mut next, &p, None);
    assert_eq!(next.active_profile.as_deref(), Some("codex-gpt-x"));
    let saved = serde_json::to_value(next.cli_profiles.as_ref().unwrap()).unwrap();
    assert_eq!(
        saved,
        json!([{"name": "codex-gpt-x", "backend": "codex", "model": "gpt-x"}])
    );
    assert!(!saved.to_string().contains("label"));
    // Saved now: the same name, no longer unsaved.
    let again = choices_found(&next, &no_env(), &d);
    assert!(
        again
            .iter()
            .find(|c| c.profile.name() == "codex-gpt-x")
            .unwrap()
            .saved
    );
}

#[test]
fn choosing_an_unsaved_server_model_saves_a_profile_on_that_servers_settings_with_its_key_read_then()
 {
    let fx = Fx::new();
    fx.store.put(
        &credential_name(APP2, Slot::Local, LOCAL, Some("g0")),
        "SENTINEL-local",
    );
    fx.store.put(
        &credential_name(APP2, Slot::Anthropic, ANTHROPIC_ENDPOINT, Some("g0")),
        "SENTINEL-claude",
    );
    let d = found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    });
    let profiles = real_profiles(settings(), &fx, d);
    let backend = profiles.prepare_sync("local-llama3--e26aa154").unwrap();
    let block = backend.settings.local.clone().unwrap();
    assert_eq!(
        (
            block.url.as_deref(),
            block.model.as_deref(),
            block.context,
            block.think
        ),
        (Some(LOCAL), Some("llama3"), Some(32768), Some(true))
    );
    profiles.commit_sync(&backend).unwrap();
    assert_eq!(profiles.active(), "local-llama3--e26aa154");
}

#[test]
fn a_model_whose_key_isnt_available_says_to_set_it_with_setup_and_nothing_is_prompted() {
    let fx = Fx::new();
    let mut config = settings();
    config.openai = Some(LocalModel {
        url: Some(OPENAI.into()),
        model: Some("gpt-m".into()),
        context: Some(1000),
        think: Some(false),
        ..Default::default()
    });
    config.credentials.as_mut().unwrap().insert(
        Slot::Openai,
        Binding {
            endpoint: OPENAI.into(),
            source: Source::Saved,
            id: Some("g0".into()),
            env_allowed: Some(true),
        },
    );
    let name = credential_name(APP2, Slot::Openai, OPENAI, Some("g0"));
    fx.store.put(&name, "SENTINEL-openai");
    let profiles = Profiles::new(config, fx.opts());
    assert_eq!(
        profiles
            .prepare_sync("openai-gpt-m")
            .unwrap()
            .key
            .as_deref(),
        Some("SENTINEL-openai")
    );
    engineer_core::store::SecretStore::delete(fx.store.as_ref(), &name).unwrap(); // gone from the store
    let error = profiles
        .prepare_sync("openai-gpt-m")
        .map(|_| ())
        .unwrap_err();
    assert!(error.contains("Set its key with --setup"), "{error}");
}

#[test]
fn a_server_written_two_ways_is_listed_as_one_and_its_key_is_not_sent_to_the_other_spelling() {
    let fx = Fx::new();
    let other = LOCAL.replace("127.0.0.1", "localhost");
    assert_ne!(other, LOCAL);
    let mut v = serde_json::to_value(settings()).unwrap();
    v["local"]["apiKey"] = json!("SENTINEL-local");
    v["profiles"] = json!([{"name": "there", "backend": "local", "url": format!("{other}/v1"), "model": "b", "context": 32768, "think": true}]);
    v["cliProfiles"] = json!([{"name": "oc", "backend": "opencode", "model": "local/b", "opencodeLocal": {"url": format!("{other}/v1")}}]);
    let config: Config = serde_json::from_value(v).unwrap();
    let list = choices(&config, &no_env());
    let servers: Vec<&str> = list
        .iter()
        .filter(|c| c.provider.starts_with("local"))
        .map(|c| c.provider.as_str())
        .collect();
    assert_eq!(servers, ["local", "local"]);
    let cli = &list
        .iter()
        .find(|c| c.profile.name() == "oc")
        .unwrap()
        .profile;
    assert_eq!(profile_key(&config, cli, &fx.opts()).unwrap(), None);
}

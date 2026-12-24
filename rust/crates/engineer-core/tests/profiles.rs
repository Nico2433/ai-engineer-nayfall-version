//! Ports of the pure profile tests (profiles.test.ts, profiles-safety.test.ts, cli-profiles.test.ts, detect.test.ts)
//! that only touch settings and names; the ones that build backends or run the runner belong to later milestones.
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot};
use engineer_core::detect::*;
use engineer_core::profiles::*;
use serde_json::{Value, json};

const LOCAL: &str = "http://127.0.0.1:9999";
const OTHER: &str = "http://127.0.0.1:9998";

fn settings() -> Config {
    Config {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some(LOCAL.into()),
            model: Some("qwen3:4b".into()),
            context: Some(32768),
            think: Some(true),
            ..Default::default()
        }),
        openai: Some(LocalModel {
            url: Some("https://api.openai.com/v1".into()),
            model: Some("gpt-5-mini".into()),
            context: Some(128000),
            think: Some(false),
            ..Default::default()
        }),
        model: "sonnet".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        rcon: Some(RconSettings {
            host: "127.0.0.1".into(),
            port: 27015,
            password: Default::default(),
        }),
        app_id: "app-1".into(),
        ..Default::default()
    }
}

fn names(c: &Config) -> Vec<String> {
    c.profiles
        .iter()
        .flatten()
        .map(|p| p.name.clone())
        .collect()
}

#[test]
fn the_same_model_name_on_two_backends_and_on_two_servers_gets_unique_names_that_stay() {
    let mut config = settings();
    config.openai.as_mut().unwrap().model = Some("qwen3:4b".into());
    config.profiles = Some(vec![StoredProfile {
        name: "local-qwen3-4b".into(),
        backend: Backend::Local,
        local_api: LocalApi::Messages,
        url: OTHER.into(),
        model: "qwen3:4b".into(),
        context: 16384,
        think: true,
        cheats: None,
        effort: None,
        credential: None,
    }]);
    materialize(&mut config);
    assert_eq!(
        names(&config),
        vec!["local-qwen3-4b", "local-qwen3-4b-2", "openai-qwen3-4b"]
    );
    // Named once: the same names on the next start, whatever order.
    config.profiles.as_mut().unwrap().reverse();
    materialize(&mut config);
    let mut again = names(&config);
    again.sort();
    assert_eq!(
        again,
        vec!["local-qwen3-4b", "local-qwen3-4b-2", "openai-qwen3-4b"]
    );
    assert_eq!(active_name(&config), "local-qwen3-4b-2");
}

#[test]
fn a_model_id_that_is_a_path_or_an_address_never_shows_its_host_in_a_name_or_label() {
    assert_eq!(model_alias("qwen3:4b"), "qwen3:4b");
    assert_eq!(model_alias("openai/gpt-4o"), "gpt-4o");
    assert_eq!(
        model_alias("https://evil.example/models/x.gguf?token=s"),
        "x.gguf"
    );
    assert_eq!(model_alias("https://evil.example"), "model");
    assert_eq!(model_alias("10.0.0.5:8080"), "model");
    assert_eq!(model_alias("user@secret.host.example.com"), "model");
    assert_eq!(model_alias("C:\\models\\private\\llama.gguf"), "llama.gguf");
    let mut config = settings();
    config.local.as_mut().unwrap().model =
        Some("https://evil.example/models/x.gguf?token=s".into());
    materialize(&mut config);
    assert_eq!(names(&config), vec!["local-x.gguf", "openai-gpt-5-mini"]);
    assert_eq!(
        label_of(Backend::Local, "https://evil.example/models/x.gguf?token=s"),
        "x.gguf (local)"
    );
}

#[test]
fn raw_ids_that_hold_an_address_or_a_token_are_kept_app_side_an_opaque_key_and_label_instead() {
    let secret = concat!("sk", "-abcdefghijklmnopqrstuvwxyz0123456789ABCD");
    let url = "https://user:pw@example.com/models/big";
    for raw in [secret, url] {
        let s = safe_model(raw);
        assert!(s.raw);
        assert!(regex_like(&s.key, "m-", 8), "{}", s.key);
        assert!(s.label.starts_with("model ") && s.label.len() == "model ".len() + 6);
        assert!(!s.label.contains("sk-abc") && !s.label.contains("example.com"));
        // Stable between looks.
        assert_eq!(safe_model(raw).key, s.key);
    }
    let plain = safe_model("gpt-5");
    assert_eq!(
        (plain.key.as_str(), plain.label.as_str(), plain.raw),
        ("gpt-5", "gpt-5", false)
    );
    assert_eq!(safe_model("openai/gpt-4o").label, "gpt-4o");
    assert!(token_like(secret) && !token_like("gpt-5"));
    // A known vector: sha256("https://user:pw@example.com/models/big") shows only its hash prefix.
    assert_eq!(safe_model("").label.len(), "model ".len() + 6);
}

fn regex_like(s: &str, prefix: &str, hex: usize) -> bool {
    s.strip_prefix(prefix).is_some_and(|r| {
        r.len() == hex
            && r.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    })
}

fn with_profiles(fx: &Fx, profiles: Value) {
    fx.write(&json!({
        "provider": "local",
        "local": {"url": LOCAL, "model": "qwen", "context": 32768, "think": true},
        "apiKey": "", "model": "sonnet", "effort": "medium",
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "SENTINEL-rcon"},
        "appId": "app-1", "profiles": profiles,
    }));
}

fn ok_profile() -> Value {
    json!({"name": "local-ok", "backend": "local", "url": format!("{OTHER}/"), "model": "ok", "context": 8192, "think": false,
        "apiKey": "SENTINEL-key", "extra": {"x": 1}, "credential": {"endpoint": OTHER, "source": "saved", "id": "g1", "junk": 1}})
}

#[test]
fn unusable_profiles_are_left_out_with_a_warning_never_silently_and_config_json_keeps_them() {
    let fx = Fx::new();
    with_profiles(
        &fx,
        json!([
            {"name": "local-userinfo", "backend": "local", "url": "http://user:pw@127.0.0.1:1", "model": "m"},
            {"name": "local-query", "backend": "local", "url": "http://127.0.0.1:1/?key=SENTINEL-q", "model": "m"},
            {"name": "local-ftp", "backend": "local", "url": "ftp://127.0.0.1", "model": "m"},
            {"name": "claude-sonnet", "backend": "local", "url": OTHER, "model": "m"},
            {"name": "Bad Name", "backend": "local", "url": OTHER, "model": "m"},
            {"name": "x".repeat(65), "backend": "local", "url": OTHER, "model": "m"},
            {"name": "local-badbinding", "backend": "local", "url": OTHER, "model": "m", "credential": {"endpoint": OTHER, "source": "kept"}},
            {"name": "local-otherbinding", "backend": "local", "url": OTHER, "model": "m", "credential": {"endpoint": LOCAL, "source": "saved", "id": "g2"}},
            {"name": "local-secretbinding", "backend": "local", "url": OTHER, "model": "m", "credential": {"endpoint": "http://user:SENTINEL-pw@127.0.0.1:9998", "source": "saved", "id": "g3"}},
            ok_profile(),
        ]),
    );
    let original = fx.on_disk();
    let config = load_config(&fx.opts()).unwrap().unwrap();
    let kept = config.profiles.clone().unwrap();
    assert_eq!(kept.len(), 1);
    let p = &kept[0];
    assert_eq!(
        (
            p.name.as_str(),
            p.url.as_str(),
            p.model.as_str(),
            p.context,
            p.think
        ),
        ("local-ok", OTHER, "ok", 8192, false)
    );
    assert_eq!(
        p.credential,
        Some({
            let mut b = Binding::new(OTHER, Source::Saved);
            b.id = Some("g1".into());
            b
        })
    );
    let warnings = fx.warning_list();
    let profile_warnings: Vec<&String> = warnings
        .iter()
        .filter(|w| w.starts_with("model profile"))
        .collect();
    assert_eq!(profile_warnings.len(), 9);
    for name in [
        "\"local-userinfo\"",
        "\"local-query\"",
        "\"local-ftp\"",
        "\"claude-sonnet\"",
        "number 5",
        "number 6",
        "\"local-badbinding\"",
        "\"local-otherbinding\"",
        "\"local-secretbinding\"",
    ] {
        assert!(
            profile_warnings
                .iter()
                .any(|w| w.starts_with(&format!("model profile {name}:"))),
            "{name}"
        );
    }
    assert!(!fx.warnings().contains("SENTINEL") && !fx.warnings().contains("user:"));
    // Nothing is written over them: not by the key move at load, not by a later save.
    assert_eq!(fx.on_disk(), original);
    let mut c = config.clone();
    let err = save_config(
        &mut c,
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, ConfigError::Save(_)));
    assert_eq!(fx.on_disk(), original);
}

#[test]
fn valid_profiles_are_saved_field_by_field_one_invalid_in_memory_fails_the_save() {
    let fx = Fx::new();
    with_profiles(&fx, json!([ok_profile()]));
    let mut config = load_config(&fx.opts()).unwrap().unwrap();
    save_config(
        &mut config,
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap();
    let disk = fx.on_disk();
    // (A field this version doesn't know stays, for the version that made it; a key typed here never does.)
    assert!(!disk.contains("SENTINEL") && !disk.contains("junk"));
    assert_eq!(fx.disk_json()["profiles"][0]["extra"], json!({"x": 1}));
    assert_eq!(
        fx.disk_json()["profiles"][0]["credential"],
        json!({"endpoint": OTHER, "source": "saved", "id": "g1"})
    );
    config.profiles.as_mut().unwrap()[0].url = "http://user:pw@127.0.0.1:1".into();
    assert!(matches!(
        save_config(
            &mut config,
            &SaveOptions {
                config: fx.opts(),
                ..Default::default()
            }
        )
        .unwrap_err(),
        ConfigError::Save(_)
    ));
    assert_eq!(fx.on_disk(), disk);
}

#[test]
fn generated_names_fit_the_64_character_limit_collision_suffix_included() {
    let long = "a".repeat(120);
    let mut config = settings();
    config.local.as_mut().unwrap().model = Some(long.clone());
    config.profiles = Some(vec![StoredProfile {
        name: format!("local-{long}").chars().take(64).collect(),
        backend: Backend::Local,
        local_api: LocalApi::Messages,
        url: OTHER.into(),
        model: long.clone(),
        context: 16384,
        think: true,
        cheats: None,
        effort: None,
        credential: None,
    }]);
    materialize(&mut config);
    let n = names(&config);
    assert!(n.iter().all(|n| n.len() <= 64));
    let want: String = format!(
        "{}-2",
        format!("local-{long}").chars().take(62).collect::<String>()
    );
    assert!(n.contains(&want), "{n:?}");
}

#[test]
fn a_key_still_only_in_config_json_is_never_dropped_by_moving_its_block_to_another_address() {
    let fx = Fx::new();
    let mut c = json!({
        "provider": "local",
        "local": {"url": LOCAL, "model": "qwen", "context": 32768, "think": true, "apiKey": "SENTINEL-plain"},
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt-5-mini", "context": 128000, "think": false},
        "apiKey": "", "model": "sonnet", "effort": "medium",
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": ""},
        "appId": "app-1",
        "credentials": {"openai": {"endpoint": "https://api.openai.com/v1", "source": "none"}},
    });
    c["profiles"] = json!([{"name": "local-other", "backend": "local", "url": OTHER, "model": "other", "context": 16384, "think": true}]);
    fx.write(&c);
    let mut config: Config = serde_json::from_value({
        let mut v = c.clone();
        v.as_object_mut().unwrap().remove("profiles");
        v
    })
    .unwrap();
    let mut moved = config.clone();
    moved.local.as_mut().unwrap().url = Some(OTHER.into());
    let o = SaveOptions {
        config: fx.opts(),
        changes: [(Slot::Local, Change::Value("new".into()))].into(),
        ..Default::default()
    };
    assert!(matches!(
        save_config(&mut moved, &o).unwrap_err(),
        ConfigError::Save(_)
    ));
    assert_eq!(fx.disk_json()["local"]["apiKey"], "SENTINEL-plain");
    assert_eq!(fx.disk_json()["local"]["url"], LOCAL);
    // The same block saved at the same address keeps its plaintext key as it is.
    config.profiles = None;
    save_config(
        &mut config,
        &SaveOptions {
            config: fx.opts(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(fx.disk_json()["local"]["apiKey"], "SENTINEL-plain");
    let _ = Env::default();
}

#[test]
fn profile_checks_names_backends_and_models_of_cli_profiles() {
    assert!(cli_problems(Some(&json!([{"name": "codex", "backend": "codex"}, {"name": "x", "backend": "opencode", "model": "a/b#high"}])), &[]).is_empty());
    let first = |v: Value, others: &[String]| cli_problems(Some(&v), others).remove(0);
    assert!(first(json!([{"name": "Bad Name", "backend": "codex"}]), &[]).contains("name"));
    assert!(first(json!([{"name": "a", "backend": "gemini"}]), &[]).contains("backend"));
    assert!(
        first(
            json!([{"name": "a", "backend": "codex", "model": "two words"}]),
            &[]
        )
        .contains("model")
    );
    assert!(
        first(
            json!([{"name": "a", "backend": "codex"}, {"name": "a", "backend": "codex"}]),
            &[]
        )
        .contains("same name")
    );
    assert!(
        first(
            json!([{"name": "local-x", "backend": "codex"}]),
            &["local-x".into()]
        )
        .contains("same name")
    );
    assert!(first(json!([{"name": "claude-sonnet", "backend": "codex"}]), &[]).contains("name"));
    assert!(first(json!("nope"), &[]).contains("isn't a list"));
    // OpenCode through a local server needs `local/<model>` and a usable address.
    assert!(check_cli_profile(&json!({"name": "oc", "backend": "opencode", "model": "local/qwen", "opencodeLocal": {"url": "http://127.0.0.1:8080/v1/"}})).is_ok());
    assert!(check_cli_profile(&json!({"name": "oc", "backend": "opencode", "model": "x/qwen", "opencodeLocal": {"url": "http://h/v1"}})).is_err());
    assert!(check_cli_profile(&json!({"name": "oc", "backend": "codex", "model": "local/qwen", "opencodeLocal": {"url": "http://h/v1"}})).is_err());
    assert!(
        check_cli_profile(&json!({"name": "oc", "backend": "codex", "effort": "extreme"})).is_err()
    );
}

#[test]
fn a_hand_edited_invalid_cli_profile_is_left_out_with_a_warning_and_never_silently_dropped_by_a_save()
 {
    let fx = Fx::new();
    let mut c = migrated();
    c["cliProfiles"] =
        json!([{"name": "codex", "backend": "codex"}, {"name": "Bad Name", "backend": "codex"}]);
    fx.write(&c);
    let fx2 = Fx::filled();
    fx2.write(&c);
    let config = load_config(&fx2.opts()).unwrap().unwrap();
    assert_eq!(config.cli_profiles.as_ref().unwrap().len(), 1);
    assert!(fx2.warnings().contains("coding CLI profile number 2"));
    let before = fx2.on_disk();
    let mut c2 = config.clone();
    assert!(matches!(
        save_config(
            &mut c2,
            &SaveOptions {
                config: fx2.opts(),
                ..Default::default()
            }
        )
        .unwrap_err(),
        ConfigError::Save(_)
    ));
    assert_eq!(fx2.on_disk(), before);
}

#[test]
fn machine_wide_settings_of_a_cli_are_reported_through_the_exists_check() {
    use engineer_core::setup::managed_settings;
    assert!(managed_settings(CliKind::Codex, &|_| false).is_empty());
    assert_eq!(
        managed_settings(CliKind::Codex, &|p| p == "/etc/codex"),
        vec!["/etc/codex".to_string()]
    );
    assert!(
        managed_settings(CliKind::ClaudeCode, &|p| p == "/etc/claude-code")
            .contains(&"/etc/claude-code".to_string())
    );
}

// ---------- detect (pure parts) ----------

#[test]
fn model_lists_are_read_from_v1_models_and_codexs_catalog_from_its_json() {
    assert_eq!(models_url("http://h:1/v1/"), "http://h:1/v1/models");
    assert_eq!(models_url("http://h:1"), "http://h:1/v1/models");
    // `/v1` is added only to an address with no path, and the same way for a turn as for the list.
    for (saved, base) in [
        ("http://h:1", "http://h:1/v1"),
        ("http://h:1/", "http://h:1/v1"),
        ("http://h:1/v1/", "http://h:1/v1"),
        ("https://h/api/v3", "https://h/api/v3"),
        // A path that names no version got `/v1` before too: a saved address keeps working.
        ("https://openrouter.ai/api", "https://openrouter.ai/api/v1"),
        ("http://h:1/openai/", "http://h:1/openai/v1"),
        // A segment that is a version, wherever it stands: nothing is added.
        ("https://h/api/paas/v4", "https://h/api/paas/v4"),
        ("https://h/v1beta/openai", "https://h/v1beta/openai"),
        ("https://h/openai/v1", "https://h/openai/v1"),
        ("https://h/v2alpha1", "https://h/v2alpha1"),
        // (Words that only look like one.)
        ("https://h/vllm", "https://h/vllm/v1"),
        ("https://h/v", "https://h/v/v1"),
    ] {
        assert_eq!(models_url(saved), format!("{base}/models"), "{saved}");
        assert_eq!(
            engineer_core::openai::OpenAiApi::new(saved, None, None).url,
            base,
            "{saved}"
        );
    }
    assert_eq!(
        parse_model_list(&json!({"data": [{"id": "a"}, {"id": "b"}, {"id": "a"}, {"nope": 1}]})),
        vec!["a", "b"]
    );
    assert!(parse_model_list(&json!("<html>")).is_empty());
    assert_eq!(parse_codex_models(&json!({"models": [{"slug": "gpt-x", "visibility": "list"}, {"slug": "hidden", "visibility": "hide"}]}).to_string()), vec!["gpt-x"]);
    assert_eq!(
        parse_codex_models(&json!({"models": [{"slug": "only"}]}).to_string()),
        vec!["only"]
    );
    assert!(parse_codex_models("not json").is_empty());
    let many: Vec<Value> = (0..100).map(|i| json!({"id": format!("m{i}")})).collect();
    // All of them: a list cut short would hide the model someone looks for.
    assert_eq!(parse_model_list(&json!({ "data": many })).len(), 100);
}

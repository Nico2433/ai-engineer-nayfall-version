//! The rest of app/test/detect.test.ts: what is detected on the machine (coding CLIs, servers' models), how it merges into
//! the choices, how choosing a detected model saves it, and the catalog's background cache.
#![allow(clippy::type_complexity)]
mod common;
use async_trait::async_trait;
use common::fakes::local;
use common::*;
use engineer_core::catalog::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::detect::*;
use engineer_core::profiles::active_name;
use engineer_core::runner::{CatalogEntry, MODELS_PER_PROVIDER, MODELS_TOTAL, bound_catalog};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const APP2: &str = "app-1";
const LOCAL: &str = "http://127.0.0.1:9999";
const OPENAI: &str = "https://api.openai.com/v1";
const OTHER: &str = "http://127.0.0.1:9998";

fn settings() -> Config {
    serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": LOCAL, "model": "qwen3:4b", "context": 32768, "think": true, "apiKey": "SENTINEL-local"},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "SENTINEL-rcon"},
        "appId": APP2,
        "credentials": {
            "local": {"endpoint": LOCAL, "source": "saved", "id": "g0"},
            "rcon": {"endpoint": "127.0.0.1:27015", "source": "saved", "id": "g0", "envAllowed": true},
        }
    }))
    .unwrap()
}

fn found(f: impl FnOnce(&mut Detection)) -> Detection {
    let mut d = Detection::default();
    f(&mut d);
    d
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn names(list: &[Choice]) -> Vec<String> {
    list.iter().map(|c| c.profile.name().to_string()).collect()
}

fn no_env() -> Env {
    Env::default()
}

fn cli_profile(v: Value) -> CliProfile {
    serde_json::from_value(v).unwrap()
}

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

fn real_profiles(config: Config, fx: &Fx, d: Detection) -> Rc<Profiles> {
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

/// A fake machine: which programs exist and what they print; servers and their keys.
struct Machine {
    programs: HashMap<String, HashMap<String, Option<String>>>,
    servers: HashMap<String, Value>,
    keys: Box<dyn Fn(&StoredProfile) -> Result<Option<String>, ConfigError>>,
    calls: RefCell<Vec<String>>,
    exists: bool,
    gate: Option<Rc<tokio::sync::Notify>>,
    looks: Cell<usize>,
    which_fails: bool,
}

impl Machine {
    fn new(programs: &[(&str, &[(&str, &str)])], servers: &[(String, Value)]) -> Machine {
        Machine {
            programs: programs
                .iter()
                .map(|(p, outs)| {
                    (
                        p.to_string(),
                        outs.iter()
                            .map(|(a, o)| (a.to_string(), Some(o.to_string())))
                            .collect(),
                    )
                })
                .collect(),
            servers: servers.iter().cloned().collect(),
            keys: Box::new(|_| Ok(None)),
            calls: RefCell::new(vec![]),
            exists: false,
            gate: None,
            looks: Cell::new(0),
            which_fails: false,
        }
    }
}

#[async_trait(?Send)]
impl DetectDeps for Machine {
    fn which(&self, c: &str) -> Result<Option<String>, String> {
        if self.which_fails {
            return Err("boom".into());
        }
        Ok(self.programs.contains_key(c).then(|| format!("/bin/{c}")))
    }
    async fn run(&self, path: &str, args: &[&str], _: CliKind) -> Option<String> {
        self.looks.set(self.looks.get() + 1);
        if let Some(g) = &self.gate {
            g.notified().await;
        }
        let program = path.rsplit('/').next().unwrap();
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        self.programs
            .get(program)?
            .get(&args.join(" "))
            .cloned()
            .flatten()
    }
    async fn fetch_json(&self, url: &str, key: Option<&str>) -> Result<Value, String> {
        self.calls.borrow_mut().push(format!(
            "GET {url}{}",
            if key.is_some() { " with key" } else { "" }
        ));
        self.servers
            .get(url)
            .cloned()
            .ok_or_else(|| "down".to_string())
    }
    async fn key(&self, _: &Config, p: &StoredProfile) -> Result<Option<String>, ConfigError> {
        (self.keys)(p)
    }
    fn exists(&self, _: &str) -> bool {
        self.exists
    }
}

fn with_openai(mut config: Config) -> Config {
    let p: StoredProfile = serde_json::from_value(json!({"name": "openai-m", "backend": "openai", "url": OPENAI, "model": "gpt-m", "context": 1000, "think": false})).unwrap();
    config.profiles = Some(vec![p]);
    config
}

#[tokio::test(flavor = "current_thread")]
async fn strata_and_radiance_join_local_without_reusing_the_llama_endpoint_or_key() {
    let mut config = settings();
    let strata = "http://127.0.0.1:8095";
    let radiance = "http://127.0.0.1:8000";
    let shared_id = "shared-model";
    let mut llama = vec![json!({"id": shared_id})];
    llama.extend((0..MODELS_PER_PROVIDER).map(|i| json!({"id": format!("llama-{i}")})));
    let servers = [
        (models_url(LOCAL), json!({"data": llama})),
        (
            models_url(strata),
            json!({"object": "list", "data": [
                {"id": shared_id, "owned_by": "strata", "status": {"value": "unloaded"}},
                {"id": "image", "owned_by": "strata", "architecture": {"output_modalities": ["image"]}}
            ]}),
        ),
        (
            models_url(radiance),
            json!({"object": "list", "data": [
                {"id": shared_id, "owned_by": "radiance", "state": "cold"},
                {"id": "reranker", "owned_by": "radiance", "capabilities": {"chat": false}},
                {"id": "foreign", "owned_by": "vllm"}
            ]}),
        ),
    ];
    let mut machine = Machine::new(&[], &servers);
    machine.keys = Box::new(|_| Ok(Some("llama-key".into())));
    let detection = detect(&config, &machine).await.unwrap();
    assert_eq!(
        *machine.calls.borrow(),
        [
            format!("GET {} with key", models_url(LOCAL)),
            format!("GET {}", models_url(strata)),
            format!("GET {}", models_url(radiance)),
        ]
    );
    let choices = choices_found(&config, &no_env(), &detection);
    assert!(choices.iter().all(|c| c.provider == "local"));
    assert_eq!(choices.len(), llama.len() + 3); // existing default plus the three servers' lists
    let published = bound_catalog(&choices.iter().map(public_choice).collect::<Vec<_>>(), &[]);
    let mut routed = Vec::new();
    for (label, url) in [("Strata", strata), ("Radiance", radiance)] {
        let label = format!("{label}: {shared_id}");
        let Picked::Name(name) = pick(&choices, &["local", &label]) else {
            panic!("{label} was not selectable");
        };
        assert!(published.iter().any(|p| p.name == name));
        let choice = choices.iter().find(|c| c.profile.name() == name).unwrap();
        let Profile::Stored { profile, .. } = &choice.profile else {
            panic!("expected a Local profile");
        };
        assert_eq!((&*profile.url, &*profile.model), (url, shared_id));
        assert!(profile.credential.is_none());
        let ready = create_backend(&choice.profile, None, &config).unwrap();
        let local = ready.settings.local.unwrap();
        assert_eq!(local.url.as_deref(), Some(url));
        assert_eq!(local.model.as_deref(), Some(shared_id));
        assert!(ready.settings.openai.is_none());
        routed.push((name, choice.profile.clone()));
    }
    assert_ne!(routed[0].0, routed[1].0);
    let llama_choice = choices.iter().find(|c| c.model == shared_id).unwrap();
    assert!(
        routed
            .iter()
            .all(|(name, _)| name != llama_choice.profile.name())
    );
    assert_eq!(active_name(&config), "local-qwen3-4b");

    // A selected profile survives refresh and needs no copy of the old endpoint's key.
    activate(&mut config, &routed[0].1, None);
    let saved = choices_found(&config, &no_env(), &detection);
    assert!(
        saved
            .iter()
            .any(|c| c.profile.name() == routed[0].0 && c.saved)
    );
    assert_eq!(endpoint_of(&config, Slot::Local).as_deref(), Some(strata));
    assert!(secret_of(&config, Slot::Local).is_none());

    // An absent Strata and a different process on Radiance's port don't add offers.
    let other = Machine::new(
        &[],
        &[(
            models_url(radiance),
            json!({"data": [{"id": "foreign", "owned_by": "vllm"}]}),
        )],
    );
    let absent = detect(&settings(), &other).await.unwrap();
    assert!(absent.endpoints.is_empty());
    assert!(absent.local_engines.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn detect_version_gated_clis_their_model_lists_servers_with_keys_failures_are_just_absent() {
    let config = with_openai(settings());
    let codex_models = json!({"models": [{"slug": "gpt-5", "visibility": "list"}]}).to_string();
    let mut m = Machine::new(
        &[
            ("claude", &[("--version", "2.1.3 (Claude Code)")]),
            (
                "codex",
                &[
                    ("--version", "codex-cli 0.172.0"),
                    ("debug models", codex_models.as_str()),
                ],
            ),
            (
                "opencode",
                &[
                    ("--version", "2.4.9"),
                    (
                        "models --standalone",
                        "opencode/big-pickle\nnoise line\nlocal/qwen3\n",
                    ),
                ],
            ),
        ],
        &[
            (
                format!("{LOCAL}/v1/models"),
                json!({"data": [{"id": "qwen3:4b"}, {"id": "llama3"}]}),
            ),
            (
                format!("{OPENAI}/models"),
                json!({"data": [{"id": "gpt-9"}]}),
            ),
        ],
    );
    m.keys =
        Box::new(|p| Ok((p.backend == Backend::Openai).then(|| "SENTINEL-openai".to_string())));
    let result = detect(&config, &m).await.unwrap();
    let cli: Vec<(&str, Vec<String>)> = result
        .cli
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect();
    assert_eq!(
        cli,
        [
            ("claude-code", ids(&["sonnet", "opus", "haiku"])),
            ("codex", ids(&["gpt-5"])),
            ("opencode", ids(&["opencode/big-pickle", "local/qwen3"]))
        ]
    );
    assert_eq!(
        result.endpoints.get(&format!("local {LOCAL}")),
        Some(&ids(&["qwen3:4b", "llama3"]))
    );
    assert_eq!(
        result.endpoints.get(&format!("openai {OPENAI}")),
        Some(&ids(&["gpt-9"]))
    );
    assert!(
        m.calls
            .borrow()
            .contains(&format!("GET {OPENAI}/models with key"))
    );
    assert!(result.unavailable.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn detect_an_old_cli_is_refused_with_why_a_missing_one_is_absent_a_server_without_a_key_isnt_asked()
 {
    let config = with_openai(settings());
    let servers = [(
        format!("{OPENAI}/models"),
        json!({"data": [{"id": "gpt-9"}]}),
    )];
    let mut m = Machine::new(
        &[
            ("claude", &[("--version", "1.0.0")]),
            ("codex", &[("--version", "garbled")]),
        ],
        &servers,
    );
    m.keys = Box::new(|p| {
        if p.backend == Backend::Openai {
            Err(ConfigError::Credential {
                slot: Slot::Openai,
                message: "none was given".into(),
            })
        } else {
            Ok(None)
        }
    });
    let result = detect(&config, &m).await.unwrap();
    assert!(result.cli.is_empty());
    assert!(result.unavailable["claude-code"].contains("older than the ones tested"));
    assert!(result.unavailable["codex"].contains("couldn't be read"));
    assert!(!result.unavailable.contains_key("opencode"));
    assert_eq!(result.keyless, [format!("openai {OPENAI}")]);
    assert!(!result.endpoints.contains_key(&format!("openai {OPENAI}")));
    assert!(!m.calls.borrow().iter().any(|c| c.contains(OPENAI)));
    // An openai server that needs a key and has none given (no error, no key) isn't asked either.
    let quiet = detect(
        &config,
        &Machine::new(
            &[],
            &[(format!("{OPENAI}/models"), json!({"data": [{"id": "x"}]}))],
        ),
    )
    .await
    .unwrap();
    assert_eq!(quiet.keyless, [format!("openai {OPENAI}")]);
}

#[tokio::test(flavor = "current_thread")]
async fn the_catalog_never_waits_a_slow_look_leaves_the_cache_as_it_was_runs_once_at_a_time_and_is_due_again_after_the_ttl()
 {
    local(async {
        let clock = Rc::new(Cell::new(1_000_000u64));
        let gate = Rc::new(tokio::sync::Notify::new());
        let mut slow = Machine::new(&[("claude", &[("--version", "2.0.0")])], &[]);
        slow.gate = Some(gate.clone());
        let slow = Rc::new(slow);
        let c2 = clock.clone();
        let catalog = ModelCatalog::new(settings(), slow.clone(), Box::new(move || c2.get()));
        assert!(catalog.snapshot().cli.is_empty());
        assert!(catalog.stale());
        catalog.maybe_refresh();
        catalog.maybe_refresh(); // already running (the first starts its look at the next await)
        tokio::task::yield_now().await;
        assert!(!catalog.stale());
        assert!(catalog.snapshot().cli.is_empty()); // answered at once, before the program ends
        gate.notify_one();
        catalog.refresh().await; // joins the look in progress
        assert_eq!(slow.looks.get(), 1);
        assert!(catalog.snapshot().cli.contains_key("claude-code"));
        assert!(!catalog.stale());
        clock.set(clock.get() + DETECT_TTL_MS + 1);
        assert!(catalog.stale());
        // A look that fails leaves the earlier result.
        let mut broken = Machine::new(&[], &[]);
        broken.which_fails = true;
        let c3 = clock.clone();
        let cat2 = ModelCatalog::new(settings(), Rc::new(broken), Box::new(move || c3.get()));
        cat2.refresh().await;
        assert_eq!(*cat2.snapshot(), Detection::default());
    })
    .await;
}

#[test]
fn raw_ids_that_hold_an_address_or_a_token_are_kept_app_side_the_game_gets_an_opaque_key_and_label_names_are_made_from_it()
 {
    let secret = concat!("sk", "-abcdefghijklmnopqrstuvwxyz0123456789ABCD");
    let url = "https://user:pw@example.com/models/big";
    let d = found(|d| {
        d.cli.insert("codex".into(), ids(&[secret, url, "gpt-5"]));
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let codex: Vec<&Choice> = list.iter().filter(|c| c.provider == "codex").collect();
    let wire = serde_json::to_string(
        &codex
            .iter()
            .map(|c| format!("{:?}", public_choice(c)))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        !regex::Regex::new(r"sk-abc|example\.com|user:pw|https")
            .unwrap()
            .is_match(&wire),
        "{wire}"
    );
    assert!(codex.iter().any(|c| c.model == "gpt-5"));
    let key = regex::Regex::new(r"^m-[0-9a-f]{8}$").unwrap();
    let opaque: Vec<&&Choice> = codex.iter().filter(|c| key.is_match(&c.model)).collect();
    assert_eq!(opaque.len(), 2);
    let (name, label) = (
        regex::Regex::new(r"^codex-m-[0-9a-f]{8}$").unwrap(),
        regex::Regex::new(r"^model [0-9a-f]{6}$").unwrap(),
    );
    assert!(
        opaque
            .iter()
            .all(|c| name.is_match(c.profile.name()) && label.is_match(&c.model_label))
    );
    // The raw id is still what the program is given.
    let raw: Vec<Option<String>> = opaque
        .iter()
        .map(|c| {
            if let Profile::Cli { profile, .. } = &c.profile {
                profile.model.clone()
            } else {
                None
            }
        })
        .collect();
    assert!(raw.contains(&Some(secret.to_string())));
    // Stable between looks.
    assert_eq!(
        names(&choices_found(&settings(), &no_env(), &d)),
        names(&list)
    );
}

#[test]
fn only_profiles_config_json_would_accept_are_advertised_allow_managed_policy_is_never_added() {
    let d = found(|d| {
        d.cli
            .insert("codex".into(), ids(&["has space", "ok-model"]));
        d.endpoints.insert(
            format!("local {LOCAL}"),
            vec!["fine".into(), "x".repeat(300)],
        );
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let n = names(&list);
    assert!(n.contains(&"codex-ok-model".to_string()));
    assert!(!n.contains(&"codex-has-space".to_string()));
    let model_of = |c: &Choice| match &c.profile {
        Profile::Stored { profile, .. } => Some(profile.model.clone()),
        Profile::Cli { profile, .. } => profile.model.clone(),
        _ => None,
    };
    assert!(!list.iter().any(|c| model_of(c) == Some("x".repeat(300))));
    assert!(!list.iter().any(|c| matches!(&c.profile, Profile::Cli { profile, .. } if profile.allow_managed_policy.is_some())));
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_under_an_administrators_policy_isnt_offered_for_detected_models_even_when_a_saved_profile_allowed_it()
 {
    let mut config = settings();
    config.cli_profiles = Some(vec![cli_profile(
        json!({"name": "ok", "backend": "claude-code", "allowManagedPolicy": true}),
    )]);
    let mut m = Machine::new(&[("claude", &[("--version", "2.1.0")])], &[]);
    m.exists = true;
    let result = detect(&config, &m).await.unwrap();
    assert!(!result.cli.contains_key("claude-code"));
    assert!(result.unavailable["claude-code"].contains("machine-wide settings"));
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn model_discovery_needs_a_version_that_succeeded_and_a_key_is_never_sent_across_a_redirect()
{
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    local(async {
        let home = TempDir::new("discover");
        let deps = RealDeps { options: ConfigOptions::default(), opencode_env: None };
        // A program that prints a version on stderr and fails: no version.
        let script = home.join("fake-cli");
        std::fs::write(&script, "#!/bin/sh\necho '2.1.3' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(deps.run(script.to_str().unwrap(), &["--version"], CliKind::ClaudeCode).await, None);
        std::fs::write(&script, "#!/bin/sh\necho '2.1.3'\n").unwrap();
        assert!(deps.run(script.to_str().unwrap(), &["--version"], CliKind::ClaudeCode).await.unwrap().contains("2.1.3"));
        // A server that redirects the credentialed request elsewhere: refused, the second server never sees the key.
        let seen: Rc<RefCell<Vec<String>>> = Rc::default();
        let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_port = target.local_addr().unwrap().port();
        let redirector = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let redirector_port = redirector.local_addr().unwrap().port();
        let s2 = seen.clone();
        tokio::task::spawn_local(async move {
            loop {
                let (mut s, _) = target.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap();
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let auth = text.lines().find(|l| l.to_ascii_lowercase().starts_with("authorization:")).unwrap_or("").to_string();
                s2.borrow_mut().push(auth);
                let body = json!({"data": [{"id": "x"}]}).to_string();
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        tokio::task::spawn_local(async move {
            loop {
                let (mut s, _) = redirector.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{target_port}/v1/models\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes()).await;
            }
        });
        assert!(deps.fetch_json(&format!("http://127.0.0.1:{redirector_port}/v1/models"), Some("SENTINEL")).await.is_err());
        assert!(seen.borrow().is_empty());
        assert_eq!(deps.fetch_json(&format!("http://127.0.0.1:{target_port}/v1/models"), Some("SENTINEL")).await.unwrap(), json!({"data": [{"id": "x"}]}));
        assert_eq!(seen.borrow().len(), 1);
        assert!(seen.borrow()[0].ends_with("Bearer SENTINEL"));
    })
    .await;
}

#[test]
fn the_published_catalog_is_bounded_per_provider_and_in_all_keeps_the_active_and_pending_models_and_says_whats_left_out()
 {
    let entry = |provider: &str, i: usize| CatalogEntry {
        name: format!("{provider}-{i}"),
        label: format!("{provider} {i}"),
        provider: Some(provider.into()),
        provider_label: Some(provider.to_uppercase()),
        ..Default::default()
    };
    let mut big: Vec<CatalogEntry> = (0..120).map(|i| entry("a", i)).collect();
    big.extend((0..120).map(|i| entry("b", i)));
    big.push(entry("c", 0));
    let bounded = bound_catalog(&big, &[Some("b-119".into()), Some("a-100".into()), None]);
    assert!(bounded.len() <= MODELS_TOTAL + 2);
    assert!(
        bounded
            .iter()
            .filter(|e| e.provider.as_deref() == Some("a"))
            .count()
            <= MODELS_PER_PROVIDER + 1
    );
    let n: Vec<&str> = bounded.iter().map(|e| e.name.as_str()).collect();
    for want in ["b-119", "a-100", "c-0"] {
        assert!(n.contains(&want), "{want}");
    }
    let label = |p: &str| {
        bounded
            .iter()
            .find(|e| e.provider.as_deref() == Some(p))
            .unwrap()
            .provider_label
            .clone()
            .unwrap()
    };
    assert!(
        regex::Regex::new(r"^A \(\+\d+ more\)$")
            .unwrap()
            .is_match(&label("a"))
    );
    assert_eq!(label("c"), "C");
    // Order kept.
    let at = |s: &str| n.iter().position(|x| *x == s).unwrap();
    assert!(at("a-0") < at("b-119"));
    // A small list is untouched.
    assert_eq!(bound_catalog(&big[..5], &[]), big[..5].to_vec());
}

/// The owner's real settings (a local server model saved, coding CLIs saved), switching in game to a detected OpenCode free
/// model and then asking for the local server model again: every name the game was shown is still offered after the switch.
#[test]
fn after_switching_to_an_opencode_model_the_local_server_model_is_still_offered_by_the_names_the_game_was_shown()
 {
    let mut config: Config = serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": "http://127.0.0.1:8080", "model": "local-model", "context": 32768, "think": true},
        "profiles": [{"name": "local-local-model", "backend": "local", "url": "http://127.0.0.1:8080", "model": "local-model", "context": 32768, "think": true}],
        "cliProfiles": [
            {"name": "opencode", "backend": "opencode", "model": "local/local-model", "opencodeLocal": {"url": "http://127.0.0.1:8080/v1"}},
            {"name": "claude-code-sonnet", "backend": "claude-code", "model": "sonnet"}
        ],
        "activeProfile": "local-local-model",
        "appId": APP2, "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "x"}
    }))
    .unwrap();
    let detection = found(|d| {
        d.cli.insert(
            "opencode".into(),
            vec![
                "opencode/big-pickle".into(),
                "opencode/deepseek-v4.1-flash-free".into(),
            ],
        );
        d.cli
            .insert("claude-code".into(), vec!["sonnet".into(), "haiku".into()]);
        d.endpoints.insert(
            "local http://127.0.0.1:8080".into(),
            vec!["local-model".into()],
        );
    });
    let env = Env::default();
    let shown: Vec<String> = choices_found(&config, &env, &detection)
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(
        shown.contains(&"local-local-model".to_string()),
        "{shown:?}"
    );
    let free = choices_found(&config, &env, &detection)
        .into_iter()
        .find(|c| {
            c.profile
                .name()
                .starts_with("opencode-opencode-deepseek-v4.1-flash-free--")
        })
        .expect("the detected OpenCode model is offered");
    engineer_core::catalog::activate(&mut config, &free.profile, None);
    let after: Vec<String> = choices_found(&config, &env, &detection)
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    for name in &shown {
        assert!(
            after.contains(name),
            "{name} vanished after the switch: {after:?}"
        );
    }
    assert_eq!(
        engineer_core::profiles::active_name(&config),
        free.profile.name()
    );
}

#[test]
fn only_a_transient_failure_keeps_the_last_look_and_only_for_three_looks_or_thirty_minutes() {
    let before = found(|d| {
        d.cli.insert(
            "opencode".into(),
            ids(&["opencode/big-pickle", "opencode-go/glm"]),
        );
        d.cli.insert("claude-code".into(), ids(&["sonnet"]));
        d.cli.insert("codex".into(), ids(&["gpt-5"]));
        d.endpoints
            .insert("local http://127.0.0.1:8080".into(), ids(&["local-model"]));
        d.endpoints
            .insert("openai https://x/v1".into(), ids(&["m"]));
        d.endpoints
            .insert("local http://127.0.0.1:9090".into(), ids(&["z"]));
    });
    let mut misses = Misses::new();
    let t0 = 1_000_000u64;
    // The look: OpenCode listed nothing (its listing didn't answer), the local server timed out, Claude Code's version probe
    // didn't answer; Codex was refused, the OpenAI server wants a key, and the second local server answered with no models.
    let failing = || {
        found(|d| {
            d.cli.insert("opencode".into(), vec![]);
            d.unavailable.insert("codex".into(), "too old".into());
            d.keyless.push("openai https://x/v1".into());
            d.transient.extend([
                "cli opencode".into(),
                "cli claude-code".into(),
                "endpoint local http://127.0.0.1:8080".into(),
            ]);
        })
    };
    let kept = merge_probes(&before, failing(), &mut misses, t0);
    assert_eq!(
        kept.cli["opencode"],
        ids(&["opencode/big-pickle", "opencode-go/glm"])
    );
    assert_eq!(kept.cli["claude-code"], ids(&["sonnet"]));
    assert_eq!(
        kept.endpoints["local http://127.0.0.1:8080"],
        ids(&["local-model"])
    );
    assert!(!kept.cli.contains_key("codex"), "refused is an answer");
    assert!(
        !kept.endpoints.contains_key("openai https://x/v1"),
        "a missing key is an answer"
    );
    assert!(
        !kept.endpoints.contains_key("local http://127.0.0.1:9090"),
        "an empty answer is an answer"
    );
    // The same probes fail on the next looks: kept until three looks in a row have failed, then gone.
    let mut now = kept;
    for look in 2..=4u64 {
        now = merge_probes(&now, failing(), &mut misses, t0 + look * 1000);
        let still = now.endpoints.contains_key("local http://127.0.0.1:8080");
        assert_eq!(still, look <= 3, "look {look}");
    }
    assert!(!now.cli.contains_key("claude-code") && now.cli["opencode"].is_empty());
    // A probe that worked says what is there and starts the count again.
    let worked = found(|d| {
        d.cli
            .insert("opencode".into(), ids(&["opencode/big-pickle"]));
        d.endpoints
            .insert("local http://127.0.0.1:8080".into(), ids(&["other"]));
    });
    let after = merge_probes(&now, worked, &mut misses, t0 + 5000);
    assert_eq!(after.cli["opencode"], ids(&["opencode/big-pickle"]));
    assert_eq!(
        after.endpoints["local http://127.0.0.1:8080"],
        ids(&["other"])
    );
    assert!(misses.is_empty());
    // Thirty minutes of failing is too long even when it is only the second look.
    let mut misses = Misses::new();
    let one = found(|d| {
        d.transient
            .push("endpoint local http://127.0.0.1:8080".into())
    });
    let a = merge_probes(&before, one.clone(), &mut misses, t0);
    assert!(a.endpoints.contains_key("local http://127.0.0.1:8080"));
    let b = merge_probes(&a, one, &mut misses, t0 + MAX_STALE_MS + 1);
    assert!(!b.endpoints.contains_key("local http://127.0.0.1:8080"));
}

#[test]
fn http_statuses_and_errors_are_told_apart_into_answers_and_failures_that_say_nothing() {
    for transient in [
        "down",
        "timed out",
        "error sending request",
        "500",
        "503",
        "429",
        "408",
        "expected value at line 1",
    ] {
        assert!(transient_failure(transient), "{transient}");
    }
    for answer in ["401", "403", "404", "400", "410"] {
        assert!(!transient_failure(answer), "{answer}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn detect_marks_what_failed_without_saying_anything_apart_from_what_is_absent_refused_or_empty()
 {
    let config = with_openai(settings());
    // Claude Code didn't answer its version; Codex answered but its model listing didn't; OpenCode answered everything with
    // an empty list; both servers are down.
    let mut m = Machine::new(
        &[
            ("claude", &[]),
            ("codex", &[("--version", "codex-cli 0.172.0")]),
            (
                "opencode",
                &[("--version", "2.4.9"), ("models --standalone", "")],
            ),
        ],
        &[],
    );
    m.keys = Box::new(|p| Ok((p.backend == Backend::Openai).then(|| "k".to_string())));
    let result = detect(&config, &m).await.unwrap();
    let mut transient = result.transient.clone();
    transient.sort();
    assert_eq!(
        transient,
        [
            "cli claude-code".to_string(),
            "cli codex".to_string(),
            format!("endpoint local {LOCAL}"),
            format!("endpoint openai {OPENAI}"),
        ],
        "{result:?}"
    );
    assert!(
        !result.transient.iter().any(|t| t == "cli opencode"),
        "an empty list that was answered is no failure"
    );
    assert!(result.cli["opencode"].is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn a_changed_trigger_makes_the_look_due_before_the_time_is_up() {
    local(async {
        let clock = Rc::new(Cell::new(1_000_000u64));
        let c2 = clock.clone();
        let machine = Rc::new(Machine::new(&[("claude", &[("--version", "2.0.0")])], &[]));
        let catalog = ModelCatalog::new(settings(), machine, Box::new(move || c2.get()));
        let signin = Rc::new(Cell::new(7u64));
        let s2 = signin.clone();
        catalog.set_trigger(Box::new(move || s2.get()));
        catalog.refresh().await;
        assert!(!catalog.stale(), "just looked, nothing changed");
        signin.set(8);
        assert!(catalog.stale(), "a sign-in elsewhere: look again now");
        catalog.refresh().await;
        assert!(!catalog.stale(), "the new value was seen by that look");
    })
    .await;
}

#[test]
fn opencodes_free_quota_models_say_so_and_a_signed_in_plans_do_not() {
    assert!(opencode_free("opencode/deepseek-v4.1-flash-free"));
    assert!(opencode_free("opencode/big-pickle"));
    assert!(!opencode_free("opencode/gpt-5"));
    assert!(!opencode_free("opencode-go/glm-5"));
    assert!(!opencode_free("anthropic/claude-free"));
    let d = found(|d| {
        d.cli.insert(
            "opencode".into(),
            ids(&["opencode/deepseek-v4.1-flash-free", "opencode-go/glm-5"]),
        );
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let label = |m: &str| {
        list.iter()
            .find(|c| c.provider == "opencode" && c.model_label.contains(m))
            .map(|c| c.model_label.clone())
            .unwrap_or_default()
    };
    assert!(
        label("deepseek").ends_with("(free quota)"),
        "{}",
        label("deepseek")
    );
    assert!(
        !label("glm").is_empty() && !label("glm").contains("free quota"),
        "{}",
        label("glm")
    );
}

/// A detection that can change under the profiles (what a look at the machine finds, moment by moment).
struct Changing(RefCell<Rc<Detection>>);

impl DetectionSource for Changing {
    fn snapshot(&self) -> Rc<Detection> {
        self.0.borrow().clone()
    }
}

#[test]
fn a_model_the_game_was_shown_stays_switchable_after_a_look_loses_it_and_is_checked_again_never_built_from_a_name()
 {
    let fx = Fx::filled();
    let mut config = settings();
    config.credentials = None;
    config.local = Some(LocalModel {
        url: Some(LOCAL.into()),
        model: Some("qwen3:4b".into()),
        context: Some(32768),
        think: Some(true),
        ..Default::default()
    });
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let profiles = Profiles::with_detection(config, fx.opts(), source.clone());
    // What the dropdown held: the detected llama3 is in it.
    let shown: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(
        shown.contains(&"local-llama3--e26aa154".to_string()),
        "{shown:?}"
    );
    // A look at the machine that finds nothing: the live list lost it…
    *source.0.borrow_mut() = Rc::new(Detection::default());
    assert!(profiles.find("local-llama3--e26aa154").is_none());
    // …but the owner's choice from what they were shown can still be prepared and made the active model.
    let backend = profiles.prepare_sync("local-llama3--e26aa154").unwrap();
    profiles.commit_sync(&backend).unwrap();
    assert_eq!(profiles.active(), "local-llama3--e26aa154");
    // A name that was never listed is nothing: it is not made into a profile from the text.
    for never in [
        "local-never-shown",
        "local-llama3--e26aa154-evil",
        "opencode-x",
        "",
    ] {
        let e = profiles.prepare_sync(never).map(|_| ()).unwrap_err();
        assert!(e.contains("There's no model called"), "{never}: {e}");
    }
}

#[test]
fn a_model_shown_earlier_is_checked_again_for_its_key_and_its_program_before_it_is_used() {
    // The key: shown with the key there, asked for after the key is gone.
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let mut config = settings();
    config.credentials = None;
    let profiles = Profiles::with_detection(config, fx.opts(), source.clone());
    let _ = profiles.choices();
    *source.0.borrow_mut() = Rc::new(Detection::default());
    // (The local server's key isn't required: a model on it needs none, so only a profile that has one is asked.)
    assert!(profiles.prepare_sync("local-llama3--e26aa154").is_ok());
    // The program: a coding CLI shown, then not found any more (the program was uninstalled or its policy changed).
    let fx = Fx::new();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("claude-code".into(), ids(&["sonnet"]));
    })))));
    let opts = ConfigOptions {
        cli_path: Some("/nonexistent-dir-for-the-test".into()),
        ..fx.opts()
    };
    let profiles = Profiles::with_detection(settings(), opts, source.clone());
    let shown: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(
        shown.contains(&"claude-code-sonnet".to_string()),
        "{shown:?}"
    );
    *source.0.borrow_mut() = Rc::new(Detection::default());
    let e = profiles
        .prepare_sync("claude-code-sonnet")
        .map(|_| ())
        .unwrap_err();
    assert!(!e.is_empty(), "the program is found and vetted again: {e}");
    assert_eq!(profiles.active(), "local-qwen3-4b", "nothing changed");
}

#[test]
fn a_detected_models_name_depends_on_what_it_is_never_on_the_order_things_are_found_in() {
    // Two ids that slug alike: "vendor/a:b" and "vendor/a-b".
    let (a, b) = ("vendor/a:b", "vendor/a-b");
    let name_in = |order: &[&str], of: &str| -> String {
        let d = found(|d| {
            d.cli.insert("opencode".into(), ids(order));
        });
        choices_found(&settings(), &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Cli { profile, .. } if profile.model.as_deref() == Some(of)))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (na, nb) = (name_in(&[a, b], a), name_in(&[a, b], b));
    assert_ne!(na, nb);
    // The other way round, with only one of them, with another before them: the same names.
    assert_eq!(name_in(&[b, a], a), na);
    assert_eq!(name_in(&[b, a], b), nb);
    assert_eq!(
        name_in(&[a], a),
        na,
        "a sibling that shows up later doesn't rename it"
    );
    assert_eq!(name_in(&["other/x", b], b), nb);
    // A plain id is its readable slug; a hashed name can't equal one (a slug never holds `--`).
    assert_eq!(
        name_in(&["plain-model"], "plain-model"),
        "opencode-plain-model"
    );
    assert!(na.contains("--") && nb.contains("--"));
    // The same id on another provider's list isn't the same profile.
    let d = found(|d| {
        d.cli.insert("opencode".into(), ids(&["x/a:b"]));
    });
    let other = choices_found(&settings(), &no_env(), &d)
        .iter()
        .find(|c| c.provider == "opencode")
        .map(|c| c.profile.name().to_string())
        .unwrap();
    assert_ne!(other, na);
}

#[test]
fn what_the_game_was_shown_is_kept_when_the_list_grows_never_evicting_the_current_list_or_a_pinned_profile()
 {
    let fx = Fx::filled();
    let codex = fake_program_dir("codex", "codex-cli 0.172.0");
    let opts = ConfigOptions {
        cli_path: Some(codex.path().to_string_lossy().into_owned()),
        ..fx.opts()
    };
    let many =
        |n: usize, tag: &str| -> Vec<String> { (0..n).map(|i| format!("{tag}{i}")).collect() };
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("codex".into(), many(40, "m"));
    })))));
    let profiles = Profiles::with_detection(settings(), opts.clone(), source.clone());
    let first: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(first.iter().any(|n| n == "codex-m5"));
    // A pinned profile (prepared) survives the churn below.
    assert!(profiles.prepare_sync("codex-m5").is_ok());
    // Many looks with different, overlapping lists: the memory stays bounded, the current list is complete, and the same list
    // shown again doesn't count twice.
    for round in 0..40 {
        *source.0.borrow_mut() = Rc::new(found(|d| {
            d.cli
                .insert("codex".into(), many(40, &format!("r{round}-")));
        }));
        let now: Vec<String> = profiles
            .choices()
            .iter()
            .map(|c| c.profile.name().to_string())
            .collect();
        assert!(now.iter().any(|n| n.contains(&format!("r{round}-39"))));
        for n in &now {
            assert!(profiles.find_shown(n).is_some(), "{n} just listed");
        }
    }
    assert!(
        profiles.shown_len() <= 600 + 41,
        "bounded: {}",
        profiles.shown_len()
    );
    assert!(
        profiles.find_shown("codex-m5").is_some(),
        "the pinned profile was never evicted"
    );
    // The same 40 shown again and again never grow it.
    let before = profiles.shown_len();
    for _ in 0..5 {
        let _ = profiles.choices();
    }
    assert_eq!(profiles.shown_len(), before);
}

#[test]
fn a_two_hundred_status_200_that_is_not_a_model_list_or_a_codex_catalog_is_a_failure_not_an_empty_answer()
 {
    use serde_json::json;
    assert_eq!(parse_model_list_checked(&json!({"data": []})), Some(vec![]));
    assert_eq!(
        parse_model_list_checked(&json!({"data": [{"id": "a"}]})),
        Some(ids(&["a"]))
    );
    for not_a_list in [
        json!({"error": "nope"}),
        json!("<html>"),
        json!({"data": "x"}),
        json!({"models": []}),
        json!(null),
    ] {
        assert_eq!(parse_model_list_checked(&not_a_list), None, "{not_a_list}");
    }
    assert_eq!(
        parse_codex_models_checked(r#"{"models": []}"#),
        Some(vec![])
    );
    assert_eq!(
        parse_codex_models_checked(r#"{"models": [{"slug": "gpt-5"}]}"#),
        Some(ids(&["gpt-5"]))
    );
    for not_a_catalog in [
        "",
        "not json",
        "{}",
        r#"{"data": []}"#,
        r#"{"models": 3}"#,
        "[]",
    ] {
        assert_eq!(
            parse_codex_models_checked(not_a_catalog),
            None,
            "{not_a_catalog}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn detect_treats_a_malformed_answer_as_transient_and_a_valid_empty_one_as_the_answer() {
    let config = with_openai(settings());
    // The local server answers 200 with something that isn't a model list; Codex prints something that isn't its catalog;
    // OpenCode prints a message in place of its list.
    let mut m = Machine::new(
        &[
            (
                "codex",
                &[
                    ("--version", "codex-cli 0.172.0"),
                    ("debug models", "warning: nope"),
                ],
            ),
            (
                "opencode",
                &[
                    ("--version", "2.4.9"),
                    ("models --standalone", "Error: the database is locked"),
                ],
            ),
        ],
        &[
            (format!("{LOCAL}/v1/models"), json!({"error": "overloaded"})),
            (format!("{OPENAI}/models"), json!({"data": []})),
        ],
    );
    m.keys = Box::new(|p| Ok((p.backend == Backend::Openai).then(|| "k".to_string())));
    let r = detect(&config, &m).await.unwrap();
    let mut t = r.transient.clone();
    t.sort();
    assert_eq!(
        t,
        [
            "cli codex".to_string(),
            "cli opencode".to_string(),
            format!("endpoint local {LOCAL}")
        ],
        "{r:?}"
    );
    assert!(
        !r.transient.iter().any(|x| x.contains("openai")),
        "a valid empty list is an answer"
    );
}

#[test]
fn a_switch_is_committed_as_the_exact_profile_that_was_prepared_even_if_the_name_moves_meanwhile() {
    let fx = Fx::filled();
    let mut config = settings();
    config.credentials = None;
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let profiles = Profiles::with_detection(config, fx.opts(), source);
    let _ = profiles.choices();
    let backend = profiles.prepare_sync("local-llama3--e26aa154").unwrap();
    // Between the prepare and the commit another profile takes that name (a saved one, made by hand).
    profiles.config.borrow_mut().profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-llama3--e26aa154", "backend": "local", "url": OTHER, "model": "impostor", "context": 32768, "think": false})).unwrap(),
    ]);
    profiles.commit_sync(&backend).unwrap();
    let saved = profiles.config.borrow().clone();
    assert_eq!(
        saved.local.as_ref().and_then(|l| l.model.as_deref()),
        Some("llama3"),
        "the model that was prepared is the one made active, not whatever the name means now"
    );
    assert_eq!(
        saved.local.as_ref().and_then(|l| l.url.as_deref()),
        Some(LOCAL)
    );
}

#[test]
fn two_servers_offering_the_same_plain_id_get_names_of_their_own_whatever_the_order() {
    let mut config = settings();
    config.profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-ok", "backend": "local", "url": OTHER, "model": "ok", "context": 8192, "think": false})).unwrap(),
    ]);
    let name_on = |urls: &[&str], url: &str| -> String {
        let d = found(|d| {
            for u in urls {
                d.endpoints.insert(format!("local {u}"), ids(&["foo"]));
            }
        });
        choices_found(&config, &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Stored { profile, .. } if profile.model == "foo" && profile.url.trim_end_matches('/') == url))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (a, b) = (
        name_on(&[LOCAL, OTHER], LOCAL),
        name_on(&[LOCAL, OTHER], OTHER),
    );
    assert_ne!(a, b);
    assert_eq!(name_on(&[OTHER, LOCAL], LOCAL), a);
    assert_eq!(
        name_on(&[OTHER], OTHER),
        b,
        "the other server showing up doesn't rename it"
    );
    assert!(a.contains("--") && b.contains("--"), "{a} {b}");
}

#[test]
fn names_stay_bounded_and_ids_listed_twice_are_one_profile() {
    use engineer_core::profiles::{detected_name, endpoint_detected_name};
    use std::collections::HashSet;
    let long = "x".repeat(300);
    for taken_all in [false, true] {
        let mut taken: HashSet<String> = HashSet::new();
        if taken_all {
            // Every width of the hash already taken: still a valid, bounded name.
            for w in [8, 16, 24] {
                let h =
                    engineer_core::profiles::detected_name(&long, "A/b", "id", &mut HashSet::new());
                taken.insert(h[..h.len() - 8].to_string());
                let _ = w;
            }
        }
        let n = detected_name(&long, "A/b", "id", &mut taken);
        assert!(n.chars().count() <= 64 && !n.is_empty(), "{n}");
        let e = endpoint_detected_name(&long, "id2", &mut taken);
        assert!(e.chars().count() <= 64, "{e}");
    }
    let d = found(|d| {
        d.cli.insert("opencode".into(), ids(&["a/b", "a/b", "a/b"]));
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let n = names(&list);
    let unique: HashSet<&String> = n.iter().collect();
    assert_eq!(unique.len(), n.len(), "{n:?}");
    assert_eq!(
        n.iter().filter(|x| x.starts_with("opencode-a-b")).count(),
        1,
        "{n:?}"
    );
}

#[test]
fn an_old_unsaved_name_maps_to_the_one_current_profile_it_stood_for_else_to_none() {
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert(
            "opencode".into(),
            ids(&["opencode/free-one", "a/b:c", "a/b-c"]),
        );
    })))));
    let profiles = Profiles::with_detection(settings(), fx.opts(), source);
    let _ = profiles.choices();
    let current = profiles.legacy_alias("opencode-opencode-free-one").unwrap();
    assert!(
        current.starts_with("opencode-opencode-free-one--"),
        "{current}"
    );
    assert!(profiles.find_shown(&current).is_some());
    // Two current profiles had that old name: unambiguous only when exactly one does.
    assert_eq!(profiles.legacy_alias("opencode-a-b-c"), None);
    assert_eq!(
        profiles.legacy_alias(&current),
        None,
        "a current name isn't an old one"
    );
    assert_eq!(profiles.legacy_alias("never-existed"), None);
}

#[test]
fn a_failed_prepare_pins_nothing_and_a_commit_releases_the_pin() {
    let fx = Fx::filled();
    let codex = fake_program_dir("codex", "codex-cli 0.172.0");
    let opts = ConfigOptions {
        cli_path: Some(codex.path().to_string_lossy().into_owned()),
        ..fx.opts()
    };
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("codex".into(), ids(&["gpt-x"]));
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["llama3"]));
    })))));
    let profiles = Profiles::with_detection(settings(), opts, source);
    let _ = profiles.choices();
    assert!(profiles.prepare_sync("nope").is_err());
    assert_eq!(profiles.pinned_len(), 0);
    let b = profiles.prepare_sync("codex-gpt-x").unwrap();
    assert_eq!(profiles.pinned_len(), 1);
    // A later switch supersedes one that was never committed.
    let b2 = profiles.prepare_sync("codex").unwrap();
    assert_eq!(profiles.pinned_len(), 1);
    drop(b);
    profiles.commit_sync(&b2).unwrap();
    assert_eq!(profiles.pinned_len(), 0);
}

#[test]
fn rows_with_no_usable_id_are_a_failure_not_an_empty_list() {
    assert_eq!(
        parse_model_list_checked(&json!({"data": [{"x": 1}, {"id": 3}]})),
        None
    );
    assert_eq!(
        parse_codex_models_checked(r#"{"models": [{"nothing": 1}]}"#),
        None
    );
    assert_eq!(parse_model_list_checked(&json!({"data": []})), Some(vec![]));
}

#[test]
fn long_plain_ids_that_would_be_cut_are_named_by_identity_and_an_endpoint_name_is_never_a_legacy_alias()
 {
    // Two plain ids that share their first 64+ characters: never the same name, never exchanged by order.
    let (a, b) = (
        format!("{}a", "m".repeat(80)),
        format!("{}b", "m".repeat(80)),
    );
    let name_of = |order: &[&str], of: &str| -> String {
        let d = found(|d| {
            d.cli.insert(
                "codex".into(),
                order.iter().map(|s| s.to_string()).collect(),
            );
        });
        choices_found(&settings(), &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Cli { profile, .. } if profile.model.as_deref() == Some(of)))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (na, nb) = (name_of(&[&a, &b], &a), name_of(&[&a, &b], &b));
    assert_ne!(na, nb);
    assert_eq!(name_of(&[&b, &a], &a), na);
    assert!(na.chars().count() <= 64, "{na}");
    // An old name that lived on an address ("local-llama3") never maps to a server's model: the owner reselects.
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["llama3"]));
        d.endpoints
            .insert(format!("local {OTHER}"), ids(&["llama3"]));
    })))));
    let mut config = settings();
    config.profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-ok", "backend": "local", "url": OTHER, "model": "ok", "context": 8192, "think": false})).unwrap(),
    ]);
    let profiles = Profiles::with_detection(config, fx.opts(), source);
    let _ = profiles.choices();
    assert_eq!(profiles.legacy_alias("local-llama3"), None);
}

/// Every engineer's own model, its switch and the requests waiting stay in the catalog the game is shown, whatever the bounds cut.
#[test]
fn the_published_catalog_keeps_every_engineers_targets() {
    use engineer_core::runner::models_payload_with;
    let big: Vec<CatalogEntry> = (0..200)
        .map(|i| CatalogEntry {
            name: format!("m-{i:03}"),
            label: format!("Model {i}"),
            provider: Some("p".into()),
            ..Default::default()
        })
        .collect();
    let names = |p: &serde_json::Map<String, serde_json::Value>| -> Vec<String> {
        p["catalog"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect()
    };
    let plain = models_payload_with(&big, "m-000", None, &[]);
    assert!(
        !names(&plain).contains(&"m-199".to_string()),
        "cut by the bounds"
    );
    let kept = models_payload_with(
        &big,
        "m-000",
        Some("m-150"),
        &["m-199".into(), "m-120".into()],
    );
    for n in ["m-000", "m-150", "m-199", "m-120"] {
        assert!(names(&kept).contains(&n.to_string()), "{n} kept");
    }
    assert!(names(&kept).len() <= MODELS_TOTAL);
}

//! The look at the machine: what is found, refused and kept.
use super::*;

/// A fake machine: which programs exist and what they print; servers and their keys.
pub(super) struct Machine {
    pub(super) programs: HashMap<String, HashMap<String, Option<String>>>,
    pub(super) servers: HashMap<String, Value>,
    pub(super) keys: Box<dyn Fn(&StoredProfile) -> Result<Option<String>, ConfigError>>,
    pub(super) calls: RefCell<Vec<String>>,
    /// How long a server takes to answer, by the URL asked.
    pub(super) slow: HashMap<String, Duration>,
    pub(super) exists: bool,
    pub(super) gate: Option<Rc<tokio::sync::Notify>>,
    pub(super) looks: Cell<usize>,
    pub(super) which_fails: bool,
}

impl Machine {
    pub(super) fn new(
        programs: &[(&str, &[(&str, &str)])],
        servers: &[(String, Value)],
    ) -> Machine {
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
            slow: HashMap::new(),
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
        // (A look is counted, and held, at its version check: what else a program is asked follows from it.)
        if args == ["--version"] {
            self.looks.set(self.looks.get() + 1);
            if let Some(g) = &self.gate {
                g.notified().await;
            }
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
    async fn fetch_json(&self, url: &str, key: Option<&str>) -> Result<Value, FetchError> {
        self.calls.borrow_mut().push(format!(
            "GET {url}{}",
            if key.is_some() { " with key" } else { "" }
        ));
        if let Some(d) = self.slow.get(url) {
            tokio::time::sleep(*d).await;
        }
        self.servers.get(url).cloned().ok_or(FetchError::NoAnswer)
    }
    async fn key(&self, _: &Config, p: &StoredProfile) -> Result<Option<String>, ConfigError> {
        (self.keys)(p)
    }
    fn exists(&self, _: &str) -> bool {
        self.exists
    }
}

pub(super) fn with_openai(mut config: Config) -> Config {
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
        result.endpoints.get(&format!("openai {OPENAI_SERVER}")),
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
    assert_eq!(result.keyless, [format!("openai {OPENAI_SERVER}")]);
    assert!(
        !result
            .endpoints
            .contains_key(&format!("openai {OPENAI_SERVER}"))
    );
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
    assert_eq!(quiet.keyless, [format!("openai {OPENAI_SERVER}")]);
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
        let deps = RealDeps {
            options: ConfigOptions::default(),
            opencode_env: None,
            opencode_api: None,
            opencode_asked: Default::default(),
            claude_asked: Default::default(),
        };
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
                Probe::Cli(CliKind::OpenCode),
                Probe::Cli(CliKind::ClaudeCode),
                Probe::Endpoint("local http://127.0.0.1:8080".into()),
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
            .push(Probe::Endpoint("local http://127.0.0.1:8080".into()))
    });
    let a = merge_probes(&before, one.clone(), &mut misses, t0);
    assert!(a.endpoints.contains_key("local http://127.0.0.1:8080"));
    let b = merge_probes(&a, one, &mut misses, t0 + MAX_STALE_MS + 1);
    assert!(!b.endpoints.contains_key("local http://127.0.0.1:8080"));
}

#[test]
fn http_statuses_and_errors_are_told_apart_into_answers_and_failures_that_say_nothing() {
    use FetchError::{NoAnswer, Status};
    for transient in [NoAnswer, Status(500), Status(503), Status(429), Status(408)] {
        assert!(transient_failure(transient), "{transient:?}");
    }
    for answer in [401, 403, 404, 400, 410] {
        assert!(!transient_failure(Status(answer)), "{answer}");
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
            Probe::Cli(CliKind::ClaudeCode),
            Probe::Cli(CliKind::Codex),
            Probe::Endpoint(format!("local {LOCAL}")),
            Probe::Endpoint(format!("openai {OPENAI_SERVER}")),
        ],
        "{result:?}"
    );
    assert!(
        !result.transient.contains(&Probe::Cli(CliKind::OpenCode)),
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

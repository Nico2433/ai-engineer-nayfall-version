//! Port of app/test/cli-profiles.test.ts (coding CLIs as profiles): stand-in programs on a private PATH, never the real ones.
#![cfg(unix)]
#![allow(clippy::type_complexity)]
mod common;
use async_trait::async_trait;
use common::fakes::*;
use common::*;
use engineer_core::agent::*;
use engineer_core::catalog::*;
use engineer_core::cli::driver::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::failure::FailureKind;
use engineer_core::profiles::active_name;
use engineer_core::runner::{AUTO_TURNS, Runner, RunnerOptions};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

const APP2: &str = "app-cli";

/// A PATH with stand-ins for the three programs (never run here beyond `--version`).
fn bin() -> TempDir {
    let bin = TempDir::new("clibin");
    let versions = [
        ("claude", "2.1.332 (Claude Code)"),
        ("codex", "codex-cli 0.172.0"),
        ("opencode", "opencode v2.4.2"),
    ];
    for (name, version) in versions {
        write_program(
            &bin,
            name,
            &format!(
                "#!/bin/sh\ncase \"$1\" in --version) echo \"{version}\";; auth) echo \"Anthropic  Anthropic  stored\";; esac\n"
            ),
        );
    }
    bin
}

fn write_program(bin: &TempDir, name: &str, text: &str) {
    std::fs::write(bin.join(name), text).unwrap();
    std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn path_of(bin: &TempDir) -> String {
    bin.path().to_string_lossy().into_owned()
}

/// An owner with only a coding CLI set up: no API key anywhere.
fn only() -> Config {
    serde_json::from_value(json!({
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "SENTINEL-rcon"},
        "appId": APP2,
        "cliProfiles": [
            {"name": "claude-code", "backend": "claude-code"},
            {"name": "codex", "backend": "codex", "model": "gpt-x"},
            {"name": "opencode", "backend": "opencode", "model": "anthropic/claude-haiku-5-5"}
        ],
        "activeProfile": "codex",
    }))
    .unwrap()
}

fn names(list: &[Profile]) -> Vec<String> {
    list.iter().map(|p| p.name().to_string()).collect()
}

#[test]
fn coding_clis_are_profiles_named_labelled_without_addresses_active_by_name_no_claude_listed_without_a_key()
 {
    let config = only();
    let list = list_profiles(&config, &Env::default());
    assert_eq!(names(&list), ["claude-code", "codex", "opencode"]);
    let labels: Vec<(&str, &str)> = list.iter().map(|p| (p.name(), p.label())).collect();
    assert_eq!(
        labels,
        [
            ("claude-code", "Claude Code (coding CLI)"),
            ("codex", "Codex (gpt-x) (coding CLI)"),
            ("opencode", "OpenCode (claude-haiku-5-5) (coding CLI)")
        ]
    );
    assert_eq!(active_name(&config), "codex");
    // With a Claude key too, the Claude models are listed first and the CLI stays active.
    let keyed = Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "k");
    assert_eq!(
        names(&list_profiles(&config, &keyed)),
        [
            "claude-sonnet",
            "claude-haiku",
            "claude-opus",
            "claude-code",
            "codex",
            "opencode"
        ]
    );
}

#[test]
fn a_cli_profiles_backend_has_a_driver_no_key_and_plain_settings_the_program_must_exist_and_opencode_needs_a_model()
 {
    let bin = bin();
    let path = path_of(&bin);
    let list = list_profiles(&only(), &Env::default());
    let codex = create_backend_in(&list[1], None, &only(), Some(&path)).unwrap();
    let cli = codex.cli.clone().unwrap();
    let driver = cli.as_any().downcast_ref::<CliDriver>().unwrap();
    assert_eq!(
        (cli.kind(), driver.options.model.as_deref()),
        ("codex", Some("gpt-x"))
    );
    assert_eq!(codex.settings.provider.as_deref(), Some("cli"));
    assert_eq!(codex.family, Format::Plain);
    let no_model = Profile::Cli {
        label: "x".into(),
        profile: serde_json::from_value(json!({"name": "oc", "backend": "opencode"})).unwrap(),
    };
    assert!(
        create_backend_in(&no_model, None, &only(), Some(&path))
            .map(|_| ())
            .unwrap_err()
            .contains("needs a model")
    );
    // OpenCode needs no login: its free models and local servers work without an account.
    let oc = create_backend_in(&list[2], None, &only(), Some(&path)).unwrap();
    assert_eq!(oc.cli.unwrap().kind(), "opencode");
    // The program is run by its absolute path, from then on.
    assert_eq!(
        driver.options.command.as_deref(),
        Some(bin.join("codex").to_str().unwrap())
    );
    let error = create_backend_in(&list[0], None, &only(), Some("/nonexistent"))
        .map(|_| ())
        .unwrap_err();
    assert!(error.contains("isn't installed"), "{error}");
}

#[test]
fn cheats_are_never_offered_to_a_cli_backend_whatever_the_map_allows() {
    let bin = bin();
    let dir = TempDir::new("clicheat");
    let backend = create_backend_in(
        &list_profiles(&only(), &Env::default())[1],
        None,
        &only(),
        Some(&path_of(&bin)),
    )
    .unwrap();
    let agent = Agent::new(
        backend.api.clone(),
        backend.settings.clone(),
        dir.path(),
        "s",
        catalog(),
        None,
        backend.cli.clone(),
    )
    .unwrap();
    agent.set_map_cheats(true);
    assert!(!agent.cheats());
    assert!(agent.uses_cli());
    assert!(!agent.paid());
    assert!(agent.plain_model().is_none());
}

fn remember(fx: &Fx, slot: Slot, endpoint: &str, value: &str) {
    fx.store
        .put(&credential_name(APP2, slot, endpoint, Some("g0")), value);
}

#[test]
fn switching_to_a_cli_saves_only_its_name_the_api_settings_stay_for_switching_back_and_the_app_starts_without_any_api_key()
 {
    let bin = bin();
    let fx = Fx::new();
    remember(&fx, Slot::Anthropic, ANTHROPIC_ENDPOINT, "SENTINEL-claude");
    remember(&fx, Slot::Rcon, "127.0.0.1:27015", "SENTINEL-rcon");
    let mut config = only();
    config.active_profile = None;
    config.provider = Some("anthropic".into());
    config.api_key = "SENTINEL-claude".into();
    config.credentials = Some(
        [
            (
                Slot::Anthropic,
                Binding {
                    endpoint: ANTHROPIC_ENDPOINT.into(),
                    source: Source::Saved,
                    id: Some("g0".into()),
                    env_allowed: Some(true),
                },
            ),
            (
                Slot::Rcon,
                Binding {
                    endpoint: "127.0.0.1:27015".into(),
                    source: Source::Saved,
                    id: Some("g0".into()),
                    env_allowed: Some(true),
                },
            ),
        ]
        .into_iter()
        .collect(),
    );
    let opts = ConfigOptions {
        cli_path: Some(path_of(&bin)),
        ..fx.opts()
    };
    let profiles = Profiles::new(config, opts.clone());
    assert_eq!(profiles.active(), "claude-sonnet");
    let backend = profiles.prepare_sync("claude-code").unwrap();
    assert_eq!(backend.key, None);
    profiles.commit_sync(&backend).unwrap();
    assert_eq!(profiles.active(), "claude-code");
    let file = fx.on_disk();
    let saved: Value = serde_json::from_str(&file).unwrap();
    assert_eq!(saved["activeProfile"], "claude-code");
    assert_eq!(saved["provider"], "anthropic");
    assert!(!file.contains("SENTINEL"));
    // Restart with the Claude key gone: a CLI needs none, only RCON's password.
    engineer_core::store::SecretStore::delete(
        fx.store.as_ref(),
        &credential_name(APP2, Slot::Anthropic, ANTHROPIC_ENDPOINT, Some("g0")),
    )
    .unwrap();
    let loaded = load_config(&fx.opts()).unwrap().unwrap();
    assert_eq!(loaded.active_profile.as_deref(), Some("claude-code"));
    assert_eq!(Profiles::new(loaded, opts.clone()).active(), "claude-code");
    // Back to Claude (its key present again) makes Claude the active one again.
    remember(&fx, Slot::Anthropic, ANTHROPIC_ENDPOINT, "SENTINEL-claude");
    let again = load_config(&ConfigOptions {
        slots: Some(vec![Slot::Anthropic, Slot::Rcon]),
        ..fx.opts()
    })
    .unwrap()
    .unwrap();
    let back = Profiles::new(again, opts);
    back.commit_sync(&back.prepare_sync("claude-sonnet").unwrap())
        .unwrap();
    assert_eq!(back.active(), "claude-sonnet");
}

/// A driver that answers instantly without a program: only the runner's limits and messages are looked at.
struct Instant {
    kind: &'static str,
    turns: RefCell<Vec<String>>,
    fail: Option<CliError>,
}

#[async_trait(?Send)]
impl CliHandle for Instant {
    fn kind(&self) -> &str {
        self.kind
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        self.turns.borrow_mut().push(run.prompt.clone());
        match &self.fail {
            Some(e) => Err(e.clone()),
            None => {
                run.game.say("ok", false).await;
                Ok(CliOutcome {
                    session: Some("s1".into()),
                    texts: vec!["ok".into()],
                    calls: 0,
                })
            }
        }
    }
    fn forget(&self, _: &str) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn cli_runner(
    cli: Rc<Instant>,
    dir: &TempDir,
    log: Option<Rc<dyn Fn(&str)>>,
) -> (Rc<FakeGame>, Rc<Runner>) {
    let game = FakeGame::new();
    let config = AgentConfig {
        provider: Some("cli".into()),
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    };
    let handle: Rc<dyn CliHandle> = cli;
    let agent = Rc::new(
        Agent::new(
            FakeApi::new(vec![]),
            config,
            dir.path(),
            "s",
            catalog(),
            None,
            Some(handle),
        )
        .unwrap(),
    );
    let runner = Runner::new(
        game.clone(),
        agent,
        RunnerOptions {
            log,
            ..Default::default()
        },
    );
    (game, runner)
}

#[tokio::test(flavor = "current_thread")]
async fn a_coding_clis_automatic_turns_are_limited_per_owner_message_with_no_cost_shown() {
    local(async {
        let dir = TempDir::new("clirun");
        let cli = Rc::new(Instant {
            kind: "claude-code",
            turns: RefCell::default(),
            fail: None,
        });
        let (game, runner) = cli_runner(cli.clone(), &dir, None);
        runner.tick().await.unwrap();
        game.push("message", json!({"text": "mine iron"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        assert_eq!(cli.turns.borrow().len(), 1);
        for _ in 0..AUTO_TURNS + 3 {
            game.push("job_done", json!({"job": "x", "result": {}}));
            runner.tick().await.unwrap();
            runner.idle().await;
        }
        assert_eq!(cli.turns.borrow().len() as i64, 1 + AUTO_TURNS);
        // The next tick says it paused (about the CLI's quota, not API costs).
        assert!(
            game.said_texts().last().unwrap().contains("coding CLI"),
            "{:?}",
            game.said_texts()
        );
        // No dollar amounts in the status.
        assert!(game.statuses().iter().all(|s| !s.contains('$')));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_clis_failure_text_never_reaches_the_games_chat_a_fixed_message_there_the_redacted_excerpt_in_the_apps_log()
 {
    local(async {
        let dir = TempDir::new("clifail");
        let cli = Rc::new(Instant {
            kind: "codex",
            turns: RefCell::default(),
            fail: Some(CliError::new("Codex failed: INTERNAL-STDERR-DETAIL")),
        });
        let logs: Rc<RefCell<Vec<String>>> = Rc::default();
        let l2 = logs.clone();
        let (game, runner) = cli_runner(
            cli,
            &dir,
            Some(Rc::new(move |line: &str| {
                l2.borrow_mut().push(line.to_string())
            })),
        );
        runner.tick().await.unwrap();
        game.push("message", json!({"text": "hi"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        assert_eq!(game.said_texts(), [CHAT_FAILURE]);
        assert!(!game.logged().join("\n").contains("INTERNAL-STDERR-DETAIL"));
        assert!(logs.borrow().join("\n").contains("INTERNAL-STDERR-DETAIL"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_rate_limited_free_opencode_model_is_said_plainly_in_the_game_other_failures_with_a_fixed_message()
 {
    local(async {
        let dir = TempDir::new("clilimit");
        let error = CliError {
            message: "OpenCode failed: Free usage limit reached".into(),
            kind: FailureKind::FreeLimit,
            cli: Some(CliKind::OpenCode),
            ..Default::default()
        };
        let cli = Rc::new(Instant {
            kind: "opencode",
            turns: RefCell::default(),
            fail: Some(error),
        });
        let (game, runner) = cli_runner(cli, &dir, None);
        runner.tick().await.unwrap();
        game.push("message", json!({"text": "hi"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        let said = game.said_texts();
        assert_eq!(said.len(), 1);
        assert!(
            said[0].starts_with("OpenCode's free quota is used up")
                && said[0].contains("opencode login"),
            "{said:?}"
        );
    })
    .await;
}

#[test]
fn a_cli_profile_is_refused_when_its_version_is_too_old_or_the_machine_has_policy_files_unless_allowed()
 {
    let bin = bin();
    let path = path_of(&bin);
    let list = list_profiles(&only(), &Env::default());
    let one = list
        .iter()
        .find(|p| p.name() == "claude-code")
        .unwrap()
        .clone();
    write_program(&bin, "claude", "#!/bin/sh\necho \"1.0.3 (Claude Code)\"\n");
    assert!(
        create_backend_in(&one, None, &only(), Some(&path))
            .map(|_| ())
            .unwrap_err()
            .contains("older")
    );
    write_program(&bin, "claude", "#!/bin/sh\necho \"not a version\"\n");
    assert!(
        create_backend_in(&one, None, &only(), Some(&path))
            .map(|_| ())
            .unwrap_err()
            .contains("couldn't be read")
    );
    let problems = |v: Value| cli_problems(Some(&v), &[]);
    assert_eq!(
        problems(json!([{"name": "a", "backend": "codex", "allowManagedPolicy": true}])),
        Vec::<String>::new()
    );
    assert!(
        problems(json!([{"name": "a", "backend": "codex", "allowManagedPolicy": false}]))[0]
            .contains("allowManagedPolicy")
    );
}

#[test]
fn opencode_through_a_local_server_validated_profile_the_key_from_the_credential_store_only_for_the_same_address()
 {
    let bin = bin();
    let problems = |v: Value| cli_problems(Some(&v), &[]);
    assert_eq!(
        problems(
            json!([{"name": "oc", "backend": "opencode", "model": "local/qwen3:4b", "opencodeLocal": {"url": "http://127.0.0.1:8080/v1/"}}])
        ),
        Vec::<String>::new()
    );
    assert!(problems(json!([{"name": "oc", "backend": "opencode", "model": "anthropic/x", "opencodeLocal": {"url": "http://127.0.0.1:8080/v1"}}]))[0].contains("local/"));
    assert!(problems(json!([{"name": "oc", "backend": "opencode", "model": "local/x", "opencodeLocal": {"url": "http://u:p@h/v1"}}]))[0].contains("address"));
    assert!(problems(json!([{"name": "oc", "backend": "opencode", "model": "local/x", "opencodeLocal": {"url": "http://h/v1?key=1"}}]))[0].contains("address"));
    assert!(problems(json!([{"name": "oc", "backend": "codex", "model": "local/x", "opencodeLocal": {"url": "http://h/v1"}}]))[0].contains("OpenCode"));
    assert!(problems(json!([{"name": "oc", "backend": "opencode", "model": "local/bad id", "opencodeLocal": {"url": "http://h/v1"}}]))[0].contains("model"));
    let fx = Fx::new();
    fx.store.put(
        &credential_name(APP2, Slot::Local, "http://127.0.0.1:8080", Some("g0")),
        "SENTINEL-llama",
    );
    let mut config = only();
    config.provider = Some("local".into());
    config.local = Some(LocalModel {
        url: Some("http://127.0.0.1:8080".into()),
        model: Some("q".into()),
        context: Some(32768),
        think: Some(true),
        ..Default::default()
    });
    config.credentials = Some(
        [(
            Slot::Local,
            Binding {
                endpoint: "http://127.0.0.1:8080".into(),
                source: Source::Saved,
                id: Some("g0".into()),
                env_allowed: None,
            },
        )]
        .into_iter()
        .collect(),
    );
    config.cli_profiles = Some(
        serde_json::from_value(json!([
            {"name": "oc-llama", "backend": "opencode", "model": "local/q", "opencodeLocal": {"url": "http://127.0.0.1:8080/v1"}},
            {"name": "oc-other", "backend": "opencode", "model": "local/q", "opencodeLocal": {"url": "http://127.0.0.1:9999/v1"}},
            {"name": "oc-free", "backend": "opencode", "model": "opencode/big-pickle-free"}
        ]))
        .unwrap(),
    );
    let list = list_profiles(&config, &Env::default());
    let by = |name: &str| list.iter().find(|p| p.name() == name).unwrap().clone();
    let key = |name: &str| profile_key(&config, &by(name), &fx.opts()).unwrap();
    assert_eq!(key("oc-llama").as_deref(), Some("SENTINEL-llama"));
    // Another address never gets that key; a free model has none.
    assert_eq!(key("oc-other"), None);
    assert_eq!(key("oc-free"), None);
    let backend = create_backend_in(
        &by("oc-llama"),
        Some("SENTINEL-llama"),
        &config,
        Some(&path_of(&bin)),
    )
    .unwrap();
    let cli = backend.cli.unwrap();
    let local = cli
        .as_any()
        .downcast_ref::<CliDriver>()
        .unwrap()
        .options
        .local
        .clone()
        .unwrap();
    assert_eq!(
        (local.url.as_str(), local.key.as_deref()),
        ("http://127.0.0.1:8080/v1", Some("SENTINEL-llama"))
    );
}

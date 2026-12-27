//! Ports of app/test/cheats-effort.test.ts (cheats and effort on every kind of profile).
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::catalog::{Profile, create_backend, list_profiles};
use engineer_core::config::*;
use engineer_core::credentials::Env;
use engineer_core::openai::to_chat;
use serde_json::{Value, json};
use std::rc::Rc;

fn names(tools: &Value) -> Vec<String> {
    tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

fn base() -> Config {
    Config {
        api_key: "k".into(),
        model: "sonnet".into(),
        manner: engineer_core::config::Manner::new("medium", Some(2)),
        rcon: Some(RconSettings {
            host: "h".into(),
            port: 1,
            password: "p".into(),
        }),
        app_id: "a".into(),
        profile_cheats: Some([("claude-opus".to_string(), true)].into_iter().collect()),
        ..Default::default()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn claude_api_models_cheats_off_by_default_per_model_when_set_and_offered_only_while_the_map_allows_them()
 {
    let dir = TempDir::new("cheats");
    let config = base();
    let env = Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "k");
    let list = list_profiles(&config, &env);
    let find = |n: &str| list.iter().find(|p| p.name() == n).unwrap().clone();
    let (sonnet, opus) = (find("claude-sonnet"), find("claude-opus"));
    let sonnet_settings = create_backend(&sonnet, Some("k"), &config)
        .unwrap()
        .settings;
    let opus_settings = create_backend(&opus, Some("k"), &config).unwrap().settings;
    assert_eq!(sonnet_settings.cheats, None);
    assert_eq!(opus_settings.cheats, Some(true));
    let cat = catalog();
    let cheats: Vec<String> = names(&Value::Array(cat.cheats.clone()));
    let tools: Vec<String> = names(&Value::Array(cat.tools.clone()));
    let run = |settings: AgentConfig, map: bool| {
        let dir = dir.path().to_path_buf();
        async move {
            let api = FakeApi::new(vec![reply("end_turn", vec![text("ok")])]);
            let agent = Agent::new(
                api.clone(),
                settings,
                &dir,
                &format!("claude-{map}-{}", rand_id()),
                catalog(),
                None,
                None,
            )
            .unwrap();
            agent.set_map_cheats(map);
            agent
                .run(
                    "hi",
                    &TestHooks::new(),
                    &Signal::new(),
                    TurnRecord::default(),
                )
                .await
                .unwrap();
            api.request(0)
        }
    };
    let off = run(sonnet_settings, true).await;
    assert_eq!(names(&off["tools"]), tools);
    assert!(
        !off["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cheats are on")
    );
    let on = run(opus_settings.clone(), true).await;
    assert_eq!(names(&on["tools"]), [tools.clone(), cheats].concat());
    assert!(
        on["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cheats are on")
    );
    // The map's setting decides too.
    assert_eq!(names(&run(opus_settings, false).await["tools"]), tools);
}

fn rand_id() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

#[test]
fn a_local_or_openai_compatible_profiles_own_cheats_setting_still_decides_and_the_profile_setting_can_override()
 {
    let dir = TempDir::new("cheats-local");
    let local = LocalModel {
        url: Some("http://127.0.0.1:1".into()),
        model: Some("m".into()),
        context: Some(32768),
        think: Some(false),
        cheats: Some(true),
        ..Default::default()
    };
    let config = |cheats: Option<bool>| AgentConfig {
        provider: Some("local".into()),
        model: "sonnet".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        local: Some(local.clone()),
        cheats,
        ..Default::default()
    };
    let a = Agent::new(
        FakeApi::new(vec![]),
        config(None),
        dir.path(),
        "s1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    a.set_map_cheats(true);
    assert!(a.cheats());
    let b = Agent::new(
        FakeApi::new(vec![]),
        config(Some(false)),
        dir.path(),
        "s2",
        catalog(),
        None,
        None,
    )
    .unwrap();
    b.set_map_cheats(true);
    assert!(!b.cheats());
}

#[test]
fn openai_compatible_reasoning_effort_is_sent_only_when_set() {
    let request =
        json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}]});
    assert!(to_chat(&request, None).get("reasoning_effort").is_none());
    assert_eq!(to_chat(&request, Some("low"))["reasoning_effort"], "low");
    let config: Config = serde_json::from_value(json!({
        "provider": "openai",
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt", "context": 128000, "think": false, "effort": "high"},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "h", "port": 1, "password": "p"}, "appId": "a",
    }))
    .unwrap();
    let find = |c: &Config| -> Profile {
        list_profiles(c, &Env::default()).into_iter().find(|p| matches!(p, Profile::Stored { profile, .. } if profile.backend == Backend::Openai)).unwrap()
    };
    let profile = find(&config);
    let Profile::Stored {
        profile: stored, ..
    } = &profile
    else {
        unreachable!()
    };
    assert_eq!(stored.effort.as_deref(), Some("high"));
    let ready = create_backend(&profile, Some("k"), &config).unwrap();
    assert_eq!(
        ready.settings.openai.as_ref().unwrap().effort.as_deref(),
        Some("high")
    );
    let mut none = config.clone();
    none.openai.as_mut().unwrap().effort = None;
    let Profile::Stored {
        profile: stored, ..
    } = find(&none)
    else {
        unreachable!()
    };
    assert_eq!(stored.effort, None);
}

use engineer_core::runner::{Runner, RunnerOptions};

fn call_reply(id: &str, name: &str, input: Value) -> Value {
    reply(
        "tool_use",
        vec![json!({"type": "tool_use", "id": id, "name": name, "input": input})],
    )
}

#[tokio::test(flavor = "current_thread")]
async fn a_cheat_tool_is_refused_unless_its_allowed_and_the_latest_request_is_the_owners_runner_and_agent_checks_any_backend()
 {
    local(async {
        let dir = TempDir::new("cheat-call");
        let game = FakeGame::new();
        game.s.borrow_mut().cheats_allowed = true;
        let api = FakeApi::new(vec![
            call_reply(
                "t1",
                "cheat_items",
                json!({"item": "iron-plate", "count": 5}),
            ),
            reply("end_turn", vec![text("done")]),
            call_reply(
                "t2",
                "cheat_items",
                json!({"item": "iron-plate", "count": 5}),
            ),
            reply("end_turn", vec![text("done")]),
        ]);
        let config = AgentConfig {
            provider: Some("anthropic".into()),
            model: "sonnet".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            cheats: Some(true),
            ..Default::default()
        };
        let agent =
            Rc::new(Agent::new(api, config, dir.path(), "s", catalog(), None, None).unwrap());
        let runner = Runner::new(game.clone(), agent, RunnerOptions::default());
        runner.tick().await.unwrap();
        // The poll tells the mod this profile offers cheats.
        assert_eq!(game.s.borrow().cheats_sent.last(), Some(&true));
        let cheat_calls = |g: &FakeGame| {
            g.s.borrow()
                .calls
                .iter()
                .filter(|c| c.0 == "cheat_items")
                .count()
        };
        game.push("message", json!({"text": "give me iron"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        assert_eq!(cheat_calls(&game), 1);
        // Another player's request: refused by the runner.
        game.push("message", json!({"text": "give me iron", "from": "Bob"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        assert_eq!(cheat_calls(&game), 1);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_profile_with_cheats_off_tells_the_mod_so_the_polls_cheats_flag_follows_the_active_profile()
 {
    local(async {
        let dir = TempDir::new("cheat-off");
        let game = FakeGame::new();
        let config = AgentConfig {
            provider: Some("anthropic".into()),
            model: "sonnet".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            ..Default::default()
        };
        let agent = Rc::new(
            Agent::new(
                FakeApi::new(vec![]),
                config,
                dir.path(),
                "s",
                catalog(),
                None,
                None,
            )
            .unwrap(),
        );
        let runner = Runner::new(game.clone(), agent, RunnerOptions::default());
        runner.tick().await.unwrap();
        assert_eq!(game.s.borrow().cheats_sent.last(), Some(&false));
    })
    .await;
}

#[test]
fn cheats_and_effort_are_validated_on_every_stored_profile_kind() {
    let problems = |v: Value| cli_problems(Some(&v), &[]);
    assert_eq!(
        problems(json!([{"name": "a", "backend": "codex", "cheats": true, "effort": "high"}])),
        Vec::<String>::new()
    );
    assert!(
        problems(json!([{"name": "a", "backend": "codex", "cheats": "yes"}]))[0].contains("cheats")
    );
    assert!(
        problems(json!([{"name": "a", "backend": "codex", "effort": "max"}]))[0].contains("effort")
    );
    let base = json!({"name": "oa", "backend": "openai", "url": "https://api.openai.com/v1", "model": "m", "context": 8192, "think": false});
    let with = |extra: Value| {
        let mut v = base.clone();
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    assert_eq!(
        check_profile(&with(json!({"effort": "high"})))
            .unwrap()
            .effort
            .as_deref(),
        Some("high")
    );
    assert_eq!(
        check_profile(&with(json!({"effort": "extreme"})))
            .unwrap()
            .effort,
        None
    );
    // (Local servers only toggle reasoning: `think`.)
    assert_eq!(
        check_profile(&with(
            json!({"name": "lo", "backend": "local", "effort": "high"})
        ))
        .unwrap()
        .effort,
        None
    );
}

#[test]
fn coding_clis_effort_goes_to_the_flag_each_has_and_only_when_set() {
    use engineer_core::cli::backends::{RunSpec, launch};
    let spec = |kind, effort: Option<&str>, model: &str| RunSpec {
        kind,
        model: Some(model.into()),
        effort: effort.map(String::from),
        system: "S".into(),
        prompt: "P".into(),
        session: None,
        dir: "/tmp/r".into(),
        home: "/tmp/h".into(),
        opencode_db: None,
        local: None,
        url: "http://127.0.0.1:1/mcp".into(),
    };
    let after = |a: &[String], f: &str| a[a.iter().position(|x| x == f).unwrap() + 1].clone();
    let claude = launch(&spec(CliKind::ClaudeCode, Some("high"), "m")).args;
    assert_eq!(after(&claude, "--effort"), "high");
    assert!(
        !launch(&spec(CliKind::ClaudeCode, None, "m"))
            .args
            .contains(&"--effort".to_string())
    );
    let codex = launch(&spec(CliKind::Codex, Some("low"), "m")).args;
    assert!(codex.contains(&"model_reasoning_effort=\"low\"".to_string()));
    assert!(
        !launch(&spec(CliKind::Codex, None, "m"))
            .args
            .join(" ")
            .contains("model_reasoning_effort")
    );
    // OpenCode has no flag: its model reference takes a variant.
    let opencode = launch(&spec(
        CliKind::OpenCode,
        Some("medium"),
        "opencode/big-pickle",
    ))
    .args;
    assert_eq!(after(&opencode, "--model"), "opencode/big-pickle#medium");
    let plain = launch(&spec(CliKind::OpenCode, None, "opencode/big-pickle")).args;
    assert_eq!(after(&plain, "--model"), "opencode/big-pickle");
}

#[cfg(unix)]
#[test]
fn a_cli_profiles_effort_and_cheats_reach_its_driver_and_agent_settings() {
    use engineer_core::catalog::create_backend_in;
    use engineer_core::cli::driver::CliDriver;
    use std::os::unix::fs::PermissionsExt;
    let bin = TempDir::new("ceb");
    std::fs::write(bin.join("codex"), "#!/bin/sh\necho \"codex-cli 0.172.0\"\n").unwrap();
    std::fs::set_permissions(bin.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let config: Config = serde_json::from_value(json!({
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2, "rcon": {"host": "h", "port": 1, "password": "p"}, "appId": "a",
        "cliProfiles": [{"name": "codex", "backend": "codex", "cheats": true, "effort": "low"}], "activeProfile": "codex"
    }))
    .unwrap();
    let profile = list_profiles(&config, &Env::default())
        .into_iter()
        .find(|p| p.name() == "codex")
        .unwrap();
    let backend =
        create_backend_in(&profile, None, &config, Some(bin.path().to_str().unwrap())).unwrap();
    assert_eq!(backend.settings.cheats, Some(true));
    let cli = backend.cli.unwrap();
    assert_eq!(
        cli.as_any()
            .downcast_ref::<CliDriver>()
            .unwrap()
            .options
            .effort
            .as_deref(),
        Some("low")
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn a_coding_cli_the_cheat_tools_are_on_the_mcp_server_only_in_turns_where_theyre_allowed_and_the_lock_down_treats_them_as_game_tools()
 {
    use engineer_core::cli::backends::game_tool;
    use engineer_core::cli::driver::{CliDriver, CliOptions};
    use engineer_core::cli::events::{CliEvent, parse_line};
    local(async {
        let (dir, root) = (TempDir::new("cli-cheat"), TempDir::new("cli-cheat-root"));
        let report = root.join("r.json");
        let live: Rc<dyn CliHandle> = Rc::new(CliDriver::new(
            CliKind::ClaudeCode,
            CliOptions {
                command: Some(env!("CARGO_BIN_EXE_aie-fake-cli").into()),
                root: Some(root.path().into()),
                extra_env: [("FAKE_REPORT".to_string(), report.to_string_lossy().into_owned())].into(),
                ..Default::default()
            },
        ));
        let config = |cheats| AgentConfig { provider: Some("cli".into()), model: "sonnet".into(), manner: engineer_core::config::Manner::new("medium", None), cheats: Some(cheats), ..Default::default() };
        let cat = catalog();
        let tool_names: Vec<String> = cat.tools.iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        let cheat_names: Vec<String> = cat.cheats.iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        let tools_file = format!("{}.tools", report.display());
        let agent = Agent::new(FakeApi::new(vec![]), config(true), dir.path(), "cli-cheat", catalog(), None, Some(live.clone())).unwrap();
        let hooks = TestHooks::new();
        agent.set_map_cheats(false);
        agent.run("[Your owner says] one", &hooks, &Signal::new(), TurnRecord::default()).await.unwrap();
        let listed: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&tools_file).unwrap()).unwrap();
        assert_eq!(listed, tool_names);
        assert!(!std::fs::read_to_string(&report).unwrap().contains("Cheats are on"));
        // Next turn the map allows them: the list the CLI sees changes, and it isn't an alarm (they're game tools).
        agent.set_map_cheats(true);
        std::fs::remove_file(&tools_file).unwrap();
        agent.run("[Your owner says] two", &hooks, &Signal::new(), TurnRecord::default()).await.unwrap();
        let listed: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&tools_file).unwrap()).unwrap();
        assert_eq!(listed, [tool_names.clone(), cheat_names].concat());
        assert!(std::fs::read_to_string(&report).unwrap().contains("Cheats are on"));
        // A cheat call made while they're off is refused even if the CLI knew the name.
        let off = Agent::new(FakeApi::new(vec![]), config(false), dir.path(), "cli-nocheat", catalog(), None, Some(live)).unwrap();
        off.set_map_cheats(true);
        assert!(!off.cheats());
        assert_eq!(game_tool(CliKind::ClaudeCode, "mcp__factorio__run_lua", None).as_deref(), Some("run_lua"));
        assert_eq!(game_tool(CliKind::OpenCode, "factorio_cheat_items", None).as_deref(), Some("cheat_items"));
        let init = parse_line(CliKind::ClaudeCode, &json!({"type": "system", "subtype": "init", "session_id": "s", "tools": ["mcp__factorio__observe", "mcp__factorio__run_lua"], "mcp_servers": [{"name": "factorio"}]}).to_string());
        assert!(!init.iter().any(|e| matches!(e, CliEvent::Violation(_))));
    })
    .await;
}

#[test]
fn an_older_file_keeps_each_models_effort_and_the_file_stays_one_0_2_79_can_load() {
    let fx = common::Fx::new();
    fx.write(&json!({
        "model": "sonnet", "effort": "high", "humor": 2, "appId": "a",
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "x"},
        "cliProfiles": [
            {"name": "codex", "backend": "codex"},
            {"name": "claude-code", "backend": "claude-code", "effort": "low"},
            {"name": "opencode", "backend": "opencode", "model": "opencode/big-pickle"},
        ],
        "activeProfile": "codex",
    }));
    // (A detected model an engineer plays with, never saved.)
    let conversations = fx.dir.join("conversations");
    std::fs::create_dir_all(&conversations).unwrap();
    std::fs::write(conversations.join("g-1.model"), "codex-gpt-6-luna\n").unwrap();
    let load = || load_config(&fx.opts()).unwrap().unwrap();
    let level = |c: &Config, name: &str| {
        let p = c.cli_profiles.iter().flatten().find(|p| p.name == name);
        p.unwrap().level().map(String::from)
    };
    let mut c = load();
    assert_eq!(level(&c, "codex").as_deref(), Some("high"));
    assert_eq!(level(&c, "claude-code").as_deref(), Some("low"));
    assert_eq!(level(&c, "opencode"), None);
    let kept = c.profile_effort.as_ref().unwrap();
    assert_eq!(kept["claude-sonnet"], "high");
    assert_eq!(kept["codex-gpt-6-luna"], "high");

    // A level 0.2.79 doesn't know goes where it doesn't look; the general one stays for it.
    c.cli_profiles.as_mut().unwrap()[0].set_level(Some("xhigh"));
    c.cli_profiles.as_mut().unwrap()[1].set_level(None);
    let save = |c: &mut Config| {
        let options = SaveOptions {
            config: fx.opts(),
            ..Default::default()
        };
        save_config(c, &options).unwrap();
    };
    save(&mut c);
    let disk = fx.disk_json();
    assert_eq!(disk["effort"], "high");
    assert_eq!(disk["effortPerModel"], true);
    assert_eq!(disk["cliProfiles"][0]["modelEffort"], "xhigh");
    assert!(disk["cliProfiles"][0].get("effort").is_none(), "{disk}");
    // Carried once: a model set to its default stays there.
    let c = load();
    assert_eq!(level(&c, "codex").as_deref(), Some("xhigh"));
    assert_eq!(level(&c, "claude-code"), None);

    // 0.2.79 sets its own `effort` beside the key it doesn't know: that one is the newer choice.
    let mut disk = fx.disk_json();
    disk["cliProfiles"][0]["effort"] = json!("low");
    fx.write(&disk);
    assert_eq!(level(&load(), "codex").as_deref(), Some("low"));
}

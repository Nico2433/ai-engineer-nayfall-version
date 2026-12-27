//! A CLI's turns through the agent.
use super::*;

// --- through the agent ----------------------------------------------------------------------------------------------

pub(super) fn cli_config() -> AgentConfig {
    AgentConfig {
        provider: Some("cli".into()),
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    }
}

pub(super) fn cli_agent(dir: &Path, root: &Path, env: &[(&str, &str)], session: &str) -> Agent {
    let handle: Rc<dyn CliHandle> = Rc::new(driver(root, env, |_| {}));
    Agent::new(
        FakeApi::new(vec![]),
        cli_config(),
        dir,
        session,
        catalog(),
        None,
        Some(handle),
    )
    .unwrap()
}

pub(super) fn no_signal() -> Signal {
    Signal::new()
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_a_cli_turns_tool_call_goes_through_the_game_hook_the_session_is_kept_per_conversation_and_resumed_after_a_restart()
 {
    local(async {
        let (dir, root) = (TempDir::new("agent"), TempDir::new("agent-root"));
        let r = root.join("r.json");
        let env = [("FAKE_REPORT", r.to_str().unwrap())];
        let hooks = TestHooks::new();
        let agent = cli_agent(dir.path(), root.path(), &env, "s");
        agent
            .run(
                "[Your owner says] hello",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] hello".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(hooks.tool_names(), ["observe"]);
        assert_eq!(
            hooks.said.borrow().last().unwrap(),
            &("Done: [Your owner says] hello".to_string(), false)
        );
        let first = report(&r);
        assert!(
            first["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
        // The conversation file keeps the input and the final words, and the CLI's session id.
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        assert_eq!(saved["format"], "plain");
        let roles: Vec<&str> = saved["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "assistant"]);
        assert_eq!(
            saved["cliSessions"],
            json!({"claude-code": first["session"]})
        );
        // A restarted app resumes that session instead of starting a new one, and sends no summary.
        let again = cli_agent(dir.path(), root.path(), &env, "s");
        again
            .run(
                "[Your owner says] again",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        let second = report(&r);
        let args: Vec<String> = second["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(after(&args, "--resume"), first["session"].as_str().unwrap());
        assert_eq!(second["prompt"], "[Your owner says] again");
        // A new conversation (the owner cleared the chat) starts a new session.
        again.reset().unwrap();
        let cleared: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        assert!(cleared.get("cliSessions").is_none());
        again
            .run(
                "[Your owner says] fresh",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(
            report(&r)["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_a_cli_starting_its_first_session_after_a_switch_is_told_the_earlier_conversation_as_a_summary()
 {
    local(async {
        let (dir, root) = (TempDir::new("switch"), TempDir::new("switch-root"));
        let r = root.join("r.json");
        // Earlier turns written by another backend: a request and a reply.
        let api = FakeApi::new(vec![reply("end_turn", vec![text("Furnace placed.")])]);
        let local_cfg = AgentConfig {
            model: "opus".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            ..Default::default()
        };
        let agent = Agent::new(
            api.clone(),
            local_cfg,
            dir.path(),
            "s",
            catalog(),
            None,
            None,
        )
        .unwrap();
        let hooks = TestHooks::new();
        agent
            .run(
                "[Your owner says] build a furnace",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] build a furnace".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let live: Rc<dyn CliHandle> = Rc::new(driver(
            root.path(),
            &[("FAKE_REPORT", r.to_str().unwrap())],
            |_| {},
        ));
        agent.switch_backend(api, cli_config(), Some(live)).unwrap();
        agent
            .run(
                "[Your owner says] what next?",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] what next?".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let seen = report(&r);
        let prompt = seen["prompt"].as_str().unwrap();
        assert!(prompt.contains("[Prior conversation]"), "{prompt}");
        assert!(prompt.contains("build a furnace"));
        assert!(prompt.contains("Furnace placed."));
        assert!(prompt.ends_with("[Your owner says] what next?"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_tools_are_checked_like_a_models_calls_bad_input_refused_one_job_per_turn_cheats_never_offered()
 {
    local(async {
        let (dir, root) = (TempDir::new("jobs"), TempDir::new("jobs-root"));
        let r = root.join("r.json");
        let agent = cli_agent(
            dir.path(),
            root.path(),
            &[
                ("FAKE_MODE", "two-jobs"),
                ("FAKE_REPORT", r.to_str().unwrap()),
            ],
            "s",
        );
        let hooks = TestHooks::new();
        agent
            .run(
                "[Your owner says] go",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        // Only the first walk_to reached the game; the second was refused.
        assert_eq!(hooks.tool_names(), ["walk_to"]);
        let results: Vec<Value> = std::fs::read_to_string(format!("{}.results", r.display()))
            .unwrap()
            .trim()
            .split('\n')
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(
            results[0]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Job started")
        );
        assert_eq!(results[1]["isError"], true);
        assert!(
            results[1]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("only one runs at a time")
        );
        // The tool list is the catalog without cheats.
        let listed: Vec<String> = serde_json::from_str(
            &std::fs::read_to_string(format!("{}.tools", r.display())).unwrap(),
        )
        .unwrap();
        assert_eq!(listed, names(&catalog().tools));
        assert!(!agent.cheats());
        assert!(!agent.paid());
        assert!(agent.metered());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_messages_that_arrive_during_a_cli_turn_ride_along_with_the_next_tool_result() {
    local(async {
        let (dir, root) = (TempDir::new("ride"), TempDir::new("ride-root"));
        let r = root.join("r.json");
        let agent = cli_agent(
            dir.path(),
            root.path(),
            &[("FAKE_REPORT", r.to_str().unwrap())],
            "s",
        );
        let hooks = TestHooks::new();
        hooks
            .inbox
            .borrow_mut()
            .push("[Your owner says] and stop at the lake".into());
        agent
            .run(
                "[Your owner says] go",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(
            std::fs::read_to_string(format!("{}.results", r.display()))
                .unwrap()
                .contains(
                    "[New message: the current request] [Your owner says] and stop at the lake"
                )
        );
    })
    .await;
}

// --- homes kept between turns, fail-closed checks -------------------------------------------------------------------

#[tokio::test(flavor = "current_thread")]
async fn a_conversations_private_home_is_kept_between_turns_so_the_clis_own_session_really_resumes_and_is_deleted_with_the_conversation()
 {
    local(async {
        let root = TempDir::new("keep");
        let r = root.join("r.json");
        let live = driver(root.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {});
        let (game, signal) = (Game::new(), Signal::new());
        let home = root.join("conv/keep-1/claude-code/home");
        // What a run leaves in its temporary folder goes when it ends.
        std::fs::create_dir_all(home.join(".tmp/unpacked")).unwrap();
        std::fs::write(home.join(".tmp/unpacked/lib.so"), "22 MB").unwrap();
        let first = live
            .run(CliRun {
                conversation: "keep-1".into(),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        assert!(!home.join(".tmp/unpacked").exists());
        let session = first.session.clone().unwrap();
        assert!(home.join(".claude/sessions").join(&session).exists());
        let second = live
            .run(CliRun {
                conversation: "keep-1".into(),
                session: Some(session.clone()),
                prompt: "again".into(),
                fresh_prompt: Some("SUMMARY again".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        assert_eq!(live.restarts.get(), 0);
        let seen = report(&r);
        assert!(
            seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--resume")
        );
        assert_eq!(seen["prompt"], "again");
        assert_eq!(second.session, first.session);
        // Another conversation has a home of its own: its session isn't there.
        let lost = live
            .run(CliRun {
                conversation: "keep-2".into(),
                session: Some(session.clone()),
                prompt: "x".into(),
                fresh_prompt: Some("SUMMARY x".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        assert_eq!(live.restarts.get(), 1);
        assert_ne!(lost.session, first.session);
        forget_conversation("keep-1", root.path());
        assert!(!root.join("conv/keep-1").exists());
        assert!(root.join("conv/keep-2").exists());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_clearing_the_chat_deletes_the_clis_homes() {
    local(async {
        let (dir, root) = (TempDir::new("clear"), TempDir::new("clear-root"));
        let agent = cli_agent(dir.path(), root.path(), &[], "clear-me");
        agent
            .run(
                "[Your owner says] hi",
                &TestHooks::new(),
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(root.join("conv/clear-me/claude-code/home").exists());
        agent.reset().unwrap();
        assert!(!root.join("conv/clear-me").exists());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_is_refused_take_all_unless_the_owner_asked_for_everything_at_the_start_or_meanwhile()
{
    local(async {
        let all = "[Your owner says] take everything from that chest";
        // (What starts the turn, what arrives during it, whether the take reaches the game.)
        for (n, (start, meanwhile, allowed)) in [
            ("[Your owner says] take the iron plates", None, false),
            (all, None, true),
            ("[Your owner says] take the iron plates", Some(all), true),
        ]
        .into_iter()
        .enumerate()
        {
            let (dir, root) = (TempDir::new("takeall"), TempDir::new("takeall-root"));
            let r = root.join("r.json");
            let env = [
                ("FAKE_MODE", "take-all"),
                ("FAKE_REPORT", r.to_str().unwrap()),
            ];
            // (The fixture's `take` predates `all`; the mod's declares it.)
            let mut tools = catalog();
            let take = tools
                .tools
                .iter_mut()
                .find(|t| t["name"] == "take")
                .unwrap();
            take["input_schema"]["properties"]["all"] = json!({"type": "boolean"});
            let handle: Rc<dyn CliHandle> = Rc::new(driver(root.path(), &env, |_| {}));
            let agent = Agent::new(
                FakeApi::new(vec![]),
                cli_config(),
                dir.path(),
                "s",
                tools,
                None,
                Some(handle),
            )
            .unwrap();
            let hooks = TestHooks::new();
            hooks.inbox.borrow_mut().extend(meanwhile.map(String::from));
            agent
                .run(start, &hooks, &no_signal(), TurnRecord::default())
                .await
                .unwrap();
            let results = std::fs::read_to_string(format!("{}.results", r.display())).unwrap();
            assert_eq!(
                hooks.tool_names().contains(&"take".to_string()),
                allowed,
                "case {n}: {results}"
            );
            assert_eq!(
                results.contains("ask you to take everything"),
                !allowed,
                "case {n}: {results}"
            );
        }
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_coding_cli_reasons_at_its_profiles_own_effort_and_the_general_one_is_not_sent() {
    local(async {
        let (dir, root) = (TempDir::new("effort"), TempDir::new("effort-root"));
        let r = root.join("r.json");
        let env = [("FAKE_REPORT", r.to_str().unwrap())];
        let general = cli_agent(dir.path(), root.path(), &env, "general");
        let own: Rc<dyn CliHandle> =
            Rc::new(driver(root.path(), &env, |o| o.effort = Some("low".into())));
        let own = Agent::new(
            FakeApi::new(vec![]),
            cli_config(),
            dir.path(),
            "own",
            catalog(),
            None,
            Some(own),
        )
        .unwrap();
        for (agent, saved, used) in [(&general, "high", None), (&own, "high", Some("low"))] {
            agent.take_manner(&engineer_core::config::Manner::new(saved, None));
            let hooks = TestHooks::new();
            agent
                .run("hello", &hooks, &no_signal(), TurnRecord::default())
                .await
                .unwrap();
            let args = report(&r)["args"].to_string();
            match used {
                Some(used) => assert!(args.contains(&format!(r#""--effort","{used}""#)), "{args}"),
                None => assert!(!args.contains(r#""--effort""#), "{args}"),
            }
        }
    })
    .await;
}

//! The driver against a fake CLI.
use super::*;

// --- the driver, against a fake CLI ---------------------------------------------------------------------------------

#[tokio::test(flavor = "current_thread")]
async fn a_run_the_tool_call_reaches_the_game_words_become_progress_then_the_reply_nothing_is_left_behind()
 {
    local(async {
        let dir = TempDir::new("run");
        let r = dir.join("report.json");
        let calls = Rc::new(RefCell::new(vec![]));
        let c2 = calls.clone();
        let game = Game::with(move |n, a| {
            c2.borrow_mut().push((n.to_string(), a.clone()));
            McpResult::ok(json!({"position": {"x": 1, "y": 2}, "note": "FAKE-OBSERVE"}).to_string())
        });
        let outcome = driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        assert_eq!(*calls.borrow(), vec![("observe".to_string(), json!({}))]);
        assert_eq!(
            *game.said.borrow(),
            vec![
                ("Let me look around.".to_string(), true),
                ("Done: [Your owner says] hello".to_string(), false)
            ]
        );
        assert_eq!(outcome.texts.len(), 2);
        assert_eq!(outcome.calls, 1);
        assert_eq!(game.started.borrow().len(), 1);
        assert!(outcome.session.is_some());
        let seen = report(&r);
        // The tool list the CLI got is the game's tools and nothing else; the result came back to it.
        let listed: Vec<String> = serde_json::from_str(
            &std::fs::read_to_string(format!("{}.tools", r.display())).unwrap(),
        )
        .unwrap();
        assert_eq!(listed, names(&tool_list()));
        assert!(
            std::fs::read_to_string(format!("{}.results", r.display()))
                .unwrap()
                .contains("FAKE-OBSERVE")
        );
        // Its config names one server; the token traveled in the environment.
        assert_eq!(
            seen["config"]["mcpServers"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            vec!["factorio"]
        );
        let env: Vec<&str> = seen["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(env.contains(&TOKEN_ENV));
        assert!(!env.iter().any(|k| k.starts_with("AI_ENGINEER_")));
        // It ran in the conversation's own folder under the app's data folder (kept for its next turn); the run's per-run
        // files are gone.
        let cwd = PathBuf::from(seen["cwd"].as_str().unwrap());
        assert_eq!(
            cwd.canonicalize().unwrap(),
            dir.path()
                .join("conv/chat-1/claude-code/work")
                .canonicalize()
                .unwrap()
        );
        let mcp_config = PathBuf::from(after(
            &seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect::<Vec<_>>(),
            "--mcp-config",
        ));
        assert!(!mcp_config.starts_with(dir.path()));
        assert!(!mcp_config.exists());
    })
    .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn a_run_the_run_directory_is_0700_and_holds_only_the_clis_own_per_run_files_the_conversations_folders_are_0700()
 {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        let dir = TempDir::new("perm");
        let r = dir.join("r.json");
        let seen: Rc<RefCell<Option<(u32, Vec<String>)>>> = Rc::default();
        let (s2, r2) = (seen.clone(), r.clone());
        let game = Game::with(move |_, _| {
            let v = report(&r2);
            let args: Vec<String> = v["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
                .collect();
            let run_dir = PathBuf::from(after(&args, "--mcp-config"))
                .parent()
                .unwrap()
                .to_path_buf();
            let mode = std::fs::metadata(&run_dir).unwrap().permissions().mode() & 0o777;
            let mut entries: Vec<String> = std::fs::read_dir(&run_dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            // The conversation's folders are private too, and the CLI's working folder starts empty.
            let cwd = PathBuf::from(v["cwd"].as_str().unwrap());
            assert_eq!(
                std::fs::metadata(&cwd).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(cwd.join("..").join("home"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(std::fs::read_dir(&cwd).unwrap().count(), 0);
            *s2.borrow_mut() = Some((mode, entries));
            McpResult::ok("{}")
        });
        driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        let (mode, entries) = seen.borrow().clone().unwrap();
        assert_eq!(mode, 0o700);
        assert_eq!(entries, [".owner", "mcp.json"]);
    })
    .await;
}

#[cfg(unix)]
pub(super) fn pids(file: &Path) -> Option<(u32, u32, String)> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut parts = text.trim().split(' ');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.to_string(),
    ))
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn stop_kills_the_cli_and_the_helper_it_started_and_a_revoked_lease_serves_nothing() {
    local(async {
        let dir = TempDir::new("stop");
        let file = dir.join("pids");
        std::fs::write(&file, "").unwrap();
        let signal = Signal::new();
        let game = Game::new();
        let d = driver(
            dir.path(),
            &[("FAKE_MODE", "hang"), ("FAKE_PIDS", file.to_str().unwrap())],
            |_| {},
        );
        let run = tokio::task::spawn_local({
            let signal = signal.clone();
            let game = Rc::new(game);
            async move {
                let d = d;
                let g = game.clone();
                d.run(run_of(&g, &signal)).await
            }
        });
        assert!(until(|| pids(&file).is_some(), 8000).await);
        let (cli, helper, _) = pids(&file).unwrap();
        assert!(alive(cli) && alive(helper));
        signal.abort();
        let outcome = run.await.unwrap().unwrap();
        assert!(outcome.texts.is_empty());
        assert!(until(|| !alive(cli) && !alive(helper), 8000).await);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_uses_a_tool_of_its_own_is_stopped_and_the_run_fails() {
    local(async {
        let dir = TempDir::new("shell");
        let e = driver(dir.path(), &[("FAKE_MODE", "shell")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("Bash"), "{e}");
        assert!(e.message.contains("stopped"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_whose_own_account_of_its_tools_has_anything_but_the_games_is_an_alarm_stopped_the_run_fails()
 {
    local(async {
        let dir = TempDir::new("strange");
        let e = driver(dir.path(), &[("FAKE_MODE", "strange-tools")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("offers tools of its own"), "{e}");
        assert!(e.message.contains("Bash"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_fails_says_why_with_a_pointer_to_its_login_when_thats_the_problem() {
    local(async {
        let dir = TempDir::new("crash");
        let e = driver(dir.path(), &[("FAKE_MODE", "crash")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("Not logged in"), "{e}");
        assert!(e.message.contains("claude"));
        let missing = CliDriver::new(
            CliKind::Codex,
            CliOptions {
                command: Some("/nonexistent/codex".into()),
                root: Some(dir.path().into()),
                ..Default::default()
            },
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(missing.message.contains("isn't installed"), "{missing}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_that_takes_too_long_is_stopped() {
    local(async {
        let dir = TempDir::new("slow");
        let e = driver(dir.path(), &[("FAKE_MODE", "silent")], |o| {
            o.turn = Some(Duration::from_millis(400))
        })
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(e.message.contains("longer than"), "{e}");
    })
    .await;
}

pub(super) fn quick(o: &mut CliOptions) {
    o.silence = Some(Duration::from_millis(900));
    o.notice = Some(Duration::from_millis(250));
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_shows_nothing_is_said_to_wait_in_the_log_then_stopped_long_before_the_turn_is_up()
 {
    local(async {
        let dir = TempDir::new("silence");
        let game = Game::new();
        let started = std::time::Instant::now();
        let e = driver(dir.path(), &[("FAKE_MODE", "silent")], quick)
            .run(CliRun {
                // (A session it could resume: a silence is no reason to start over, so it runs once.)
                session: None,
                ..run_of(&game, &Signal::new())
            })
            .await
            .unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
        assert!(
            e.message.contains("showed nothing for") && e.message.contains("was stopped"),
            "{e}"
        );
        assert!(!e.fresh, "no start over");
        // One clear sentence for the game; the detail stays in the log.
        assert!(
            e.chat
                .as_deref()
                .is_some_and(|c| c.contains("stopped answering"))
        );
        // The log says it waits (about once per notice, not on every look), and what the model's waiting cost is told once.
        let logs = game.logs.borrow().clone();
        assert!((1..=3).contains(&logs.len()), "{logs:?}");
        assert!(
            logs[0].contains("has shown nothing for") && logs[0].contains("waiting for the model")
        );
        let waited = game.waited.borrow().clone();
        assert_eq!(waited.len(), 1, "{waited:?} {logs:?}");
        assert!(waited[0] >= 0.8, "{waited:?}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_slow_start_that_answers_in_time_is_a_normal_run_and_a_slow_game_tool_call_isnt_silence()
{
    local(async {
        let dir = TempDir::new("late");
        // Nothing for 600 ms, then a run: under the limit.
        let game = Game::new();
        let outcome = driver(
            dir.path(),
            &[("FAKE_MODE", "late"), ("FAKE_DELAY_MS", "600")],
            quick,
        )
        .run(run_of(&game, &Signal::new()))
        .await
        .unwrap();
        assert_eq!(outcome.calls, 1);
        assert!(game.waited.borrow().is_empty() && game.started.borrow().len() == 1);
        // A game tool call longer than the whole limit isn't silence: the clock runs only between calls.
        let slow = Game::new();
        slow.delay.set(Duration::from_millis(2500));
        let outcome = driver(dir.path(), &[], quick)
            .run(run_of(&slow, &Signal::new()))
            .await
            .unwrap();
        assert_eq!(outcome.calls, 1);
        assert!(slow.logs.borrow().is_empty(), "{:?}", slow.logs.borrow());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_whose_provider_keeps_failing_says_why_in_the_log_and_is_still_stopped_by_the_silence()
 {
    local(async {
        let dir = TempDir::new("retrying");
        let game = Game::new();
        let e = driver(dir.path(), &[("FAKE_MODE", "retrying")], quick)
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap_err();
        assert!(
            e.message
                .contains("It was retrying: overloaded (529), attempt"),
            "{e}"
        );
        let logs = game.logs.borrow().clone();
        assert!(
            logs.iter()
                .any(|l| l.contains("it is retrying, overloaded (529)")),
            "{logs:?}"
        );
    })
    .await;
}

#[test]
fn the_retries_of_opencode_and_claude_code_are_read_as_their_reason_not_as_output() {
    // As OpenCode 2.6.4 printed them against a stand-in answering 429 (and 503 without retryAfterMs).
    let line = r#"{"type":"retry","timestamp":1797713238068,"sessionID":"ses_x","messageID":"msg_x","attempt":3,"nextRetryAt":1797713241801,"error":{"type":"provider.rate-limit","message":"stub says 429","status":429,"response":{"body":"{}"},"retryAfterMs":3000}}"#;
    assert_eq!(
        parse_line(CliKind::OpenCode, line),
        vec![
            CliEvent::Session("ses_x".into()),
            CliEvent::Retry(
                "provider.rate-limit (429): stub says 429, attempt 3, next try in 4s".into()
            )
        ]
    );
    let claude = r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":2000,"error_status":null,"error":"overloaded","session_id":"x"}"#;
    assert_eq!(
        parse_line(CliKind::ClaudeCode, claude),
        vec![CliEvent::Retry("overloaded, attempt 2 of 10".into())]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_stopped_for_silence_counts_its_wait_as_waiting_for_the_model_through_the_agent() {
    local(async {
        let (dir, root) = (
            TempDir::new("agent-silent"),
            TempDir::new("agent-silent-root"),
        );
        let handle: Rc<dyn CliHandle> =
            Rc::new(driver(root.path(), &[("FAKE_MODE", "silent")], quick));
        let agent = Agent::new(
            FakeApi::new(vec![]),
            cli_config(),
            dir.path(),
            "s",
            catalog(),
            None,
            Some(handle),
        )
        .unwrap();
        let hooks = TestHooks::new();
        let result = agent
            .run(
                "[Your owner says] hello",
                &hooks,
                &Signal::new(),
                TurnRecord::default(),
            )
            .await;
        assert!(matches!(result, Err(AgentError::Cli(_))));
        let waits = hooks.waits.borrow().clone();
        assert_eq!(waits.len(), 1);
        assert!(waits[0] >= 0.8, "{waits:?}");
        assert!(
            hooks
                .logs
                .borrow()
                .iter()
                .any(|l| l.contains("has shown nothing"))
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_older_save_drops_a_clis_session_and_its_next_turn_gets_the_paragraph_and_the_summary() {
    local(async {
        let (dir, root) = (TempDir::new("older"), TempDir::new("older-root"));
        let r = root.join("r.json");
        let env = [("FAKE_REPORT", r.to_str().unwrap())];
        let hooks = TestHooks::new();
        let agent = cli_agent(dir.path(), root.path(), &env, "s");
        for n in 1..=2 {
            let ask = format!("[Your owner says] ASK-{n}");
            agent
                .run(
                    &ask,
                    &hooks,
                    &no_signal(),
                    TurnRecord {
                        spoken: vec![ask.clone()],
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        let first = report(&r);
        assert!(agent.cli_session("claude-code").is_some());
        // The game's save holds the stamp of the first turn only: the line of turns goes back to it.
        let line = agent.turn_stamp().unwrap();
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        let first_stamp = saved["turns"][0][1].as_i64().unwrap();
        assert!(agent.turn_answered(Some(line), Some(first_stamp)).is_some());
        assert!(agent.cli_session("claude-code").is_none());
        agent
            .run(
                "[Your owner says] ASK-3",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        let next = report(&r);
        let args = next["args"].as_array().unwrap();
        assert!(!args.iter().any(|a| a == "--resume"), "{args:?}");
        let prompt = next["prompt"].as_str().unwrap();
        assert!(
            prompt.contains("[Older save]") && prompt.contains("ASK-3"),
            "{prompt}"
        );
        // What the CLI is told came before is what happened: the first turn is in the summary, the second isn't.
        assert!(
            prompt.contains("ASK-1") && !prompt.contains("ASK-2"),
            "{prompt}"
        );
        let _ = first;
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_resume_the_cli_cant_find_starts_over_once_with_the_summary() {
    local(async {
        let dir = TempDir::new("resume");
        let r = dir.join("r.json");
        let game = Game::new();
        let signal = Signal::new();
        let d = driver(
            dir.path(),
            &[
                ("FAKE_MODE", "resume-missing"),
                ("FAKE_REPORT", r.to_str().unwrap()),
            ],
            |_| {},
        );
        let outcome = d
            .run(CliRun {
                session: Some("gone".into()),
                prompt: "NEW".into(),
                fresh_prompt: Some("SUMMARY\nNEW".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        let seen = report(&r);
        assert!(
            seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
        assert_eq!(seen["prompt"], "SUMMARY\nNEW");
        assert_eq!(outcome.session.as_deref(), seen["session"].as_str());
        assert_eq!(d.restarts.get(), 1);
    })
    .await;
}

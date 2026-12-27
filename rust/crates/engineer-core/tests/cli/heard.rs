//! What a coding CLI's session hasn't heard of the conversation is said at the start of its next turn: other models play the
//! same engineer between its turns, turns are cut off and asked again, and an earlier version kept no mark of it.
use super::*;

/// The fake CLI under another CLI's name, so that one conversation has two of them.
struct Named(&'static str, CliDriver);

#[async_trait(?Send)]
impl CliHandle for Named {
    fn kind(&self) -> &str {
        self.0
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        self.1.run(run).await
    }
    fn forget(&self, conversation: &str) {
        self.1.forget(conversation)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// One conversation and the CLIs that take turns in it: each writes what it was sent to a file of its own.
struct Table {
    dir: TempDir,
    root: TempDir,
    agent: Agent,
    hooks: TestHooks,
}

impl Table {
    fn new(name: &str) -> Table {
        let (dir, root) = (TempDir::new(name), TempDir::new(&format!("{name}-root")));
        let agent = cli_agent(dir.path(), root.path(), &[], "s");
        Table {
            dir,
            root,
            agent,
            hooks: TestHooks::new(),
        }
    }
    fn report_of(&self, kind: &str) -> PathBuf {
        self.root.join(&format!("{kind}.json"))
    }
    /// `kind` plays from now on (`env`: how the fake behaves).
    fn hand_to(&self, kind: &'static str, env: &[(&str, &str)]) {
        let report = self.report_of(kind);
        let mut all = vec![("FAKE_REPORT", report.to_str().unwrap())];
        all.extend_from_slice(env);
        let handle: Rc<dyn CliHandle> =
            Rc::new(Named(kind, driver(self.root.path(), &all, |_| {})));
        self.agent
            .switch_backend(FakeApi::new(vec![]), cli_config(), Some(handle))
            .unwrap();
    }
    /// A turn the owner's words start.
    async fn asked(&self, words: &str) {
        let said = format!("[Your owner says] {words}");
        let record = TurnRecord {
            spoken: vec![said.clone()],
            ..Default::default()
        };
        self.agent
            .run(&said, &self.hooks, &no_signal(), record)
            .await
            .unwrap();
    }
    /// A turn a finished job starts.
    async fn woken(&self, job: &str) {
        let record = TurnRecord {
            done: vec![format!("job_done: {job}")],
            ..Default::default()
        };
        let input = format!("[Game events]\njob_done: {job} -> {{}}");
        self.agent
            .run(&input, &self.hooks, &no_signal(), record)
            .await
            .unwrap();
    }
    fn prompt(&self, kind: &str) -> String {
        report(&self.report_of(kind))["prompt"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn resumed(&self, kind: &str) -> bool {
        report(&self.report_of(kind))["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a == "--resume")
    }
}

// The owner's day: Codex, a Stop, Claude Code for half an hour, sent to scout, back to Codex.
#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_comes_back_hears_what_the_others_did_and_what_the_owner_asked_of_them() {
    local(async {
        let t = Table::new("day");
        t.hand_to("codex", &[("FAKE_MODE", "two-jobs")]);
        t.asked("finish the ghosts").await;
        t.agent.stopped();
        t.hand_to("claude-code", &[]);
        t.asked("check for nests there").await;
        t.asked("place a mining outpost").await;
        // (Its own turns in a row: it has heard everything, and only the new input is sent.)
        assert!(t.resumed("claude-code"));
        assert_eq!(
            t.prompt("claude-code"),
            "[Your owner says] place a mining outpost"
        );
        t.asked("scout there").await;
        t.hand_to("codex", &[]);
        t.woken("walk_to").await;
        let heard = t.prompt("codex");
        assert!(t.resumed("codex"), "its own session goes on: {heard}");
        for part in [
            "[Prior conversation]",
            "Other AI models may have played you since your last turn",
            "Your owner: check for nests there",
            "Your owner: place a mining outpost",
            "Your owner: scout there",
            // (What Claude said: the fake answers with its prompt's last line.)
            "Done: [Your owner says] scout there",
            "Your owner pressed Stop",
        ] {
            assert!(heard.contains(part), "{part}: {heard}");
        }
        // (What it heard itself isn't told again.)
        assert!(!heard.contains("finish the ghosts"), "{heard}");
        assert!(
            heard.ends_with("[Game events]\njob_done: walk_to -> {}"),
            "{heard}"
        );
        // And once told, not told again.
        t.woken("walk_to").await;
        assert_eq!(t.prompt("codex"), "[Game events]\njob_done: walk_to -> {}");
    })
    .await;
}

// A conversation saved by 0.2.79 says which sessions there are and nothing of how far each heard.
#[tokio::test(flavor = "current_thread")]
async fn a_saved_session_with_no_mark_of_what_it_heard_is_told_the_whole_conversation() {
    local(async {
        let t = Table::new("old-file");
        t.hand_to("claude-code", &[]);
        t.asked("build a furnace").await;
        let file = t.dir.join("s.json");
        let mut saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        saved.as_object_mut().unwrap().remove("cliHeard");
        std::fs::write(&file, saved.to_string()).unwrap();
        let agent = cli_agent(t.dir.path(), t.root.path(), &[], "s");
        let t = Table { agent, ..t };
        t.hand_to("claude-code", &[]);
        t.asked("what next?").await;
        let heard = t.prompt("claude-code");
        assert!(t.resumed("claude-code"));
        assert!(heard.contains("Your owner: build a furnace"), "{heard}");
    })
    .await;
}

/// A tool that the game refuses.
fn refused() -> TestHooks {
    TestHooks::with(|_, _| Ok(ToolResult::Err("there is no path there".into())))
}

// The turn's first model got as far as a call; the CLI that is asked again has nothing of it.
#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_takes_over_a_turn_cut_off_part_way_hears_the_request_and_what_was_done() {
    local(async {
        let t = Table::new("cut");
        let api = FakeApi::new(vec![reply(
            "tool_use",
            vec![text("Looking first."), call("t1", "observe", json!({}))],
        )]);
        let claude = AgentConfig {
            model: "opus".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            ..Default::default()
        };
        t.agent.switch_backend(api.clone(), claude, None).unwrap();
        // (The second request finds no reply to give: the turn fails after its call.)
        let said = "[Your owner says] build a furnace".to_string();
        let record = TurnRecord {
            spoken: vec![said.clone()],
            ..Default::default()
        };
        let failed = t.agent.run(&said, &t.hooks, &no_signal(), record).await;
        assert!(failed.is_err());
        t.hand_to("codex", &[]);
        let start = t.agent.begin_resume().unwrap();
        t.agent
            .run_turn(start, &t.hooks, &no_signal())
            .await
            .unwrap();
        let heard = t.prompt("codex");
        for part in [
            "[App] Your turn was cut off part way",
            "[Your owner says] build a furnace",
            "Looking first.",
        ] {
            assert!(heard.contains(part), "{part}: {heard}");
        }
    })
    .await;
}

// Words that came while a turn ran are only in its CLI's session: a failed turn hands them back to be asked again.
#[tokio::test(flavor = "current_thread")]
async fn words_heard_by_a_turn_that_failed_are_asked_again() {
    local(async {
        let t = Table::new("back");
        t.hand_to("claude-code", &[("FAKE_MODE", "gives-up")]);
        let late = "[Your owner says] and stop at the lake".to_string();
        t.hooks.inbox.borrow_mut().push(late.clone());
        let failed = t
            .agent
            .run(
                "[Your owner says] go",
                &t.hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await;
        assert!(failed.is_err());
        assert_eq!(t.hooks.given_back.borrow().as_slice(), [late]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_call_the_game_refused_in_one_clis_turn_is_said_to_the_next() {
    local(async {
        let t = Table {
            hooks: refused(),
            ..Table::new("refused")
        };
        t.hand_to("claude-code", &[]);
        t.asked("go to the lake").await;
        t.hand_to("codex", &[]);
        t.asked("did you get there?").await;
        let heard = t.prompt("codex");
        assert!(heard.contains("observe: there is no path there"), "{heard}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_session_the_cli_lost_starts_over_with_the_whole_conversation() {
    local(async {
        let t = Table::new("lost");
        t.hand_to("claude-code", &[]);
        t.asked("build a furnace").await;
        t.hand_to("claude-code", &[("FAKE_MODE", "resume-missing")]);
        t.asked("what next?").await;
        let heard = t.prompt("claude-code");
        assert!(!t.resumed("claude-code"));
        assert!(heard.contains("Your owner: build a furnace"), "{heard}");
    })
    .await;
}

// Claude's history can't be given to a CLI: it is handed over as a summary, and the CLI's marks counted the messages before.
#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_comes_back_after_a_summarized_switch_hears_the_summary_and_what_follows() {
    local(async {
        let t = Table::new("handed");
        t.hand_to("codex", &[]);
        t.asked("mine coal").await;
        let api = FakeApi::new(vec![reply(
            "end_turn",
            vec![
                json!({"type": "thinking", "thinking": "x", "signature": "sig"}),
                text("Gears made."),
            ],
        )]);
        let claude = AgentConfig {
            model: "opus".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            ..Default::default()
        };
        t.agent.switch_backend(api, claude, None).unwrap();
        t.asked("make gears").await;
        t.hand_to("codex", &[]);
        t.asked("status?").await;
        let heard = t.prompt("codex");
        assert!(t.resumed("codex"));
        for part in [
            "Your owner: make gears",
            "Gears made.",
            "may have played you",
        ] {
            assert!(heard.contains(part), "{part}: {heard}");
        }
    })
    .await;
}

// More than the cap holds: the newest is told, and that something is left out. The session still has its own older part.
#[tokio::test(flavor = "current_thread")]
async fn more_than_the_cap_holds_is_cut_from_the_oldest_and_said_to_be() {
    local(async {
        let t = Table::new("long");
        t.hand_to("codex", &[]);
        t.asked("first").await;
        t.hand_to("claude-code", &[]);
        for n in 0..80 {
            t.asked(&format!("request {n} {}", "x".repeat(150))).await;
        }
        t.hand_to("codex", &[]);
        t.asked("well?").await;
        let heard = t.prompt("codex");
        assert!(t.resumed("codex"));
        assert!(heard.len() < 6600, "{}", heard.len());
        assert!(heard.contains("(The oldest of it is left out.)"), "{heard}");
        assert!(heard.contains("request 79 "), "{heard}");
        assert!(!heard.contains("request 0 "), "{heard}");
    })
    .await;
}

// What was built is in no message a CLI's next player reads: one line a call that changed something, and none for a look.
#[tokio::test(flavor = "current_thread")]
async fn what_one_clis_calls_changed_is_said_to_the_next_and_its_looks_are_not() {
    local(async {
        let t = Table::new("did");
        t.hand_to("claude-code", &[("FAKE_MODE", "two-jobs")]);
        t.asked("go and look").await;
        t.hand_to("codex", &[]);
        t.asked("where are you?").await;
        let heard = t.prompt("codex");
        assert!(heard.contains("- walk_to at (1,2)"), "{heard}");
        // (The second was refused, one job a turn: it changed nothing.)
        assert!(!heard.contains("(3,4)"), "{heard}");
        // (Codex only looked.)
        t.hand_to("claude-code", &[]);
        t.asked("and now?").await;
        let heard = t.prompt("claude-code");
        assert!(heard.contains("may have played you"), "{heard}");
        assert!(!heard.contains("observe"), "{heard}");
        assert!(!heard.contains("Changed with tools"), "{heard}");
    })
    .await;
}

// The same of a model the app talks to itself; calls that differ only in where are one line, counted.
#[tokio::test(flavor = "current_thread")]
async fn what_another_models_calls_changed_is_said_to_a_cli() {
    local(async {
        let t = Table::new("did-api");
        t.hand_to("codex", &[]);
        t.asked("hello").await;
        let furnace = |x: i32| json!({"item": "stone-furnace", "x": x, "y": 0});
        let api = FakeApi::new(vec![
            reply(
                "tool_use",
                vec![
                    call("t1", "observe", json!({})),
                    call(
                        "t2",
                        "craft",
                        json!({"recipe": "iron-gear-wheel", "count": 10}),
                    ),
                    call(
                        "t3",
                        "steps",
                        json!({"steps": [
                            {"action": "place", "item": "stone-furnace", "x": 1, "y": 0},
                            {"action": "place", "item": "stone-furnace", "x": 4, "y": 0},
                            {"action": "insert", "item": "coal", "count": 5, "x": 1, "y": 0},
                        ]}),
                    ),
                ],
            ),
            reply("tool_use", vec![call("t4", "place", furnace(7))]),
            reply("end_turn", vec![text("Built.")]),
        ]);
        let claude = AgentConfig {
            model: "opus".into(),
            manner: engineer_core::config::Manner::new("medium", None),
            ..Default::default()
        };
        t.agent.switch_backend(api, claude, None).unwrap();
        t.asked("smelt").await;
        t.hand_to("codex", &[]);
        t.asked("well?").await;
        let heard = t.prompt("codex");
        for part in [
            "Changed with tools",
            "- craft iron-gear-wheel 10",
            "- place stone-furnace (x2)",
            "- insert coal 5",
        ] {
            assert!(heard.contains(part), "{part}: {heard}");
        }
        assert!(!heard.contains("observe"), "{heard}");
    })
    .await;
}

// A CLI's refused call is in no message either: the one that takes over its turn hears it.
#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_takes_over_another_clis_turn_hears_its_calls() {
    local(async {
        let t = Table {
            hooks: refused(),
            ..Table::new("cut-cli")
        };
        t.hand_to("claude-code", &[("FAKE_MODE", "gives-up")]);
        let said = "[Your owner says] go to the lake".to_string();
        let record = TurnRecord {
            spoken: vec![said.clone()],
            ..Default::default()
        };
        let failed = t.agent.run(&said, &t.hooks, &no_signal(), record).await;
        assert!(failed.is_err());
        t.hand_to("codex", &[]);
        let start = t.agent.begin_resume().unwrap();
        t.agent
            .run_turn(start, &t.hooks, &no_signal())
            .await
            .unwrap();
        let heard = t.prompt("codex");
        assert!(heard.contains("observe: there is no path there"), "{heard}");
    })
    .await;
}

// The other way round: a model the app talks to reads the conversation, which holds none of a CLI's calls.
#[tokio::test(flavor = "current_thread")]
async fn a_model_after_a_cli_is_told_what_its_calls_did_once() {
    local(async {
        let t = Table::new("after-cli");
        t.hand_to("claude-code", &[("FAKE_MODE", "two-jobs")]);
        t.asked("go and look").await;
        let api = FakeApi::new(vec![
            reply("end_turn", vec![text("Here.")]),
            reply("end_turn", vec![text("Still here.")]),
        ]);
        let local_model = AgentConfig {
            provider: Some("local".into()),
            local: Some(engineer_core::config::LocalModel {
                url: Some("http://127.0.0.1:9999".into()),
                model: Some("qwen".into()),
                context: Some(16_000),
                ..Default::default()
            }),
            ..Default::default()
        };
        t.agent
            .switch_backend(api.clone(), local_model, None)
            .unwrap();
        t.asked("where are you?").await;
        t.asked("and now?").await;
        let sent = |i: usize| api.request(i)["messages"].to_string();
        assert!(sent(0).contains("walk_to at (1,2)"), "{}", sent(0));
        assert_eq!(
            sent(1).matches("walk_to at (1,2)").count(),
            1,
            "{}",
            sent(1)
        );
    })
    .await;
}

//! Ports of app/test/switch.test.ts and app/test/switch-safety.test.ts.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::config::LocalModel;
use engineer_core::runner::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn opus() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn sonnet() -> AgentConfig {
    AgentConfig {
        provider: Some("anthropic".into()),
        model: "sonnet".into(),
        ..opus()
    }
}

fn local_with(cheats: bool, context: i64, think: bool) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some("http://127.0.0.1:9999".into()),
            model: Some("qwen".into()),
            context: Some(context),
            think: Some(think),
            cheats: cheats.then_some(true),
            ..Default::default()
        }),
        ..opus()
    }
}

fn end(t: &str) -> Value {
    reply("end_turn", vec![text(t)])
}

struct S {
    dir: TempDir,
    game: Rc<FakeGame>,
    start: Rc<FakeApi>,
    switcher: Rc<FakeSwitcher>,
    agent: Rc<Agent>,
    runner: Rc<Runner>,
    logs: Rc<RefCell<Vec<String>>>,
    store: Rc<MemoryStore>,
}

/// A runner on `start`, with profiles `sonnet`, `local`, `opus` and `tiny` (fake APIs) a fake switcher hands out.
fn setup(start_cfg: AgentConfig, first: Vec<Value>, saved: Option<Value>) -> S {
    let dir = TempDir::new("switch");
    if let Some(saved) = saved {
        std::fs::write(dir.join("s.json"), saved.to_string()).unwrap();
    }
    let game = FakeGame::new();
    let start = FakeApi::new(first);
    let switcher = FakeSwitcher::new(vec![
        ("sonnet", sonnet()),
        ("local", local_with(true, 32768, false)),
        ("opus", opus()),
        ("tiny", local_with(true, 8192, true)),
    ]);
    let agent = Rc::new(
        Agent::new(
            start.clone(),
            start_cfg,
            dir.path(),
            "s",
            catalog(),
            None,
            None,
        )
        .unwrap(),
    );
    let logs: Rc<RefCell<Vec<String>>> = Default::default();
    let l2 = logs.clone();
    let store = MemoryStore::new();
    let runner = Runner::new(
        game.clone(),
        agent.clone(),
        RunnerOptions {
            log: Some(Rc::new(move |l| l2.borrow_mut().push(l.to_string()))),
            store: Some(Box::new(SharedStore(store.clone()))),
            profiles: Some(switcher.clone()),
            on_status: None,
            ..Default::default()
        },
    );
    S {
        dir,
        game,
        start,
        switcher,
        agent,
        runner,
        logs,
        store,
    }
}

impl S {
    async fn tick(&self) {
        self.runner.tick().await.unwrap();
    }
    fn log_starts(&self, p: &str) -> bool {
        self.logs.borrow().iter().any(|l| l.starts_with(p))
    }
    fn file(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("s.json")).unwrap()).unwrap()
    }
}

fn signed_history() -> Value {
    json!([
        {"role": "user", "content": [text("[Your owner says] make gears")]},
        {"role": "assistant", "content": [{"type": "thinking", "thinking": "x", "signature": "sig"}, text("Making gears.")]},
    ])
}

fn fp() -> String {
    prompt_fingerprint(None, &catalog(), "")
}

#[tokio::test(flavor = "current_thread")]
async fn two_switches_asked_during_a_held_turn_plus_a_guests_message_the_turn_ends_on_the_old_model_then_only_the_latest_applies()
 {
    local(async {
        // Claude's signed thinking: a local model can't take this history, so it gets a summary.
        let t = setup(
            opus(),
            vec![
                reply(
                    "tool_use",
                    vec![
                        json!({"type": "thinking", "thinking": "x", "signature": "sig"}),
                        call("t1", "mine", json!({"name": "coal"})),
                    ],
                ),
                end("Bob, coming after the coal."),
            ],
            None,
        );
        let held = t.game.hold("mine");
        t.tick().await;
        t.game.push("message", json!({"text": "mine coal"}));
        t.tick().await;
        held.started().await; // waiting on the mine tool
        t.runner.request_profile("sonnet", None);
        t.runner.request_profile("local", None);
        t.game
            .push("message", json!({"text": "come here", "from": "Bob"}));
        t.tick().await;
        assert!(t.runner.busy());
        assert!(t.switcher.prepared().is_empty()); // nothing until the turn has ended
        held.release();
        t.runner.idle().await;
        assert_eq!(t.start.request_count(), 2); // the guest's message was answered by the old model
        assert!(
            t.start.request(1)["messages"]
                .to_string()
                .contains("[Player Bob says] come here")
        );
        t.tick().await;
        assert_eq!(t.switcher.prepared(), vec!["local"]);
        assert_eq!(t.switcher.committed(), vec!["local"]);
        assert_eq!(t.agent.local().unwrap().model.as_deref(), Some("qwen"));
        assert!(!t.runner.busy());
        // The next request goes to the new model, with the handed-over summary first.
        t.switcher
            .api("local")
            .responses
            .borrow_mut()
            .push_back(end("Done."));
        t.game.push("message", json!({"text": "status?"}));
        t.tick().await;
        t.runner.idle().await;
        let first = t.switcher.api("local").request(0)["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            first.starts_with("[Prior conversation]") && first.contains("Player Bob: come here")
        );
        assert!(t.log_starts(
            "model: now Model local (the earlier conversation was handed over as a summary)"
        ));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_idle_switch_makes_no_model_call_a_local_model_gets_its_warm_up_hook() {
    local(async {
        let t = setup(opus(), vec![], None);
        t.tick().await;
        t.runner.request_profile("local", None);
        assert_eq!(t.runner.pending_model().as_deref(), Some("local"));
        t.tick().await;
        assert_eq!(t.runner.pending_model(), None);
        assert_eq!(t.start.request_count(), 0);
        for name in ["sonnet", "local", "opus", "tiny"] {
            assert_eq!(t.switcher.api(name).request_count(), 0);
        }
        assert!(!t.runner.busy());
        assert_eq!(*t.switcher.warmed.borrow(), vec!["local"]);
        // A context too small for the conversation is said, as at start.
        t.runner.request_profile("tiny", None);
        t.tick().await;
        assert!(t.log_starts("Only about"));
        assert!(t.game.logged().iter().any(|l| l.starts_with("Only about")));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_switch_that_cant_be_prepared_or_saved_keeps_the_old_model() {
    local(async {
        for fail_prepare in [true, false] {
            let t = setup(opus(), vec![end("Still here.")], None);
            t.switcher.fail_prepare.set(fail_prepare);
            t.switcher.fail_commit.set(!fail_prepare);
            t.tick().await;
            t.runner.request_profile("local", None);
            t.tick().await;
            assert!(t.agent.local().is_none());
            assert!(t.log_starts("model: couldn't switch to local, still on the previous one"));
            t.game.push("message", json!({"text": "hi"}));
            t.tick().await;
            t.runner.idle().await;
            assert_eq!(t.start.request_count(), 1);
            assert_eq!(t.switcher.api("local").request_count(), 0);
        }
        // An unknown name is refused the same way.
        let t = setup(opus(), vec![], None);
        t.tick().await;
        t.runner.request_profile("nope", None);
        t.tick().await;
        assert!(t.agent.local().is_none());
        assert!(t.switcher.committed().is_empty());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_clear_before_the_switch_the_new_model_starts_fresh_a_stop_the_switch_still_applies_no_turn_starts()
 {
    local(async {
        let t = setup(
            opus(),
            vec![reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            )],
            None,
        );
        let held = t.game.hold("mine");
        t.tick().await;
        t.game.push("message", json!({"text": "mine coal"}));
        t.tick().await;
        held.started().await;
        t.runner.request_profile("local", None);
        t.game.push("reset", json!(null));
        t.tick().await;
        held.release();
        t.runner.idle().await;
        t.tick().await;
        assert_eq!(t.agent.local().unwrap().model.as_deref(), Some("qwen"));
        assert!(t.agent.history().is_empty());
        assert_eq!(t.agent.handoff_summary(), "");
        assert!(!t.dir.join("s.prev.json").exists());

        let u = setup(
            opus(),
            vec![reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            )],
            None,
        );
        let held = u.game.hold("mine");
        u.tick().await;
        u.game.push("message", json!({"text": "mine coal"}));
        u.tick().await;
        held.started().await;
        u.runner.request_profile("sonnet", None);
        u.game.push("stop", json!(null));
        u.tick().await;
        held.release();
        u.runner.idle().await;
        u.tick().await;
        assert!(u.game.said_texts().iter().any(|s| s == "Stopped."));
        assert_eq!(u.switcher.committed(), vec!["sonnet"]);
        assert!(!u.runner.busy());
        assert_eq!(u.switcher.api("sonnet").request_count(), 0);
        // The same kind of model: the history goes on as it is.
        assert!(!u.agent.history().is_empty());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn after_a_reconnect_the_new_runner_and_agent_carry_on_with_the_switched_model_and_its_handoff()
 {
    local(async {
        let t = setup(opus(), vec![end("Hello.")], None);
        t.tick().await;
        t.game.push("message", json!({"text": "hi"}));
        t.tick().await;
        t.runner.idle().await;
        // A Claude reply with thinking, so a local model gets a summary.
        t.start.responses.borrow_mut().push_back(reply(
            "end_turn",
            vec![
                json!({"type": "thinking", "thinking": "x", "signature": "sig"}),
                text("Sure."),
            ],
        ));
        t.game.push("message", json!({"text": "make gears"}));
        t.tick().await;
        t.runner.idle().await;
        t.runner.request_profile("local", None);
        t.tick().await;
        // The connection drops; main builds a new agent from the active backend and a new runner.
        use engineer_core::runner::ProfileSwitcher;
        let backend = t.switcher.prepare("local").await.unwrap();
        let api = FakeApi::new(vec![end("On it.")]);
        let agent = Rc::new(
            Agent::new(
                api.clone(),
                backend.settings.clone(),
                t.dir.path(),
                "s",
                catalog(),
                None,
                None,
            )
            .unwrap(),
        );
        let game = FakeGame::new();
        let runner = Runner::new(
            game.clone(),
            agent,
            RunnerOptions {
                profiles: Some(t.switcher.clone()),
                ..Default::default()
            },
        );
        runner.tick().await.unwrap();
        game.push("message", json!({"text": "status?"}));
        runner.tick().await.unwrap();
        runner.idle().await;
        let first = api.request(0)["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(first.starts_with("[Prior conversation]"));
        assert!(first.contains("Your owner: make gears"));
        assert_eq!(api.request(0)["model"], "qwen");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn cheats_no_work_starts_in_the_switching_tick_the_next_poll_tells_the_mod_before_any_tool_call()
 {
    local(async {
        let t = setup(local_with(true, 32768, false), vec![], None);
        t.game.s.borrow_mut().cheats_allowed = true;
        t.tick().await;
        assert!(t.agent.cheats());
        assert_eq!(t.game.s.borrow().cheats_sent.last(), Some(&true));
        let sent_at_call: Rc<RefCell<Vec<bool>>> = Default::default();
        let (s2, g2) = (sent_at_call.clone(), t.game.clone());
        t.game.on_tool("observe", move |_| {
            s2.borrow_mut()
                .push(*g2.s.borrow().cheats_sent.last().unwrap());
            Box::pin(async { ToolResult::Ok(json!({})) })
        });
        t.switcher
            .api("sonnet")
            .responses
            .borrow_mut()
            .push_back(end("Hi."));
        t.runner.request_profile("sonnet", None);
        t.game.push("message", json!({"text": "hi"}));
        t.tick().await;
        assert!(!t.runner.busy()); // switched, nothing started
        assert!(!t.agent.cheats());
        t.tick().await;
        t.runner.idle().await;
        assert_eq!(*sent_at_call.borrow(), vec![false]); // the turn's observe came after a poll offering no cheats
        assert_eq!(t.switcher.api("sonnet").request_count(), 1);
        t.runner.request_profile("local", None);
        t.tick().await;
        t.tick().await;
        assert_eq!(t.game.s.borrow().cheats_sent.last(), Some(&true));
        assert!(t.agent.cheats());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn paid_limits_follow_the_model_a_free_one_is_woken_by_events_claude_pauses_once_out_of_automatic_turns()
 {
    local(async {
        let t = setup(local_with(true, 32768, false), vec![end("ok")], None);
        t.tick().await;
        t.game
            .push("job_done", json!({"job": "mine", "result": {}}));
        t.tick().await;
        t.runner.idle().await;
        assert_eq!(t.start.request_count(), 1); // free: woken without an owner message
        assert_eq!(t.game.statuses().last().unwrap(), "");
        t.runner.request_profile("sonnet", None);
        t.tick().await;
        t.game
            .push("job_done", json!({"job": "mine", "result": {}}));
        t.tick().await;
        assert!(!t.runner.busy());
        assert_eq!(t.switcher.api("sonnet").request_count(), 0);
        assert_eq!(
            t.game.said().last().unwrap().0,
            "I've paused to keep API costs in check. Send me a message to keep going."
        );
        assert_eq!(t.game.statuses().last().unwrap(), "$0.00 spent"); // the spend shows for a paid model
    })
    .await;
}

// ---------- switch-safety ----------

#[tokio::test(flavor = "current_thread")]
async fn shutdown_aborts_and_drains_the_old_turn_applies_a_clear_it_already_took_and_ticks_no_more()
{
    local(async {
        let t = setup(
            opus(),
            vec![
                reply(
                    "tool_use",
                    vec![call("t1", "mine", json!({"name": "coal"}))],
                ),
                end("LATE REPLY"),
            ],
            None,
        );
        let held = t.game.hold("mine");
        t.tick().await;
        t.game.push("message", json!({"text": "mine coal"}));
        t.tick().await;
        held.started().await; // the turn waits on the mine tool
        t.game.push("reset", json!(null));
        t.tick().await; // the clear is taken (the cursor moves past it) but waits for the turn
        let r = t.runner.clone();
        let closing = tokio::task::spawn_local(async move { r.shutdown().await });
        held.release(); // the connection's calls fail or return; the turn ends
        closing.await.unwrap().unwrap();
        assert!(!t.runner.busy());
        assert_eq!(t.start.request_count(), 1); // no reply after the abort
        assert_eq!(t.file()["messages"], json!([])); // the clear wasn't lost with the runner
        assert_eq!(t.store.get().unwrap()["after"], t.game.s.borrow().seq);
        // The next session's agent loads exactly that.
        let next = Agent::new(
            FakeApi::new(vec![]),
            opus(),
            t.dir.path(),
            "s",
            catalog(),
            None,
            None,
        )
        .unwrap();
        assert!(next.history().is_empty());
        let polls = t.game.s.borrow().thinking.len();
        t.tick().await;
        assert_eq!(t.game.s.borrow().thinking.len(), polls);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn shutdown_without_a_clear_the_aborted_turns_late_reply_never_lands_in_the_history() {
    local(async {
        let t = setup(
            opus(),
            vec![
                reply(
                    "tool_use",
                    vec![call("t1", "mine", json!({"name": "coal"}))],
                ),
                end("LATE REPLY"),
            ],
            None,
        );
        let held = t.game.hold("mine");
        t.tick().await;
        t.game.push("message", json!({"text": "mine coal"}));
        t.tick().await;
        held.started().await;
        let r = t.runner.clone();
        let closing = tokio::task::spawn_local(async move { r.shutdown().await });
        held.release();
        closing.await.unwrap().unwrap();
        let file = t.file();
        assert!(!file["messages"].to_string().contains("LATE REPLY"));
        assert_eq!(
            file["messages"].as_array().unwrap().last().unwrap()["role"],
            "user"
        ); // the tool call has its result: a valid history to reload
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_stays_running_until_its_last_status_write_has_finished() {
    local(async {
        let t = setup(opus(), vec![end("Hi.")], None);
        *t.game.status_hold.borrow_mut() = Some("spent".into());
        t.tick().await;
        t.game.push("message", json!({"text": "hi"}));
        t.tick().await;
        until(|| t.game.status_gate.borrow().is_some()).await; // the reply is in; the final status write hangs
        assert!(t.runner.busy());
        t.game.open_status();
        t.runner.idle().await;
        assert!(!t.runner.busy());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_handoff_that_cant_be_written_keeps_the_old_model_history_and_settings() {
    local(async {
        let t = setup(
            opus(),
            vec![],
            Some(json!({"format": "claude", "fingerprint": fp(), "messages": signed_history()})),
        );
        std::fs::create_dir(t.dir.join("s.prev.json")).unwrap(); // the old history's copy can't be written
        t.tick().await;
        t.runner.request_profile("local", None);
        t.tick().await;
        assert!(t.switcher.committed().is_empty());
        assert!(t.agent.local().is_none());
        assert_eq!(Value::Array(t.agent.history()), signed_history());
        assert_eq!(t.file()["messages"], signed_history());
        assert!(t.log_starts("model: couldn't switch to local"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_profile_that_cant_be_saved_after_the_handoff_the_agent_and_its_history_are_rolled_back()
{
    local(async {
        let t = setup(
            opus(),
            vec![end("Still Claude.")],
            Some(json!({"format": "claude", "fingerprint": fp(), "messages": signed_history()})),
        );
        t.switcher.fail_commit.set(true);
        t.tick().await;
        t.runner.request_profile("local", None);
        t.tick().await;
        assert!(t.agent.local().is_none());
        assert_eq!(Value::Array(t.agent.history()), signed_history());
        assert_eq!(t.agent.handoff_summary(), "");
        let file = t.file();
        assert_eq!(file["messages"], signed_history());
        assert!(file.get("handoff").is_none());
        assert_eq!(file["format"], "claude");
        t.game.push("message", json!({"text": "hi"}));
        t.tick().await;
        t.runner.idle().await;
        assert_eq!(t.start.request_count(), 1);
        assert_eq!(
            t.start.request(0)["messages"][0]["content"][0]["text"],
            "[Your owner says] make gears"
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_newer_request_while_the_key_is_read_wins_no_turn_runs_on_the_superseded_model() {
    local(async {
        let t = setup(opus(), vec![], None);
        *t.switcher.gate_name.borrow_mut() = Some("sonnet".into());
        t.tick().await;
        t.runner.request_profile("sonnet", None);
        t.game.push("message", json!({"text": "hi"}));
        let r = t.runner.clone();
        let switching = tokio::task::spawn_local(async move { r.tick().await });
        sleep(5).await;
        t.runner.request_profile("local", None);
        t.switcher.open_gate();
        switching.await.unwrap().unwrap();
        assert!(t.switcher.committed().is_empty());
        assert!(!t.runner.busy());
        t.tick().await; // the newer one, before any work
        assert_eq!(t.switcher.committed(), vec!["local"]);
        assert!(!t.runner.busy());
        t.switcher
            .api("local")
            .responses
            .borrow_mut()
            .push_back(end("Hello."));
        t.tick().await; // the queued message, answered by the new model
        t.runner.idle().await;
        assert_eq!(t.switcher.api("sonnet").request_count(), 0);
        assert_eq!(t.start.request_count(), 0);
        assert!(
            t.switcher.api("local").request(0)["messages"]
                .to_string()
                .contains("[Your owner says] hi")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_stop_that_arrives_while_switching_is_handled_before_any_work_starts() {
    local(async {
        let t = setup(opus(), vec![], None);
        *t.switcher.gate_name.borrow_mut() = Some("sonnet".into());
        t.tick().await;
        t.runner.request_profile("sonnet", None);
        t.game.push("message", json!({"text": "mine coal"}));
        let r = t.runner.clone();
        let switching = tokio::task::spawn_local(async move { r.tick().await });
        sleep(5).await;
        t.game.push("stop", json!(null));
        t.switcher.open_gate();
        switching.await.unwrap().unwrap();
        assert_eq!(t.switcher.committed(), vec!["sonnet"]);
        t.tick().await;
        t.runner.idle().await;
        assert!(t.game.said_texts().iter().any(|s| s == "Stopped."));
        assert_eq!(t.start.request_count(), 0);
        for name in ["sonnet", "local"] {
            assert_eq!(t.switcher.api(name).request_count(), 0);
        }
    })
    .await;
}

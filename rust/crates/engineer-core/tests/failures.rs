//! What a failure leaves behind: files that can't be written, turns that end badly, models that don't answer.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::MessagesApi;
use engineer_core::runner::*;
use serde_json::{Value, json};
use std::rc::Rc;

fn claude() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn agent(api: Rc<dyn MessagesApi>, dir: &TempDir) -> Rc<Agent> {
    Rc::new(Agent::new(api, claude(), dir.path(), "s", catalog(), None, None).unwrap())
}

fn end(t: &str) -> Value {
    reply("end_turn", vec![text(t)])
}

/// The conversation's file can't be written while this is held (a folder is in its place).
struct Blocked {
    file: std::path::PathBuf,
    was: Option<Vec<u8>>,
}

impl Blocked {
    fn new(dir: &TempDir) -> Blocked {
        let file = dir.path().join("s.json");
        let was = std::fs::read(&file).ok();
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir(&file).unwrap();
        Blocked { file, was }
    }
}

impl Drop for Blocked {
    fn drop(&mut self) {
        std::fs::remove_dir(&self.file).unwrap();
        if let Some(was) = &self.was {
            std::fs::write(&self.file, was).unwrap();
        }
    }
}

struct Rig {
    game: Rc<FakeGame>,
    agent: Rc<Agent>,
    store: Rc<MemoryStore>,
    runner: Rc<Runner>,
    dir: TempDir,
}

fn rig(api: Rc<dyn MessagesApi>) -> Rig {
    let dir = TempDir::new("failures");
    let (game, store) = (FakeGame::new(), MemoryStore::new());
    let agent = agent(api, &dir);
    let runner = Runner::new(
        game.clone(),
        agent.clone(),
        RunnerOptions {
            store: Some(Box::new(SharedStore(store.clone()))),
            ..Default::default()
        },
    );
    Rig {
        game,
        agent,
        store,
        runner,
        dir,
    }
}

impl Rig {
    async fn round(&self) -> Result<(), String> {
        let done = self.runner.tick().await;
        self.runner.idle().await;
        done
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_message_that_could_not_be_written_is_not_in_the_conversation_twice() {
    local(async {
        let r = rig(FakeApi::new(vec![end("hello")]));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "SAID-ONCE"}));
        {
            let _full = Blocked::new(&r.dir);
            r.round().await.unwrap();
            assert_eq!(r.agent.history_len(), 0, "memory is where the file is");
        }
        r.round().await.unwrap();
        let history = r.agent.history();
        assert_eq!(history.len(), 2, "{history:?}");
        assert_eq!(json!(history).to_string().matches("SAID-ONCE").count(), 1);
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(r.agent.file()).unwrap()).unwrap();
        assert_eq!(file["spoken"].as_array().unwrap().len(), 1, "{file}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_answer_that_could_not_be_written_leaves_no_call_without_its_result() {
    local(async {
        let dir = TempDir::new("failures");
        let a = agent(
            FakeApi::new(vec![
                reply("tool_use", vec![call("t1", "observe", json!({}))]),
                end("done"),
            ]),
            &dir,
        );
        let hooks = TestHooks::new();
        let signal = engineer_core::api::Signal::new();
        let start = a.begin("look", TurnRecord::default()).unwrap();
        let blocked = Blocked::new(&dir);
        assert!(a.run_turn(start, &hooks, &signal).await.is_err());
        assert_eq!(a.history_len(), 1);
        assert!(hooks.tool_names().is_empty());
        drop(blocked);
        a.run("again", &hooks, &signal, TurnRecord::default())
            .await
            .unwrap();
        for m in a.history() {
            assert!(!m.to_string().contains("Interrupted."), "{m}");
        }
    })
    .await;
}

/// What a player said while the turn worked is in no file yet when the results can't be written: it is asked again, not lost.
#[tokio::test(flavor = "current_thread")]
async fn words_taken_by_a_round_that_could_not_be_written_go_back_to_the_queue() {
    local(async {
        let r = rig(FakeApi::new(vec![
            reply("tool_use", vec![call("t1", "stop", json!({}))]),
            end("heard"),
        ]));
        r.round().await.unwrap();
        let gate = r.game.hold("stop");
        r.game.push("message", json!({"text": "stop now"}));
        r.runner.tick().await.unwrap();
        gate.started().await;
        r.game.push("message", json!({"text": "SAID-MEANWHILE"}));
        r.runner.tick().await.unwrap();
        let blocked = Blocked::new(&r.dir);
        gate.release();
        r.runner.idle().await;
        drop(blocked);
        r.round().await.unwrap();
        let all = json!(r.agent.history()).to_string();
        assert!(all.contains("SAID-MEANWHILE"), "{all}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_chat_clear_that_could_not_be_written_is_done_later_and_survives_a_restart() {
    local(async {
        let r = rig(FakeApi::new(vec![end("hello"), end("new")]));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "BEFORE"}));
        r.round().await.unwrap();
        assert_eq!(r.agent.history_len(), 2);
        r.game.push("reset", json!({}));
        let full = Blocked::new(&r.dir);
        r.round()
            .await
            .expect("its own trouble, not the connection's");
        // The app closes before the disk has room again: the next run clears it.
        assert!(r.runner.shutdown().await.is_err());
        drop(full);
        let next = agent(FakeApi::new(vec![]), &r.dir);
        assert_eq!(next.history_len(), 2, "the file still has it");
        let again = Runner::new(
            r.game.clone(),
            next.clone(),
            RunnerOptions {
                store: Some(Box::new(SharedStore(r.store.clone()))),
                ..Default::default()
            },
        );
        again.tick().await.unwrap();
        assert_eq!(next.history_len(), 0);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_state_that_could_not_be_written_is_written_at_the_next_round() {
    local(async {
        let r = rig(FakeApi::new(vec![]));
        r.round().await.unwrap();
        r.game.push("research_finished", json!({"name": "steel"}));
        *r.store.fail_when.borrow_mut() = Some(Box::new(|_| true));
        r.round()
            .await
            .expect("its own trouble, not the connection's");
        *r.store.fail_when.borrow_mut() = None;
        r.round().await.unwrap();
        assert!(json!(r.store.get()).to_string().contains("steel"));
    })
    .await;
}

/// A model whose first request is a bug in the app.
struct Panics(Rc<FakeApi>);

#[async_trait::async_trait(?Send)]
impl MessagesApi for Panics {
    async fn create(
        &self,
        request: &Value,
        signal: &engineer_core::api::Signal,
    ) -> Result<Value, engineer_core::api::ApiError> {
        let answer = self.0.create(request, signal).await;
        assert!(self.0.request_count() > 1, "a bug in the app (this test's)");
        answer
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_that_panics_is_over_said_and_the_next_one_starts() {
    local(async {
        let r = rig(Rc::new(Panics(FakeApi::new(vec![end("x"), end("hello")]))));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "one"}));
        r.runner.tick().await.unwrap();
        let over = tokio::time::timeout(std::time::Duration::from_secs(5), r.runner.idle()).await;
        assert!(over.is_ok(), "the turn never ended");
        r.round().await.unwrap();
        assert_eq!(r.game.said_texts(), [CRASHED]);
        r.game.push("message", json!({"text": "two"}));
        r.round().await.unwrap();
        assert_eq!(r.game.said_texts(), [CRASHED, "hello"]);
        assert!(!r.runner.busy());
    })
    .await;
}

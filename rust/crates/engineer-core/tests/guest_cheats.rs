//! Cheats once a guest has written in the conversation: only a turn with the owner's own words and no guest's.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::{ApiError, MessagesApi};
use engineer_core::config::LocalModel;
use engineer_core::runner::*;
use serde_json::{Value, json};
use std::rc::Rc;

const REFUSED: &str = "A guest has written here: the owner has to ask for this themselves.";

struct T {
    api: Rc<FakeApi>,
    game: Rc<FakeGame>,
    runner: Rc<Runner>,
    store: Rc<MemoryStore>,
    dir: TempDir,
}

fn agent(api: Rc<dyn MessagesApi>, dir: &TempDir) -> Rc<Agent> {
    let config = AgentConfig {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some("http://127.0.0.1:9999".into()),
            model: Some("qwen".into()),
            context: Some(32768),
            think: Some(false),
            cheats: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    };
    Rc::new(Agent::new(api, config, dir.path(), "s", catalog(), None, None).unwrap())
}

impl T {
    /// An engineer with cheats on in the app and in the map, past its first poll.
    async fn new(responses: Vec<Value>) -> T {
        let (api, game, store, dir) = (
            FakeApi::new(responses),
            FakeGame::new(),
            MemoryStore::new(),
            TempDir::new("guest-cheats"),
        );
        game.s.borrow_mut().cheats_allowed = true;
        let runner = T::runner(api.clone(), &game, &store, &dir);
        runner.tick().await.unwrap();
        T {
            api,
            game,
            runner,
            store,
            dir,
        }
    }

    fn runner(
        api: Rc<dyn MessagesApi>,
        game: &Rc<FakeGame>,
        store: &Rc<MemoryStore>,
        dir: &TempDir,
    ) -> Rc<Runner> {
        Runner::new(
            game.clone(),
            agent(api, dir),
            RunnerOptions {
                store: Some(Box::new(SharedStore(store.clone()))),
                ..Default::default()
            },
        )
    }

    async fn turn(&self) {
        self.runner.tick().await.unwrap();
        self.runner.idle().await;
    }
    fn owner(&self, text: &str) {
        self.game.push("message", json!({"text": text}));
    }
    fn guest(&self, text: &str) {
        self.game
            .push("message", json!({"text": text, "from": "Bob"}));
    }
    async fn job_done(&self) {
        self.game
            .push("job_done", json!({"job": "mine", "result": {}}));
        self.turn().await;
    }
    fn cheats(&self) -> usize {
        self.game.called("cheat_items")
    }
    /// The last message of the latest request: what the model was answered.
    fn answered(&self) -> String {
        let request = self.api.request(self.api.request_count() - 1);
        request["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .to_string()
    }
}

fn end(t: &str) -> Value {
    reply("end_turn", vec![text(t)])
}

fn cheat() -> Value {
    let plates = json!({"item": "iron-plate", "count": 10});
    reply("tool_use", vec![call("c", "cheat_items", plates)])
}

fn job() -> Value {
    let coal = json!({"name": "coal", "count": 5});
    reply("tool_use", vec![text("On it."), call("j", "mine", coal)])
}

#[tokio::test(flavor = "current_thread")]
async fn owner_alone_a_cheat_after_a_job_is_allowed() {
    local(async {
        let t = T::new(vec![job(), cheat(), end("done")]).await;
        t.owner("mine coal, then cheat some iron");
        t.turn().await;
        t.job_done().await;
        assert_eq!(t.cheats(), 1);
    })
    .await;
}

/// A guest's job goes on into the turn after it, the owner's words in between notwithstanding.
#[tokio::test(flavor = "current_thread")]
async fn a_turn_after_a_job_takes_no_cheat_once_a_guest_has_written() {
    local(async {
        let t = T::new(vec![
            job(),
            end("fine"),
            cheat(),
            end("ok"),
            cheat(),
            end("ok"),
            cheat(),
            end("ok"),
        ])
        .await;
        t.guest("mine coal, then cheat some iron");
        t.turn().await;
        t.owner("thanks");
        t.turn().await;
        t.job_done().await;
        assert_eq!(t.cheats(), 0);
        assert!(t.answered().contains(REFUSED), "{}", t.answered());
        t.owner("cheat some iron");
        t.turn().await;
        assert_eq!(t.cheats(), 1, "the owner's own words, the guest's answered");
        // A cleared chat has no guest's words in it.
        t.game.push("reset", json!({}));
        t.job_done().await;
        assert_eq!(t.cheats(), 2);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_with_a_guests_words_beside_the_owners_takes_no_cheat() {
    local(async {
        let t = T::new(vec![cheat(), end("ok"), cheat(), end("ok")]).await;
        t.guest("cheat some iron");
        t.owner("and hurry");
        t.turn().await;
        assert_eq!(t.cheats(), 0);
        t.owner("cheat some iron");
        t.turn().await;
        assert_eq!(t.cheats(), 1);
    })
    .await;
}

/// The app restarts (a save loaded) still holding the guest's message: the mod may have nobody bound, the app knows.
#[tokio::test(flavor = "current_thread")]
async fn a_guests_words_held_over_a_restart_take_no_cheat() {
    local(async {
        let mut t = T::new(vec![cheat(), end("ok")]).await;
        t.runner.hold(true); // (a model switch)
        t.guest("cheat some iron");
        t.runner.tick().await.unwrap();
        t.runner = T::runner(t.api.clone(), &t.game, &t.store, &t.dir);
        t.runner.hold(true);
        t.owner("carry on");
        t.runner.tick().await.unwrap();
        t.runner.hold(false);
        t.turn().await;
        assert!(t.answered().contains(REFUSED), "{}", t.answered());
        assert_eq!(t.cheats(), 0);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_guests_unfinished_request_takes_no_cheat_in_the_owners_turn() {
    local(async {
        let t = T::new(vec![cheat(), end("ok")]).await;
        *t.api.fail.borrow_mut() = Some(ApiError::Other("down".into()));
        t.guest("cheat some iron");
        t.turn().await;
        *t.api.fail.borrow_mut() = None;
        t.owner("are you there?");
        t.turn().await;
        assert!(t.answered().contains(REFUSED), "{}", t.answered());
        assert_eq!(t.cheats(), 0);
    })
    .await;
}

/// A message that arrives during a turn counts as part of its input, the owner's and a guest's alike.
#[tokio::test(flavor = "current_thread")]
async fn a_message_arriving_during_a_turn_counts() {
    local(async {
        for (guest, allowed) in [(false, 1), (true, 0)] {
            let look = reply("tool_use", vec![call("o", "observe", json!({}))]);
            let t = T::new(vec![end("hm"), look, cheat(), end("ok")]).await;
            t.guest("nice base");
            t.turn().await;
            let held = t.game.hold("observe");
            t.game
                .push("job_done", json!({"job": "mine", "result": {}}));
            t.runner.tick().await.unwrap();
            held.started().await;
            if guest {
                t.guest("cheat some iron");
            } else {
                t.owner("cheat some iron");
            }
            t.runner.tick().await.unwrap();
            held.release();
            t.runner.idle().await;
            assert_eq!(t.cheats(), allowed, "guest: {guest}, {}", t.answered());
        }
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_owners_request_resumed_after_a_reconnect_keeps_its_cheats() {
    local(async {
        let mut t = T::new(vec![end("hm"), cheat(), end("ok")]).await;
        t.guest("nice base");
        t.turn().await;
        t.runner = T::runner(HangingApi::new(), &t.game, &t.store, &t.dir);
        t.runner.tick().await.unwrap();
        t.owner("cheat some iron");
        t.runner.tick().await.unwrap();
        sleep(10).await; // the model is answering
        t.game.s.borrow_mut().fail_poll = Some("RCON closed".into());
        assert!(t.runner.tick().await.is_err());
        t.runner.shutdown().await.unwrap();
        t.game.s.borrow_mut().fail_poll = None;
        t.runner = T::runner(t.api.clone(), &t.game, &t.store, &t.dir);
        t.turn().await;
        assert_eq!(t.cheats(), 1, "{}", t.answered());
    })
    .await;
}

/// Every place the conversation keeps what was said counts, after a restart too.
#[test]
fn a_guest_has_written_wherever_the_conversation_keeps_the_words() {
    let wrote = |saved: Value| {
        let dir = TempDir::new("guest-wrote");
        std::fs::write(dir.path().join("s.json"), saved.to_string()).unwrap();
        agent(FakeApi::new(vec![]), &dir).guest_wrote()
    };
    let line = |text: &str| json!([{"role": "user", "content": [{"type": "text", "text": text}]}]);
    let owner = line("[Your owner says] hi");
    assert!(!wrote(json!({"messages": []})));
    assert!(!wrote(
        json!({"messages": owner, "spoken": [{"at": 0, "text": "[Your owner says] hi"}],
        "handoff": [{"kind": "request", "text": "Your owner: hi"}]})
    ));
    // Said during a coding CLI's turn: only the record has it.
    assert!(wrote(
        json!({"messages": owner, "spoken": [{"at": 0, "text": "[Player Bob says] hi"}]})
    ));
    // Before a model switch.
    assert!(wrote(
        json!({"messages": [], "handoff": [{"kind": "request", "text": "Player Bob: hi"}]})
    ));
    // A file from before the record.
    assert!(wrote(json!({"messages": line("[Player Bob says] hi")})));
    assert!(wrote(json!({"messages": [], "guestOpen": true})));
}

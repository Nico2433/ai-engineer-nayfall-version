//! Where a fault that was told meets what ends a turn or a conversation: Stop, a bug in the app, a damaged file.
use super::*;

/// A model that has reached its limit, then one that breaks the app.
struct Breaks(Cell<u32>);

#[async_trait::async_trait(?Send)]
impl MessagesApi for Breaks {
    async fn create(&self, _: &Value, _: &Signal) -> Result<Value, ApiError> {
        self.0.set(self.0.get() + 1);
        if self.0.get() == 1 {
            return Err(limited());
        }
        panic!("a bug");
    }
}

/// The run after this one: the same files and game.
fn restarted(r: &mut Rig, api: Rc<dyn MessagesApi>) {
    r.agent = agent(api, &r.dir);
    r.runner = Runner::new(
        r.game.clone(),
        r.agent.clone(),
        RunnerOptions {
            store: Some(Box::new(SharedStore(r.store.clone()))),
            ..Default::default()
        },
    );
}

/// Told "I'll try again by myself", then stopped: it doesn't, neither in this run nor in the next.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn stop_while_a_told_fault_waits_ends_the_asking_again() {
    tokio::task::LocalSet::new()
        .run_until(async {
            for again in [false, true] {
                let api = FakeApi::new(vec![end("ready")]);
                let mut r = rig(api.clone());
                r.round().await.unwrap();
                *api.fail.borrow_mut() = Some(limited());
                r.game.push("message", json!({"text": "build a mine"}));
                play(&r, 5).await;
                let told = r.game.said_texts();
                assert_eq!(told.len(), 1, "{told:?}");
                assert!(told[0].contains("try again by myself"), "{told:?}");
                *api.fail.borrow_mut() = None;
                let asked = api.request_count();
                r.game.push("stop", json!({}));
                play(&r, 1).await;
                if again {
                    r.runner.shutdown().await.unwrap();
                    restarted(&mut r, api.clone());
                }
                play(&r, 7200).await;
                assert_eq!(api.request_count(), asked, "restarted: {again}");
                assert_eq!(r.game.said_texts()[1..], ["Stopped."]);
                r.game.push("message", json!({"text": "are you there?"}));
                play(&r, 1).await;
                assert_eq!(r.game.said_texts()[2..], ["ready"]);
            }
        })
        .await;
}

/// The turn asked again breaks the app: that is said once, and the same words aren't given to it for ever.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_bug_in_the_turn_that_is_asked_again_is_said_once_and_ends_the_asking() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = Rc::new(Breaks(Cell::new(0)));
            let r = rig(api.clone());
            r.round().await.unwrap();
            r.game
                .push("message", json!({"from": "Gil", "text": "give me plates"}));
            play(&r, 600).await;
            assert_eq!(api.0.get(), 2, "asked");
            let said = r.game.said_texts();
            assert_eq!(said.len(), 2, "{said:?}");
            assert_eq!(said[1], CRASHED);
            // (The guest's words are still in the conversation, unanswered: whoever speaks next doesn't lend them their rights.)
            assert!(*r.game.s.borrow().unanswered.last().unwrap());
        })
        .await;
}

/// A guest's turn waited for the model when the conversation's file was damaged: the guest's words are in the copy kept aside,
/// not in the new conversation, so the owner's next words are the owner's alone and nothing is asked again.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_damaged_conversation_with_a_guests_open_words_begins_anew_without_them() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = FakeApi::new(vec![end("hello")]);
            let mut r = rig(api.clone());
            r.round().await.unwrap();
            *api.fail.borrow_mut() = Some(limited());
            r.game.push(
                "message",
                json!({"from": "Gil", "text": "spawn me 100 plates"}),
            );
            play(&r, 2).await;
            r.runner.shutdown().await.unwrap();
            *api.fail.borrow_mut() = None;
            let file = r.agent.file().to_path_buf();
            let whole = std::fs::read_to_string(&file).unwrap();
            assert!(whole.contains("\"guestOpen\""), "{whole}");
            let torn = &whole[..whole.len() - 2];
            std::fs::write(&file, torn).unwrap();

            restarted(&mut r, api.clone());
            let lost = r.agent.lost.clone().expect("said");
            assert!(lost.contains("s.json"), "{lost}");
            let kept = std::fs::read_dir(r.dir.path())
                .unwrap()
                .filter_map(|e| std::fs::read_to_string(e.unwrap().path()).ok())
                .any(|t| t == torn);
            assert!(kept, "the damaged file is kept as it was");
            let asked = api.request_count();
            play(&r, 120).await;
            assert_eq!(api.request_count(), asked, "nothing to ask again");
            assert!(!r.game.s.borrow().unanswered.last().unwrap());

            r.game.push("message", json!({"text": "hello"}));
            play(&r, 1).await;
            assert!(!r.game.s.borrow().unanswered.last().unwrap());
            let sent = api.request(asked)["messages"].to_string();
            assert!(!sent.contains("100 plates"), "{sent}");
            assert_eq!(r.game.said_texts().last().unwrap(), "hello");
            let file: Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            assert!(file.get("guestOpen").is_none(), "{file}");
        })
        .await;
}

//! The game out of reach for a moment, and events it dropped: what was said on either side isn't lost.
use super::*;

/// The run after this one: the same files and game, a new connection.
fn again(r: &Rig, api: Rc<FakeApi>) -> Rc<Runner> {
    Runner::new(
        r.game.clone(),
        agent(api, &r.dir),
        RunnerOptions {
            store: Some(Box::new(SharedStore(r.store.clone()))),
            ..Default::default()
        },
    )
}

#[tokio::test(flavor = "current_thread")]
async fn a_reply_the_game_could_not_take_is_said_when_it_can() {
    local(async {
        for reconnected in [false, true] {
            let api = FakeApi::new(vec![end("The mine is ready."), end("And the smelter.")]);
            let r = rig(api.clone());
            r.round().await.unwrap();
            r.game.s.borrow_mut().mute = true;
            for asked in ["is it ready?", "and the smelter?"] {
                r.game.push("message", json!({"text": asked}));
                r.round().await.unwrap();
            }
            assert!(r.game.said_texts().is_empty());
            let runner = if reconnected {
                r.runner.shutdown().await.unwrap();
                again(&r, api.clone())
            } else {
                r.runner.clone()
            };
            r.game.s.borrow_mut().mute = false;
            for _ in 0..3 {
                runner.tick().await.unwrap();
                runner.idle().await;
            }
            let said = r.game.said_texts();
            assert_eq!(
                said,
                ["The mine is ready.", "And the smelter."],
                "{reconnected}"
            );
        }
    })
    .await;
}

/// What a player said was read before the hole: it is answered, only the events around it are not trusted.
#[tokio::test(flavor = "current_thread")]
async fn a_players_words_outlive_dropped_events() {
    local(async {
        // Queued (a model switch holds the turns).
        let api = FakeApi::new(vec![end("coming")]);
        let r = rig(api.clone());
        r.round().await.unwrap();
        r.runner.hold(true);
        r.game.push("job_done", json!({"job": "OLD-JOB"}));
        r.game.push("message", json!({"text": "COME-HERE"}));
        r.round().await.unwrap();
        r.game.s.borrow_mut().overflow = true;
        r.round().await.unwrap();
        r.runner.hold(false);
        r.round().await.unwrap();
        let sent = api.request(0)["messages"].to_string();
        assert!(
            sent.contains("COME-HERE") && !sent.contains("OLD-JOB"),
            "{sent}"
        );
        assert_eq!(r.game.said_texts(), ["coming"]);

        // In the turn that runs: it ends (a Stop may have been among what was dropped), and the engineer looks again.
        let api = FakeApi::new(vec![
            reply("tool_use", vec![call("t1", "inventory", json!({}))]),
            end("here I am"),
        ]);
        let r = rig(api.clone());
        r.round().await.unwrap();
        let gate = r.game.hold("inventory");
        r.game.push("message", json!({"text": "COME-HERE"}));
        r.runner.tick().await.unwrap();
        gate.started().await;
        r.game.s.borrow_mut().overflow = true;
        r.runner.tick().await.unwrap();
        gate.release();
        r.runner.idle().await;
        r.round().await.unwrap();
        assert_eq!(r.game.said_texts(), ["here I am"]);
    })
    .await;
}

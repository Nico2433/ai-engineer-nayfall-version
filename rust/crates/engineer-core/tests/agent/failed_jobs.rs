//! A job that failed, and the same call sent again in a later turn.
use super::guards::assistant_reply;
use super::*;

const STEPS_FAILED: &str =
    "[Game events]\njob_failed: steps -> Step 1 of 1 failed (take): take from a chest needs count";

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_resending_a_failed_job_in_a_later_turn_is_refused_and_then_stops() {
    // Live Qwen3.5-9B: the same steps call 28 times, each job_failed waking a new turn.
    let steps = json!({"steps": [{"action": "take", "item": "wooden-chest", "x": 4, "y": 10}]});
    let reordered = json!({"steps": [{"y": 10, "x": 4, "item": "wooden-chest", "action": "take"}]});
    let t = local(
        vec![
            reply("tool_use", vec![call("a", "steps", steps.clone())]),
            reply("tool_use", vec![call("b", "steps", reordered)]),
            reply("tool_use", vec![call("c", "observe", json!({}))]),
            reply("tool_use", vec![call("d", "steps", steps.clone())]),
            reply("end_turn", vec![text("never asked for")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] take the chest").await;
    t.run(STEPS_FAILED).await;
    assert_eq!(t.hooks.tool_names(), vec!["steps", "observe"]);
    assert_eq!(t.api.request_count(), 4);
    assert!(engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(
        "You already sent exactly this call and it failed: Step 1 of 1 failed (take): take from a chest needs count. Change the arguments"
    ));
    assert_eq!(
        t.hooks.said_texts(),
        vec![
            "I'm stuck, so I stopped trying: Step 1 of 1 failed (take): take from a chest needs count"
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_job_that_failed_only_because_it_is_not_ready_yet_may_be_sent_again() {
    // Live Qwen3.5-9B: "I'm stuck" on a brick the furnace was still smelting.
    let take = json!({"item": "stone-brick", "x": 2, "y": 0});
    let t = local(
        vec![
            reply("tool_use", vec![call("a", "take", take.clone())]),
            reply("tool_use", vec![call("b", "take", take.clone())]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    let failed = "[Game events]\njob_failed: taking from stone-furnace -> Nothing to take (stone-brick) from the stone-furnace yet: it's still making the first one";
    let again = TurnRecord {
        again: true,
        ..Default::default()
    };
    t.agent
        .run(failed, &t.hooks, &Signal::new(), again)
        .await
        .unwrap();
    assert_eq!(t.hooks.tool_names(), vec!["take", "take"]);
    assert!(t.hooks.said_texts().iter().all(|s| !s.contains("stuck")));
}

#[tokio::test(flavor = "current_thread")]
async fn a_job_that_failed_for_a_recipe_not_researched_yet_is_not_sent_again() {
    let place = json!({"item": "assembling-machine-1", "x": 2, "y": 0});
    let t = local(
        vec![
            reply("tool_use", vec![call("a", "place", place.clone())]),
            reply("tool_use", vec![call("b", "place", place.clone())]),
            assistant_reply(),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] place an assembler making rockets")
        .await;
    t.run("[Game events]\njob_failed: placing assembling-machine-1 -> rocket-part isn't researched yet")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["place"]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_job_may_be_sent_again_after_something_changed_or_by_claude() {
    let steps = json!({"steps": [{"action": "take", "item": "wooden-chest", "x": 4, "y": 10}]});
    let again = |id: &str| reply("tool_use", vec![call(id, "steps", steps.clone())]);
    for between in [
        "[Your owner says] try again",
        "[Game events]\njob_done: walk -> {}",
    ] {
        let t = local(vec![again("a"), assistant_reply(), again("b")], "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run("[Your owner says] take the chest").await;
        t.run(&format!("{STEPS_FAILED}\n")).await;
        t.run(between).await;
        assert_eq!(t.hooks.tool_names(), vec!["steps", "steps"], "{between}");
    }
    let t = claude(vec![again("a"), again("b")]);
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] take the chest").await;
    t.run(STEPS_FAILED).await;
    assert_eq!(t.hooks.tool_names(), vec!["steps", "steps"]);
}

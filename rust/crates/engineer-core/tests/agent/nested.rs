//! The refusals look at what a call really runs: the steps of a chain, a queued task.
use super::*;

/// Asked to defend or to automate, a small model isn't let around the refusal by a chain of steps or the queue.
#[tokio::test(flavor = "current_thread")]
async fn hand_work_is_refused_inside_steps_and_the_queue_too() {
    let turret = json!({"item": "gun-turret", "x": 1, "y": 1});
    let mut step = turret.clone();
    step["action"] = json!("place");
    let craft = json!({"steps": [{"action": "craft", "recipe": "iron-gear-wheel"}]});
    for (asked, name, input, why) in [
        (
            "defend the mine at 10,10",
            "steps",
            json!({"steps": [step]}),
            "call fortify",
        ),
        (
            "defend the mine at 10,10",
            "queue",
            json!({"action": "add", "tool": "place", "args": turret}),
            "call fortify",
        ),
        (
            "automate iron gear wheels",
            "queue",
            json!({"tool": "steps", "args": craft}),
            "asked to automate",
        ),
    ] {
        let t = local(
            vec![
                reply("tool_use", vec![call("t1", name, input.clone())]),
                reply("end_turn", vec![text("Shall I?")]),
            ],
            "qwen3:8b",
        );
        t.run(&format!("[Your owner says] {asked}")).await;
        let all = json!(t.agent.history()).to_string();
        assert!(all.contains(why), "{name} {input}: {all}");
        assert!(t.hooks.tool_names().is_empty(), "{name} {input}");
    }
}

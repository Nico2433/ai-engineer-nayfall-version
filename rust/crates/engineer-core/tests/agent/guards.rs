//! Calls refused: repeats, failures, goals and hand work.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn the_same_successful_call_over_and_over_is_refused_after_two_and_the_turn_ends() {
    let mut responses: Vec<Value> = (0..8)
        .map(|i| {
            reply(
                "tool_use",
                vec![call(&format!("o{i}"), "observe", json!({"radius": 16}))],
            )
        })
        .collect();
    responses.push(reply("end_turn", vec![text("Done looking.")]));
    let t = setup(responses, local_config("local-model", 32768, false));
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] what's around?").await;
    assert_eq!(t.hooks.tool_names(), vec!["observe", "observe"]);
    assert!(t.api.request_count() <= 6); // refused three times, then the turn ends
}

#[tokio::test(flavor = "current_thread")]
async fn the_same_tool_failing_the_same_way_three_times_ends_that_line_whatever_its_arguments() {
    let aim = |id: &str, x: i64| {
        reply(
            "tool_use",
            vec![call(
                id,
                "place",
                json!({"item": "burner-mining-drill", "x": x, "y": 2}),
            )],
        )
    };
    let t = claude(vec![
        aim("a", 1),
        aim("b", 2),
        aim("c", 3),
        reply("end_turn", vec![text("done")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, input| {
        Ok(ToolResult::Err(format!(
            "No ore under {{x = {}, y = 2}} for burner-mining-drill.",
            input["x"]
        )))
    });
    t.run("put a drill on the gold").await;
    assert_eq!(t.hooks.tools.borrow().len(), 3);
    let saved = t.saved();
    let results: Vec<String> = [1, 2, 3]
        .iter()
        .map(|i| {
            saved[i * 2]["content"][0]["content"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert!(!results[0].contains("Stop doing this") && !results[1].contains("Stop doing this"));
    assert!(
        results[2].contains("failed this same way 3 times")
            && results[2].contains("tell your owner")
    );
}

#[test]
fn an_owners_correction_keeps_the_last_reply_the_owner_saw_and_only_that_one() {
    let m = vec![
        user("[Your owner says] hi"),
        assistant("Hello."),
        user("[Your owner says] how much stone is there?"),
        assistant("About 40."),
        user(NUDGE),
        assistant("I'll count."),
        user("[Your owner says] no, I meant iron"),
    ];
    let sent = local_history(&m, 100_000, &latest());
    assert_eq!(
        sent.iter().map(content_text).collect::<Vec<_>>(),
        vec![
            "[Your owner says] how much stone is there?",
            "I'll count.",
            "[Your owner says] no, I meant iron"
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_says_it_will_let_the_running_job_finish_isnt_nudged_to_act() {
    for (running, nudged) in [(false, true), (true, false)] {
        let t = local(
            vec![
                reply(
                    "end_turn",
                    vec![text("I'll let the mining finish and then check.")],
                ),
                reply("end_turn", vec![text("Still checking.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.agent.job_running.set(running);
        t.run("[Your owner says] any news").await;
        assert_eq!(t.api.request_count() > 1, nudged);
        if !nudged {
            assert_eq!(t.api.request_count(), 1);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_running_job_and_a_reply_that_lets_it_finish_suppress_the_request_reminder_too() {
    for (running, count) in [(false, 2), (true, 1)] {
        let t = local(
            vec![
                reply(
                    "end_turn",
                    vec![text("The mining is in progress; let it finish.")],
                ),
                reply("end_turn", vec![text("Still waiting.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.agent.job_running.set(running);
        t.run("[Your owner says] keep mining").await;
        assert_eq!(t.api.request_count(), count);
    }
}

#[test]
fn the_last_reply_is_sent_again_as_a_bounded_excerpt_even_when_the_budget_cut_its_turn() {
    let long = "x".repeat(5000);
    let m = vec![
        user("[Your owner says] first"),
        assistant(&long),
        user("[Your owner says] get wood"),
        json!({"role": "assistant", "content": [call("t1", "mine", json!({"name": "wood"}))]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "{}"}]}),
        user("[Your owner says] no, stone"),
    ];
    let sent = local_history(&m, 100_000, &latest());
    let replies: Vec<&Value> = sent
        .iter()
        .filter(|m| m["role"] == "assistant" && m["content"][0]["type"] == "text")
        .collect();
    assert_eq!(replies.len(), 1);
    assert!(engineer_core::wire::len(replies[0]["content"][0]["text"].as_str().unwrap()) <= 600);
    assert_eq!(sent.last().unwrap()["role"], "user");
    // A budget so small that only the current turn fits: the excerpt is still there, tool calls and results aren't.
    let tiny = local_history(&m, 1, &latest());
    assert!(!engineer_core::wire::stringify(&Value::Array(tiny)).contains("tool_use"));
}

pub(super) fn goal_call(id: &str, input: Value) -> Value {
    reply("tool_use", vec![call(id, "goal", input)])
}

#[tokio::test(flavor = "current_thread")]
async fn a_one_time_count_automated_as_a_goal_is_refused_once_even_after_a_job_ended_the_turn() {
    let goal = json!({"item": "stone-brick", "per_minute": 10});
    let give = json!({"item": "stone-brick", "count": 10});
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("a", "mine", json!({"name": "stone", "count": 20}))],
            ),
            goal_call("b", goal.clone()),
            reply("tool_use", vec![call("c", "give", give.clone())]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    t.run("[Game event] job_done mine").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![
            ("mine".to_string(), json!({"name": "stone", "count": 20})),
            ("give".to_string(), give)
        ]
    );
    assert!(
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(
            "Your owner asked for 10 stone-brick once, not automation: make them and hand them over with give (or insert into a chest), item and count."
        )
    );

    let t = local(
        vec![
            goal_call("a", goal.clone()),
            goal_call("b", goal.clone()),
            reply("end_turn", vec![text("Should I keep it?")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] craft 10 stone bricks please")
        .await;
    assert_eq!(*t.hooks.tools.borrow(), vec![("goal".to_string(), goal)]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_goal_for_a_rate_automation_or_another_item_isnt_refused() {
    for (request, item) in [
        ("automate stone bricks", "stone-brick"),
        ("make 10 stone bricks per minute", "stone-brick"),
        ("make me 10 stone bricks/min", "stone-brick"),
        ("keep making, get me 10 stone bricks", "stone-brick"),
        ("make me 10 stone furnaces", "stone"),
    ] {
        let goal = json!({"action": "add", "item": item, "per_minute": 10});
        let t = local(
            vec![
                goal_call("a", goal.clone()),
                reply("end_turn", vec![text("Should I do more?")]),
            ],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {request}")).await;
        assert_eq!(
            *t.hooks.tools.borrow(),
            vec![("goal".to_string(), goal)],
            "{request}"
        );
    }
}

pub(super) const STEPS_FAILED: &str =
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

pub(super) fn assistant_reply() -> Value {
    reply("end_turn", vec![text("Should I try something else?")])
}

#[tokio::test(flavor = "current_thread")]
async fn a_silent_wake_is_nudged_only_while_the_owners_request_is_open() {
    // Live Qwen3.5-9B on Lignumis: mine stone, job_done, a reply of only reasoning, and nothing more happened.
    let silent = || reply("end_turn", vec![]);
    let mine = |id: &str| {
        reply(
            "tool_use",
            vec![call(id, "mine", json!({"name": "stone", "count": 20}))],
        )
    };
    let wake = "[Game events]\njob_done: mine -> {}";
    let nudged = |t: &T| {
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains("reply was empty")
    };

    let t = local(vec![mine("a"), silent(), mine("b")], "qwen");
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    // (An insert on the way to the bricks doesn't close the request.)
    t.run("[Game events]\njob_done: insert -> {\"inserted\":20}")
        .await;
    assert!(nudged(&t));
    assert_eq!(t.hooks.tool_names(), vec!["mine", "mine"]);

    // No request, one already answered, handed over, or stopped.
    let t = local(vec![silent()], "qwen");
    t.run(wake).await;
    assert!(!nudged(&t));

    let t = local(
        vec![
            mine("a"),
            reply("end_turn", vec![text("Should I make more?")]),
            silent(),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    t.run(wake).await;
    t.run(wake).await;
    assert!(!nudged(&t));

    for (request, next, stop) in [
        (
            "make me 10 stone bricks",
            "[Game events]\njob_done: give -> {\"given\":10}",
            false,
        ),
        (
            "put 20 stone in the chest",
            "[Game events]\njob_done: insert -> {\"inserted\":20}",
            false,
        ),
        ("make me 10 stone bricks", wake, true),
    ] {
        let t = local(vec![mine("a"), silent()], "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {request}")).await;
        if stop {
            t.agent.stopped();
        }
        t.run(next).await;
        assert!(!nudged(&t), "{request}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn automating_only_an_ingredient_of_what_the_owner_asked_for_is_nudged_once() {
    let lumber = goal_call("g1", json!({"item":"lumber","per_second":0.167}));
    for (ask, goal, nudged) in [
        ("automate wood science packs", &lumber, true),
        ("keep making wood science packs", &lumber, true),
        ("I want 10 wood science packs per minute", &lumber, true),
        ("automate lumber", &lumber, false),
        ("build me a lumber mill", &lumber, false),
    ] {
        let monitor = || reply("end_turn", vec![text("I'll monitor the goal.")]);
        let t = local(vec![goal.clone(), monitor(), monitor()], "qwen");
        *t.hooks.handler.borrow_mut() =
            Box::new(|_, _| Ok(ToolResult::Ok(json!({"status":"ACTIVE"}))));
        t.run(&format!("[Your owner says] {ask}")).await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert_eq!(
            history.matches("Your owner asked to automate").count(),
            usize::from(nudged),
            "{ask}: {history}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn hand_work_before_the_goal_the_owner_asked_for_is_refused_a_few_times() {
    let craft = |id: &str| {
        reply(
            "tool_use",
            vec![call(id, "craft", json!({"recipe":"lumber"}))],
        )
    };
    let goal = || goal_call("g1", json!({"item":"wood-science-pack"}));
    let done = || reply("end_turn", vec![text("Should I do anything else?")]);
    for (ask, calls, ran) in [
        (
            "automate wood science packs",
            vec![craft("a"), goal(), craft("b")],
            vec!["goal", "craft"],
        ),
        // Insisting goes through.
        (
            "automate wood science packs",
            vec![craft("a"), craft("b"), craft("c"), craft("d")],
            vec!["craft"],
        ),
        (
            "automate wood science packs",
            vec![goal(), craft("a")],
            vec!["goal", "craft"],
        ),
        ("make me 10 lumber", vec![craft("a")], vec!["craft"]),
        ("build me a lumber mill", vec![craft("a")], vec!["craft"]),
    ] {
        let mut responses = calls;
        responses.push(done());
        let t = local(responses, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {ask}")).await;
        assert_eq!(t.hooks.tool_names(), ran, "{ask}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn hand_placing_before_the_goal_is_refused_a_few_times() {
    let place = |id: &str| {
        reply(
            "tool_use",
            vec![call(
                id,
                "place",
                json!({"item":"obsidiax-foundry","x":1,"y":2}),
            )],
        )
    };
    let steps = |id: &str| {
        reply(
            "tool_use",
            vec![call(
                id,
                "steps",
                json!({"steps":[{"action":"craft","recipe":"boiler"}]}),
            )],
        )
    };
    let goal = || goal_call("g1", json!({"item":"wood-science-pack"}));
    let done = || reply("end_turn", vec![text("Should I do anything else?")]);
    for (ask, calls, ran) in [
        (
            "automate the first science pack this planet needs",
            vec![place("a"), steps("b"), goal(), place("c")],
            vec!["goal", "place"],
        ),
        (
            "automate wood science packs",
            vec![place("a"), place("b"), place("c"), place("d")],
            vec!["place"],
        ),
        ("make me a foundry", vec![place("a")], vec!["place"]),
    ] {
        let mut responses = calls;
        responses.push(done());
        let t = local(responses, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {ask}")).await;
        assert_eq!(t.hooks.tool_names(), ran, "{ask}");
    }
}

pub(super) fn goal_added(_: &str, input: &Value) -> ToolOutcome {
    Ok(ToolResult::Ok(
        json!({"id": "g1", "status": if input["action"] == "cancel" { "CANCELLED" } else { "ACTIVE" }}),
    ))
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_a_goal_just_added_is_refused_once_unless_asked_or_reported() {
    let add = json!({"item": "automation-science-pack", "per_second": 1});
    let cancel = json!({"action": "cancel", "id": "g1"});
    // (what follows the add, how many cancels the model sends, how many reach the game)
    for (wake, sent, ran) in [
        ("reminder: check", 1, 0),
        ("reminder: check", 2, 1),
        ("[Your owner says] cancel that", 1, 1),
        ("[Your owner says] stop making science", 1, 1),
        ("goal_blocked: g1 (automation-science-pack): NO_ROOM", 1, 1),
    ] {
        let mut replies = vec![
            goal_call("a", add.clone()),
            reply("end_turn", vec![text("Should I do more?")]),
        ];
        replies.extend((0..sent).map(|i| goal_call(&format!("c{i}"), cancel.clone())));
        replies.push(reply("end_turn", vec![text("Should I do more?")]));
        let t = local(replies, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(goal_added);
        t.run("[Your owner says] get research going").await;
        t.run(wake).await;
        let cancels = t
            .hooks
            .tools
            .borrow()
            .iter()
            .filter(|c| c.1 == cancel)
            .count();
        assert_eq!(cancels, ran, "{wake} x{sent}");
        assert_eq!(
            engineer_core::wire::stringify(&Value::Array(t.agent.history()))
                .contains("That goal was added moments ago"),
            ran < sent,
            "{wake} x{sent}"
        );
    }
}

/// The game's answer to goal calls: the id follows the item, so each item is its own goal.
pub(super) fn goals_by_item(_: &str, input: &Value) -> ToolOutcome {
    let id = match input["item"].as_str() {
        Some("copper-plate") => "g2",
        Some(_) => "g1",
        None => input["id"].as_str().unwrap_or("g1"),
    };
    let status = if input["action"] == "cancel" {
        "CANCELLED"
    } else {
        "ACTIVE"
    };
    Ok(ToolResult::Ok(json!({"id": id, "status": status})))
}

pub(super) const PACK_ASK: &str =
    "[Your owner says] get research going: automate the first science pack this planet needs";

#[tokio::test(flavor = "current_thread")]
async fn a_goal_done_for_another_item_leaves_the_automate_request_open() {
    let done = "[Game events]\ngoal_done: g2 (copper-plate): output verified. Tell your owner in a sentence.";
    let running = || reply("end_turn", vec![text("Verified and running.")]);
    // (request, the nudge expected)
    for (ask, nudge) in [
        (
            "[Your owner says] automate automation science packs",
            "[App] copper-plate is automated, but your owner asked to automate automation-science-pack: add a goal for automation-science-pack now.",
        ),
        (
            PACK_ASK,
            "[App] copper-plate is automated, but your owner asked to automate a science pack (goal with the pack's item name): add a goal for a science pack (goal with the pack's item name) now.",
        ),
    ] {
        // The pack's goal is added, cancelled by insisting, and an ingredient automated instead.
        let cancel = |id: &str| goal_call(id, json!({"action": "cancel", "id": "g1"}));
        let t = local(
            vec![
                goal_call("a", json!({"item": "automation-science-pack"})),
                cancel("b"),
                cancel("c"),
                cancel("d"),
                cancel("e"),
                goal_call("f", json!({"item": "copper-plate"})),
                reply("end_turn", vec![text("Should I wait?")]),
                running(),
                running(),
                running(),
            ],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(ask).await;
        t.run(done).await;
        t.run("reminder: check").await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert_eq!(history.matches(nudge).count(), 1, "{ask}: {history}");
    }
    // With the asked goal still running, or once it's done, nothing is said.
    for (first, then) in [
        ("automation-science-pack", done),
        (
            "automation-science-pack",
            "[Game events]\ngoal_done: g1 (automation-science-pack): output verified.\ngoal_done: g2 (copper-plate): output verified.",
        ),
    ] {
        let t = local(
            vec![goal_call("a", json!({"item": first})), running(), running()],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(PACK_ASK).await;
        t.run(then).await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert!(!history.contains("is automated, but"), "{history}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_the_goal_the_owner_asked_for_is_refused_three_times() {
    let cancel = json!({"action": "cancel", "id": "g1"});
    for (wake, ran) in [("reminder: check", 1), ("[Your owner says] cancel it", 4)] {
        let mut replies = vec![
            goal_call("a", json!({"item": "automation-science-pack"})),
            reply("end_turn", vec![text("Should I do more?")]),
        ];
        replies.extend((0..4).map(|i| goal_call(&format!("c{i}"), cancel.clone())));
        replies.push(reply("end_turn", vec![text("Should I do more?")]));
        let t = local(replies, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(PACK_ASK).await;
        t.run(wake).await;
        let cancels = t
            .hooks
            .tools
            .borrow()
            .iter()
            .filter(|c| c.1 == cancel)
            .count();
        // (The app's repeat guard stops identical successful calls after two.)
        assert_eq!(cancels, ran.min(2), "{wake}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn each_goal_just_added_is_refused_its_own_first_cancel() {
    let cancel = |id: &str, goal: &str| goal_call(id, json!({"action": "cancel", "id": goal}));
    let t = local(
        vec![
            goal_call("a", json!({"item": "iron-plate"})),
            goal_call("b", json!({"item": "copper-plate"})),
            cancel("c", "g1"),
            cancel("d", "g2"),
            reply("end_turn", vec![text("Should I do more?")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
    t.run("[Your owner says] get plates going").await;
    assert_eq!(t.hooks.tool_names(), vec!["goal", "goal"]);
}

pub(super) fn counted_tool(runs: &Rc<std::cell::Cell<usize>>) -> ToolFn {
    let runs = runs.clone();
    Box::new(move |_, _| {
        runs.set(runs.get() + 1);
        Ok(ToolResult::Ok(json!({})))
    })
}

pub(super) fn tool_ids(history: &[Value], role: &str, kind: &str, key: &str) -> Vec<Value> {
    history
        .iter()
        .filter(|m| m["role"] == role)
        .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
        .filter(|b| b["type"] == kind)
        .map(|b| b[key].clone())
        .collect()
}

#[tokio::test(flavor = "current_thread")]
async fn three_hundred_identical_calls_in_a_cut_off_reply_run_once_and_leave_a_short_history() {
    let calls: Vec<Value> = (0..300)
        .map(|i| call(&format!("t{i}"), "mine", json!({"name": "coal"})))
        .collect();
    let t = local(
        vec![
            reply("max_tokens", calls),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3.5:9b",
    );
    let runs = Rc::new(std::cell::Cell::new(0));
    *t.hooks.handler.borrow_mut() = counted_tool(&runs);
    t.run("[Your owner says] get coal").await;
    assert_eq!(runs.get(), 1);
    let h = t.agent.history();
    let uses = tool_ids(&h, "assistant", "tool_use", "id");
    assert_eq!(uses, vec![json!("t0")]);
    assert_eq!(tool_ids(&h, "user", "tool_result", "tool_use_id"), uses);
    assert!(
        h.iter()
            .any(|m| m["content"].to_string().contains("were ignored"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn only_the_last_block_of_a_cut_off_reply_is_cut_off() {
    let t = local(
        vec![
            reply(
                "max_tokens",
                vec![
                    call("a", "find", json!({"name": "coal"})),
                    call("b", "find", json!({"name": "iron-ore"})),
                    call("c", "find", json!({"name": "stone"})),
                ],
            ),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3.5:9b",
    );
    let runs = Rc::new(std::cell::Cell::new(0));
    *t.hooks.handler.borrow_mut() = counted_tool(&runs);
    t.run("[Your owner says] get coal").await;
    assert_eq!(runs.get(), 2);
    let h = t.agent.history();
    let results: Vec<&Value> = h
        .iter()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .filter(|b| b["type"] == "tool_result")
        .collect();
    assert_eq!(results.len(), 3);
    assert!(results[0]["is_error"].is_null() && results[1]["is_error"].is_null());
    assert!(results[2]["content"].as_str().unwrap().contains("cut off"));
}

#[test]
fn limit_tool_calls_keeps_distinct_calls_up_to_the_cap() {
    let c: Vec<Value> = (0..12)
        .map(|i| call(&format!("t{i}"), "mine", json!({"n": i % 10})))
        .collect();
    let (kept, dropped) = limit_tool_calls(&c, Some(8));
    assert_eq!((kept.len(), dropped), (8, 4));
    assert_eq!(limit_tool_calls(&c, None).1, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn the_mods_started_text_ends_the_turn_not_the_catalogs_job_flag() {
    // A job tool with nothing to start (arm with everything in hand): the model goes on.
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "defense", json!({"action": "arm"}))],
        ),
        reply("end_turn", vec![text("Armed.")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Ok(ToolResult::Ok(json!({"equipped": {}}))));
    t.run("arm").await;
    assert_eq!(t.api.request_count(), 2);
    // A tool that isn't marked as a job but started one (craft fetching materials): the turn ends.
    let t = claude(vec![reply(
        "tool_use",
        vec![call("a", "craft", json!({"recipe": "iron-gear-wheel"}))],
    )]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Ok(json!({"started": "fetching"}))));
    t.run("gears").await;
    assert_eq!(t.api.request_count(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn a_call_the_game_never_answered_may_be_sent_again() {
    let again = || {
        reply(
            "tool_use",
            vec![call("a", "research", json!({"technology": "automation"}))],
        )
    };
    let t = claude(vec![again(), again(), reply("end_turn", vec![])]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Err("Factorio didn't answer in time".into()));
    t.run("go").await;
    assert_eq!(t.hooks.tool_names().len(), 2);
    assert!(
        t.saved()[2]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("It may have run")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn the_same_arguments_in_another_order_are_the_same_call() {
    let find = |id: &str, input: &str| {
        let input: Value = serde_json::from_str(input).unwrap();
        reply("tool_use", vec![call(id, "find", input)])
    };
    let t = claude(vec![
        find("a", r#"{"name":"iron-ore","limit":2}"#),
        find("b", r#"{"name":"iron-ore","limit":2}"#),
        find("c", r#"{"limit":2,"name":"iron-ore"}"#),
        reply("end_turn", vec![text("Done.")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] what's around?").await;
    assert_eq!(t.hooks.tool_names().len(), 2);
}

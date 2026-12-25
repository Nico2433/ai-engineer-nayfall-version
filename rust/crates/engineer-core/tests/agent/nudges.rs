//! The nudges a local model gets.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_gets_a_plain_request_no_cost_and_no_raw_thinking_in_the_chat() {
    let t = setup(
        vec![reply(
            "end_turn",
            vec![
                json!({"type": "thinking", "thinking": "Long raw reasoning...", "signature": ""}),
                text("Hi!"),
            ],
        )],
        local_config("qwen3:8b", 16384, true),
    );
    t.run("[Your owner says] hello").await;
    let r = t.api.request(0);
    assert_eq!(r["model"], "qwen3:8b");
    assert!(r["system"].is_string());
    assert_eq!(
        r["thinking"],
        json!({"type": "enabled", "budget_tokens": 5120})
    );
    for key in [
        "betas",
        "cache_control",
        "context_management",
        "fallbacks",
        "output_config",
    ] {
        assert!(r.get(key).is_none(), "{key}");
    }
    assert!(
        !r["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t.get("eager_input_streaming").is_some())
    );
    assert_eq!(r["max_tokens"], 6144);
    assert_eq!(t.hooks.said_texts(), vec!["Hi!"]);
    assert_eq!(t.hooks.spent.get(), 0.0);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_models_turn_ends_once_a_job_starts_so_the_next_job_doesnt_replace_it() {
    let t = setup(
        vec![
            reply(
                "tool_use",
                vec![call("t1", "walk_to", json!({"x": 5, "y": 5}))],
            ),
            reply(
                "tool_use",
                vec![call("t2", "mine", json!({"name": "coal"}))],
            ),
        ],
        local_config("qwen3:8b", 16384, true),
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] go").await;
    assert_eq!(t.hooks.tool_names(), vec!["walk_to"]);
    assert_eq!(t.api.request_count(), 1);
    let h = t.agent.history();
    assert!(
        h.last().unwrap()["content"][0]["type"] == "tool_result"
            && h.last().unwrap()["content"][0]["tool_use_id"] == "t1"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_only_announces_an_action_is_reminded_once_to_call_the_tool() {
    let t = local(
        vec![
            reply("end_turn", vec![text("I'll mine coal to fuel the drill.")]),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
            reply("end_turn", vec![text("I will now place the drill.")]),
            reply("end_turn", vec![text("I will place it now.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.hooks.tool_names(), vec!["mine"]);
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    // The nudge isn't a new turn, so trimming the context never cuts the owner's request off it.
    assert_eq!(
        recent_turns(&t.agent.history(), 1)[0]["content"],
        json!([{"type": "text", "text": "[Your owner says] get coal"}])
    );
    // At most once per turn: the second announcement ends the turn.
    t.run("[Event] job_done").await;
    assert_eq!(t.api.request_count(), 4);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_asks_its_owner_something_isnt_nudged_to_act_one_that_only_announces_is()
{
    let cases: [(&str, bool); 6] = [
        (
            "Iron can't be made here. Would you like gold plates or lumber instead? Let me know and I'll get started.",
            false,
        ),
        (
            "Iron can't be made here. Let me know what you'd prefer and I'll get started.",
            false,
        ),
        ("I'll mine some iron now, shall I?", false),
        ("I'll mine some iron now.", true),
        // Stock closers after an announced action are no question: still nudged.
        (
            "I'll mine some iron now. Let me know if you need anything else.",
            true,
        ),
        ("Heading to the furnace. Anything else?", true),
    ];
    for (r, nudged) in cases {
        let t = local(
            vec![
                reply("end_turn", vec![text(r)]),
                reply("end_turn", vec![text("Done.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.run("[Your owner says] make me 10 iron plates").await;
        assert_eq!(t.api.request_count(), if nudged { 2 } else { 1 }, "{r}");
        if nudged {
            assert_eq!(
                t.agent.history()[2]["content"],
                json!([{"type": "text", "text": NUDGE}])
            );
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_says_it_handed_items_over_without_calling_give_is_reminded_to_give_them()
 {
    let t = local(
        vec![
            reply("end_turn", vec![text("Gave you 6 wood.")]),
            reply(
                "tool_use",
                vec![call("t1", "give", json!({"item": "wood"}))],
            ),
            reply("end_turn", vec![text("Gave you 6 wood.")]),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Game events]\njob_done: mining wood -> {\"mined\":6,\"item\":\"wood\"}")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["give"]);
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": GIVE_NUDGE}])
    );
    // Once the give job is done, saying so is just the truth.
    t.run("[Game events]\njob_done: giving wood to you -> {\"given\":6,\"item\":\"wood\"}")
        .await;
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_more_than_its_give_handed_over_is_told_the_real_number_thanks_arent_nudged()
 {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text("I've made 10 iron plates and given them to you.")],
            ),
            reply(
                "end_turn",
                vec![text("Sorry, I gave you only 1 iron plate.")],
            ),
            // Thanks for earlier: no give this turn, but no nudge either.
            reply(
                "end_turn",
                vec![text("You're welcome, I have given you the plates.")],
            ),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Game events]\njob_done: giving iron-plate to you -> {\"item\":\"iron-plate\",\"given\":1,\"note\":\"Only 1 of the 10 iron-plate asked for\"}").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": give_count_nudge(1.0, "iron-plate")}])
    );
    assert_eq!(t.api.request_count(), 2);
    t.run("[Your owner says] thank you").await;
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn the_humor_setting_adds_a_personality_to_the_system_prompt_for_claude_and_local_models() {
    let done = || reply("end_turn", vec![text("Hi!")]);
    let t = setup(
        vec![done()],
        AgentConfig {
            manner: engineer_core::config::Manner::new("medium", Some(3)),
            ..claude_config("sonnet")
        },
    );
    t.run("[Your owner says] hi").await;
    assert!(
        t.api.request(0)["system"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with(&personality(Some(3)))
    );
    assert!(personality(Some(3)).contains("stranded"));
    let l = setup(
        vec![done()],
        AgentConfig {
            manner: engineer_core::config::Manner::new("medium", Some(0)),
            ..local_config("qwen3:4b-instruct", 16384, false)
        },
    );
    l.run("[Your owner says] hi").await;
    assert!(
        l.api.request(0)["system"]
            .as_str()
            .unwrap()
            .contains(&personality(Some(0)))
    );
    assert_ne!(
        prompt_fingerprint(Some(2), &catalog(), ""),
        prompt_fingerprint(Some(3), &catalog(), "")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_made_the_items_another_way_is_reminded_to_hand_them_over_turns_later() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "insert",
                    json!({"x": 1, "y": 1, "item": "stone", "count": 20}),
                )],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t2",
                    "take",
                    json!({"x": 1, "y": 1, "item": "stone-brick", "count": 10}),
                )],
            ),
            reply(
                "end_turn",
                vec![text("Took 10 stone bricks from the furnace.")],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t3",
                    "give",
                    json!({"item": "stone-brick", "count": 10}),
                )],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] give me 10 stone bricks").await;
    t.run("[Game events]\njob_done: putting stone -> {\"inserted\":20}")
        .await;
    t.run(
        "[Game events]\njob_done: taking -> {\"taken\":[{\"name\":\"stone-brick\",\"count\":10}]}",
    )
    .await;
    assert_eq!(t.hooks.tool_names(), vec!["insert", "take", "give"]);
    assert!(
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(HAND_OVER_NUDGE)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn i_still_dont_have_them_keeps_an_unfinished_give_request_open_a_new_request_closes_it() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "craft",
                    json!({"recipe": "firearm-magazine", "count": 10}),
                )],
            ),
            reply("end_turn", vec![text("Crafting them now.")]),
            // Nudged, it still only talks: the turn ends without the magazines handed over.
            reply("end_turn", vec![text("They're queued.")]),
            // The owner complains: the request is still open, so talk gets the nudge again.
            reply("end_turn", vec![text("Sorry about that!")]),
            reply(
                "tool_use",
                vec![call(
                    "t2",
                    "give",
                    json!({"item": "firearm-magazine", "count": 10}),
                )],
            ),
            // A new request closes it: talk only gets the usual request nudge, not the hand-over one.
            reply("end_turn", vec![text("On it.")]),
            reply(
                "tool_use",
                vec![call("t3", "mine", json!({"name": "wood"}))],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make 10 firearm magazine and give to me")
        .await;
    t.run("[Your owner says] i still dont have the firearm magazines")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["craft", "give"]);
    t.run("[Your owner says] chop some trees").await;
    let all = engineer_core::wire::stringify(&Value::Array(t.agent.history()));
    assert_eq!(all.split(HAND_OVER_NUDGE).count() - 1, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_models_repeated_lines_are_kept_once_saying_itll_wait_after_setting_a_reminder_isnt_nudged()
 {
    let looped = "I'll mine 3 trees.\n\nI'll then give the wood.\n\n".repeat(20);
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![
                    text(&looped),
                    call("t1", "remind_me", json!({"seconds": 30, "note": "check"})),
                ],
            ),
            reply("end_turn", vec![text("I'll wait for the reminder.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get wood").await;
    assert_eq!(
        t.hooks.said_texts()[0],
        "I'll mine 3 trees.\n\nI'll then give the wood."
    );
    assert_eq!(t.api.request_count(), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_answers_a_request_with_chat_only_is_told_to_start_it_chat_isnt() {
    let t = local(
        vec![
            reply("end_turn", vec![text("Thanks for asking! I'm doing well.")]),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "wood", "count": 10}))],
            ),
            reply("end_turn", vec![text("Glad you like it!")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] collect 10 wood and put it in a chest")
        .await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": REQUEST_NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["mine"]);
    t.run("[Your owner says] i see the wood now").await;
    assert_eq!(t.api.request_count(), 3); // no nudge for chat
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_goes_silent_mid_request_is_told_to_go_on() {
    // Live Qwen3.5-9B: recipes and find, then a reply of only reasoning, and the request just stopped.
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("t1", "find", json!({"name": "stone", "limit": 5}))],
            ),
            reply(
                "end_turn",
                vec![
                    json!({"type": "thinking", "thinking": "Now place a furnace.", "signature": ""}),
                ],
            ),
            reply(
                "tool_use",
                vec![call("t2", "mine", json!({"name": "stone", "count": 20}))],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    assert_eq!(t.hooks.tool_names(), vec!["find", "mine"]);
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"] == json!([{"type": "text", "text": SILENT_NUDGE}]))
    );
    // (The mine job ends the turn: no fourth request.)
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_saying_following_you_is_nudged_and_a_bare_tool_name_as_the_reply_is_run_as_that_tool()
 {
    let t = local(
        vec![
            reply("end_turn", vec![text("Following you.")]),
            reply("end_turn", vec![text("follow_me")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] come over here").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["follow_me"]);
    assert_eq!(t.agent.history()[3]["content"][0]["type"], "tool_use");
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_going_silent_after_taking_gear_it_was_asked_to_equip_is_nudged_once() {
    // Live Qwen3.5-9B: walk_to the chest, then on the job_done wake took the armor and replied with nothing.
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("t1", "walk_to", json!({"x": 5.5, "y": 0.5}))],
            ),
            reply(
                "tool_use",
                vec![call("t2", "take", json!({"item": "mech-armor"}))],
            ),
            reply("end_turn", vec![text("\n\n")]),
            reply("end_turn", vec![text("")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] equip yourself for combat, the gear is in the chest")
        .await;
    t.run("[Events]\njob_done: walking to the chest").await;
    let nudges = t
        .agent
        .history()
        .iter()
        .filter(|m| m["content"] == json!([{"type": "text", "text": SILENT_NUDGE}]))
        .count();
    assert_eq!(nudges, 1);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_to_be_fortifying_with_no_tool_called_is_nudged_once() {
    // Live Qwen3.5-9B: "I'm fortifying the base ... right now." and no tool, so nothing happened and the turn ended.
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "I'm fortifying the base at (27.5, 0.5) with turrets and walls right now.",
                )],
            ),
            reply(
                "tool_use",
                vec![call("t1", "walk_to", json!({"x": 27.5, "y": 0.5}))],
            ),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] the natives are about to attack the base at (27.5,0.5), defend it")
        .await;
    let nudges = t
        .agent
        .history()
        .iter()
        .filter(|m| {
            let c = m["content"].to_string();
            c.contains(NUDGE) || c.contains(REQUEST_NUDGE)
        })
        .count();
    assert_eq!(nudges, 1);
    assert_eq!(t.hooks.tool_names(), vec!["walk_to"]);
}

#[tokio::test(flavor = "current_thread")]
async fn take_all_is_refused_unless_the_owner_asked_for_everything() {
    // Live Qwen3.5-9B emptied a chest of armors, capsules and ammo with take all=true after being told to arm.
    // (The frozen catalog has no `all`: what is checked is whether the app's refusal is the answer.)
    async fn refused(owner: &str, name: &str, input: Value) -> bool {
        let t = local(
            vec![
                reply("tool_use", vec![call("t1", name, input)]),
                reply("end_turn", vec![text("Done.")]),
            ],
            "qwen3:4b-instruct",
        );
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(owner).await;
        serde_json::to_string(&t.agent.history())
            .unwrap()
            .contains("didn't ask you to take everything")
    }
    // The same inside a chain of steps, in the queue, and in steps in the queue.
    let steps = json!({"steps": [{"action": "walk_to", "x": 1, "y": 1}, {"action": "take", "x": 1, "y": 2, "all": true}]});
    for (name, input) in [
        ("take", json!({"x": -2.5, "y": 7.5, "all": true})),
        ("steps", steps.clone()),
        (
            "queue",
            json!({"action": "add", "tool": "take", "args": {"x": 1, "y": 2, "all": true}}),
        ),
        ("queue", json!({"tool": "steps", "args": steps})),
    ] {
        let equip = "[Your owner says] equip yourself and clear the nests";
        assert!(refused(equip, name, input.clone()).await, "{name} {input}");
        let all = "[Your owner says] take everything from that chest";
        assert!(!refused(all, name, input.clone()).await, "{name} {input}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn after_a_goal_starts_active_a_local_models_ill_reply_ends_the_turn_status_or_blocked_still_nudges()
 {
    async fn run(goal: Value, status: &'static str) -> usize {
        let t = local(
            vec![
                reply("tool_use", vec![call("g", "goal", goal)]),
                reply(
                    "end_turn",
                    vec![text(
                        "The automation is already active. I'll keep an eye on it.",
                    )],
                ),
                reply("end_turn", vec![text("I'll wait for it.")]),
            ],
            "qwen3:4b-instruct",
        );
        *t.hooks.handler.borrow_mut() = Box::new(move |_, _| {
            Ok(ToolResult::Ok(
                json!({"id": "g1", "item": "iron-gear-wheel", "status": status}),
            ))
        });
        t.run("[Your owner says] automate gears").await;
        count_apps(&t.agent.history())
    }
    assert_eq!(
        run(
            json!({"action": "add", "item": "iron-gear-wheel"}),
            "ACTIVE"
        )
        .await,
        0
    );
    assert_eq!(run(json!({"item": "iron-gear-wheel"}), "ACTIVE").await, 0);
    assert_eq!(
        run(json!({"action": "resume", "id": "g1"}), "ACTIVE").await,
        0
    );
    assert_eq!(
        run(json!({"action": "status", "id": "g1"}), "ACTIVE").await,
        1
    );
    assert_eq!(
        run(
            json!({"action": "add", "item": "iron-gear-wheel"}),
            "BLOCKED"
        )
        .await,
        1
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_it_filled_a_chest_without_calling_insert_is_told_to_insert() {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "I've filled the wooden chest with wood from the trees.",
                )],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 20}),
                )],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Game events]\njob_done: mining wood -> {\"mined\":19,\"item\":\"wood\"}")
        .await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": INSERT_NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["insert"]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_curly_apostrophe_counts_as_announcing_and_keep_filling_it_counts_as_a_request() {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "Thanks! I’ll start filling the chest with wood right away.",
                )],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 1000}),
                )],
            ),
            reply("end_turn", vec![text("On it, filling now")]),
            reply(
                "tool_use",
                vec![call(
                    "t2",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 1000}),
                )],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] keep filling it with wood").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    t.run("[Your owner says] you're not doing anything").await;
    assert_eq!(t.hooks.tool_names(), vec!["insert", "insert"]);
}

/// Stop and a cleared chat leave nothing of the request behind: a later wake isn't held to it.
#[tokio::test(flavor = "current_thread")]
async fn after_a_stop_or_a_clear_no_nudge_is_about_the_old_request() {
    for clear in [false, true] {
        for asked in [
            "[Your owner says] give me 10 iron plates",
            "[Your owner says] defend the mine at 10,10",
            "[Your owner says] this chest is yours",
            "[Your owner says] make 10 bricks",
        ] {
            let started = || {
                reply(
                    "tool_use",
                    vec![call("t1", "walk_to", json!({"x": 5, "y": 5}))],
                )
            };
            let after = vec![
                call("t2", "place", json!({"item": "gun-turret", "x": 1, "y": 1})),
                call(
                    "t3",
                    "goal",
                    json!({"action": "add", "item": "stone-brick", "rate": 10}),
                ),
            ];
            let t = local(
                vec![
                    started(),
                    reply("tool_use", after),
                    reply("end_turn", vec![text("Fine.")]),
                ],
                "qwen3:8b",
            );
            t.run(asked).await;
            if clear {
                t.agent.reset().unwrap();
            } else {
                t.agent.stopped();
            }
            t.run("[Game events]\nresearch_finished: steel").await;
            // (A stop says it was one, and nothing else of the app's follows.)
            let mut said = t.agent.history();
            said.retain(|m| {
                !m["content"][0]["text"]
                    .as_str()
                    .is_some_and(|x| x.starts_with("[App] Your owner stopped"))
            });
            let now = json!(said).to_string();
            for old in ["[App]", "Your owner asked"] {
                assert!(!now.contains(old), "{asked} (clear: {clear}): {now}");
            }
        }
    }
}

/// A hosted OpenAI-compatible model is a capable one: it takes plain requests, and none of a small model's rules hold it back.
#[tokio::test(flavor = "current_thread")]
async fn a_hosted_model_is_not_held_to_a_small_models_rules() {
    let config = |url: &str| AgentConfig {
        provider: Some("openai".into()),
        local: None,
        openai: Some(LocalModel {
            url: Some(url.into()),
            ..local_model("gpt-5", 200_000, false)
        }),
        ..local_config("", 0, false)
    };
    let replies = || {
        vec![
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "place",
                    json!({"item": "gun-turret", "x": 1, "y": 1}),
                )],
            ),
            reply("end_turn", vec![text("I'll look at the ore next.")]),
            reply("end_turn", vec![text("Done.")]),
            reply("end_turn", vec![text("Done.")]),
        ]
    };
    for (url, small) in [
        ("https://openrouter.ai/api/v1", false),
        ("http://192.168.1.20:8000/v1", true),
    ] {
        let t = setup(replies(), config(url));
        t.run("[Your owner says] defend the mine at 10,10").await;
        assert_eq!(t.api.request(0)["model"], "gpt-5");
        let all = json!(t.agent.history()).to_string();
        assert_eq!(all.contains("fortify"), small, "{url}: {all}");
        assert_eq!(t.api.request_count() > 2, small, "{url}: {all}");
    }
}

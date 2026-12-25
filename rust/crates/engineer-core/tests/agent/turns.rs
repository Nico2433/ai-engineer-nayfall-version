//! A turn's tool calls, stops and the history it leaves.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn a_turn_runs_tools_speaks_progress_and_final_text_and_keeps_history_append_only() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![
                json!({"type": "thinking", "thinking": "Checking the area.", "signature": "s"}),
                call("t1", "observe", json!({"radius": 16})),
            ],
        ),
        reply("end_turn", vec![text("There's iron to the east.")]),
    ]);
    t.hooks
        .inbox
        .borrow_mut()
        .push("[Your owner says] also grab wood".into());
    t.run("[Your owner says] what's around?").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![("observe".to_string(), json!({"radius": 16}))]
    );
    assert_eq!(
        *t.hooks.said.borrow(),
        vec![
            ("Checking the area.".to_string(), true),
            ("There's iron to the east.".to_string(), false)
        ]
    );
    let (first, second) = (t.api.request(0), t.api.request(1));
    assert_eq!(first["model"], "claude-opus-5-6");
    assert_eq!(
        first["thinking"],
        json!({"type": "adaptive", "display": "updates", "block_binding": {"prefix_mismatch_behavior": "drop_block"}})
    );
    assert_eq!(first["fallbacks"], "default");
    assert_eq!(
        first["system"][0]["cache_control"],
        json!({"type": "ephemeral", "ttl": "1h"})
    );
    assert_eq!(first["cache_control"], json!({"type": "ephemeral"}));
    assert_eq!(
        first["context_management"]["edits"][0]["trigger"],
        json!({"type": "input_tokens", "value": COMPACT_AT})
    );
    assert!(
        first["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["eager_input_streaming"] == true)
    );
    let n = first["messages"].as_array().unwrap().len();
    assert_eq!(
        second["messages"].as_array().unwrap()[..n],
        first["messages"].as_array().unwrap()[..]
    );
    let results = &second["messages"].as_array().unwrap().last().unwrap()["content"];
    assert!(results[0]["type"] == "tool_result" && results[0]["tool_use_id"] == "t1");
    assert_eq!(
        results[1],
        json!({"type": "text", "text": "[New message: the current request] [Your owner says] also grab wood"})
    );
    assert_eq!(t.saved().len(), 4);
}

#[test]
fn one_hour_cache_writes_cost_2x_input_five_minute_writes_1_25x() {
    let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 2_000_000,
        "cache_creation": {"ephemeral_1h_input_tokens": 1_000_000, "ephemeral_5m_input_tokens": 1_000_000}});
    // Sonnet: 1M * $4 (1 hour) + 1M * $2.50 (5 minutes)
    assert!((cost_of("claude-sonnet-5-5", "sonnet", Some(&usage)) - 6.5).abs() < 1e-9);
}

#[tokio::test(flavor = "current_thread")]
async fn invalid_tool_input_goes_back_to_claude_without_running_the_tool() {
    let t = claude(vec![
        reply("tool_use", vec![call("t1", "walk_to", json!({"x": "far"}))]),
        reply("end_turn", vec![text("ok")]),
    ]);
    t.run("go").await;
    assert!(t.hooks.tools.borrow().is_empty());
    let last = t.api.request(1)["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["content"][0]["is_error"], true);
}

#[tokio::test(flavor = "current_thread")]
async fn haiku_skips_betas_it_doesnt_support_and_a_refusal_gets_a_polite_reply() {
    let t = setup(vec![reply("refusal", vec![])], claude_config("haiku"));
    t.run("hi").await;
    let r = t.api.request(0);
    assert_eq!(
        r["thinking"],
        json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}})
    );
    assert_eq!(
        r["betas"],
        json!(["compact-2026-01-12", "thinking-binding-controls-2026-08-01"])
    );
    assert!(t.hooks.said_texts()[0].contains("can't help"));
}

#[tokio::test(flavor = "current_thread")]
async fn stopping_mid_turn_answers_every_pending_tool_call_so_the_conversation_stays_valid() {
    let t = claude(vec![reply(
        "tool_use",
        vec![
            call("a", "mine", json!({"name": "iron-ore"})),
            call("b", "craft", json!({"recipe": "iron-gear-wheel"})),
        ],
    )]);
    let signal = Signal::new();
    let s2 = signal.clone();
    *t.hooks.handler.borrow_mut() = Box::new(move |name, _| {
        s2.abort();
        Ok(ToolResult::Ok(json!({"started": name})))
    });
    t.agent
        .run("go", &t.hooks, &signal, TurnRecord::default())
        .await
        .unwrap();
    let saved = t.saved();
    let results = saved.last().unwrap()["content"].as_array().unwrap().clone();
    assert_eq!(
        results
            .iter()
            .map(|r| r["tool_use_id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("a"), json!("b")]
    );
    assert!(results[1]["content"].as_str().unwrap().contains("Stopped"));
}

#[tokio::test(flavor = "current_thread")]
async fn only_one_job_starts_per_response_other_tools_still_run() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![
                call("a", "take", json!({"x": 1, "y": 1})),
                call("b", "inventory", json!({})),
                call("c", "take", json!({"x": 2, "y": 2})),
            ],
        ),
        reply("end_turn", vec![]),
    ]);
    t.run("go").await;
    assert_eq!(t.hooks.tool_names(), vec!["take", "inventory"]);
    let results = t.saved()[2]["content"].clone();
    assert!(results[2]["tool_use_id"] == "c" && results[2]["is_error"] == true);
    assert!(
        results[2]["content"]
            .as_str()
            .unwrap()
            .contains("already started a job")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_research_that_failed_isnt_run_again_in_the_same_turn_and_repeating_it_ends_the_turn() {
    let again = || {
        reply(
            "tool_use",
            vec![call("r", "research", json!({"technology": "red-science"}))],
        )
    };
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "research", json!({"technology": "red-science"}))],
        ),
        again(),
        again(),
        again(),
        reply("end_turn", vec![text("never asked for")]),
    ]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Err("Unknown technology red-science.".into())));
    t.run("research red science").await;
    assert_eq!(t.hooks.tools.borrow().len(), 1);
    assert_eq!(t.api.request_count(), 4);
    let repeated = t.saved()[4]["content"][0].clone();
    assert_eq!(repeated["is_error"], true);
    assert!(
        repeated["content"]
            .as_str()
            .unwrap()
            .contains("You already tried exactly this")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn after_a_stop_a_call_that_failed_earlier_in_the_turn_is_asked_of_the_game_again() {
    let research = call("r", "research", json!({"technology": "automation"}));
    let mut research2 = research.clone();
    research2["id"] = json!("r2");
    let t = claude(vec![
        reply("tool_use", vec![research]),
        reply("tool_use", vec![call("s", "stop", json!({}))]),
        reply("tool_use", vec![research2]),
        reply("end_turn", vec![text("Researching.")]),
    ]);
    let mut busy = true;
    *t.hooks.handler.borrow_mut() = Box::new(move |name, _| {
        if name == "stop" {
            busy = false;
            return Ok(ToolResult::Ok(json!({"stopped": "mining"})));
        }
        Ok(if busy {
            ToolResult::Err("Busy.".into())
        } else {
            ToolResult::Ok(json!({"researching": "automation"}))
        })
    });
    t.run("[Your owner says] research automation").await;
    assert_eq!(t.hooks.tool_names(), vec!["research", "stop", "research"]);
    let saved = t.saved();
    let c = &saved[saved.len() - 2]["content"][0];
    assert!(c["tool_use_id"] == "r2" && c["content"] == r#"{"researching":"automation"}"#);
}

#[tokio::test(flavor = "current_thread")]
async fn asked_to_bring_more_ore_than_is_mined_by_hand_a_refused_mine_runs_give_instead() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "mine", json!({"name": "iron-ore", "count": 20}))],
        ),
        reply("end_turn", vec![text("I'm building a drill for it.")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|name, _| {
        Ok(ToolResult::Err(if name == "mine" {
            "Not more than 10 iron-ore by hand: call give or insert instead".into()
        } else {
            "Not started yet: you're building a drill and chest for iron-ore".into()
        }))
    });
    t.run("[Your owner says] bring me 20 iron ore").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![
            ("mine".to_string(), json!({"name": "iron-ore", "count": 20})),
            ("give".to_string(), json!({"item": "iron-ore", "count": 20}))
        ]
    );
    assert!(
        t.saved()[2]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("you called give instead: Not started yet")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn any_call_that_failed_isnt_run_again_in_the_same_turn() {
    let again = || {
        reply(
            "tool_use",
            vec![call(
                "g",
                "goal",
                json!({"action": "add", "item": "copper-ore", "per_minute": 15}),
            )],
        )
    };
    let t = claude(vec![
        again(),
        again(),
        again(),
        again(),
        reply("end_turn", vec![text("never asked for")]),
    ]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Err("copper-ore is mined, not made".into())));
    t.run("automate copper").await;
    assert_eq!(t.hooks.tools.borrow().len(), 1);
    assert_eq!(t.api.request_count(), 4);
}

#[test]
fn steps_are_validated_against_the_schema_of_each_steps_tool() {
    let c = catalog();
    assert_eq!(c.validate("steps", &json!({"steps": [{"action": "place", "item": "stone-furnace", "x": 1, "y": 2}, {"action": "insert", "x": 1, "y": 2, "item": "coal"}]})), None);
    assert!(
        c.validate("steps", &json!({"steps": []}))
            .unwrap()
            .contains("1 to 20")
    );
    assert!(
        c.validate("steps", &json!({"steps": [{"action": "follow_me"}]}))
            .unwrap()
            .contains("action must be one of")
    );
    assert_eq!(
        c.validate(
            "steps",
            &json!({"steps": [{"action": "place", "item": "stone-furnace", "x": 1}]})
        )
        .as_deref(),
        Some("step 1 (place): Missing y")
    );
    assert!(
        c.validate(
            "steps",
            &json!({"steps": [{"action": "take", "x": 1, "y": 2, "radius": 3}]})
        )
        .unwrap()
        .contains("Unknown argument radius")
    );
    assert!(c.job_names.contains("steps"));
}

#[test]
fn a_conversation_left_with_unanswered_tool_calls_is_repaired_on_load_by_appending() {
    let t = claude(vec![]);
    std::fs::write(
        t.dir.join("save-1.json"),
        json!([user("hi"), {"role": "assistant", "content": [call("x", "observe", json!({}))]}])
            .to_string(),
    )
    .unwrap();
    let agent = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    let h = agent.history();
    assert_eq!(h.len(), 3);
    assert!(h[2]["content"][0]["tool_use_id"] == "x" && h[2]["content"][0]["is_error"] == true);
    assert!(agent.interrupted);
}

#[tokio::test(flavor = "current_thread")]
async fn thinking_saved_under_an_older_system_prompt_is_removed_once_the_conversation_is_kept() {
    let t = claude(vec![reply("end_turn", vec![text("Still here.")])]);
    let thinking = json!({"type": "thinking", "thinking": "", "signature": "old"});
    std::fs::write(
        t.dir.join("save-1.json"),
        json!([user("hi"), {"role": "assistant", "content": [thinking, text("Hello!")]}, user("again"), {"role": "assistant", "content": [thinking]}]).to_string(),
    )
    .unwrap();
    let agent = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(agent.history()[1]["content"], json!([text("Hello!")]));
    // (A reply of thinking alone is nothing to send: it goes.)
    assert_eq!(agent.history().len(), 3);
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(t.dir.join("save-1.json")).unwrap()).unwrap();
    assert!(file["fingerprint"].is_string());

    agent
        .run(
            "[Your owner says] hi",
            &t.hooks,
            &Signal::new(),
            TurnRecord::default(),
        )
        .await
        .unwrap();
    let request = t.api.request(0);
    assert_eq!(
        request["thinking"]["block_binding"],
        json!({"prefix_mismatch_behavior": "drop_block"})
    );
    assert!(
        request["betas"]
            .as_array()
            .unwrap()
            .contains(&json!("thinking-binding-controls-2026-08-01"))
    );

    // Loading again with the same prompt changes nothing.
    let again = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(again.history(), agent.history());
}

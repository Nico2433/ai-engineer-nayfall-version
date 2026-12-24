//! A local model's window, reasoning and cut-off replies.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn without_cheats_a_local_model_isnt_offered_them_and_a_call_to_one_is_refused() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("c", "run_lua", json!({"code": "return 1"}))],
            ),
            reply("end_turn", vec![text("ok")]),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Your owner says] hi").await;
    let r = t.api.request(0);
    assert!(
        !r["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "run_lua")
    );
    assert!(
        !r["system"]
            .as_str()
            .unwrap()
            .contains("Options your owner turned on")
    );
    assert!(t.hooks.tools.borrow().is_empty());
}

#[test]
fn a_local_model_is_sent_the_turns_since_its_owners_last_two_requests_without_earlier_talk_only_replies()
 {
    let m = vec![
        user("[Your owner says] hi"),
        assistant("Hello."),
        user("[Your owner says] get wood"),
        assistant("I'll get wood."),
        user(NUDGE),
        assistant("I will now chop trees."),
        user("[Your owner says] do it"),
        json!({"role": "assistant", "content": [call("t1", "mine", json!({"name": "wood"}))]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "{}"}]}),
        user("[Game events]\njob_done: mining wood"),
        assistant("I'll give it to you."),
        user(NUDGE),
    ];
    let mut merged = m[8]["content"].as_array().unwrap().clone();
    merged.push(json!({"type": "text", "text": "[Game events]\njob_done: mining wood"}));
    assert_eq!(
        local_history(&m, 100_000, &latest()),
        vec![
            json!({"role": "user", "content": [{"type": "text", "text": "[Your owner says] get wood"}, {"type": "text", "text": "[Your owner says] do it"}]}),
            m[7].clone(),
            json!({"role": "user", "content": merged}),
            // The current turn is sent whole, nudge included.
            m[10].clone(),
            m[11].clone(),
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn reasoning_a_local_model_returns_as_reply_text_is_left_out_of_the_chat_and_the_history() {
    let t = local(
        vec![reply(
            "tool_use",
            vec![
                text("Okay, let's see. The owner wants coal...\n</think>\n\n"),
                call("t1", "mine", json!({"name": "coal"})),
            ],
        )],
        "qwen3:4b",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.api.request(0)["thinking"], json!({"type": "disabled"}));
    assert_eq!(t.api.request(0)["max_tokens"], 2048);
    assert!(t.hooks.said.borrow().is_empty());
    assert_eq!(
        t.agent.history()[1]["content"],
        json!([call("t1", "mine", json!({"name": "coal"}))])
    );
    assert_eq!(
        without_reasoning(&[text("thinking...</think>\nOn it.")]),
        vec![text("On it.")]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_reply_cut_off_before_any_text_or_tool_call_is_reported_instead_of_ending_silently() {
    let t = claude(vec![reply(
        "max_tokens",
        vec![json!({"type": "thinking", "thinking": "", "signature": "s"})],
    )]);
    t.run("[Your owner says] build a base").await;
    assert_eq!(
        *t.hooks.said.borrow(),
        vec![(
            "I ran out of room while thinking and didn't get to act. Try a simpler request."
                .to_string(),
            false
        )]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_while_thinking_is_retried_once_with_a_nudge() {
    let t = local(
        vec![
            reply(
                "max_tokens",
                vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
            ),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
        ],
        "qwen3.5:9b",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .all(|(s, _)| !s.contains("ran out of room"))
    );
    let second = t.api.request(1).to_string();
    assert!(second.contains("Your reasoning ran too long"));
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"].to_string().contains("t1"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_twice_on_an_open_request_gets_one_more_try_with_thinking_off() {
    let cut = || {
        reply(
            "max_tokens",
            vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
        )
    };
    let t = setup(
        vec![
            cut(),
            cut(),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
        ],
        local_config("qwen3.5:9b", 16384, true),
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.api.request(1)["thinking"]["type"], "enabled");
    assert_eq!(t.api.request(2)["thinking"], json!({"type": "disabled"}));
    assert!(
        t.api
            .request(2)
            .to_string()
            .contains("Your reasoning ran too long")
    );
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .all(|(s, _)| !s.contains("ran out of room"))
    );
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"].to_string().contains("t1"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_three_times_still_says_so() {
    let cut = || {
        reply(
            "max_tokens",
            vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
        )
    };
    let t = setup(
        vec![cut(), cut(), cut(), reply("end_turn", vec![text("Okay.")])],
        local_config("qwen3.5:9b", 16384, true),
    );
    t.run("[Your owner says] get coal").await;
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .any(|(s, _)| s.contains("ran out of room"))
    );
}

#[test]
fn recent_turns_keeps_the_newest_whole_turns_that_fit_and_always_the_current_one() {
    let input = |s: &str| user(s);
    let rep = |id: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "observe", "input": {}}]});
    let result = |id: &str| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "x".repeat(300)}]});
    let m = vec![
        input("one"),
        rep("a"),
        result("a"),
        input("two"),
        rep("b"),
        result("b"),
        input("three"),
    ];
    assert_eq!(recent_turns(&m, 1_000_000), m);
    // Room for turns two and three but not one: the cut lands on an input, never on tool results.
    assert_eq!(recent_turns(&m, 200), m[3..].to_vec());
    // Too small for anything: the current turn is still sent.
    assert_eq!(recent_turns(&m, 1), m[6..].to_vec());
}

#[tokio::test(flavor = "current_thread")]
async fn a_16k_local_context_with_thinking_on_still_finishes_a_turn_with_a_tool_call() {
    let t = setup(
        vec![
            reply(
                "tool_use",
                vec![call("g", "goal", json!({"item": "stone-brick"}))],
            ),
            reply("end_turn", vec![text("I set up a goal for stone bricks.")]),
        ],
        local_config("local-model", 16384, true),
    );
    assert!(t.agent.local_room() < MIN_ROOM);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Ok(ToolResult::Ok(json!({"id": "g1"}))));
    t.run("[Your owner says] automate stone bricks").await;
    assert_eq!(
        t.hooks.said_texts(),
        vec!["I set up a goal for stone bricks."]
    );
    // The next request still carries the conversation.
    assert!(t.api.request(1)["messages"].as_array().unwrap().len() > 1);
}

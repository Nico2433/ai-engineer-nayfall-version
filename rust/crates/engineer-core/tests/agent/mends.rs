//! What may stand in a conversation: empty replies, calls cut by the reply limit, repeated call ids.
use super::*;
use crate::common::http::{Reply, serve};
use engineer_core::anthropic::AnthropicApi;
use engineer_core::api::MessagesApi;
use engineer_core::openai::OpenAiApi;
use engineer_core::prompt::WorldFacts;

fn openai_config() -> AgentConfig {
    AgentConfig {
        provider: Some("openai".into()),
        ..local_config("gpt-x", 32768, false)
    }
}

/// Whether some assistant message has nothing a server takes.
fn has_empty_reply(messages: &[Value]) -> bool {
    messages.iter().any(|m| {
        m["role"] == "assistant"
            && m["content"].as_array().is_some_and(|c| {
                c.iter().all(|b| match b["type"].as_str() {
                    Some("text") => b["text"].as_str().unwrap_or("").trim().is_empty(),
                    Some("thinking") => true,
                    _ => false,
                })
            })
    })
}

fn ids(messages: &[Value], kind: &str, key: &str) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == kind)
        .map(|b| b[key].as_str().unwrap().to_string())
        .collect()
}

/// The app started again over the same files.
fn again(t: &T, config: AgentConfig) -> Agent {
    Agent::new(
        t.api.clone(),
        config,
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap()
}

/// The saved conversation, edited.
fn edit_file(t: &T, edit: impl FnOnce(&mut Vec<Value>)) {
    let file = t.agent.file();
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    edit(saved["messages"].as_array_mut().unwrap());
    std::fs::write(file, saved.to_string()).unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn an_empty_reply_never_enters_the_conversation() {
    let thought = json!({"type": "thinking", "thinking": "hm", "signature": ""});
    for (config, empty) in [
        (claude_config("opus"), vec![]),
        (claude_config("opus"), vec![text("  ")]),
        (claude_config("opus"), vec![thought.clone()]),
        (openai_config(), vec![thought]),
    ] {
        let t = setup(
            vec![
                reply("end_turn", empty),
                reply("end_turn", vec![text("a")]),
                reply("end_turn", vec![text("b")]),
            ],
            config,
        );
        t.run("how are you?").await;
        t.run("and now?").await;
        for i in 0..t.api.request_count() {
            let sent = t.api.request(i)["messages"].as_array().unwrap().clone();
            assert!(!has_empty_reply(&sent), "request {i}: {sent:?}");
        }
        assert!(!has_empty_reply(&t.saved()));
    }
}

/// A conversation an earlier version wrote: the empty reply goes, the rest stays.
#[tokio::test(flavor = "current_thread")]
async fn a_saved_empty_reply_is_taken_out_at_load() {
    let t = claude(vec![reply("end_turn", vec![text("a")])]);
    t.run("how are you?").await;
    let had = t.agent.history();
    edit_file(&t, |m| {
        m.insert(1, json!({"role": "assistant", "content": []}));
        m.insert(2, json!({"role": "user", "content": [{"type": "text", "text": "[App] You ended without answering."}]}));
    });
    let loaded = again(&t, claude_config("opus")).history();
    assert!(!has_empty_reply(&loaded), "{loaded:?}");
    assert_eq!(loaded.len(), had.len() + 1);
    assert_eq!(loaded[0], had[0]);
    assert_eq!(loaded.last(), had.last());
    assert_eq!(t.saved(), loaded);
}

#[tokio::test(flavor = "current_thread")]
async fn repeated_call_ids_get_ids_of_our_own_and_survive_a_restart() {
    let t = setup(
        vec![
            reply("tool_use", vec![call("call_0", "inventory", json!({}))]),
            reply("end_turn", vec![text("a")]),
            reply("tool_use", vec![call("call_0", "inventory", json!({}))]),
            reply("end_turn", vec![text("b")]),
        ],
        openai_config(),
    );
    t.run("what have you got?").await;
    t.run("and now?").await;
    let before = t.agent.history();
    let calls = ids(&before, "tool_use", "id");
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0], calls[1]);
    assert_eq!(ids(&before, "tool_result", "tool_use_id"), calls);
    assert_eq!(again(&t, openai_config()).history().len(), before.len());

    // A file written with the repeated ids is mended, not replaced by a summary.
    edit_file(&t, |m| {
        let second = m
            .iter()
            .rposition(|m| m["content"][0]["type"] == "tool_use");
        let second = second.unwrap();
        m[second]["content"][0]["id"] = json!("call_0");
        m[second + 1]["content"][0]["tool_use_id"] = json!("call_0");
    });
    let loaded = again(&t, openai_config()).history();
    assert_eq!(loaded.len(), before.len());
    let calls = ids(&loaded, "tool_use", "id");
    assert_ne!(calls[0], calls[1]);
    assert_eq!(ids(&loaded, "tool_result", "tool_use_id"), calls);
}

/// A reply cut in the middle of a tool call: the model is told, and the same request isn't sent again.
async fn cut_call(replies: Vec<Reply>, api: impl FnOnce(&str) -> Rc<dyn MessagesApi>) {
    tokio::task::LocalSet::new()
        .run_until(async {
            let server = serve(replies).await;
            let dir = TempDir::new("cut");
            let agent = Agent::new(
                api(&server.url),
                openai_config(),
                dir.path(),
                "s",
                catalog(),
                None,
                None,
            )
            .unwrap();
            let hooks = TestHooks::new();
            agent
                .run(
                    "write a big script",
                    &hooks,
                    &Signal::new(),
                    TurnRecord::default(),
                )
                .await
                .unwrap();
            let seen = server.seen.borrow();
            assert_eq!(seen.len(), 2);
            assert_ne!(seen[0].body, seen[1].body);
            assert!(seen[1].body.contains("cut off"), "{}", seen[1].body);
        })
        .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cut_tool_call_is_said_to_a_chat_completions_model() {
    let chat = |finish: &str, message: Value| {
        Reply::json(
            200,
            &json!({"choices": [{"finish_reason": finish, "message": message}], "usage": {"prompt_tokens": 1, "completion_tokens": 1}}).to_string(),
        )
    };
    let cut = json!({"content": null, "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "lua", "arguments": "{\"code\": \"local a = "}}]});
    cut_call(
        vec![
            chat("length", cut),
            chat("stop", json!({"content": "Shorter, then."})),
        ],
        |url| Rc::new(OpenAiApi::new(&format!("{url}/v1"), None, None)),
    )
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cut_tool_call_is_said_to_a_model_on_claudes_stream() {
    let stream = |block: Value, delta: Value, stop: &str| {
        let events = [
            json!({"type": "message_start", "message": {"role": "assistant", "content": [], "usage": {"input_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": block}),
            json!({"type": "content_block_delta", "index": 0, "delta": delta}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 1}}),
            json!({"type": "message_stop"}),
        ];
        let body: String = events
            .iter()
            .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
            .collect();
        Reply::sse(vec![body.into_bytes()])
    };
    cut_call(
        vec![
            stream(
                json!({"type": "tool_use", "id": "t1", "name": "lua", "input": {}}),
                json!({"type": "input_json_delta", "partial_json": "{\"code\": \"local a = "}),
                "max_tokens",
            ),
            stream(
                json!({"type": "text", "text": ""}),
                json!({"type": "text_delta", "text": "Shorter, then."}),
                "end_turn",
            ),
        ],
        |url| Rc::new(AnthropicApi::local(url, None)),
    )
    .await;
}

/// A world that hides a tool from a small model: a restart is no update, and the reasoning stays.
#[tokio::test(flavor = "current_thread")]
async fn a_restart_in_a_world_that_hides_a_tool_keeps_the_reasoning() {
    let config = || local_config("qwen3:4b", 32768, false);
    let facts = || WorldFacts {
        planet: Some("nauvis".into()),
        brief: Some("[World] Nauvis.".into()),
        unavailable: Some(vec!["mine_patch".to_string()]),
        ..Default::default()
    };
    let dir = TempDir::new("hidden");
    let thought = json!({"type": "thinking", "thinking": "hm", "signature": "s"});
    let api = FakeApi::new(vec![reply("end_turn", vec![thought, text("a")])]);
    let agent = || {
        Agent::new(
            api.clone(),
            config(),
            dir.path(),
            "s",
            catalog(),
            Some(facts()),
            None,
        )
        .unwrap()
    };
    let thinks = |a: &Agent| json!(a.history()).to_string().contains("\"thinking\"");
    let first = agent();
    first
        .run("hi", &TestHooks::new(), &Signal::new(), Default::default())
        .await
        .unwrap();
    assert!(thinks(&first));
    assert!(thinks(&agent()));
}

/// The limit cuts only the last call: a broken one before it is refused as any, and nothing of the reply runs.
async fn broken_before_the_cut(cut: Reply, api: impl FnOnce(&str) -> Rc<dyn MessagesApi>) {
    tokio::task::LocalSet::new()
        .run_until(async {
            let server = serve(vec![cut]).await;
            let api = api(&server.url);
            let request = json!({"model": "m", "max_tokens": 1, "messages": [{"role": "user", "content": "go"}]});
            let e = api.create(&request, &Signal::new()).await.unwrap_err();
            assert!(e.to_string().contains("valid JSON"), "{e}");
        })
        .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_broken_call_before_the_cut_one_is_refused_in_chat_completions() {
    let call = |id: &str, arguments: &str| json!({"id": id, "type": "function", "function": {"name": "mine", "arguments": arguments}});
    let message = json!({"content": null, "tool_calls": [call("c1", "{\"x\": 12"), call("c2", "{\"name\": \"co")]});
    let cut = Reply::json(
        200,
        &json!({"choices": [{"finish_reason": "length", "message": message}]}).to_string(),
    );
    broken_before_the_cut(cut, |url| {
        Rc::new(OpenAiApi::new(&format!("{url}/v1"), None, None))
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_broken_call_before_the_cut_one_is_refused_on_claudes_stream() {
    let block = |i: usize, json_text: &str| {
        [
            json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": format!("t{i}"), "name": "mine", "input": {}}}),
            json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": json_text}}),
            json!({"type": "content_block_stop", "index": i}),
        ]
    };
    let mut events = vec![json!({"type": "message_start", "message": {"content": []}})];
    events.extend(block(0, "{\"x\": 12"));
    events.extend(block(1, "{\"name\": \"co"));
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}}));
    events.push(json!({"type": "message_stop"}));
    let body: String = events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect();
    broken_before_the_cut(Reply::sse(vec![body.into_bytes()]), |url| {
        Rc::new(AnthropicApi::local(url, None))
    })
    .await;
}

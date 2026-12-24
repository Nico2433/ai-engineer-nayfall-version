//! Port of app/test/openai.test.ts (the TS tests inject a fake `fetch`; these run against a scripted local HTTP server).
mod common;
use common::TempDir;
use common::fakes::*;
use common::http::*;
use engineer_core::agent::*;
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::catalog::{Profile, create_backend};
use engineer_core::config::{Config, LocalModel, check_profile};
use engineer_core::failure::{FailureKind, Front};
use engineer_core::openai::*;
use engineer_core::runner::friendly;
use serde_json::{Value, json};
use std::rc::Rc;

#[test]
fn anthropic_messages_become_chat_completions_messages_tool_results_right_after_their_call() {
    let chat = to_chat(
        &json!({
            "model": "m", "max_tokens": 100, "system": "be useful",
            "tools": [{"name": "walk_to", "description": "Walk", "input_schema": {"type": "object"}}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "go"}]},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "hmm", "signature": ""},
                    {"type": "text", "text": "Walking."},
                    {"type": "tool_use", "id": "c1", "name": "walk_to", "input": {"x": 1, "y": 2}}]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "c1", "content": "blocked", "is_error": true},
                    {"type": "text", "text": "[New message: the current request] hurry"}]},
            ]
        }),
        None,
    );
    assert_eq!(
        chat["messages"],
        json!([
            {"role": "system", "content": "be useful"},
            {"role": "user", "content": "go"},
            {"role": "assistant", "content": "Walking.", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "walk_to", "arguments": "{\"x\":1,\"y\":2}"}}]},
            {"role": "tool", "tool_call_id": "c1", "content": "Error: blocked"},
            {"role": "user", "content": "[New message: the current request] hurry"},
        ])
    );
    assert_eq!(
        chat["tools"],
        json!([{"type": "function", "function": {"name": "walk_to", "description": "Walk", "parameters": {"type": "object"}}}])
    );
    assert!(chat.get("reasoning_effort").is_none());
    assert_eq!(
        to_chat(
            &json!({"model": "m", "max_tokens": 1, "messages": []}),
            Some("high")
        )["reasoning_effort"],
        "high"
    );
}

#[test]
fn a_chat_completions_reply_becomes_an_anthropic_message() {
    let m = from_chat(&json!({
        "model": "m",
        "choices": [{"finish_reason": "tool_calls", "message": {"content": "", "reasoning_content": "think", "tool_calls": [{"id": "t", "function": {"name": "mine", "arguments": "{\"name\":\"wood\"}"}}]}}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 3}
    }))
    .unwrap();
    assert_eq!(m["stop_reason"], "tool_use");
    assert_eq!(
        m["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["thinking", "tool_use"]
    );
    assert_eq!(m["content"][1]["input"], json!({"name": "wood"}));
    assert_eq!(m["usage"]["output_tokens"], 3);
    assert_eq!(
        from_chat(
            &json!({"choices": [{"finish_reason": "length", "message": {"content": "cut"}}]})
        )
        .unwrap()["stop_reason"],
        "max_tokens"
    );
    let bad = from_chat(&json!({"choices": [{"message": {"tool_calls": [{"id": "t", "function": {"name": "x", "arguments": "{oops"}}]}}]})).unwrap_err();
    assert!(bad.to_string().contains("valid JSON") && matches!(bad, ApiError::Other(_)));
}

#[tokio::test(flavor = "current_thread")]
async fn requests_go_to_chat_completions_with_the_key_and_http_errors_are_api_errors() {
    local(async {
        let server = serve(vec![sse_reply(json!({"content": "hi"}), "stop"), Reply::json(401, &json!({"error": {"message": "bad key"}}).to_string())]).await;
        let api = OpenAiApi::new(&format!("{}/v1/", server.url), Some("sk-x"), None);
        let params = json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hello"}]});
        let reply = api.create(&params, &Signal::new()).await.unwrap();
        assert!(reply["content"][0]["type"] == "text" && reply["content"][0]["text"] == "hi");
        let seen = server.seen.borrow()[0].clone();
        assert_eq!((seen.method.as_str(), seen.path.as_str()), ("POST", "/v1/chat/completions"));
        assert_eq!(seen.header("authorization").as_deref(), Some("Bearer sk-x"));
        let error = api.create(&params, &Signal::new()).await.unwrap_err();
        assert!(error.kind() == FailureKind::Key && error.to_string().contains("bad key"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_agent_on_an_openai_compatible_api_runs_tools_and_counts_as_paid_only_with_a_key() {
    local(async {
        let replies = vec![
            sse_reply(json!({"content": "", "tool_calls": [{"index": 0, "id": "a", "function": {"name": "inventory", "arguments": "{}"}}]}), "tool_calls"),
            sse_reply(json!({"content": "You have nothing."}), "stop"),
        ];
        let server = serve(replies).await;
        let dir = TempDir::new("openai");
        let model = LocalModel { url: Some(format!("{}/v1", server.url)), model: Some("m".into()), context: Some(16384), think: Some(false), ..Default::default() };
        let cfg = |m: LocalModel| AgentConfig { provider: Some("openai".into()), model: "sonnet".into(), manner: engineer_core::config::Manner::new("medium", None), openai: Some(m), ..Default::default() };
        let api: Rc<dyn MessagesApi> = Rc::new(OpenAiApi::new(&format!("{}/v1", server.url), None, None));
        let agent = Agent::new(api, cfg(model.clone()), dir.path(), "s", catalog(), None, None).unwrap();
        assert!(!agent.paid());
        let hooks = TestHooks::with(|name, _| Ok(ToolResult::Ok(json!({"tool": name}))));
        agent.run("[Your owner says] what do I have?", &hooks, &Signal::new(), TurnRecord::default()).await.unwrap();
        assert_eq!(hooks.said_texts(), vec!["You have nothing."]);
        let bodies: Vec<Value> = server.seen.borrow().iter().map(|s| serde_json::from_str(&s.body).unwrap()).collect();
        assert_eq!(bodies[1]["messages"].as_array().unwrap().last().unwrap(), &json!({"role": "tool", "tool_call_id": "a", "content": "{\"tool\":\"inventory\"}"}));
        assert!(!bodies[0]["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "run_lua"));
        let keyed_api: Rc<dyn MessagesApi> = Rc::new(OpenAiApi::new(&format!("{}/v1", server.url), Some("k"), None));
        let keyed = Agent::new(keyed_api, cfg(LocalModel { api_key: Some("k".into()), ..model }), dir.path(), "t", catalog(), None, None).unwrap();
        assert!(keyed.paid());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_chat_completions_gateway_uses_bearer_auth_and_local_model_settings() {
    local(async {
        let server = serve(vec![
            sse_reply(json!({"tool_calls": [{"index": 0, "id": "a", "function": {"name": "inventory", "arguments": "{}"}}]}), "tool_calls"),
            sse_reply(json!({"content": "You have nothing."}), "stop"),
        ]).await;
        let profile = check_profile(&json!({
            "name": "local-gateway", "backend": "local", "localApi": "chat-completions",
            "model": "qwen35-9b", "url": server.url, "think": false, "cheats": true,
        })).unwrap();
        let backend = create_backend(
            &Profile::Stored { label: "Gateway".into(), profile },
            Some("gateway-key"),
            &Config::default(),
        ).unwrap();
        let dir = TempDir::new("local-chat");
        let agent = Agent::new(backend.api, backend.settings, dir.path(), "s", catalog(), None, None).unwrap();
        assert!(!agent.paid());
        assert!(agent.cheats_setting());
        assert!(!agent.cheats()); // The server setting alone cannot enable map cheats.
        agent.set_map_cheats(true);
        let hooks = TestHooks::with(|name, _| Ok(ToolResult::Ok(json!({"tool": name}))));
        agent.run("[Your owner says] what do I have?", &hooks, &Signal::new(), TurnRecord::default()).await.unwrap();
        assert_eq!(hooks.said_texts(), vec!["You have nothing."]);
        let seen = server.seen.borrow();
        assert_eq!(seen.len(), 2);
        for req in &*seen {
            assert_eq!(req.path, "/v1/chat/completions");
            assert_eq!(req.header("authorization").as_deref(), Some("Bearer gateway-key"));
            assert!(req.header("x-api-key").is_none());
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["model"], "qwen35-9b");
            assert_eq!(body["chat_template_kwargs"], json!({"enable_thinking": false}));
            assert!(body["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "run_lua"));
        }
    }).await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_unreachable_server_is_a_connection_error_and_the_owner_is_told_which_address_to_check()
{
    local(async {
        // A port nothing listens on.
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let url = format!("http://127.0.0.1:{port}/v1");
        let error = OpenAiApi::new(&url, None, None)
            .create(
                &json!({"model": "m", "max_tokens": 1, "messages": []}),
                &Signal::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.kind(), FailureKind::Unreachable);
        assert!(
            friendly(
                &AgentError::Api(error.clone()),
                Some(&url),
                None,
                Front::Window
            )
            .contains(&format!("at {url}"))
        );
        assert!(!friendly(&AgentError::Api(error), None, None, Front::Window).contains("Ollama"));
    })
    .await;
}

fn sse_reply(delta: Value, finish: &str) -> Reply {
    Reply::sse(vec![
        (chunk(delta, Value::Null) + &chunk(json!({}), json!(finish)) + "data: [DONE]\n\n")
            .into_bytes(),
    ])
}

fn chunk(delta: Value, finish: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "c1", "model": "m", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
    )
}

fn chat_stream() -> String {
    [
        chunk(json!({"role": "assistant", "reasoning_content": "hm é"}), Value::Null),
        chunk(json!({"content": "Mining "}), Value::Null),
        chunk(json!({"content": "coal."}), Value::Null),
        chunk(json!({"tool_calls": [{"index": 0, "id": "call_1", "function": {"name": "mine", "arguments": ""}}]}), Value::Null),
        chunk(json!({"tool_calls": [{"index": 0, "function": {"arguments": "{\"name\":"}}]}), Value::Null),
        chunk(json!({"tool_calls": [{"index": 0, "function": {"arguments": "\"coal\"}"}}]}), Value::Null),
        chunk(json!({}), json!("tool_calls")),
        format!("data: {}\n\n", json!({"id": "c1", "choices": [], "usage": {"prompt_tokens": 12, "completion_tokens": 7}})),
        "data: [DONE]\n\n".to_string(),
    ]
    .concat()
}

fn run_stream(chunks: Vec<Vec<u8>>) -> Result<Value, ApiError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(local(async move {
        let server = serve(vec![Reply::sse(chunks)]).await;
        let api = OpenAiApi::new(&format!("{}/v1", server.url), Some("k"), Some("low"));
        let r = api.create(&json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}]}), &Signal::new()).await;
        let body: Value = serde_json::from_str(&server.seen.borrow()[0].body).unwrap();
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"], json!({"include_usage": true}));
        r
    }))
}

#[test]
fn a_chat_stream_assembles_text_reasoning_tool_calls_and_usage_in_any_fragmentation() {
    let text = chat_stream();
    let whole = run_stream(vec![text.clone().into_bytes()]).unwrap();
    assert_eq!(whole["stop_reason"], "tool_use");
    assert_eq!(
        whole["content"][0],
        json!({"type": "thinking", "thinking": "hm é", "signature": ""})
    );
    assert_eq!(whole["content"][1]["text"], "Mining coal.");
    assert_eq!(
        whole["content"][2],
        json!({"type": "tool_use", "id": "call_1", "name": "mine", "input": {"name": "coal"}})
    );
    assert_eq!(
        whole["usage"],
        json!({"input_tokens": 12, "output_tokens": 7})
    );
    // One byte per chunk splits multi-byte characters and event boundaries everywhere.
    let bytes: Vec<Vec<u8>> = text.bytes().map(|b| vec![b]).collect();
    assert_eq!(run_stream(bytes).unwrap(), whole);
    let thirds: Vec<Vec<u8>> = text.as_bytes().chunks(7).map(|c| c.to_vec()).collect();
    assert_eq!(run_stream(thirds).unwrap(), whole);
}

#[test]
fn a_chat_stream_that_ends_early_or_breaks_fails_closed() {
    let text = chat_stream();
    // Cut before the finish chunk: partial text and a half tool call must not become a reply.
    let cut = text.find("\"finish_reason\":\"tool_calls\"").unwrap();
    let early = run_stream(vec![text.as_bytes()[..cut].to_vec()]).unwrap_err();
    assert_eq!(early.kind(), FailureKind::Unreachable, "{early:?}");
    assert!(run_stream(vec![]).is_err());
    let garbage = run_stream(vec![b"data: {nope\n\n".to_vec()]).unwrap_err();
    assert!(garbage.to_string().contains("JSON"), "{garbage}");
    let error = run_stream(vec![
        format!(
            "data: {}\n\n",
            json!({"error": {"message": "out of memory"}})
        )
        .into_bytes(),
    ])
    .unwrap_err();
    assert!(error.to_string().contains("out of memory"));
    // A tool call whose streamed arguments aren't JSON is the agent's retryable error.
    let bad = [
        chunk(json!({"tool_calls": [{"index": 0, "id": "x", "function": {"name": "mine", "arguments": "{\"na"}}]}), Value::Null),
        chunk(json!({}), json!("tool_calls")),
    ]
    .concat();
    let e = run_stream(vec![bad.into_bytes()]).unwrap_err();
    assert!(
        matches!(e, ApiError::Other(_)) && e.to_string().contains("wasn't valid JSON"),
        "{e:?}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_without_a_key_gets_no_authorization_header() {
    local(async {
        let server = serve(vec![sse_reply(json!({"content": "hi"}), "stop")]).await;
        let api = OpenAiApi::new(&format!("{}/v1", server.url), None, None);
        api.create(&json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hello"}]}), &Signal::new()).await.unwrap();
        assert_eq!(server.seen.borrow()[0].header("authorization"), None);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_that_ignores_stream_true_and_answers_with_the_whole_reply_is_read_from_the_same_response()
 {
    local(async {
        let server = serve(vec![Reply::json(200, &json!({"choices": [{"finish_reason": "stop", "message": {"content": "hi"}}], "usage": {"prompt_tokens": 3, "completion_tokens": 2}}).to_string())]).await;
        let api = OpenAiApi::new(&format!("{}/v1", server.url), None, None);
        let reply = api.create(&json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hello"}]}), &Signal::new()).await.unwrap();
        assert_eq!(reply["content"][0]["text"], "hi");
        assert_eq!(reply["usage"], json!({"input_tokens": 3, "output_tokens": 2}));
        assert_eq!(server.seen.borrow().len(), 1, "the request was sent again");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_redirect_is_never_followed_the_second_origin_gets_no_request_and_no_key() {
    local(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let other = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let hits = std::rc::Rc::new(std::cell::Cell::new(0));
        let h = hits.clone();
        tokio::task::spawn_local(async move {
            while let Ok((_s, _)) = listener.accept().await {
                h.set(h.get() + 1);
            }
        });
        for status in [301, 302, 307, 308] {
            let server = serve(vec![Reply::redirect(
                status,
                &format!("{other}/v1/chat/completions"),
            )])
            .await;
            let api = OpenAiApi::new(&format!("{}/v1", server.url), Some("TEST-key"), None);
            let e = api
                .create(
                    &json!({"model": "m", "max_tokens": 10, "messages": []}),
                    &Signal::new(),
                )
                .await
                .unwrap_err();
            assert_eq!(e.status(), Some(status), "{e:?}");
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(hits.get(), 0, "a redirect was followed");
    })
    .await;
}

/// Some servers leave `index` out: a call with an id or a name of its own is another call, a piece with neither goes on with the last.
#[test]
fn parallel_calls_without_an_index_stay_apart() {
    let piece = |id: Value, name: Value, args: &str| {
        chunk(
            json!({"tool_calls": [{"id": id, "function": {"name": name, "arguments": args}}]}),
            Value::Null,
        )
    };
    let no = || Value::Null;
    let by_id = [
        piece(json!("a"), json!("mine"), "{\"name\":"),
        piece(no(), no(), "\"coal\"}"),
        piece(json!("b"), json!("observe"), "{}"),
    ];
    // (The id of the call repeated on each piece.)
    let repeated = [
        piece(json!("a"), json!("mine"), "{\"name\":"),
        piece(json!("a"), no(), "\"coal\"}"),
        piece(json!("b"), json!("observe"), "{}"),
    ];
    let by_name = [
        piece(no(), json!("mine"), "{\"name\":\"coal\"}"),
        piece(no(), json!("observe"), "{}"),
    ];
    for pieces in [by_id.concat(), repeated.concat(), by_name.concat()] {
        let end = chunk(json!({}), json!("tool_calls"));
        let stream = format!("{pieces}{end}data: [DONE]\n\n");
        let r = run_stream(vec![stream.into_bytes()]).unwrap();
        let calls: Vec<(&Value, &Value)> = (r["content"].as_array().unwrap().iter())
            .map(|c| (&c["name"], &c["input"]))
            .collect();
        let want = (json!("mine"), json!({"name": "coal"}));
        assert_eq!(calls, [(&want.0, &want.1), (&json!("observe"), &json!({}))]);
    }
}

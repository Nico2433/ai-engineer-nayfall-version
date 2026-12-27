//! Wire-level golden tests for the Claude backend: the agent talks to a scripted server through `AnthropicApi`, and the
//! requests and the replayed conversation are checked as bytes. (No live Claude here: that test is opt-in, see below.)
mod common;
use common::TempDir;
use common::fakes::*;
use common::http::*;
use engineer_core::agent::*;
use engineer_core::anthropic::AnthropicApi;
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::config::*;
use serde_json::{Value, json};
use std::rc::Rc;

fn ev(data: Value) -> String {
    format!(
        "event: {}\ndata: {}\n\n",
        data["type"].as_str().unwrap(),
        data
    )
}

fn start(usage: Value) -> String {
    ev(
        json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-sonnet-5-5", "content": [], "stop_reason": null, "usage": usage}}),
    )
}

fn block(index: u64, content_block: Value, deltas: Vec<Value>) -> String {
    let mut out =
        ev(json!({"type": "content_block_start", "index": index, "content_block": content_block}));
    for d in deltas {
        out.push_str(&ev(
            json!({"type": "content_block_delta", "index": index, "delta": d}),
        ));
    }
    out.push_str(&ev(json!({"type": "content_block_stop", "index": index})));
    out
}

fn end(stop: &str, usage: Value) -> String {
    ev(
        json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": usage}),
    ) + &ev(json!({"type": "message_stop"}))
}

const SIGNATURE: &str = "Eu8BCkYIBxgCKkA+/AbC==\n  tail ";
const REDACTED: &str = "EmwKAhgBEgy3va3pzix/LafPsn4aDFIT2Xlxh0L5L8rLVyIwxtE3rAFBa8cr3qpP";

fn first_reply() -> String {
    [
        start(json!({"input_tokens": 1000, "cache_read_input_tokens": 2000, "cache_creation_input_tokens": 300, "cache_creation": {"ephemeral_5m_input_tokens": 200, "ephemeral_1h_input_tokens": 100}, "output_tokens": 1})),
        block(0, json!({"type": "thinking", "thinking": "", "signature": ""}), vec![
            json!({"type": "thinking_delta", "thinking": "Look first. "}),
            json!({"type": "thinking_delta", "thinking": "é😀"}),
            // The signature arrives in pieces; its bytes (spaces, newline, padding) are kept as they are.
            json!({"type": "signature_delta", "signature": &SIGNATURE[..9]}),
            json!({"type": "signature_delta", "signature": &SIGNATURE[9..]}),
        ]),
        block(1, json!({"type": "redacted_thinking", "data": REDACTED}), vec![]),
        // Empty thinking with a signature is kept.
        block(2, json!({"type": "thinking", "thinking": "", "signature": ""}), vec![json!({"type": "signature_delta", "signature": "sig-only=="})]),
        block(3, json!({"type": "compaction", "content": null}), vec![json!({"type": "compaction_delta", "content": "Summary of the earlier play."})]),
        block(4, json!({"type": "text", "text": ""}), vec![json!({"type": "text_delta", "text": "Checking "}), json!({"type": "text_delta", "text": "inventory."})]),
        block(5, json!({"type": "tool_use", "id": "toolu_1", "name": "inventory", "input": {}}), vec![json!({"type": "input_json_delta", "partial_json": "{"}), json!({"type": "input_json_delta", "partial_json": "}"})]),
        end("tool_use", json!({"output_tokens": 50})),
    ]
    .concat()
}

fn second_reply() -> String {
    [
        start(json!({"input_tokens": 10, "output_tokens": 1})),
        block(
            0,
            json!({"type": "text", "text": ""}),
            vec![json!({"type": "text_delta", "text": "You have nothing."})],
        ),
        end("end_turn", json!({"output_tokens": 5})),
    ]
    .concat()
}

fn pieces(text: &str, size: usize) -> Vec<Vec<u8>> {
    text.as_bytes().chunks(size).map(|c| c.to_vec()).collect()
}

fn claude_agent(server: &Server, dir: &TempDir, model: &str) -> Agent {
    let api: Rc<dyn MessagesApi> = Rc::new(AnthropicApi {
        base_url: server.url.clone(),
        api_key: "TEST-sk-ant".into(),
        retry: Default::default(),
        timeout: std::time::Duration::from_secs(30),
    });
    Agent::new(
        api,
        AgentConfig {
            model: model.into(),
            manner: engineer_core::config::Manner::new("high", None),
            effort: Some("high".into()),
            ..Default::default()
        },
        dir.path(),
        "s",
        catalog(),
        None,
        None,
    )
    .unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn the_claude_request_and_the_replay_of_signed_redacted_and_compaction_blocks_are_byte_exact()
{
    local(async {
        // Fragmented at 5 bytes: the signature, the emoji and the events are split anywhere.
        let server = serve(vec![Reply::sse(pieces(&first_reply(), 5)), Reply::sse(pieces(&second_reply(), 3))]).await;
        let dir = TempDir::new("golden");
        let agent = claude_agent(&server, &dir, "sonnet");
        assert!(agent.paid());
        let hooks = TestHooks::with(|name, _| Ok(ToolResult::Ok(json!({"tool": name}))));
        agent.run("[Your owner says] what do I have?", &hooks, &Signal::new(), TurnRecord::default()).await.unwrap();

        let seen = server.seen.borrow().clone();
        assert_eq!(seen.len(), 2);
        // Headers: the key, the version, the betas (in a header, not in the body), nothing else of Anthropic's.
        let first = &seen[0];
        assert_eq!((first.method.as_str(), first.path.as_str()), ("POST", "/v1/messages?beta=true"));
        assert_eq!(first.header("x-api-key").as_deref(), Some("TEST-sk-ant"));
        assert_eq!(first.header("anthropic-version").as_deref(), Some("2023-06-01"));
        assert_eq!(
            first.header("anthropic-beta").as_deref(),
            Some("compact-2026-01-12,thinking-binding-controls-2026-08-01,thinking-display-updates-2026-08-18,server-side-fallback-2026-07-01")
        );
        let (b0, b1): (Value, Value) = (serde_json::from_str(&seen[0].body).unwrap(), serde_json::from_str(&seen[1].body).unwrap());
        assert!(b0.get("betas").is_none() && b0["stream"] == true);
        // Cache boundaries: system + tools for an hour, the conversation for the default five minutes.
        assert_eq!(b0["system"][0]["cache_control"], json!({"type": "ephemeral", "ttl": "1h"}));
        assert_eq!(b0["cache_control"], json!({"type": "ephemeral"}));
        assert_eq!(b0["output_config"], json!({"effort": "high"}));
        assert_eq!(b0["fallbacks"], "default");
        assert_eq!(b0["context_management"]["edits"][0]["type"], "compact_20260112");
        // Replay: the assistant turn comes back exactly as streamed, in order, with every byte of every signature.
        let replayed = &b1["messages"].as_array().unwrap()[b1["messages"].as_array().unwrap().len() - 2];
        assert_eq!(replayed["role"], "assistant");
        let content = replayed["content"].as_array().unwrap();
        assert_eq!(content[0], json!({"type": "thinking", "thinking": "Look first. é😀", "signature": SIGNATURE}));
        assert_eq!(content[1], json!({"type": "redacted_thinking", "data": REDACTED}));
        assert_eq!(content[2], json!({"type": "thinking", "thinking": "", "signature": "sig-only=="}));
        assert_eq!(content[3], json!({"type": "compaction", "content": "Summary of the earlier play."}));
        assert_eq!(content[4]["text"], "Checking inventory.");
        assert_eq!(content[5], json!({"type": "tool_use", "id": "toolu_1", "name": "inventory", "input": {}}));
        // The signature in the request body is the very same bytes (checked on the raw text, not only the parsed value).
        assert!(seen[1].body.contains(&serde_json::to_string(SIGNATURE).unwrap()));
        assert!(seen[1].body.contains(REDACTED));
        assert_eq!(hooks.said_texts().last().map(String::as_str), Some("You have nothing."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_stream_cut_off_anywhere_and_malformed_tool_json_fail_closed() {
    local(async {
        let full = first_reply();
        // Every cut before message_stop is an error; none yields a half reply.
        let stop = full.find("event: message_stop").unwrap();
        for cut in [
            0,
            10,
            full.find("content_block_start").unwrap(),
            full.find("signature_delta").unwrap() + 20,
            stop - 1,
            stop,
        ] {
            let server = serve(vec![Reply::sse(vec![full.as_bytes()[..cut].to_vec()])]).await;
            let api = AnthropicApi {
                base_url: server.url.clone(),
                api_key: "k".into(),
                retry: engineer_core::http::Retry::ONCE,
                timeout: std::time::Duration::from_secs(5),
            };
            let r = api
                .create(
                    &json!({"model": "m", "max_tokens": 1, "messages": []}),
                    &Signal::new(),
                )
                .await;
            assert!(r.is_err(), "cut at {cut} gave {r:?}");
        }
        let bad = [
            start(json!({"input_tokens": 1, "output_tokens": 1})),
            block(
                0,
                json!({"type": "tool_use", "id": "t", "name": "mine", "input": {}}),
                vec![json!({"type": "input_json_delta", "partial_json": "{\"name\": \"co"})],
            ),
            end("tool_use", json!({"output_tokens": 2})),
        ]
        .concat();
        let server = serve(vec![Reply::sse(vec![bad.into_bytes()])]).await;
        let api = AnthropicApi {
            base_url: server.url.clone(),
            api_key: "k".into(),
            retry: engineer_core::http::Retry::ONCE,
            timeout: std::time::Duration::from_secs(5),
        };
        let e = api
            .create(
                &json!({"model": "m", "max_tokens": 1, "messages": []}),
                &Signal::new(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(e, ApiError::Other(_)) && e.to_string().contains("wasn't valid JSON"),
            "{e:?}"
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_refusal_stop_reason_reaches_the_agent_and_haiku_gets_no_betas_it_lacks() {
    local(async {
        let refusal = [
            start(json!({"input_tokens": 5, "output_tokens": 1})),
            block(
                0,
                json!({"type": "text", "text": ""}),
                vec![json!({"type": "text_delta", "text": "I can't help with that."})],
            ),
            end("refusal", json!({"output_tokens": 6})),
        ]
        .concat();
        let server = serve(vec![Reply::sse(vec![refusal.into_bytes()])]).await;
        let dir = TempDir::new("golden-refusal");
        let agent = claude_agent(&server, &dir, "haiku");
        let hooks = TestHooks::new();
        let _ = agent
            .run(
                "[Your owner says] hi",
                &hooks,
                &Signal::new(),
                TurnRecord::default(),
            )
            .await;
        let seen = server.seen.borrow()[0].clone();
        assert_eq!(
            seen.header("anthropic-beta").as_deref(),
            Some("compact-2026-01-12,thinking-binding-controls-2026-08-01")
        );
        let body: Value = serde_json::from_str(&seen.body).unwrap();
        assert!(body.get("fallbacks").is_none());
        assert_eq!(
            body["thinking"],
            json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}})
        );
        // The refusal isn't shown as the model's own words.
        assert!(
            !hooks
                .said_texts()
                .iter()
                .any(|t| t.contains("I can't help with that.")),
            "{:?}",
            hooks.said_texts()
        );
    })
    .await;
}

#[test]
fn cost_totals_count_cache_reads_and_five_minute_and_one_hour_writes_from_the_versioned_table() {
    assert_eq!(PRICES_VERSION, "2026-12-23");
    let usage = json!({"input_tokens": 1000, "output_tokens": 500, "cache_read_input_tokens": 2000, "cache_creation_input_tokens": 300,
        "cache_creation": {"ephemeral_5m_input_tokens": 200, "ephemeral_1h_input_tokens": 100}});
    // Sonnet per million: input 2, output 10, read 0.1, 5-minute write 2.5, 1-hour write 4.
    let expected = (1000.0 * 2.0 + 500.0 * 10.0 + 2000.0 * 0.1 + 200.0 * 2.5 + 100.0 * 4.0) / 1e6;
    assert!((cost_of("claude-sonnet-5-6", "sonnet", Some(&usage)) - expected).abs() < 1e-12);
    // Haiku's long-prompt tier starts over 100K tokens counting reads and writes.
    let long = json!({"input_tokens": 50_000, "output_tokens": 0, "cache_read_input_tokens": 50_001, "cache_creation_input_tokens": 0});
    assert!(
        (cost_of("claude-haiku-5-5", "haiku", Some(&long))
            - (50_000.0 * 0.5 + 50_001.0 * 0.05) / 1e6)
            .abs()
            < 1e-12
    );
    // No usage, no cost; an unknown answering model is priced as the chosen one.
    assert_eq!(cost_of("claude-sonnet-5-5", "sonnet", None), 0.0);
    assert!(
        (cost_of(
            "unknown-model",
            "opus",
            Some(&json!({"input_tokens": 1_000_000}))
        ) - 4.0)
            .abs()
            < 1e-12
    );
}

#[test]
fn a_local_messages_server_never_gets_claude_only_extensions() {
    let dir = TempDir::new("golden-local");
    let api = FakeApi::new(vec![]);
    let agent = Agent::new(
        api,
        AgentConfig {
            provider: Some("local".into()),
            model: "sonnet".into(),
            manner: engineer_core::config::Manner::new("high", None),
            local: Some(LocalModel {
                url: Some("http://localhost:11434".into()),
                model: Some("qwen".into()),
                context: Some(16384),
                think: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
        dir.path(),
        "s",
        catalog(),
        None,
        None,
    )
    .unwrap();
    let text = agent.request().to_string();
    for forbidden in [
        "cache_control",
        "betas",
        "fallbacks",
        "context_management",
        "output_config",
        "block_binding",
        "eager_input_streaming",
    ] {
        assert!(
            !text.contains(forbidden),
            "{forbidden} reached a local server"
        );
    }
    assert!(!agent.paid());
}

/// Opt-in live check: `AIE_LIVE_CLAUDE_KEY=<key> cargo test --test golden live -- --ignored`. Never runs by default.
#[tokio::test(flavor = "current_thread")]
#[ignore = "needs a real Anthropic key in AIE_LIVE_CLAUDE_KEY"]
async fn live_claude_answers_a_tiny_request_and_prices_it() {
    let Ok(key) = std::env::var("AIE_LIVE_CLAUDE_KEY") else {
        eprintln!("skipped: AIE_LIVE_CLAUDE_KEY isn't set");
        return;
    };
    let api = AnthropicApi {
        base_url: ANTHROPIC_ENDPOINT.into(),
        api_key: key,
        retry: Default::default(),
        timeout: std::time::Duration::from_secs(60),
    };
    let reply = api
        .create(&json!({"model": "claude-haiku-5-5", "max_tokens": 16, "messages": [{"role": "user", "content": "Say hi."}]}), &Signal::new())
        .await
        .unwrap();
    assert_eq!(reply["role"], "assistant");
    assert!(cost_of("claude-haiku-5-5", "haiku", Some(&reply["usage"])) > 0.0);
}

#[test]
fn every_model_that_can_answer_is_priced_as_published() {
    // (input, output, cache read, 5 minute write) per million, platform.claude.com, 2026-12-23.
    for (model, price) in [
        ("claude-sonnet-5-6", [2.0, 10.0, 0.1, 2.5]),
        ("claude-sonnet-5-5", [2.0, 10.0, 0.1, 2.5]),
        ("claude-sonnet-5", [2.0, 10.0, 0.2, 2.5]),
        ("claude-opus-5-6", [4.0, 20.0, 0.2, 5.0]),
        ("claude-opus-5-5", [4.0, 20.0, 0.2, 5.0]),
        ("claude-opus-5", [5.0, 25.0, 0.5, 6.25]),
        ("claude-opus-4-8", [5.0, 25.0, 0.5, 6.25]),
    ] {
        let fields = [
            "input_tokens",
            "output_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
        ];
        for (field, price) in fields.iter().zip(price) {
            let usage = json!({ *field: 1_000_000 });
            // (The configured model is the cheapest, so a reply priced by it shows.)
            let cost = cost_of(model, "haiku", Some(&usage));
            assert!((cost - price).abs() < 1e-9, "{model} {field}: {cost}");
        }
    }
}

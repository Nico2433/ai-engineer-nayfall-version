//! The Messages-over-SSE backend: decoder fragmentation, assembled blocks, errors, and the HTTP round trip.
mod common;
use common::fakes::*;
use common::http::*;
use engineer_core::anthropic::*;
use engineer_core::api::{ApiError, Failure, MessagesApi, Signal};
use engineer_core::failure::FailureKind;
use engineer_core::http::Retry;
use serde_json::{Value, json};

fn ev(kind: &str, data: Value) -> String {
    format!("event: {kind}\ndata: {}\n\n", data)
}

fn stream_text() -> String {
    [
        ev("message_start", json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "model": "qwen", "content": [], "stop_reason": null, "usage": {"input_tokens": 12, "output_tokens": 1}}})),
        ev("ping", json!({"type": "ping"})),
        ev("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "Let me "}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "think é"}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig"}})),
        ev("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ev("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Mining "}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "coal."}})),
        ev("content_block_stop", json!({"type": "content_block_stop", "index": 1})),
        ev("content_block_start", json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "mine", "input": {}}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"name\":"}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "\"coal\",\"count\": 5.0}"}})),
        ev("content_block_stop", json!({"type": "content_block_stop", "index": 2})),
        ev("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "tool_use", "stop_sequence": null}, "usage": {"output_tokens": 42}})),
        ev("message_stop", json!({"type": "message_stop"})),
    ]
    .concat()
}

fn decode(chunks: &[&[u8]]) -> Result<Value, ApiError> {
    let (mut d, mut b) = (SseDecoder::new(), MessageBuilder::new());
    for c in chunks {
        for e in d.push(&String::from_utf8_lossy(c)) {
            b.apply(&e.map_err(ApiError::Other)?)?;
        }
    }
    b.finish()
}

#[test]
fn a_whole_stream_becomes_the_final_message() {
    let s = stream_text();
    let m = decode(&[s.as_bytes()]).unwrap();
    assert_eq!(m["stop_reason"], "tool_use");
    assert_eq!(m["usage"], json!({"input_tokens": 12, "output_tokens": 42}));
    assert_eq!(
        m["content"][0],
        json!({"type": "thinking", "thinking": "Let me think é", "signature": "sig"})
    );
    assert_eq!(
        m["content"][1],
        json!({"type": "text", "text": "Mining coal."})
    );
    // The partial JSON is parsed once the block ends; 5.0 prints as JS prints it.
    assert_eq!(
        m["content"][2],
        json!({"type": "tool_use", "id": "toolu_1", "name": "mine", "input": {"name": "coal", "count": 5}})
    );
    assert_eq!(
        engineer_core::wire::stringify(&m["content"][2]["input"]),
        "{\"name\":\"coal\",\"count\":5}"
    );
}

#[test]
fn the_same_stream_in_any_fragmentation_gives_the_same_message() {
    let s = stream_text();
    let whole = decode(&[s.as_bytes()]).unwrap();
    // One byte at a time: the é is split across chunks, so feed whole characters only (the HTTP layer holds partial ones).
    let chars: Vec<String> = s.chars().map(|c| c.to_string()).collect();
    let refs: Vec<&[u8]> = chars.iter().map(|c| c.as_bytes()).collect();
    assert_eq!(decode(&refs).unwrap(), whole);
    // Cut at arbitrary places, with CRLF line ends.
    let crlf = s.replace('\n', "\r\n");
    let mid = crlf.len() / 3;
    let (a, rest) = crlf.split_at(
        crlf.char_indices()
            .map(|(i, _)| i)
            .find(|i| *i >= mid)
            .unwrap(),
    );
    assert_eq!(decode(&[a.as_bytes(), rest.as_bytes()]).unwrap(), whole);
}

#[test]
fn an_error_event_a_bad_tool_input_and_a_missing_start_are_errors() {
    let err = format!(
        "{}{}",
        ev(
            "message_start",
            json!({"type": "message_start", "message": {"content": []}})
        ),
        ev(
            "error",
            json!({"type": "error", "error": {"type": "authentication_error", "message": "bad key"}})
        )
    );
    assert!(
        matches!(decode(&[err.as_bytes()]).unwrap_err(), ApiError::Failed(f) if f.kind == FailureKind::Key && f.message == "bad key")
    );
    let overloaded = ev(
        "error",
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}),
    );
    assert!(matches!(
        decode(&[overloaded.as_bytes()]).unwrap_err(),
        ApiError::Failed(Failure {
            kind: FailureKind::Unreachable,
            ..
        })
    ));
    let bad = [
        ev("message_start", json!({"type": "message_start", "message": {"content": []}})),
        ev("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t", "name": "mine", "input": {}}})),
        ev("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{oops"}})),
        ev("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
    ]
    .concat();
    // A tool call that isn't JSON is retried by the agent: not an API error.
    let e = decode(&[bad.as_bytes()]).unwrap_err();
    assert!(matches!(e, ApiError::Other(_)) && e.to_string().contains("valid JSON"));
    assert!(decode(&[b"event: ping\ndata: {\"type\":\"ping\"}\n\n"]).is_err());
}

fn request() -> Value {
    json!({"model": "qwen", "max_tokens": 64, "system": "s", "messages": [{"role": "user", "content": "hi"}], "betas": ["b-1", "b-2"]})
}

#[tokio::test(flavor = "current_thread")]
async fn a_request_streams_with_the_key_the_version_and_betas_in_headers() {
    local(async {
        let s = stream_text();
        let chunks: Vec<Vec<u8>> = s.as_bytes().chunks(7).map(|c| c.to_vec()).collect();
        let server = serve(vec![Reply::sse(chunks)]).await;
        let api = AnthropicApi::local(&format!("{}/", server.url), None);
        let m = api.create(&request(), &Signal::new()).await.unwrap();
        assert_eq!(m["content"][1]["text"], "Mining coal.");
        let seen = server.seen.borrow()[0].clone();
        assert_eq!(
            (seen.method.as_str(), seen.path.as_str()),
            ("POST", "/v1/messages?beta=true")
        );
        assert_eq!(seen.header("x-api-key").as_deref(), Some("ollama"));
        assert_eq!(
            seen.header("anthropic-version").as_deref(),
            Some("2023-06-01")
        );
        assert_eq!(seen.header("anthropic-beta").as_deref(), Some("b-1,b-2"));
        let body: Value = serde_json::from_str(&seen.body).unwrap();
        assert_eq!(body["stream"], true);
        assert!(body.get("betas").is_none());
        assert_eq!(body["system"], "s");
        let keyed = AnthropicApi::local(&server.url, Some("llama-key"));
        keyed.create(&request(), &Signal::new()).await.unwrap();
        assert_eq!(
            server.seen.borrow()[1].header("x-api-key").as_deref(),
            Some("llama-key")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn http_errors_map_to_api_errors_and_a_server_error_is_retried_once() {
    local(async {
        let down = Reply::json(503, &json!({"type": "error", "error": {"type": "overloaded_error", "message": "try later"}}).to_string());
        let ok = Reply::sse(vec![stream_text().into_bytes()]);
        let server = serve(vec![down.clone(), ok]).await;
        let api = AnthropicApi::local(&server.url, None);
        assert!(api.create(&request(), &Signal::new()).await.is_ok()); // the one retry got through
        assert_eq!(server.seen.borrow().len(), 2);
        let denied = serve(vec![Reply::json(401, &json!({"error": {"message": "nope"}}).to_string())]).await;
        let e = AnthropicApi::local(&denied.url, None).create(&request(), &Signal::new()).await.unwrap_err();
        assert_eq!(e.kind(), FailureKind::Key);
        assert_eq!(denied.seen.borrow().len(), 1); // not retried
        let missing = serve(vec![Reply::json(404, "{}")]).await;
        assert_eq!(AnthropicApi::local(&missing.url, None).create(&request(), &Signal::new()).await.unwrap_err().kind(), FailureKind::Model);
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", gone.local_addr().unwrap().port());
        drop(gone);
        assert_eq!(AnthropicApi::local(&url, None).create(&request(), &Signal::new()).await.unwrap_err().kind(), FailureKind::Unreachable);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn aborting_stops_the_request() {
    local(async {
        // A reply that stalls: the abort ends the call at once.
        let stalled = Reply {
            status: 200,
            content_type: "text/event-stream",
            chunks: vec![b"event: ping\ndata: {\"type\":\"ping\"}\n\n".to_vec(); 2000],
            headers: vec![],
        };
        let server = serve(vec![stalled]).await;
        let api = AnthropicApi::local(&server.url, None);
        let signal = Signal::new();
        let s2 = signal.clone();
        tokio::task::spawn_local(async move {
            sleep(30).await;
            s2.abort();
        });
        let started = std::time::Instant::now();
        let e = api.create(&request(), &signal).await.unwrap_err();
        assert!(matches!(e, ApiError::Other(_)));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    })
    .await;
}

#[test]
fn a_crlf_split_between_two_reads_is_one_line_end() {
    // (ASCII only: this helper decodes each chunk as text by itself; the real reader keeps split characters whole.)
    let text = stream_text().replace('é', "e").replace('\n', "\r\n");
    let whole = decode(&[text.as_bytes()]).unwrap();
    // Cut right between every \r and its \n, and at every other byte too.
    let mut cuts: Vec<&[u8]> = vec![];
    let bytes = text.as_bytes();
    let mut from = 0;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\r' {
            cuts.push(&bytes[from..=i]);
            from = i + 1;
        }
    }
    cuts.push(&bytes[from..]);
    assert_eq!(decode(&cuts).unwrap(), whole);
    let singles: Vec<&[u8]> = bytes.chunks(1).collect();
    assert_eq!(decode(&singles).unwrap(), whole);
    // A lone \r is a line end too.
    let cr = stream_text().replace('é', "e").replace('\n', "\r");
    assert_eq!(decode(&[cr.as_bytes()]).unwrap(), whole);
}

/// A second origin that counts every connection it gets (a redirect that was followed would show here).
async fn tripwire() -> (String, std::rc::Rc<std::cell::Cell<usize>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let h = hits.clone();
    tokio::task::spawn_local(async move {
        while let Ok((_s, _)) = listener.accept().await {
            h.set(h.get() + 1);
        }
    });
    (url, hits)
}

#[tokio::test(flavor = "current_thread")]
async fn a_redirect_is_never_followed_the_second_origin_gets_no_request_and_no_key() {
    local(async {
        let (other, hits) = tripwire().await;
        for status in [301, 302, 307, 308] {
            let server = serve(vec![Reply::redirect(
                status,
                &format!("{other}/v1/messages?beta=true"),
            )])
            .await;
            let api = AnthropicApi {
                base_url: server.url.clone(),
                api_key: "TEST-key".into(),
                retry: Retry::ONCE,
                timeout: std::time::Duration::from_secs(5),
            };
            let e = api.create(&request(), &Signal::new()).await.unwrap_err();
            assert_eq!(e.status(), Some(status), "{e:?}");
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(hits.get(), 0, "a redirect was followed");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_that_ignores_stream_true_and_answers_with_the_whole_message_is_read_from_the_same_response()
 {
    local(async {
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant", "model": "m", "content": [{"type": "text", "text": "hi"}], "stop_reason": "end_turn", "usage": {"input_tokens": 1, "output_tokens": 1}});
        let server = serve(vec![Reply::json(200, &message.to_string())]).await;
        let api = AnthropicApi::local(&server.url, None);
        let reply = api.create(&request(), &Signal::new()).await.unwrap();
        assert_eq!(reply, message);
        assert_eq!(server.seen.borrow().len(), 1, "the request was sent again");
        // Something that isn't a message is an error, not a reply.
        let server = serve(vec![Reply::json(200, "{\"hello\": 1}")]).await;
        let e = AnthropicApi::local(&server.url, None).create(&request(), &Signal::new()).await.unwrap_err();
        assert!(e.to_string().contains("Unexpected reply"), "{e}");
    })
    .await;
}

/// Answers one request with `head` and then each chunk after `gap`; holds the connection afterwards.
async fn dripping(head: &'static str, chunks: Vec<String>, gap: std::time::Duration) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 8192];
        let _ = s.read(&mut buf).await;
        let _ = s.write_all(head.as_bytes()).await;
        for c in chunks {
            tokio::time::sleep(gap).await;
            let _ = s.write_all(c.as_bytes()).await;
        }
        let _ = s.shutdown().await;
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    });
    url
}

#[tokio::test(flavor = "current_thread")]
async fn the_time_limit_is_on_silence_not_on_the_whole_reply() {
    local(async {
        let idle = std::time::Duration::from_millis(600);
        // Longer in all than the limit, never silent for it: read whole.
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
        let mut chunks = vec![": ping\n\n".to_string(); 6];
        for e in [
            json!({"type": "message_start", "message": {"content": [], "usage": {}}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {}}),
            json!({"type": "message_stop"}),
        ] {
            chunks.push(format!("data: {e}\n\n"));
        }
        let url = dripping(head, chunks, std::time::Duration::from_millis(150)).await;
        let mut api = AnthropicApi::local(&url, None);
        api.timeout = idle;
        api.retry = Retry::ONCE;
        api.create(&request(), &Signal::new()).await.unwrap();
        // Silent for the limit: an error, not a turn that hangs for ever.
        let url = dripping("", vec![], std::time::Duration::ZERO).await;
        let mut api = AnthropicApi::local(&url, None);
        api.timeout = idle;
        api.retry = Retry::ONCE;
        let e = api.create(&request(), &Signal::new()).await.unwrap_err();
        assert_eq!(e.kind(), FailureKind::Unreachable, "{e:?}");
        let url = dripping("", vec![], std::time::Duration::ZERO).await;
        let mut api = engineer_core::openai::OpenAiApi::new(&url, None, None);
        api.timeout = idle;
        let e = api.create(&request(), &Signal::new()).await.unwrap_err();
        assert_eq!(e.kind(), FailureKind::Unreachable, "{e:?}");
    })
    .await;
}

#[test]
fn a_content_block_index_far_past_the_last_is_refused() {
    let mut m = MessageBuilder::new();
    m.apply(&json!({"type": "message_start", "message": {"content": []}}))
        .unwrap();
    m.apply(&json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text"}}))
        .unwrap();
    let e = m
        .apply(&json!({"type": "content_block_start", "index": 4_000_000_000u64, "content_block": {"type": "text"}}))
        .unwrap_err();
    assert!(e.to_string().contains("far past"), "{e}");
}

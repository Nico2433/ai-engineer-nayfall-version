//! A scripted model server for the smoke run.
use super::*;

/// What the fake model is asked to do and has seen: `slow` holds a `/v1/messages` request open (a turn in flight) until it is
/// switched off; `started` counts such held requests, `aborted` those the app dropped before an answer.
pub(super) struct Fake {
    pub(super) slow: std::sync::atomic::AtomicBool,
    pub(super) started: std::sync::atomic::AtomicUsize,
    pub(super) aborted: std::sync::atomic::AtomicUsize,
}

/// The bodies of the requests the fake model got, newest last (the settings checks read what the app sent).
pub(super) static REQUESTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub(super) static FAKE: Fake = Fake {
    slow: std::sync::atomic::AtomicBool::new(false),
    started: std::sync::atomic::AtomicUsize::new(0),
    aborted: std::sync::atomic::AtomicUsize::new(0),
};

/// The fake model's one answer, as a Messages API event stream.
pub(super) fn fake_stream() -> String {
    let send = |data: Value| {
        format!(
            "event: {}\ndata: {data}\n\n",
            data["type"].as_str().unwrap_or("")
        )
    };
    [
        send(json!({"type": "message_start", "message": {"id": "msg_fake", "type": "message", "role": "assistant", "model": "fake-model", "content": [], "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 10, "output_tokens": 1}}})),
        send(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
        send(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hello from "}})),
        send(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "the fake model."}})),
        send(json!({"type": "content_block_stop", "index": 0})),
        send(json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null}, "usage": {"output_tokens": 6}})),
        send(json!({"type": "message_stop"})),
    ]
    .concat()
}

/// One request of the fake model server: the whole request is read, one answer sent, the connection closed.
pub(super) async fn fake_answer(mut s: TcpStream) -> Option<()> {
    let mut got: Vec<u8> = vec![];
    let mut buf = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&got[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    while got.len() < head_end + length {
        let n = s.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buf[..n]);
    }
    let target = head.split_whitespace().nth(1).unwrap_or("");
    use std::sync::atomic::Ordering::SeqCst;
    if target.starts_with("/v1/messages")
        && let Ok(body) = serde_json::from_slice::<Value>(&got[head_end..])
    {
        let mut all = REQUESTS.lock().unwrap();
        all.push(body);
        let extra = all.len().saturating_sub(200);
        all.drain(..extra);
    }
    if target.starts_with("/v1/messages") && FAKE.slow.load(SeqCst) {
        FAKE.started.fetch_add(1, SeqCst);
        // Held open: an app that drops the connection (its turn was stopped) reads as end of stream.
        for _ in 0..600 {
            if !FAKE.slow.load(SeqCst) {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(100), s.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) => {
                    FAKE.aborted.fetch_add(1, SeqCst);
                    return None;
                }
                _ => {}
            }
        }
    }
    let (status, kind, body) = match target.split('?').next().unwrap_or("") {
        "/v1/models" => (
            "200 OK",
            "application/json",
            json!({"data": [{"id": "fake-model"}]}).to_string(),
        ),
        "/v1/messages" => ("200 OK", "text/event-stream", fake_stream()),
        _ => ("404 Not Found", "text/plain", "not found".to_string()),
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(reply.as_bytes()).await.ok()?;
    s.shutdown().await.ok()
}

/// The fake model server on a free loopback port, until the runtime ends.
pub(super) async fn fake_model() -> R<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(fake_answer(s));
        }
    });
    Ok(port)
}

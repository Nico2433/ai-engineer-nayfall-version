//! A Messages API over HTTP with server-sent events: a local server's `/v1/messages` (Ollama, llama.cpp's llama-server)
//! and, later, Anthropic itself. The decoder turns the event stream into the final message the SDK would have
//! assembled; the agent only ever sees that message.
use crate::api::{ApiError, MessagesApi, Signal};
use crate::wire;
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// The Messages API version header, as the official SDKs send it.
pub const API_VERSION: &str = "2023-06-01";

/// Assembles a message from stream events (`message_start`, `content_block_*`, `message_delta`, `message_stop`).
#[derive(Default)]
pub struct MessageBuilder {
    message: Option<Value>,
    /// The partial JSON of each tool_use block being streamed, by index.
    partial: std::collections::HashMap<usize, String>,
    pub done: bool,
}

impl MessageBuilder {
    pub fn new() -> MessageBuilder {
        MessageBuilder::default()
    }

    /// Applies one decoded event. An `error` event, a tool input that isn't JSON, or an event out of order is an error.
    pub fn apply(&mut self, event: &Value) -> Result<(), ApiError> {
        let kind = event["type"].as_str().unwrap_or("");
        match kind {
            "message_start" => {
                let mut m = event["message"].clone();
                if !m["content"].is_array() {
                    m["content"] = json!([]);
                }
                self.message = Some(m);
            }
            "content_block_start" => {
                let m = self.message.as_mut().ok_or_else(|| {
                    ApiError::Other("The stream's first event wasn't message_start".into())
                })?;
                let i = event["index"].as_u64().unwrap_or(0) as usize;
                let mut block = event["content_block"].clone();
                if block["type"] == "tool_use" {
                    self.partial.insert(i, String::new());
                }
                if block["type"] == "text" && block.get("text").is_none() {
                    block["text"] = json!("");
                }
                let content = m["content"].as_array_mut().unwrap();
                // (The index is the server's: one far past the next block would grow the list without limit.)
                if i > content.len() + MAX_BLOCK_GAP {
                    return Err(ApiError::Other(
                        "The stream named a content block far past the last one".into(),
                    ));
                }
                while content.len() <= i {
                    content.push(Value::Null);
                }
                content[i] = block;
            }
            "content_block_delta" => {
                let m = self.message.as_mut().ok_or_else(|| {
                    ApiError::Other("The stream's first event wasn't message_start".into())
                })?;
                let i = event["index"].as_u64().unwrap_or(0) as usize;
                let delta = &event["delta"];
                let Some(block) = m["content"].as_array_mut().and_then(|c| c.get_mut(i)) else {
                    return Err(ApiError::Other(
                        "A delta arrived for a block that wasn't started".into(),
                    ));
                };
                match delta["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        let t = format!(
                            "{}{}",
                            block["text"].as_str().unwrap_or(""),
                            delta["text"].as_str().unwrap_or("")
                        );
                        block["text"] = json!(t);
                    }
                    "thinking_delta" => {
                        let t = format!(
                            "{}{}",
                            block["thinking"].as_str().unwrap_or(""),
                            delta["thinking"].as_str().unwrap_or("")
                        );
                        block["thinking"] = json!(t);
                    }
                    // Appended whole, never trimmed or re-encoded: the provider checks these bytes when the block is replayed.
                    "signature_delta" => {
                        let t = format!(
                            "{}{}",
                            block["signature"].as_str().unwrap_or(""),
                            delta["signature"].as_str().unwrap_or("")
                        );
                        block["signature"] = json!(t);
                    }
                    "input_json_delta" => self
                        .partial
                        .entry(i)
                        .or_default()
                        .push_str(delta["partial_json"].as_str().unwrap_or("")),
                    "citations_delta" => {
                        if let Some(c) = block.get_mut("citations").and_then(Value::as_array_mut) {
                            c.push(delta["citation"].clone());
                        } else {
                            block["citations"] = json!([delta["citation"].clone()]);
                        }
                    }
                    "compaction_delta" => block["content"] = delta["content"].clone(),
                    _ => {}
                }
            }
            "content_block_stop" => {
                let i = event["index"].as_u64().unwrap_or(0) as usize;
                if let Some(raw) = self.partial.remove(&i) {
                    let input = if raw.trim().is_empty() {
                        json!({})
                    } else {
                        wire::parse(&raw).map_err(|_| {
                            ApiError::Other("The model's tool call wasn't valid JSON".into())
                        })?
                    };
                    if let Some(block) = self
                        .message
                        .as_mut()
                        .and_then(|m| m["content"].as_array_mut())
                        .and_then(|c| c.get_mut(i))
                    {
                        block["input"] = input;
                    }
                }
            }
            "message_delta" => {
                let m = self.message.as_mut().ok_or_else(|| {
                    ApiError::Other("The stream's first event wasn't message_start".into())
                })?;
                if let Some(r) = event["delta"].get("stop_reason") {
                    m["stop_reason"] = r.clone();
                }
                if let Some(r) = event["delta"].get("stop_sequence") {
                    m["stop_sequence"] = r.clone();
                }
                if let Some(u) = event["usage"].as_object() {
                    if !m["usage"].is_object() {
                        m["usage"] = json!({});
                    }
                    for (k, v) in u {
                        if !v.is_null() {
                            m["usage"][k] = v.clone();
                        }
                    }
                }
            }
            "message_stop" => self.done = true,
            "error" => {
                let e = &event["error"];
                let message = e["message"]
                    .as_str()
                    .unwrap_or("The model server reported an error")
                    .to_string();
                return Err(match e["type"].as_str() {
                    Some("authentication_error") => ApiError::Authentication(message),
                    Some("permission_error") => ApiError::PermissionDenied(message),
                    Some("not_found_error") => ApiError::NotFound(message),
                    Some("rate_limit_error") => ApiError::RateLimit(message),
                    _ => ApiError::Status(500, message),
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// The finished message; an error when the stream ended without one or before `message_stop` (it fails closed:
    /// a cut-off reply is never half used).
    pub fn finish(self) -> Result<Value, ApiError> {
        if self.message.is_some() && !self.done {
            return Err(ApiError::Connection(
                "The model's reply ended before it was complete.".into(),
            ));
        }
        let mut m = self
            .message
            .ok_or_else(|| ApiError::Other("The stream ended before a message started".into()))?;
        if let Some(c) = m["content"].as_array_mut() {
            c.retain(|b| !b.is_null());
        }
        Ok(m)
    }
}

/// Splits an SSE byte stream into the JSON payloads of its `data:` lines; events may arrive in any fragmentation.
#[derive(Default)]
pub struct SseDecoder {
    buffer: String,
    /// The last character fed was a `\r` (already stored as `\n`): a `\n` starting the next chunk belongs to it.
    after_cr: bool,
}

impl SseDecoder {
    pub fn new() -> SseDecoder {
        SseDecoder::default()
    }

    /// Feeds bytes (as text) and returns the events completed by them.
    pub fn push(&mut self, chunk: &str) -> Vec<Result<Value, String>> {
        // Line ends are `\n`, `\r\n` or `\r`, whichever way the stream was cut into chunks.
        for c in chunk.chars() {
            match c {
                '\r' => {
                    self.buffer.push('\n');
                    self.after_cr = true;
                }
                '\n' if self.after_cr => self.after_cr = false,
                c => {
                    self.after_cr = false;
                    self.buffer.push(c);
                }
            }
        }
        let mut out = vec![];
        while let Some(end) = self.buffer.find("\n\n") {
            let block: String = self.buffer.drain(..end + 2).collect();
            let data: Vec<&str> = block
                .lines()
                .filter_map(|l| l.strip_prefix("data:"))
                .map(|d| d.strip_prefix(' ').unwrap_or(d))
                .collect();
            if data.is_empty() {
                continue;
            }
            let joined = data.join("\n");
            if joined.trim() == "[DONE]" {
                continue;
            }
            out.push(wire::parse(&joined).map_err(|e| format!("a stream event wasn't JSON ({e})")));
        }
        out
    }
}

/// Whether a response is a server-sent event stream (by its content type).
pub fn is_event_stream(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.trim_start()
                .to_ascii_lowercase()
                .starts_with("text/event-stream")
        })
}

/// Feeds every event of an SSE response to `on_event`, whatever its fragmentation (a character split between two chunks
/// waits for its other bytes). A stream that breaks or isn't JSON is an error.
pub async fn read_sse(
    response: reqwest::Response,
    mut on_event: impl FnMut(Value) -> Result<(), ApiError>,
) -> Result<(), ApiError> {
    let mut stream = response.bytes_stream();
    let mut decoder = SseDecoder::new();
    let mut pending: Vec<u8> = vec![];
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::Connection(e.without_url().to_string()))?;
        pending.extend_from_slice(&chunk);
        let valid = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(e) => e.valid_up_to(),
        };
        let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
        pending.drain(..valid);
        for event in decoder.push(&text) {
            on_event(event.map_err(ApiError::Other)?)?;
        }
    }
    Ok(())
}

/// How far past the next content block a streamed index may point.
const MAX_BLOCK_GAP: usize = 4;

/// A Messages API server. `base_url` is the server's address (no `/v1`); the key goes in `x-api-key`.
pub struct AnthropicApi {
    pub base_url: String,
    pub api_key: String,
    pub max_retries: u32,
    /// How long the server may go without sending anything (not a limit on the whole reply).
    pub timeout: Duration,
}

impl AnthropicApi {
    /// A local model server (Ollama, llama-server): a dummy key when it needs none, one retry, the shared idle limit.
    pub fn local(url: &str, api_key: Option<&str>) -> AnthropicApi {
        let url = url.trim_end_matches('/');
        AnthropicApi {
            base_url: url.strip_suffix("/v1").unwrap_or(url).to_string(),
            api_key: api_key
                .filter(|k| !k.is_empty())
                .unwrap_or("ollama")
                .to_string(),
            max_retries: 1,
            timeout: crate::http::IDLE_LIMIT,
        }
    }

    fn body_and_betas(request: &Value) -> (Value, Vec<String>) {
        let mut body: Map<String, Value> = request.as_object().cloned().unwrap_or_default();
        // The SDK sends betas in a header, not in the body; and always streams.
        let betas = body
            .remove("betas")
            .and_then(|b| {
                b.as_array().map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
            })
            .unwrap_or_default();
        body.insert("stream".into(), json!(true));
        (Value::Object(body), betas)
    }

    async fn attempt(&self, body: &Value, betas: &[String]) -> Result<Value, (ApiError, bool)> {
        // Our own client, which follows no redirect (the SDK's own client follows them, and reqwest keeps `x-api-key`
        // across origins): the key goes to this server and nowhere else.
        let mut req = crate::http::client_idle(self.timeout)
            .post(format!("{}/v1/messages?beta=true", self.base_url))
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
            .body(wire::stringify(body));
        if !betas.is_empty() {
            req = req.header("anthropic-beta", betas.join(","));
        }
        let response = req
            .send()
            .await
            .map_err(|e| (ApiError::Connection(e.without_url().to_string()), true))?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            let json: Option<Value> = wire::parse(&text).ok();
            let message = json
                .as_ref()
                .and_then(|j| j["error"]["message"].as_str())
                .map(String::from)
                .unwrap_or_else(|| wire::slice(&text, 0, Some(300)));
            let retry = matches!(status.as_u16(), 408 | 409 | 429) || status.as_u16() >= 500;
            return Err((ApiError::from_status(status.as_u16(), &message), retry));
        }
        // A server that ignored `stream: true` answers with the whole message: read from this same response.
        if !is_event_stream(&response) {
            let text = response
                .text()
                .await
                .map_err(|e| (ApiError::Connection(e.without_url().to_string()), false))?;
            let message = wire::parse(&text).map_err(|_| {
                (
                    ApiError::Other(format!(
                        "Unexpected reply from the model server: {}",
                        wire::slice(&text, 0, Some(200))
                    )),
                    false,
                )
            })?;
            return if message["type"] == "message" && message["content"].is_array() {
                Ok(message)
            } else {
                Err((
                    ApiError::Other(format!(
                        "Unexpected reply from the model server: {}",
                        wire::slice(&text, 0, Some(200))
                    )),
                    false,
                ))
            };
        }
        let mut builder = MessageBuilder::new();
        read_sse(response, |event| builder.apply(&event))
            .await
            .map_err(|e| (e, false))?;
        builder.finish().map_err(|e| (e, false))
    }

    async fn send(&self, request: &Value) -> Result<Value, ApiError> {
        let (body, betas) = Self::body_and_betas(request);
        let mut tries = 0;
        loop {
            match self.attempt(&body, &betas).await {
                Ok(m) => return Ok(m),
                Err((e, retry)) => {
                    if retry && tries < self.max_retries {
                        tries += 1;
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    }
                    return Err(e);
                }
            }
        }
    }
}

#[async_trait(?Send)]
impl MessagesApi for AnthropicApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        tokio::select! {
            r = self.send(request) => r,
            _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
        }
    }
}

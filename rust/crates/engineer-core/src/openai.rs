//! An OpenAI-compatible Chat Completions server (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...) behind the same
//! `MessagesApi` the agent uses for Claude and Ollama. The agent keeps the conversation in
//! Anthropic's format; each request is translated to /chat/completions and the reply translated back.
use crate::api::{ApiError, MessagesApi, Signal};
use crate::wire;
use async_trait::async_trait;
use serde_json::{Map, Value, json};

fn text(blocks: &[Value]) -> String {
    blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .map(|b| b["text"].as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Anthropic messages -> Chat Completions messages. Thinking is left out (servers don't take it back).
pub fn to_chat(request: &Value, effort: Option<&str>) -> Value {
    let mut messages: Vec<Value> = vec![];
    if let Some(system) = request["system"].as_str().filter(|s| !s.is_empty()) {
        messages.push(json!({"role": "system", "content": system}));
    }
    for message in request["messages"].as_array().cloned().unwrap_or_default() {
        let blocks: Vec<Value> = match &message["content"] {
            Value::String(s) => vec![json!({"type": "text", "text": s})],
            Value::Array(a) => a.clone(),
            _ => vec![],
        };
        if message["role"] == "assistant" {
            let calls: Vec<&Value> = blocks.iter().filter(|b| b["type"] == "tool_use").collect();
            let said = text(&blocks);
            let mut m = Map::new();
            m.insert("role".into(), json!("assistant"));
            m.insert(
                "content".into(),
                if said.is_empty() {
                    Value::Null
                } else {
                    json!(said)
                },
            );
            if !calls.is_empty() {
                m.insert(
                    "tool_calls".into(),
                    Value::Array(
                        calls
                            .iter()
                            .map(|b| {
                                let input = if b["input"].is_null() { json!({}) } else { b["input"].clone() };
                                json!({"id": b["id"], "type": "function", "function": {"name": b["name"], "arguments": wire::stringify(&input)}})
                            })
                            .collect(),
                    ),
                );
            }
            messages.push(Value::Object(m));
            continue;
        }
        // Tool results become `tool` messages, which must come straight after the call; other text follows them.
        for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
            let content = match &b["content"] {
                Value::String(s) => s.clone(),
                Value::Array(a) => text(a),
                _ => String::new(),
            };
            let shown = if b["is_error"].as_bool().unwrap_or(false) {
                format!("Error: {content}")
            } else {
                content
            };
            messages
                .push(json!({"role": "tool", "tool_call_id": b["tool_use_id"], "content": shown}));
        }
        let said = text(&blocks);
        if !said.is_empty() {
            messages.push(json!({"role": "user", "content": said}));
        }
    }
    let mut out = Map::new();
    out.insert("model".into(), request["model"].clone());
    out.insert("max_tokens".into(), request["max_tokens"].clone());
    // Only when set: servers that don't know it would reject the field.
    if let Some(e) = effort {
        out.insert("reasoning_effort".into(), json!(e));
    }
    out.insert("messages".into(), Value::Array(messages));
    if let Some(tools) = request["tools"].as_array().filter(|t| !t.is_empty()) {
        out.insert(
            "tools".into(),
            Value::Array(tools.iter().map(|t| json!({"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["input_schema"]}})).collect()),
        );
        if request["tool_choice"]["type"] == "none" {
            out.insert("tool_choice".into(), json!("none"));
        }
    }
    Value::Object(out)
}

fn stop_reason(finish: &Value) -> &'static str {
    match finish.as_str() {
        Some("tool_calls") | Some("function_call") => "tool_use",
        Some("length") => "max_tokens",
        Some("content_filter") => "refusal",
        _ => "end_turn",
    }
}

/// A Chat Completions reply -> an Anthropic message. A tool call whose arguments aren't JSON is an error the agent
/// retries (`ApiError::Other`), unless the reply ran into its limit: then the call is kept without them, and the agent's
/// guard tells the model it was cut off.
pub fn from_chat(reply: &Value) -> Result<Value, ApiError> {
    let choice = &reply["choices"][0];
    if !choice["message"].is_object() {
        return Err(ApiError::Other(format!(
            "Unexpected reply from the model server: {}",
            wire::slice(&wire::stringify(reply), 0, Some(200))
        )));
    }
    let message = &choice["message"];
    let mut content: Vec<Value> = vec![];
    // llama.cpp and others return the reasoning separately; kept as thinking, which the agent doesn't show for these.
    let reasoning = if message["reasoning_content"].is_null() {
        &message["reasoning"]
    } else {
        &message["reasoning_content"]
    };
    if let Some(r) = reasoning.as_str().filter(|r| !r.trim().is_empty()) {
        content.push(json!({"type": "thinking", "thinking": r, "signature": ""}));
    }
    if let Some(c) = message["content"].as_str().filter(|c| !c.trim().is_empty()) {
        content.push(json!({"type": "text", "text": c, "citations": null}));
    }
    let calls = message["tool_calls"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let count = calls.len();
    for (n, call) in calls.into_iter().enumerate() {
        let last = n + 1 == count;
        let args = &call["function"]["arguments"];
        let input = match args {
            Value::String(s) if s.trim().is_empty() => json!({}),
            Value::String(s) => match wire::parse(s) {
                Ok(input) => input,
                // (The limit cuts only the last: an earlier broken one is refused as any.)
                Err(_) if last && stop_reason(&choice["finish_reason"]) == "max_tokens" => {
                    json!({})
                }
                Err(_) => {
                    return Err(ApiError::Other(format!(
                        "The model's {} call wasn't valid JSON",
                        wire::display(call["function"].get("name"))
                    )));
                }
            },
            Value::Null => json!({}),
            other => other.clone(),
        };
        let id = call["id"]
            .as_str()
            .filter(|i| !i.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
        content.push(
            json!({"type": "tool_use", "id": id, "name": call["function"]["name"], "input": input}),
        );
    }
    Ok(json!({
        "id": reply.get("id").filter(|i| !i.is_null()).cloned().unwrap_or(json!("chat")),
        "type": "message",
        "role": "assistant",
        "model": reply.get("model").filter(|i| !i.is_null()).cloned().unwrap_or(json!("")),
        "content": content,
        "stop_reason": stop_reason(&choice["finish_reason"]),
        "stop_sequence": null,
        "usage": {"input_tokens": reply["usage"]["prompt_tokens"].as_u64().unwrap_or(0), "output_tokens": reply["usage"]["completion_tokens"].as_u64().unwrap_or(0)},
    }))
}

/// Chat Completions stream chunks -> the reply a non-streaming call would have returned (then `from_chat`). Only a
/// finished stream (a `finish_reason` arrived) is a reply; one that ends early fails closed.
#[derive(Default)]
pub struct ChatStream {
    id: Option<Value>,
    model: Option<Value>,
    content: String,
    reasoning: String,
    reasoning_field: Option<&'static str>,
    calls: std::collections::BTreeMap<u64, (String, String, String)>,
    finish: Option<Value>,
    usage: Option<Value>,
}

impl ChatStream {
    pub fn new() -> ChatStream {
        ChatStream::default()
    }

    pub fn apply(&mut self, chunk: &Value) -> Result<(), ApiError> {
        if chunk.get("error").is_some_and(|e| !e.is_null()) {
            return Err(ApiError::answered(None, &wire::stringify(chunk), None));
        }
        if self.id.is_none() {
            self.id = chunk.get("id").filter(|v| !v.is_null()).cloned();
        }
        if self.model.is_none() {
            self.model = chunk.get("model").filter(|v| !v.is_null()).cloned();
        }
        if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(u.clone());
        }
        let Some(choice) = chunk["choices"].get(0) else {
            return Ok(());
        };
        let delta = &choice["delta"];
        if let Some(t) = delta["content"].as_str() {
            self.content.push_str(t);
        }
        for field in ["reasoning_content", "reasoning"] {
            if let Some(t) = delta[field].as_str() {
                self.reasoning_field.get_or_insert(field);
                self.reasoning.push_str(t);
            }
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            // Some servers leave `index` out: an id or a name of its own begins another call, a piece with neither goes on with the last.
            let index = call["index"].as_u64().unwrap_or_else(|| {
                let Some((last, (id, name, _))) = self.calls.last_key_value() else {
                    return 0;
                };
                let another = match call["id"].as_str().filter(|i| !i.is_empty()) {
                    Some(own) => own != id,
                    None => !name.is_empty() && call["function"]["name"].is_string(),
                };
                last + u64::from(another)
            });
            let slot = self.calls.entry(index).or_default();
            if let Some(id) = call["id"].as_str().filter(|i| !i.is_empty()) {
                slot.0 = id.into();
            }
            if let Some(n) = call["function"]["name"].as_str() {
                slot.1.push_str(n);
            }
            if let Some(a) = call["function"]["arguments"].as_str() {
                slot.2.push_str(a);
            }
        }
        if let Some(f) = choice.get("finish_reason").filter(|f| !f.is_null()) {
            self.finish = Some(f.clone());
        }
        Ok(())
    }

    pub fn finish(self) -> Result<Value, ApiError> {
        let Some(finish) = self.finish else {
            return Err(ApiError::cut_off(
                "The model server's reply ended before it was complete.",
            ));
        };
        let mut message = serde_json::Map::new();
        message.insert("content".into(), json!(self.content));
        if !self.reasoning.is_empty() {
            message.insert(
                self.reasoning_field.unwrap_or("reasoning_content").into(),
                json!(self.reasoning),
            );
        }
        if !self.calls.is_empty() {
            let calls: Vec<Value> = self
                .calls
                .into_values()
                .map(|(id, name, args)| json!({"id": id, "function": {"name": name, "arguments": args}}))
                .collect();
            message.insert("tool_calls".into(), json!(calls));
        }
        from_chat(&json!({
            "id": self.id, "model": self.model, "usage": self.usage,
            "choices": [{"finish_reason": finish, "message": message}],
        }))
    }
}

/// The agent's `MessagesApi` over `${url}/chat/completions`. `url` includes the API version (".../v1"). HTTP errors are
/// `ApiError::Failed`, which the agent reports.
pub struct OpenAiApi {
    pub url: String,
    pub api_key: Option<String>,
    pub effort: Option<String>,
    /// How long the server may go without sending anything (not a limit on the whole reply).
    pub timeout: std::time::Duration,
    pub retry: crate::http::Retry,
    local: bool,
}

impl OpenAiApi {
    pub fn new(url: &str, api_key: Option<&str>, effort: Option<&str>) -> OpenAiApi {
        OpenAiApi {
            url: api_base(url),
            api_key: api_key.filter(|k| !k.is_empty()).map(String::from),
            effort: effort.map(String::from),
            timeout: crate::http::IDLE_LIMIT,
            retry: Default::default(),
            local: false,
        }
    }

    pub fn local(url: &str, api_key: Option<&str>) -> Self {
        let mut api = Self::new(url, api_key, None);
        api.local = true;
        api
    }

    /// The request as this server is sent it.
    fn chat(&self, request: &Value) -> String {
        let mut chat = to_chat(request, self.effort.as_deref());
        for_server(&self.url, &mut chat);
        // Streamed, so a long reply isn't one idle connection; a server that ignores this answers with the whole reply,
        // which is read from the same response.
        if let Some(o) = chat.as_object_mut() {
            o.insert("stream".into(), json!(true));
            o.insert("stream_options".into(), json!({"include_usage": true}));
            if self.local {
                match request["thinking"]["type"].as_str() {
                    Some("enabled") => o.insert(
                        "chat_template_kwargs".into(),
                        json!({"enable_thinking": true}),
                    ),
                    Some("disabled") => o.insert(
                        "chat_template_kwargs".into(),
                        json!({"enable_thinking": false}),
                    ),
                    _ => None,
                };
            }
        }
        wire::stringify(&chat)
    }

    async fn post(&self, chat: &str) -> Result<Value, ApiError> {
        // Our client follows no redirect: the key goes to this address and nowhere else.
        let mut req = crate::http::client_idle(self.timeout)
            .post(format!("{}/chat/completions", self.url))
            .header("content-type", "application/json")
            .body(chat.to_string());
        if let Some(k) = &self.api_key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        let response = crate::anthropic::answer(req).await?;
        if crate::anthropic::is_event_stream(&response) {
            let mut stream = ChatStream::new();
            crate::anthropic::read_sse(response, |chunk| stream.apply(&chunk)).await?;
            return stream.finish();
        }
        let text = crate::anthropic::whole(response).await?;
        let reply = wire::parse(&text).unwrap_or(Value::Null);
        // (OpenRouter answers 200 with the error in the body once a provider took the request.)
        if reply["error"].is_object() {
            return Err(ApiError::answered(None, &text, None));
        }
        from_chat(&reply)
    }
}

#[async_trait(?Send)]
impl MessagesApi for OpenAiApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        let chat = self.chat(request);
        tokio::select! {
            r = crate::http::send_again(self.retry, || self.post(&chat)) => r,
            _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
        }
    }
}

/// Whether this is OpenAI's own API (other servers only speak its Chat Completions).
fn openais(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.host_str()
            .is_some_and(|h| h == "api.openai.com" || h.ends_with(".api.openai.com"))
    })
}

/// Whether tool calls to this model run without reasoning, whatever effort is chosen: OpenAI's gpt-5.x and gpt-6 take
/// function calls over Chat Completions only so (developers.openai.com/api/docs/models/gpt-6-luna; `gpt-6.1-*` and
/// `gpt-6-astra` not at all, which their error says).
pub fn runs_without_reasoning(url: &str, model: &str) -> bool {
    openais(url) && (model.starts_with("gpt-5.") || model.starts_with("gpt-6"))
}

/// What OpenAI's own API wants differently; other servers are sent the request as it is.
fn for_server(url: &str, chat: &mut Value) {
    let Some(chat) = chat.as_object_mut().filter(|_| openais(url)) else {
        return;
    };
    if let Some(limit) = chat.remove("max_tokens") {
        chat.insert("max_completion_tokens".into(), limit);
    }
    let model = chat["model"].as_str().unwrap_or("");
    if chat.contains_key("tools") && runs_without_reasoning(url, model) {
        chat.insert("reasoning_effort".into(), json!("none"));
    }
}

/// The base of an OpenAI-compatible server's API: the address, with `/v1` added unless its path already names a
/// version (`/v1`, `/api/paas/v4`, `/v1beta/openai`).
pub fn api_base(url: &str) -> String {
    let base = crate::config::trim_url(url);
    let version = |segment: &str| {
        let number = segment.strip_prefix('v').unwrap_or("");
        let after = number.trim_start_matches(|c: char| c.is_ascii_digit());
        after.len() < number.len()
            && (after.is_empty() || after.starts_with("alpha") || after.starts_with("beta"))
    };
    let versioned = url::Url::parse(&base).is_ok_and(|u| u.path().split('/').any(version));
    if versioned {
        base
    } else {
        format!("{base}/v1")
    }
}

#[cfg(test)]
mod server_tests {
    use super::*;

    fn asked(url: &str, model: &str, tools: bool) -> Value {
        let mut request = json!({"model": model, "max_tokens": 900,
            "messages": [{"role": "user", "content": "hi"}]});
        if tools {
            request["tools"] = json!([{"name": "observe", "description": "Look.",
                "input_schema": {"type": "object"}}]);
        }
        let mut chat = to_chat(&request, Some("high"));
        for_server(url, &mut chat);
        chat
    }

    #[test]
    fn openais_own_api_gets_the_fields_its_models_take() {
        let ours = asked("https://api.openai.com/v1", "gpt-6-luna", true);
        assert_eq!(ours["max_completion_tokens"], 900);
        assert!(ours.get("max_tokens").is_none());
        // Function calls over Chat Completions: only with no reasoning.
        assert_eq!(ours["reasoning_effort"], "none");
        // Without tools, and for models of no such rule, the chosen effort stands.
        let plain = asked("https://api.openai.com/v1", "gpt-6-luna", false);
        assert_eq!(plain["reasoning_effort"], "high");
        let older = asked("https://eu.api.openai.com/v1", "o4-mini", true);
        assert_eq!(older["reasoning_effort"], "high");
        assert_eq!(older["max_completion_tokens"], 900);
        // Every other server is sent what it was.
        for url in [
            "https://openrouter.ai/api/v1",
            "http://127.0.0.1:8080/v1",
            "https://api.openai.com.example.org/v1",
        ] {
            let other = asked(url, "gpt-6-luna", true);
            assert_eq!(
                (&other["max_tokens"], &other["reasoning_effort"]),
                (&json!(900), &json!("high")),
                "{url}"
            );
            assert!(other.get("max_completion_tokens").is_none(), "{url}");
        }
    }
}

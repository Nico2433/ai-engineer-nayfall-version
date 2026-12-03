//! An OpenAI-compatible Chat Completions server (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...) behind the same
//! `MessagesApi` the agent uses for Claude and Ollama (port of app/src/openai.ts). The agent keeps the conversation in
//! Anthropic's format; each request is translated to /chat/completions and the reply translated back.
use crate::api::{ApiError, MessagesApi, Signal};
use crate::js;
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
                                json!({"id": b["id"], "type": "function", "function": {"name": b["name"], "arguments": js::stringify(&input)}})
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
/// retries (`ApiError::Other`).
pub fn from_chat(reply: &Value) -> Result<Value, ApiError> {
    let choice = &reply["choices"][0];
    if !choice["message"].is_object() {
        return Err(ApiError::Other(format!(
            "Unexpected reply from the model server: {}",
            js::slice(&js::stringify(reply), 0, Some(200))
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
    for call in message["tool_calls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let args = &call["function"]["arguments"];
        let input = match args {
            Value::String(s) if s.trim().is_empty() => json!({}),
            Value::String(s) => js::parse(s).map_err(|_| {
                ApiError::Other(format!(
                    "The model's {} call wasn't valid JSON",
                    js::display(call["function"].get("name"))
                ))
            })?,
            Value::Null => json!({}),
            other => other.clone(),
        };
        let id = call["id"]
            .as_str()
            .filter(|i| !i.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("call_{}", content.len()));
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

/// The agent's `MessagesApi` over `${url}/chat/completions`. `url` includes the API version (".../v1"). HTTP errors are
/// `ApiError`s the agent reports instead of retrying.
pub struct OpenAiApi {
    pub url: String,
    pub api_key: Option<String>,
    pub effort: Option<String>,
}

impl OpenAiApi {
    pub fn new(url: &str, api_key: Option<&str>, effort: Option<&str>) -> OpenAiApi {
        OpenAiApi {
            url: url.trim_end_matches('/').to_string(),
            api_key: api_key.filter(|k| !k.is_empty()).map(String::from),
            effort: effort.map(String::from),
        }
    }

    async fn post(&self, request: &Value) -> Result<Value, ApiError> {
        let body = js::stringify(&to_chat(request, self.effort.as_deref()));
        let mut req = crate::http::client()
            .post(format!("{}/chat/completions", self.url))
            .header("content-type", "application/json")
            .body(body);
        if let Some(k) = &self.api_key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        // Unreachable server: the agent doesn't retry and the owner is told.
        let response = req
            .send()
            .await
            .map_err(|e| ApiError::Connection(e.without_url().to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| ApiError::Connection(e.to_string()))?;
        let json: Option<Value> = js::parse(&text).ok();
        if !status.is_success() {
            let message = json
                .as_ref()
                .and_then(|j| j["error"]["message"].as_str())
                .map(String::from)
                .unwrap_or_else(|| js::slice(&text, 0, Some(300)));
            return Err(ApiError::from_status(status.as_u16(), &message));
        }
        from_chat(&json.unwrap_or(Value::Null))
    }
}

#[async_trait(?Send)]
impl MessagesApi for OpenAiApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        tokio::select! {
            r = self.post(request) => r,
            _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
        }
    }
}

//! How each coding CLI's streamed JSON is read: the engineer's words, the tools used, how the run ended and why it failed.
use super::backends::{SERVER, game_tool};
use crate::config::CliKind;
use crate::failure::{FailureKind, classify};
use crate::wire;
use serde_json::Value;

/// One thing a CLI's output told us.
#[derive(Clone, Debug, PartialEq)]
pub enum CliEvent {
    Session(String),
    /// A block of the engineer's words.
    Text(String),
    /// A tool of the game server was called (name as the game knows it).
    Tool(String),
    /// The CLI used something that isn't a game tool: the run is stopped.
    Violation(String),
    /// The tools the CLI says it has (Claude Code's init line): anything that isn't a game tool is a violation.
    Inventory {
        names: Vec<String>,
        servers: Vec<String>,
    },
    /// The CLI says its provider failed and it will try again: why (it is still waiting for the model; no output).
    Retry(String),
    /// Its provider gave up on the request: why, in the CLI's own code (its words follow with `Done`).
    Failing(FailureKind),
    Done {
        /// The kind, as far as this line tells, and the CLI's own words (for the log only).
        error: Option<(FailureKind, String)>,
    },
}

fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        other => wire::display(Some(other)),
    }
}

fn nonblank(v: &Value) -> Option<&str> {
    v.as_str().filter(|t| !t.trim().is_empty())
}

/// Reads one CLI's output line by line. A line that isn't JSON is ignored.
pub fn parse_line(kind: CliKind, line: &str) -> Vec<CliEvent> {
    let Ok(e) = wire::parse(line) else {
        return vec![];
    };
    if !e.is_object() {
        return vec![];
    }
    match kind {
        CliKind::ClaudeCode => claude_events(&e),
        CliKind::Codex => codex_events(&e),
        CliKind::OpenCode => opencode_events(&e),
    }
}

/// Whether a line proves the run is at work though it says nothing: reasoning, a step, a piece of a reply under way.
/// (A retry and an error aren't: the CLI is then waiting, not working.)
pub fn shows_life(kind: CliKind, line: &str) -> bool {
    let Ok(e) = wire::parse(line) else {
        return false;
    };
    let is = e["type"].as_str().unwrap_or("");
    match kind {
        CliKind::ClaudeCode => {
            is == "stream_event"
                || (is == "system" && e["subtype"] == "thinking_tokens")
                || (is == "assistant" && !e["error"].is_string())
        }
        CliKind::Codex => {
            is == "turn.started" || (is.starts_with("item.") && e["item"]["type"] != "error")
        }
        CliKind::OpenCode => matches!(is, "step_start" | "step_finish" | "reasoning"),
    }
}

fn claude_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if e["type"] == "system"
        && e["subtype"] == "init"
        && let Some(id) = e["session_id"].as_str()
    {
        out.push(CliEvent::Session(id.into()));
        if let Some(tools) = e["tools"].as_array() {
            let servers = e["mcp_servers"]
                .as_array()
                .map(|a| a.iter().map(|x| s(&x["name"])).collect())
                .unwrap_or_default();
            out.push(CliEvent::Inventory {
                names: tools.iter().map(s).collect(),
                servers,
            });
        }
    }
    // (Documented: `error` on an assistant message says the text is Claude Code's own about a failed request, not the model's.)
    if e["type"] == "assistant" && e["error"].is_string() {
        out.push(CliEvent::Failing(claude_failure(&e["error"])));
    } else if e["type"] == "assistant"
        && let Some(blocks) = e["message"]["content"].as_array()
    {
        for block in blocks {
            if block["type"] == "text"
                && let Some(t) = nonblank(&block["text"])
            {
                out.push(CliEvent::Text(t.into()));
            } else if block["type"] == "tool_use" {
                let name = s(&block["name"]);
                out.push(match game_tool(CliKind::ClaudeCode, &name, None) {
                    Some(n) => CliEvent::Tool(n),
                    None => CliEvent::Violation(format!("Claude Code used its own tool {name}")),
                });
            }
        }
    }
    // (Documented: `system/api_retry`, one before each retry of a failed API request.)
    if e["type"] == "system" && e["subtype"] == "api_retry" {
        let status = e["error_status"]
            .as_i64()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        out.push(CliEvent::Retry(format!(
            "{}{status}, attempt {} of {}",
            s(&e["error"]),
            e["attempt"],
            e["max_retries"]
        )));
    }
    if e["type"] == "result" {
        if let Some(id) = e["session_id"].as_str() {
            out.push(CliEvent::Session(id.into()));
        }
        let error = e["is_error"].as_bool().unwrap_or(false).then(|| {
            let r = s(&e["result"]);
            let words = if !r.is_empty() && r != "null" {
                r
            } else if let Some(sub) = e["subtype"].as_str().filter(|x| !x.is_empty()) {
                sub.into()
            } else {
                "Claude Code failed".into()
            };
            let status = e["api_error_status"].as_u64().map(|s| s as u16);
            (classify(status, &[], &words), words)
        });
        out.push(CliEvent::Done { error });
    }
    out
}

/// Claude Code's own codes (code.claude.com/docs/en/agent-sdk/typescript, `SDKAssistantMessageError`).
fn claude_failure(code: &Value) -> FailureKind {
    match code.as_str().unwrap_or("") {
        "authentication_failed"
        | "oauth_org_not_allowed"
        | "account_on_hold"
        | "cloud_credential_error" => FailureKind::Key,
        "billing_error" => FailureKind::Credit,
        "rate_limit" => FailureKind::Limit,
        "model_not_found" => FailureKind::Model,
        "overloaded" | "server_error" => FailureKind::Unreachable,
        _ => FailureKind::Other,
    }
}

fn codex_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if e["type"] == "thread.started"
        && let Some(id) = e["thread_id"].as_str()
    {
        out.push(CliEvent::Session(id.into()));
    }
    let item = &e["item"];
    let kind = e["type"].as_str().unwrap_or("");
    if item.is_object() && (kind == "item.started" || kind == "item.completed") {
        let item_type = item["type"].as_str().unwrap_or("");
        if item_type == "agent_message"
            && kind == "item.completed"
            && let Some(t) = nonblank(&item["text"])
        {
            out.push(CliEvent::Text(t.into()));
        } else if item_type == "mcp_tool_call" && kind == "item.started" {
            let (tool, server) = (s(&item["tool"]), s(&item["server"]));
            out.push(match game_tool(CliKind::Codex, &tool, Some(&server)) {
                Some(n) => CliEvent::Tool(n),
                None => CliEvent::Violation(format!("Codex called {server}/{tool}")),
            });
        } else if item_type == "tool_call" {
            // Codex 0.178 reports a raw tool attempt as `tool_call {tool}` (no server, no input): an MCP tool is the
            // namespace and name joined, `mcp__<server>__<tool>`. A call that also has a typed `mcp_tool_call` item
            // is only that one; a bare one is counted when it completes (an unanswered one, started at the turn's
            // end, did nothing). `update_plan` only records a to-do list. Anything else (its code-mode `exec`, a
            // shell, an image tool, a sleep) isn't the game's.
            let tool = s(&item["tool"]);
            match tool.strip_prefix(format!("mcp__{SERVER}__").as_str()) {
                Some(name) if !name.is_empty() => {
                    if kind == "item.completed" {
                        out.push(CliEvent::Tool(name.to_string()));
                    }
                }
                _ if tool == "update_plan" => {}
                _ => out.push(CliEvent::Violation(format!(
                    "Codex started its own tool_call {tool}"
                ))),
            }
        } else if ![
            "agent_message",
            "reasoning",
            "error",
            "mcp_tool_call",
            "todo_list",
        ]
        .contains(&item_type)
        {
            // Anything else (a command, a file change, a search, an agent) isn't the game's.
            out.push(CliEvent::Violation(format!(
                "Codex started its own {}",
                s(&item["type"])
            )));
        }
    }
    if kind == "turn.completed" {
        out.push(CliEvent::Done { error: None });
    }
    if kind == "turn.failed" {
        let m = e["error"]["message"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| "Codex failed".into());
        // (Codex gives no code: only its words tell.)
        out.push(CliEvent::Done {
            error: Some((classify(None, &[], &m), m)),
        });
    }
    // (An "error" event is followed by turn.failed.)
    out
}

/// OpenCode's own codes (packages/core/src/session/to-session-error.ts); None: its words tell.
fn opencode_failure(code: &str) -> Option<FailureKind> {
    Some(match code {
        "provider.free-limit" | "provider.go-active" => FailureKind::FreeLimit,
        "provider.rate-limit"
        | "provider.go-limit"
        | "provider.chatgpt-limit"
        | "provider.chatgpt-workspace-limit" => FailureKind::Limit,
        "provider.quota" | "provider.budget-limit" | "provider.model-budget-limit" => {
            FailureKind::Credit
        }
        "provider.auth" | "provider.go-access" => FailureKind::Key,
        "provider.no-route" => FailureKind::Model,
        "provider.content-filter" => FailureKind::Refused,
        "provider.internal" | "provider.transport" | "provider.timeout" => FailureKind::Unreachable,
        _ => return None,
    })
}

fn opencode_events(e: &Value) -> Vec<CliEvent> {
    let mut out = vec![];
    if let Some(id) = e["sessionID"].as_str() {
        out.push(CliEvent::Session(id.into()));
    }
    let part = &e["part"];
    let kind = e["type"].as_str().unwrap_or("");
    if kind == "text"
        && let Some(t) = nonblank(&part["text"])
    {
        out.push(CliEvent::Text(t.into()));
    }
    if kind == "tool_use" {
        let name = s(&part["tool"]);
        match game_tool(CliKind::OpenCode, &name, None) {
            Some(n) => out.push(CliEvent::Tool(n)),
            // The offered-but-refused `read` (see READ_SENTINEL): only a call that failed is harmless.
            None if name == "read" && part["state"]["status"] == "error" => {}
            None => out.push(CliEvent::Violation(format!(
                "OpenCode used its own tool {name}"
            ))),
        }
    }
    // Its own retries with a backoff (a rate limit, an overloaded provider), said as they happen: seen with a local stand-in
    // answering 429 and 503 (OpenCode 2.6.4): {type:"retry", attempt, nextRetryAt, error:{type, message, status, retryAfterMs?}}.
    if kind == "retry" {
        let error = &e["error"];
        let status = error["status"]
            .as_i64()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        let wait = e["nextRetryAt"]
            .as_i64()
            .zip(e["timestamp"].as_i64())
            .map(|(next, now)| format!(", next try in {}s", ((next - now).max(0) + 500) / 1000))
            .unwrap_or_default();
        out.push(CliEvent::Retry(format!(
            "{}{status}: {}, attempt {}{wait}",
            s(&error["type"]),
            s(&error["message"]),
            e["attempt"]
        )));
    }
    if kind == "step_finish" && part["reason"] != "tool-calls" {
        out.push(CliEvent::Done { error: None });
    }
    if kind == "error" {
        let message = e["error"]["message"]
            .as_str()
            .map(String::from)
            .or_else(|| e["error"]["type"].as_str().map(String::from))
            .unwrap_or_else(|| "OpenCode failed".into());
        let kind = e["error"]["type"].as_str().and_then(opencode_failure);
        let status = e["error"]["status"].as_u64().map(|s| s as u16);
        out.push(CliEvent::Done {
            error: Some((
                kind.unwrap_or_else(|| classify(status, &[], &message)),
                message,
            )),
        });
    }
    out
}

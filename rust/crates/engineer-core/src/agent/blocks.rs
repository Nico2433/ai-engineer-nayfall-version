//! Message and content blocks: sizing, cleaning a reply up and whether another API takes a history.
use super::*;

/// A rough token count for local context budgeting (JSON-heavy text runs about 3 characters a token).
pub fn tokens(text: &str) -> i64 {
    (wire::len(text) as f64 / 3.0).ceil() as i64
}

/// `JSON.stringify(message, replacer)` where the replacer drops thinking blocks (an array element becomes `null`).
pub(super) fn without_thinking(v: &Value) -> Value {
    let is_thinking = |v: &Value| {
        matches!(
            v.get("type").and_then(Value::as_str),
            Some("thinking") | Some("redacted_thinking")
        )
    };
    match v {
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|e| {
                    if is_thinking(e) {
                        Value::Null
                    } else {
                        without_thinking(e)
                    }
                })
                .collect(),
        ),
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(_, e)| !is_thinking(e))
                .map(|(k, e)| (k.clone(), without_thinking(e)))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(crate) fn message_tokens(message: &Value) -> i64 {
    tokens(&wire::stringify(&without_thinking(message)))
}

pub fn blocks_of(message: &Value) -> Vec<Value> {
    match &message["content"] {
        Value::String(s) => vec![json!({"type": "text", "text": s})],
        Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

pub(crate) fn is_user(m: &Value) -> bool {
    m["role"] == "user"
}

pub(crate) fn text_of(b: &Value) -> Option<&str> {
    (b["type"] == "text").then(|| b["text"].as_str()).flatten()
}

/// Some local models always reason, and with thinking off Ollama returns that reasoning as reply text ending in
/// `</think>`. Keep only what follows it.
pub fn without_reasoning(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .flat_map(|b| {
            let Some(text) = text_of(b).filter(|t| t.contains("</think>")) else {
                return vec![b.clone()];
            };
            let at = text.rfind("</think>").unwrap() + "</think>".len();
            let kept = text[at..].trim();
            if kept.is_empty() {
                vec![]
            } else {
                let mut nb = b.clone();
                nb["text"] = json!(kept);
                vec![nb]
            }
        })
        .collect()
}

/// The reply's content without its repeated tool calls (same name and input) and, with a cap, those past the first `cap`
/// distinct ones; how many were dropped. A dropped call is never stored, so every kept tool_use still gets its result.
pub fn limit_tool_calls(content: &[Value], cap: Option<usize>) -> (Vec<Value>, usize) {
    let mut seen = HashSet::new();
    let mut dropped = 0;
    let kept = content
        .iter()
        .filter(|b| {
            if b["type"] != "tool_use" {
                return true;
            }
            let key = format!("{} {}", b["name"], b["input"]);
            let keep = !seen.contains(&key) && cap.is_none_or(|c| seen.len() < c);
            if keep {
                seen.insert(key);
            } else {
                dropped += 1;
            }
            keep
        })
        .cloned()
        .collect();
    (kept, dropped)
}

/// Small local models can loop, repeating the same lines. Keep each paragraph once.
pub fn without_repeats(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .flat_map(|b| {
            let Some(text) = text_of(b) else {
                return vec![b.clone()];
            };
            let mut seen = HashSet::new();
            let kept: Vec<&str> = rx!(r"\n\s*\n")
                .split(text)
                .filter(|p| {
                    let key = p.trim().to_lowercase();
                    !key.is_empty() && seen.insert(key)
                })
                .collect();
            if kept.is_empty() {
                vec![]
            } else {
                let mut nb = b.clone();
                nb["text"] = json!(kept.join("\n\n"));
                vec![nb]
            }
        })
        .collect()
}

/// Small local models sometimes write a tool's name as their reply instead of calling it. For a tool that needs no
/// arguments, that's an unambiguous call: make it one.
pub fn text_tool_call(content: &[Value], catalog: &Catalog) -> Vec<Value> {
    if content.iter().any(|b| b["type"] == "tool_use") {
        return content.to_vec();
    }
    let texts: Vec<&Value> = content.iter().filter(|b| b["type"] == "text").collect();
    if texts.len() != 1 {
        return content.to_vec();
    }
    let name: String = texts[0]["text"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !"`.!()".contains(*c))
        .collect();
    let tool = catalog.tools.iter().find(|t| {
        t["name"] == name.as_str()
            && t["input_schema"]["required"]
                .as_array()
                .is_none_or(|r| r.is_empty())
    });
    if tool.is_none() {
        return content.to_vec();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    content
        .iter()
        .map(|b| if b["type"] == "text" { json!({"type": "tool_use", "id": format!("toolu_text_{now}"), "name": name, "input": {}}) } else { b.clone() })
        .collect()
}

/// An error text with numbers, coordinates and quoted names dropped.
pub fn error_class(text: &str) -> String {
    let a = rx!(r"\{[^}]*\}").replace_all(text, "{}").into_owned();
    let b = rx!(r"-?\d+(\.\d+)?").replace_all(&a, "#").into_owned();
    let c = rx!(r"\s+").replace_all(&b, " ").into_owned();
    wire::slice(&c, 0, Some(120))
}

/// Counts a failure of `name`; the guidance to add to its result once it has failed MAX_SAME_FAILURES times the same way.
pub fn failure_guard(
    counts: &mut HashMap<String, usize>,
    name: &str,
    error: &str,
) -> Option<String> {
    let key = format!("{name} {}", error_class(error));
    let n = counts.entry(key).or_insert(0);
    *n += 1;
    (*n >= MAX_SAME_FAILURES).then(|| format!(" [{name} has failed this same way {n} times this turn, whatever you aimed it at. Stop doing this: try something different (another tool, another approach), or tell your owner what is blocking you.]"))
}

/// Whether an assistant's content holds nothing to send: no server takes such a message, so none enters the conversation.
/// Reasoning alone is nothing too. (Claude's thinking reference lists a request that ends with a thinking block as a 400:
/// platform.claude.com/docs/en/build-with-claude/thinking/reference/blocks. A Chat Completions server is never sent it.)
pub(super) fn says_nothing(content: &[Value]) -> bool {
    content.iter().all(|b| match b["type"].as_str() {
        Some("text") => b["text"].as_str().is_none_or(|t| t.trim().is_empty()),
        Some("thinking" | "redacted_thinking") => true,
        _ => false,
    })
}

/// The ids of every call in `messages`.
pub(super) fn call_ids(messages: &[Value]) -> HashSet<String> {
    let blocks = messages.iter().flat_map(blocks_of);
    blocks
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["id"].as_str().map(String::from))
        .collect()
}

/// A call whose id another has (`taken`: those before these) gets one of our own: a conversation names each call once, and
/// some servers number their calls afresh in every reply. Gives each renamed call as (its old id, how many of these calls
/// had that id before it, its new id).
pub(super) fn own_ids(
    content: &mut [Value],
    taken: &mut HashSet<String>,
) -> Vec<(String, usize, String)> {
    let mut here: HashMap<String, usize> = HashMap::new();
    let mut renamed = vec![];
    for block in content.iter_mut().filter(|b| b["type"] == "tool_use") {
        let Some(id) = block["id"].as_str().map(String::from) else {
            continue;
        };
        let nth = here.entry(id.clone()).or_insert(0);
        if !taken.insert(id.clone()) {
            let new = format!("call_{}", uuid::Uuid::new_v4().simple());
            taken.insert(new.clone());
            block["id"] = json!(new);
            renamed.push((id, *nth, new));
        }
        *nth += 1;
    }
    renamed
}

pub(super) fn tool_ids(blocks: &[Value]) -> Vec<&Value> {
    blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| &b["id"])
        .collect()
}

/// Tool calls and results pair exactly: every call id is unique and answered once, in the very next message, which
/// answers nothing else; no result without its call.
pub(super) fn pairs_exact(messages: &[Value]) -> bool {
    let mut ids: HashSet<String> = HashSet::new();
    for (i, message) in messages.iter().enumerate() {
        let blocks = blocks_of(message);
        let calls: Vec<&Value> = blocks.iter().filter(|b| b["type"] == "tool_use").collect();
        let results: Vec<&Value> = blocks
            .iter()
            .filter(|b| b["type"] == "tool_result")
            .collect();
        if is_user(message) && !calls.is_empty() {
            return false;
        }
        if message["role"] == "assistant" && !results.is_empty() {
            return false;
        }
        for call in &calls {
            let Some(id) = call["id"].as_str() else {
                return false;
            };
            if !ids.insert(id.to_string()) {
                return false;
            }
        }
        if !calls.is_empty() && !messages.get(i + 1).is_some_and(is_user) {
            return false;
        }
        if is_user(message) {
            let expected: Vec<Value> = match i.checked_sub(1).map(|p| &messages[p]) {
                Some(prev) if prev["role"] == "assistant" => tool_ids(&blocks_of(prev))
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>(),
                _ => vec![],
            };
            let answered: Vec<&Value> = results.iter().map(|r| &r["tool_use_id"]).collect();
            let unique: HashSet<String> = answered.iter().map(|v| v.to_string()).collect();
            if unique.len() != answered.len() || answered.len() != expected.len() {
                return false;
            }
            if !expected.iter().all(|id| answered.contains(&id)) {
                return false;
            }
        }
    }
    true
}

pub(super) fn supported(to: Format, from: Option<Format>, block: &Value) -> bool {
    let claude_id = |v: &Value| {
        v.as_str()
            .is_some_and(|s| rx!(r"^[a-zA-Z0-9_-]+$").is_match(s))
            || (!v.is_string() && rx!(r"^[a-zA-Z0-9_-]+$").is_match(&wire::show(Some(v))))
    };
    let signed = block["signature"].as_str().is_some_and(|s| !s.is_empty());
    match block["type"].as_str().unwrap_or("") {
        "text" => block["text"].is_string(),
        "tool_use" => to != Format::Claude || claude_id(&block["id"]),
        "tool_result" => to != Format::Claude || claude_id(&block["tool_use_id"]),
        // Claude replays only its own signed thinking; a plain backend only its own (unsigned) reasoning.
        "thinking" => {
            if to == Format::Claude {
                from != Some(Format::Plain) && signed
            } else {
                from == Some(Format::Plain) || (from.is_none() && !signed)
            }
        }
        "redacted_thinking" => {
            to == Format::Claude
                && from != Some(Format::Plain)
                && block["data"].as_str().is_some_and(|d| !d.is_empty())
        }
        "compaction" => to == Format::Claude && from != Some(Format::Plain),
        _ => to == Format::Claude && from == Some(Format::Claude),
    }
}

pub(super) fn results_lead(blocks: &[Value]) -> bool {
    match blocks.iter().position(|b| b["type"] != "tool_result") {
        None => true,
        Some(first) => blocks[first..].iter().all(|b| b["type"] != "tool_result"),
    }
}

/// Whether a history written by `from` (None: unknown) can be sent to a `to` backend as it is.
pub fn accepts(to: Format, from: Option<Format>, messages: &[Value]) -> bool {
    pairs_exact(messages)
        && messages
            .iter()
            .all(|m| blocks_of(m).iter().all(|b| supported(to, from, b)))
        && (to != Format::Claude || messages.iter().all(|m| results_lead(&blocks_of(m))))
}

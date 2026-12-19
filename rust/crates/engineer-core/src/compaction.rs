//! Keeping a long conversation inside a model's context (local and OpenAI-compatible models; the Claude API compacts on
//! its own side and a coding CLI keeps its own session, see docs/decisions.md).
//!
//! The saved conversation never loses a message. What is *sent* is derived from it and two numbers (`Compaction`),
//! which move in batches, and the start of what is sent also moves at each new owner request (`live_from`: older requests
//! are only in the summary), so within one request the bytes of everything already sent stay the same from request to request
//! and a server's prompt cache (llama.cpp's prefix reuse) keeps working:
//!
//! * `cut`: the messages before it (a turn start) are not sent; `handoff.rs` summarizes them in one block before the rest.
//! * `slim`: in what is sent, the world snapshots of messages before it that a newer one replaced (`[What you see
//!   now]`, `[Memory]` and the results of `observe` and `inventory`) are one short line each; the newest of each stays
//!   whole. Every tool call keeps its result, and a failed call's error is never touched.
//!
//! When what would be sent passes the high-water mark, one batch moves both (`plan`): everything older is slimmed and the
//! start is moved to the earliest turn that brings the size down to the low-water mark. Nothing is asked of a model.
use crate::agent::{REPLY_EXCERPT, blocks_of, is_user, jsre, message_tokens, rx, text_of};
use crate::handoff::{
    Detail, HandoffEntry, Spoken, Why, handoff_entries_with, request_text, summary_text_for,
};
use crate::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

/// What of a conversation is sent. Both are indexes into the saved messages and only grow (until the chat is cleared).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Compaction {
    /// The first message sent: a turn's input. Everything before is summarized.
    pub cut: usize,
    /// Messages before this one have their superseded snapshots shortened.
    pub slim: usize,
}

impl Compaction {
    /// The state as saved next to the messages; nothing when there is none.
    pub fn to_value(self) -> Option<Value> {
        (self != Compaction::default()).then(|| json!({"cut": self.cut, "slim": self.slim}))
    }

    /// The state read back, only if it fits these messages (a hand-edited or older file starts from none).
    pub fn from_value(saved: &Value, messages: &[Value]) -> Compaction {
        let at = |k: &str| {
            saved
                .get(k)
                .filter(|v| wire::is_integer(v))
                .and_then(Value::as_f64)
                .filter(|f| *f >= 0.0)
                .map(|f| f as usize)
        };
        match (at("cut"), at("slim")) {
            (Some(cut), Some(slim))
                if cut <= slim
                    && slim <= messages.len()
                    && (cut == 0 || messages.get(cut).is_some_and(starts_turn)) =>
            {
                Compaction { cut, slim }
            }
            _ => Compaction::default(),
        }
    }
}

/// What a batch decided and what it was worth, in tokens as `tokens()` counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub state: Compaction,
    pub before: i64,
    pub after: i64,
}

/// The sizes a conversation moves between, in tokens of what is sent: shortened once it passes the first, down to the second.
pub fn marks(budget: i64) -> (i64, i64) {
    (budget * 3 / 4, budget * 2 / 5)
}

/// The most characters of summary a model with `context` tokens of context, `budget` of them for the conversation, gets:
/// a sixteenth of the context or an eighth of the room, whichever is less, in steps of 100 tokens (so a tool offered or
/// hidden doesn't move it) and between 200 and 2,000 tokens.
pub fn summary_chars(context: i64, budget: i64) -> i64 {
    (context / 16)
        .min(budget / 8)
        .div_euclid(100)
        .saturating_mul(100)
        .clamp(200, 2000)
        * 3
}

/// A turn starts with an input (owner message or events), never with tool results or a nudge.
pub fn starts_turn(m: &Value) -> bool {
    is_user(m)
        && match &m["content"] {
            Value::String(_) => true,
            Value::Array(a) => a.iter().all(|b| {
                b["type"] == "text" && !b["text"].as_str().unwrap_or("").starts_with("[App]")
            }),
            _ => false,
        }
}

/// A turn the players started: a message of theirs, or the owner's setting. The runner puts `[Memory]`, the events and
/// the snapshot before the players' messages, so their label is looked for at the start of any line.
fn owner_turn(m: &Value) -> bool {
    starts_turn(m)
        && blocks_of(m).iter().filter_map(|b| text_of(b)).any(|t| {
            t.starts_with("[Setting]")
                || rx!(r"(?m)^\[(?:Your owner says|Player [^\]\n]{1,60} says)\]").is_match(t)
        })
}

/// Where the live part of the conversation starts: the owner's second-to-last request. Older requests are only ever in
/// the summary, as past: a small model that sees one as a live turn does it again, and one that sees its own earlier talk-only
/// replies copies them (CLAUDE.md, Local models: no tool call in 0 of 6 replays with the whole history, 8 of 8 with this).
pub fn live_from(messages: &[Value]) -> usize {
    let owners: Vec<usize> = (0..messages.len())
        .filter(|&i| owner_turn(&messages[i]))
        .collect();
    owners
        .len()
        .checked_sub(2)
        .map_or(0, |second_last| owners[second_last])
}

/// The first message sent for `state`: where it says, never before the live part.
pub fn cut_of(messages: &[Value], state: Compaction) -> usize {
    state.cut.max(live_from(messages)).min(messages.len())
}

/// The newest whole turns that fit in `budget` tokens, and always the current turn.
pub fn recent_turns(messages: &[Value], budget: i64) -> Vec<Value> {
    let mut start = messages.len();
    let mut used = 0;
    for i in (0..messages.len()).rev() {
        used += message_tokens(&messages[i]);
        if used > budget && start < messages.len() {
            break;
        }
        if starts_turn(&messages[i]) {
            start = i;
        }
    }
    messages[start..].to_vec()
}

/// The text of the newest talk-only reply (no tool call), cut to REPLY_EXCERPT characters.
fn last_reply_excerpt(messages: &[Value]) -> Option<String> {
    for m in messages.iter().rev() {
        if m["role"] != "assistant" {
            continue;
        }
        let blocks = blocks_of(m);
        if blocks.iter().any(|b| b["type"] == "tool_use") {
            continue;
        }
        let said = blocks
            .iter()
            .map(|b| text_of(b).unwrap_or(""))
            .collect::<Vec<_>>()
            .join(" ");
        let said = said.trim();
        if !said.is_empty() {
            return Some(if wire::len(said) > REPLY_EXCERPT {
                format!(
                    "{}…",
                    wire::slice(said, 0, Some(REPLY_EXCERPT as isize - 1))
                )
            } else {
                said.to_string()
            });
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------------------------------
// Slimming: what a newer snapshot replaced

/// Tools whose result is a look at the world: a newer call's result replaces an older one.
const SNAPSHOT_TOOLS: [&str; 2] = ["observe", "inventory"];
/// An `observe` result and the `[What you see now]` the runner puts in a turn's input (an observe of its own) are one kind of
/// snapshot: the newest of them stays whole.
fn look_kind(tool: &str) -> String {
    if tool == "observe" { "look".into() } else { tool.into() }
}
const SEEN: &str = "[What you see now]";
const MEMORY: &str = "[Memory]";
const SEEN_OLD: &str = "[What you see now] (an older look, left out: the newest is further down)";
const MEMORY_OLD: &str = "[Memory] (an older copy, left out: the newest is further down)";

/// The sections of a turn's input (the runner joins them by a blank line): where each starts.
fn section_starts(text: &str) -> Vec<usize> {
    let header = rx!(
        r"\n\n\[(?:Setting|World|Memory|Game events|What you see now|Current request[^\]\n]*|Your owner says|Player [^\]\n]{1,60} says)\]"
    );
    std::iter::once(0)
        .chain(header.find_iter(text).map(|m| m.start() + 2))
        .collect()
}

/// Whether `text` has a section that starts with `label`.
fn has_section(text: &str, label: &str) -> bool {
    section_starts(text)
        .iter()
        .any(|&at| text[at..].starts_with(label))
}

/// `text` with the sections of the kinds not kept shortened; None when nothing changes.
fn slim_text(text: &str, keep_seen: bool, keep_memory: bool) -> Option<String> {
    let starts = section_starts(text);
    let mut changed = false;
    let mut parts: Vec<&str> = vec![];
    for (n, &at) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(text.len(), |next| next - 2);
        let part = &text[at..end];
        let short = if part.starts_with(SEEN) && !keep_seen {
            Some(SEEN_OLD)
        } else if part.starts_with(MEMORY) && !keep_memory {
            Some(MEMORY_OLD)
        } else {
            None
        };
        changed |= short.is_some();
        parts.push(short.unwrap_or(part));
    }
    changed.then(|| parts.join("\n\n"))
}

/// `part` with the snapshots that something newer within its first `upto` messages replaced shortened.
fn slim_older(part: &[Value], upto: usize) -> Vec<Value> {
    let upto = upto.min(part.len());
    let mut out = part.to_vec();
    if upto == 0 {
        return out;
    }
    // The tool each call id named; the newest message of each kind.
    let mut tool_of: HashMap<&str, &str> = HashMap::new();
    let mut newest: HashMap<String, usize> = HashMap::new();
    let snapshot_result = |block: &Value, tool_of: &HashMap<&str, &str>| -> Option<String> {
        (block["type"] == "tool_result" && block["is_error"] != true)
            .then(|| block["tool_use_id"].as_str())
            .flatten()
            .and_then(|id| tool_of.get(id))
            .filter(|name| SNAPSHOT_TOOLS.contains(name))
            .map(|name| name.to_string())
    };
    for (i, message) in part[..upto].iter().enumerate() {
        let Some(blocks) = message["content"].as_array() else {
            continue;
        };
        for block in blocks {
            if block["type"] == "tool_use"
                && let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str())
            {
                tool_of.insert(id, name);
            }
            if let Some(name) = snapshot_result(block, &tool_of) {
                newest.insert(look_kind(&name), i);
            }
            if let Some(text) = text_of(block).filter(|_| is_user(message)) {
                for (kind, label) in [("look", SEEN), ("memory", MEMORY)] {
                    if has_section(text, label) {
                        newest.insert(kind.into(), i);
                    }
                }
            }
        }
    }
    for i in 0..upto {
        let Some(blocks) = part[i].get("content").and_then(Value::as_array) else {
            continue;
        };
        let whole = |kind: &str| newest.get(kind) == Some(&i);
        let mut edited: Vec<Value> = blocks.clone();
        let mut changed = false;
        for block in edited.iter_mut() {
            if let Some(name) = snapshot_result(block, &tool_of) {
                if !whole(&look_kind(&name)) {
                    block["content"] = json!(format!(
                        "(an older {name} result, left out: a newer one comes later)"
                    ));
                    changed = true;
                }
            } else if let Some(text) = text_of(block).filter(|_| is_user(&part[i]))
                && let Some(short) = slim_text(text, whole("look"), whole("memory"))
            {
                block["text"] = json!(short);
                changed = true;
            }
        }
        if changed {
            out[i]["content"] = Value::Array(edited);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// What is sent

/// The messages sent for the saved ones under `state`, without the summary of what is cut: the turns from `cut` on, the
/// older snapshots shortened, earlier talk-only replies and nudges left out, the current turn whole. What the owner last
/// saw the engineer say comes first in the current turn, as a bounded excerpt, even when it fell before the cut.
pub fn window(messages: &[Value], state: Compaction) -> Vec<Value> {
    let cut = cut_of(messages, state);
    let recent = slim_older(&messages[cut..], state.slim.saturating_sub(cut));
    let mut current = recent.len().saturating_sub(1);
    while current > 0 && !starts_turn(&recent[current]) {
        current -= 1;
    }
    let mut out: Vec<Value> = vec![];
    for (i, message) in recent.iter().enumerate() {
        let blocks = blocks_of(message);
        if i < current {
            if message["role"] == "assistant" && !blocks.iter().any(|b| b["type"] == "tool_use") {
                continue;
            }
            if is_user(message)
                && blocks
                    .iter()
                    .all(|b| text_of(b).is_some_and(|t| t.starts_with("[App]")))
            {
                continue;
            }
        }
        // The current turn is the owner's: what they last saw from the engineer comes first, as a bounded excerpt.
        if i == current
            && owner_turn(message)
            && out.last().is_some_and(is_user)
            && let Some(excerpt) = last_reply_excerpt(&messages[..cut + current])
        {
            out.push(json!({"role": "assistant", "content": [{"type": "text", "text": excerpt}]}));
        }
        // Leaving out a reply puts two user messages next to each other: send them as one.
        if out.last().is_some_and(|p| p["role"] == message["role"]) {
            let last = out.last_mut().unwrap();
            let mut merged = blocks_of(last);
            merged.extend(blocks);
            last["content"] = Value::Array(merged);
        } else {
            out.push(json!({"role": message["role"], "content": blocks}));
        }
    }
    out
}

/// What a local model is sent when nothing is remembered between requests: the newest whole turns that fit `budget`.
/// (The agent keeps a `Compaction` instead, so what it sent stays put.)
pub fn local_history(messages: &[Value], budget: i64) -> Vec<Value> {
    let cut = messages.len() - recent_turns(messages, budget).len();
    window(messages, Compaction { cut, slim: cut })
}

/// The tokens a request would carry for these messages under `state`; the summary of a cut is counted at its
/// largest (`summary_tokens`), which is what makes the decision the same wherever the text lands.
fn sent_tokens(messages: &[Value], state: Compaction, summary_tokens: i64) -> i64 {
    let summary = if cut_of(messages, state) > 0 {
        summary_tokens
    } else {
        0
    };
    summary
        + window(messages, state)
            .iter()
            .map(message_tokens)
            .sum::<i64>()
}

/// Whether the conversation has passed the high-water mark and, if so, the one batch that brings it down to the
/// low-water mark: `budget` is the tokens the model has for the conversation, `summary_tokens` the most the summary of
/// a cut can take. None while it fits, and when nothing shorter exists (a current turn that alone is too large).
pub fn plan(
    messages: &[Value],
    state: Compaction,
    budget: i64,
    summary_tokens: i64,
) -> Option<Batch> {
    let (high, low) = marks(budget);
    let before = sent_tokens(messages, state, summary_tokens);
    if before <= high || messages.is_empty() {
        return None;
    }
    // Everything there is now is slimmed; the cut goes to the earliest turn that brings it under the low mark.
    let slim = messages.len();
    let base = cut_of(messages, state);
    let slimmed = slim_older(&messages[base..], slim - base);
    let mut from_end = vec![0i64; slimmed.len() + 1];
    for i in (0..slimmed.len()).rev() {
        from_end[i] = from_end[i + 1] + message_tokens(&slimmed[i]);
    }
    let current = (base..messages.len())
        .rev()
        .find(|&i| starts_turn(&messages[i]))
        .unwrap_or(base);
    let cut = (base..=current)
        .filter(|&i| i == base || starts_turn(&messages[i]))
        .find(|&i| (if i > 0 { summary_tokens } else { 0 }) + from_end[i - base] <= low)
        .unwrap_or(current);
    let next = Compaction { cut, slim };
    let after = sent_tokens(messages, next, summary_tokens);
    // A batch changes what is sent from its start (a log line, a save, the server's cache): only for a real gain, a tenth of
    // the room, unless the request is over the room. (A current turn that alone stays above the mark would otherwise
    // be shortened by every new look.)
    (after < before && (before - after >= budget / 10 || before > budget)).then_some(Batch {
        state: next,
        before,
        after,
    })
}

/// The tokens the turn that starts at `from` is sent as when messages before `slim` have their superseded snapshots shortened.
pub fn turn_tokens(messages: &[Value], from: usize, slim: usize) -> i64 {
    let from = from.min(messages.len());
    slim_older(&messages[from..], slim.saturating_sub(from))
        .iter()
        .map(message_tokens)
        .sum()
}

/// A turn that has grown past `limit` tokens: what it is really sent as (`used`) and, when shortening every superseded
/// snapshot in it now would make it smaller, that one batch (the cut stays, `slim` moves to the end: the prompt cache is lost
/// once, not at each call). The newest look of each kind stays whole and no call loses its result.
pub fn in_turn(
    messages: &[Value],
    state: Compaction,
    from: usize,
    limit: i64,
) -> (i64, Option<Batch>) {
    let used = turn_tokens(messages, from, state.slim);
    if used <= limit || state.slim >= messages.len() {
        return (used, None);
    }
    let after = turn_tokens(messages, from, messages.len());
    let batch = (after < used).then_some(Batch {
        state: Compaction {
            cut: state.cut,
            slim: messages.len(),
        },
        before: used,
        after,
    });
    (used, batch)
}

/// A stretch of the conversation that didn't happen: an older save of the game was loaded after it (messages `from..to`, the
/// loaded save being at game tick `tick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Older {
    pub from: usize,
    pub to: usize,
    pub tick: i64,
}

impl Older {
    pub fn to_value(self) -> Value {
        json!({"from": self.from, "to": self.to, "tick": self.tick})
    }

    pub fn from_value(v: &Value, len: usize) -> Option<Older> {
        let at = |k: &str| v.get(k).filter(|x| wire::is_integer(x))?.as_i64();
        let (from, to, tick) = (at("from")?, at("to")?, at("tick")?);
        (0 <= from && from <= to && to as usize <= len).then_some(Older {
            from: from as usize,
            to: to as usize,
            tick,
        })
    }
}

/// What stands in the place of what happened after an older save was loaded.
pub const DIDNT_HAPPEN: &str = "(this didn't happen: an older save of the game was loaded afterwards)";

/// The first message of the turns that came after game tick `tick`: `ticks` is (the message a turn began at, the tick it began at).
pub fn first_after(ticks: &[(usize, i64)], tick: i64) -> Option<usize> {
    ticks.iter().find(|(_, t)| *t > tick).map(|(at, _)| *at)
}

/// `messages` with the stretches in `older` made empty of what they said happened: every text, call result and call's
/// input is a plain "didn't happen" (a call keeps its result and its id, so pairs stay exact), no result is an error, no
/// look, memory, event, failure or request of it is left. The same messages and stretches always give the same bytes.
pub fn voided(messages: &[Value], older: &[Older]) -> Vec<Value> {
    let mut out = messages.to_vec();
    for o in older {
        for m in out.iter_mut().take(o.to).skip(o.from) {
            let Some(blocks) = m["content"].as_array() else {
                continue;
            };
            let blocks: Vec<Value> = blocks
                .iter()
                .map(|b| match b["type"].as_str() {
                    Some("text") => json!({"type": "text", "text": DIDNT_HAPPEN}),
                    Some("tool_result") => {
                        json!({"type": "tool_result", "tool_use_id": b["tool_use_id"], "content": DIDNT_HAPPEN})
                    }
                    Some("tool_use") => {
                        json!({"type": "tool_use", "id": b["id"], "name": b["name"], "input": {}})
                    }
                    _ => b.clone(),
                })
                .collect();
            m["content"] = Value::Array(blocks);
        }
    }
    out
}

/// The records (`Spoken`: requests, finished jobs) of the messages outside every stretch of `older`.
pub fn outside(records: &[Spoken], older: &[Older]) -> Vec<Spoken> {
    records
        .iter()
        .filter(|r| !older.iter().any(|o| o.from <= r.at && r.at < o.to))
        .cloned()
        .collect()
}

/// What the app knows of a conversation besides its messages, for the summary of what was cut.
pub struct Kept<'a> {
    /// The lines a model switch handed over earlier.
    pub handoff: &'a [HandoffEntry],
    pub spoken: &'a [Spoken],
    pub spoken_from: usize,
    pub done: &'a [Spoken],
}

/// The summary of the messages before `cut` for a model with `context` tokens of context: the same text every time
/// for the same messages (the summarizer is `handoff.rs`; no model is asked), within `summary_chars(context, budget)`.
pub fn shortened_summary(
    messages: &[Value],
    cut: usize,
    kept: &Kept,
    context: i64,
    budget: i64,
) -> String {
    let mut entries = kept.handoff.to_vec();
    entries.extend(handoff_entries_with(
        &messages[..cut.min(messages.len())],
        Some(kept.spoken),
        Some(kept.spoken_from),
        kept.done,
        Detail::Full,
    ));
    // The owner's newest request, from the part that is sent: a failure of the same one is still worth knowing.
    let mut live = None;
    'found: for m in messages[cut.min(messages.len())..].iter().rev() {
        if !owner_turn(m) {
            continue;
        }
        for block in blocks_of(m).iter().rev() {
            let Some(text) = text_of(block) else { continue };
            for part in text.split("\n\n").rev() {
                if let Some(r) = request_text(part) {
                    live = Some(r);
                    break 'found;
                }
            }
        }
    }
    summary_text_for(
        &entries,
        summary_chars(context, budget),
        Why::Shortened,
        live.as_deref(),
    )
}

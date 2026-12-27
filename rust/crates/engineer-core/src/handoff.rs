//! The factual summary of a conversation: who asked what, what the engineer said, what finished, what failed and why,
//! what may still be open. It is the one summarizer: a model switch, a coding CLI's fresh session and the shortening of
//! a long conversation (`compaction.rs`) all read it. It is built from the messages and the game's own records, never by
//! asking a model, so the same messages always give the same text.
use crate::agent::{blocks_of, is_user, jsre, rx, text_of};
use crate::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

/// One line of a handed-off conversation: who asked what, what the engineer said, what got done, what failed.
#[derive(Clone, Debug, PartialEq)]
pub struct HandoffEntry {
    /// "request" | "reply" | "done" | "failed"
    pub kind: String,
    pub text: String,
}

impl HandoffEntry {
    pub(crate) fn new(kind: &str, text: String) -> HandoffEntry {
        HandoffEntry {
            kind: kind.into(),
            text,
        }
    }
    pub(crate) fn to_value(&self) -> Value {
        json!({"kind": self.kind, "text": self.text})
    }
}

/// A player's message as the runner labelled it, and the index of the history message that carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub at: usize,
    pub text: String,
}

impl Spoken {
    pub(crate) fn to_value(&self) -> Value {
        json!({"at": self.at, "text": self.text})
    }
}

const ENTRY_CHARS: usize = 200;
/// A failed job's reason is what the engineer needs to avoid trying the same again: it gets more room.
const FAILED_CHARS: usize = 260;
/// Entries a model switch keeps.
pub(crate) const HANDOFF_ENTRIES: usize = 60;
/// Entries a shortened conversation's summary starts from (its size is bounded by characters).
const SUMMARY_ENTRIES: usize = 200;
const DONE_SHOWN: usize = 12;
const FAILED_SHOWN: usize = 8;
const DID_SHOWN: usize = 12;
const CALL_CHARS: usize = 100;
/// The job's or goal's name in a request's label.
const NOTE_CHARS: usize = 48;
pub(crate) const CURRENT: &str = "[Current request: act on this]\n";

/// How much of a history becomes lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail<'a> {
    /// Requests, replies and finished jobs (what a model switch has always handed over).
    Brief,
    /// Also what failed and why (job failures, a goal blocked, a tool's error), and the same line seen again counted
    /// once ("… (x3)") instead of repeated.
    Full,
    /// `Full`, and each tool call that changed something (the set: the tools that only read). For a coding CLI, which gets
    /// no tool calls: a finished job's record names none of what it did.
    CatchUp(&'a std::collections::HashSet<String>),
}

/// Why a summary is being given, which words its first line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The owner switched the engineer to another model.
    Switched,
    /// The app shortened the conversation to fit the model's context.
    Shortened,
    /// A coding CLI's own session is resumed, and this is what it hasn't heard.
    Missed,
    /// A model the app talks to reads the conversation, which holds no coding CLI's calls.
    Calls,
}

fn clip_to(text: &str, max: usize) -> String {
    let one = rx!(r"\s+").replace_all(text, " ").trim().to_string();
    if wire::len(&one) > max {
        format!("{}…", wire::slice(&one, 0, Some(max as isize - 1)))
    } else {
        one
    }
}

fn clip(text: &str) -> String {
    clip_to(text, ENTRY_CHARS)
}

fn speaker_re() -> &'static Regex {
    rx!(r"^\[(Your owner says|Player ([^\]\n]{1,60}) says)\] ?(?s:(.*))$")
}

fn request_entry(labelled: &str) -> Option<HandoffEntry> {
    let said = speaker_re().captures(labelled)?;
    let body = said.get(3).map(|m| m.as_str()).unwrap_or("");
    if body.trim().is_empty() {
        return None;
    }
    let who = said
        .get(2)
        .map(|p| format!("Player {}", p.as_str()))
        .unwrap_or_else(|| "Your owner".into());
    Some(HandoffEntry::new(
        "request",
        clip(&format!("{who}: {body}")),
    ))
}

/// A finished job or goal as the runner records it from the game's event data: its name only, bounded.
pub fn completion(kind: &str, data: &Value) -> Option<String> {
    let name = |v: &Value, max: usize| -> Option<String> {
        let s = v.as_str()?;
        Regex::new(&format!(r"^[A-Za-z0-9_.-]{{1,{max}}}$"))
            .unwrap()
            .is_match(s)
            .then(|| s.to_string())
    };
    match kind {
        // (A job's name is the mod's words for it, "placing stone-furnace": one line, with none of the brackets a label or
        // rich text is made of.)
        "job_done" => (data["job"].as_str())
            .filter(|j| rx!(r"^[^\[\]\p{C}]{1,120}$").is_match(j))
            .map(|j| format!("job_done: {j}")),
        "goal_done" => {
            let goal = name(&data["goal"], 40)?;
            let item = name(&data["item"], 80)
                .map(|i| format!(" ({i})"))
                .unwrap_or_default();
            Some(format!("goal_done: {goal}{item}"))
        }
        _ => None,
    }
}

/// Requests in a history saved before `spoken` was kept, read only where the app's own boundaries make the speaker certain.
fn legacy_requests(text: &str) -> Vec<HandoffEntry> {
    let labels = rx!(r"\[(?:Your owner says|Player [^\]\n]{1,60} says)\]")
        .find_iter(text)
        .count();
    if labels > 1 || text.split(CURRENT.trim()).count() > 2 {
        return vec![];
    }
    if let Some(mid) =
        rx!(r"^\[New message(?:: the current request)?\] (\[(?s:.*))$").captures(text)
    {
        return request_entry(&mid[1]).into_iter().collect();
    }
    let parts: Vec<&str> = text.split("\n\n").collect();
    let start;
    if let Some(marked) = parts.iter().rposition(|p| p.starts_with(CURRENT)) {
        let mut s = marked;
        while s > 0 && speaker_re().is_match(parts[s - 1]) {
            s -= 1;
        }
        start = s;
    } else if speaker_re().is_match(parts[0]) {
        start = 0;
    } else {
        return vec![];
    }
    let region: Vec<String> = parts[start..]
        .iter()
        .map(|p| p.strip_prefix(CURRENT).unwrap_or(p).to_string())
        .collect();
    if region.iter().filter(|p| speaker_re().is_match(p)).count() != 1 {
        return vec![];
    }
    request_entry(&region.join("\n\n")).into_iter().collect()
}

/// A job that failed or a goal that got blocked, from a `[Game events]` line.
fn failure_line(line: &str) -> Option<HandoffEntry> {
    (line.starts_with("job_failed: ") || line.starts_with("goal_blocked: "))
        .then(|| HandoffEntry::new("failed", clip_to(line, FAILED_CHARS)))
}

/// What a tool's error says, for the errors that tell what the game refused (not the app's own refusals of a call).
fn tool_failure(name: &str, content: &Value) -> Option<HandoffEntry> {
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|b| text_of(b))
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    if text.trim().is_empty() || crate::agent::is_refusal(&text) {
        return None;
    }
    Some(HandoffEntry::new(
        "failed",
        clip_to(&format!("{name}: {text}"), FAILED_CHARS),
    ))
}

/// The same line seen again is one line, "(x3)", at the place of its last sighting (so a request asked again later
/// counts as open from then). Only what repeats by nature: requests and failures. (Finished jobs stay where they are: they
/// say which request is done; the summary's own list of them counts them.)
fn merge_repeats(list: Vec<HandoffEntry>) -> Vec<HandoffEntry> {
    merge_same(list, &["reply", "done"])
}

/// Every line but those of the kinds in `apart`, the same one once.
fn merge_same(list: Vec<HandoffEntry>, apart: &[&str]) -> Vec<HandoffEntry> {
    let apart = |e: &HandoffEntry| apart.contains(&e.kind.as_str());
    let mut count: HashMap<(String, String), usize> = HashMap::new();
    let mut last: HashMap<(String, String), usize> = HashMap::new();
    for (i, e) in list.iter().enumerate() {
        if !apart(e) {
            let key = (e.kind.clone(), e.text.clone());
            *count.entry(key.clone()).or_default() += 1;
            last.insert(key, i);
        }
    }
    list.into_iter()
        .enumerate()
        .filter_map(|(i, e)| {
            if apart(&e) {
                return Some(e);
            }
            let key = (e.kind.clone(), e.text.clone());
            if last[&key] != i {
                return None;
            }
            let n = count[&key];
            Some(if n > 1 {
                HandoffEntry::new(&e.kind, format!("{} (x{n})", e.text))
            } else {
                e
            })
        })
        .collect()
}

/// A history as handoff lines, oldest first: the players' requests with who made them, the engineer's replies, and the
/// jobs and goals that finished. Never reasoning, observations, tool calls or results.
pub fn handoff_entries(
    messages: &[Value],
    spoken: Option<&[Spoken]>,
    spoken_from: Option<usize>,
    done: &[Spoken],
) -> Vec<HandoffEntry> {
    handoff_entries_with(messages, spoken, spoken_from, done, Detail::Brief)
}

/// What a `done` record begins with when it is a call the game refused: a coding CLI's calls aren't in the conversation.
pub(crate) const TOOL_FAILED: &str = "tool_failed: ";

/// What a `done` record begins with when it is a call that changed something (`calls_made`), of a coding CLI.
pub(crate) const TOOL_DID: &str = "tool_did: ";

/// The words of a call's arguments that say what it was about, in the order they are read. (Where is left out, so that the
/// same thing done at many spots is one line, counted.)
const CALL_WORDS: [&str; 11] = [
    "action",
    "tool",
    "item",
    "name",
    "recipe",
    "resource",
    "technology",
    "place",
    "count",
    "text",
    "title",
];

fn call_line(name: &str, args: &Value) -> String {
    let mut said = vec![name.to_string()];
    let mut about = false;
    // (A queued job's own arguments are one level down.)
    for from in [args, &args["args"]] {
        for key in CALL_WORDS {
            match &from[key] {
                Value::String(s) => said.push(s.clone()),
                Value::Number(n) => said.push(n.to_string()),
                _ => continue,
            }
            about |= key != "action";
        }
    }
    if !about && args["x"].is_number() && args["y"].is_number() {
        said.push(format!("at ({},{})", args["x"], args["y"]));
    }
    clip_to(&said.join(" "), CALL_CHARS)
}

/// The lines for a call that went through: none for one that only reads, one a step for a list of steps.
pub(crate) fn calls_made(
    name: &str,
    args: &Value,
    reads: &std::collections::HashSet<String>,
) -> Vec<String> {
    let changes = match args["action"].as_str() {
        Some(action) => !matches!(action, "list" | "get" | "status"),
        // (`research` with a technology starts it, though the mod counts it as reading.)
        None => match name {
            "research" => args["technology"].is_string(),
            "goal" => args["item"].is_string(),
            _ => !reads.contains(name),
        },
    };
    if !changes {
        return vec![];
    }
    match args["steps"].as_array() {
        Some(steps) if name == "steps" => steps
            .iter()
            .filter_map(|step| {
                let action = step["action"].as_str()?;
                let mut rest = step.as_object()?.clone();
                rest.remove("action");
                Some(call_line(action, &Value::Object(rest)))
            })
            .collect(),
        _ => vec![call_line(name, args)],
    }
}

/// The line of one `done` record: a finished job or goal, or (of a coding CLI) a call the game refused or one that changed
/// something. None: not told in this much detail: a shortened conversation's summary has no calls, a hand-off has them
/// (the records are all it has of a CLI's).
pub(crate) fn record_entry(text: &str, detail: Detail) -> Option<HandoffEntry> {
    if let Some(failed) = text.strip_prefix(TOOL_FAILED) {
        let (name, said) = failed.split_once(": ")?;
        return tool_failure(name, &json!(said));
    }
    if let Some(did) = text.strip_prefix(TOOL_DID) {
        return (detail != Detail::Full).then(|| HandoffEntry::new("did", clip(did)));
    }
    Some(HandoffEntry::new("done", clip(text)))
}

/// Finished jobs come by the dozen and only the newest are shown: the others mustn't take the requests' places. Kept: the
/// newest dozen, and of each request the one that says it was done.
pub(crate) fn thin(list: &[HandoffEntry]) -> Vec<HandoffEntry> {
    let (mut seen, mut closed) = (0, false);
    let mut kept: Vec<HandoffEntry> = (list.iter().rev())
        .filter(|e| match e.kind.as_str() {
            "request" => {
                closed = false;
                true
            }
            "done" => {
                seen += 1;
                !std::mem::replace(&mut closed, true) || seen <= DONE_SHOWN
            }
            _ => true,
        })
        .cloned()
        .collect();
    kept.reverse();
    kept
}

/// What the input after a stop begins with. (Not "[App]": the input it stands before is still a turn's first.)
pub(crate) const STOP_NOTE: &str = "[Stopped] Your owner stopped you: what was asked before this is over. Don't go on with it unless asked again.";

/// The kind of the line a summary keeps for a stop.
pub(crate) const STOP_KIND: &str = "stopped";

/// Whether `message` is an input that followed a stop.
pub(crate) fn after_stop(message: &Value) -> bool {
    let first = blocks_of(message).into_iter().next();
    is_user(message) && first.is_some_and(|b| text_of(&b).is_some_and(|t| t.starts_with(STOP_NOTE)))
}

/// `handoff_entries` with the choice of how much of the history becomes lines.
pub fn handoff_entries_with(
    messages: &[Value],
    spoken: Option<&[Spoken]>,
    spoken_from: Option<usize>,
    done: &[Spoken],
    detail: Detail,
) -> Vec<HandoffEntry> {
    let spoken_from = spoken_from.unwrap_or(if spoken.is_some() { 0 } else { messages.len() });
    let mut out = vec![];
    // The tool each call id named and what it was called with, to say what its result was for.
    let mut tools: HashMap<String, (String, Value)> = HashMap::new();
    // How many requests had been made when the latest tool call was: a job runs on past the turn that started it, so it
    // is finished for the request that last started something, not for whatever was said meanwhile.
    let mut started = 0;
    let requests = |out: &[HandoffEntry]| out.iter().filter(|e| e.kind == "request").count();
    for (i, message) in messages.iter().enumerate() {
        if after_stop(message) {
            out.push(HandoffEntry::new(STOP_KIND, String::new()));
        }
        if i >= spoken_from {
            for s in spoken.unwrap_or(&[]) {
                if s.at == i {
                    out.extend(request_entry(&s.text));
                }
            }
            for d in done.iter().filter(|d| d.at == i) {
                if d.text.starts_with(TOOL_DID) {
                    started = requests(&out);
                }
                let Some(entry) = record_entry(&d.text, detail) else {
                    continue;
                };
                let next = (entry.kind == "done").then(|| {
                    let mut asked = out.iter().enumerate().filter(|(_, e)| e.kind == "request");
                    asked.nth(started).map(|(p, _)| p)
                });
                out.insert(next.flatten().unwrap_or(out.len()), entry);
            }
        }
        for block in blocks_of(message) {
            if block["type"] == "tool_use" {
                started = requests(&out);
            }
            if detail != Detail::Brief {
                if block["type"] == "tool_use" {
                    if let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) {
                        tools.insert(id.into(), (name.into(), block["input"].clone()));
                    }
                } else if block["type"] == "tool_result"
                    && let Some((name, args)) =
                        block["tool_use_id"].as_str().and_then(|id| tools.get(id))
                {
                    if block["is_error"] == true {
                        out.extend(tool_failure(name, &block["content"]));
                    } else if let Detail::CatchUp(reads) = detail {
                        let made = calls_made(name, args, reads).into_iter();
                        out.extend(made.map(|c| HandoffEntry::new("did", c)));
                    }
                }
            }
            let Some(text) = text_of(&block) else {
                continue;
            };
            if message["role"] == "assistant" {
                if !text.trim().is_empty() {
                    out.push(HandoffEntry::new("reply", clip(text)));
                }
                continue;
            }
            if text.starts_with("[App]") || text.starts_with("[Prior conversation]") {
                continue;
            }
            if detail != Detail::Brief && is_user(message) {
                out.extend(text.lines().filter_map(failure_line));
            }
            if i < spoken_from {
                out.extend(legacy_requests(text));
            }
        }
    }
    if detail != Detail::Brief {
        merge_repeats(out)
    } else {
        out
    }
}

/// A request's text without the ping the game attached to it ("[NEW ping with this message from X at (x,y), 4s ago]"): a place
/// that belonged to a request that is over isn't where the next one goes.
fn without_ping(text: &str) -> String {
    rx!(r" ?\[NEW ping[^\]]*\]")
        .replace_all(text, "")
        .to_string()
}

/// The request as `handoff_entries` words it, from a player's labelled message (None: no request in it).
pub fn request_text(labelled: &str) -> Option<String> {
    request_entry(labelled.strip_prefix(CURRENT).unwrap_or(labelled)).map(|e| e.text)
}

/// What begins the lines of a coding CLI's calls in an input. Not "[Prior conversation]": the input it stands before is read
/// as any other. (The newest input that has it says how far the calls have been told: `Agent::unsaid_calls`.)
pub(crate) const CALLS_HEADER: &str = "[Before this] A coding CLI played you in part of this conversation. What its tool calls did, which the messages don't show (not requests; the game may have changed since):";

fn header(why: Why) -> &'static str {
    match why {
        Why::Switched => {
            "[Prior conversation] Your owner switched you to another AI model. This is the app's summary of the conversation before that, not new requests; the game may have changed since, so check it before relying on this."
        }
        Why::Shortened => {
            "[Prior conversation] The app shortened this conversation to fit your context. This is its summary of the part left out, not new requests; the game may have changed since, so check it before relying on this."
        }
        Why::Calls => CALLS_HEADER,
        Why::Missed => {
            "[Prior conversation] Other AI models may have played you since your last turn. This is the app's summary of what happened meanwhile (what they said and did counts as yours), not new requests; the game may have changed since, so check it before relying on this."
        }
    }
}

/// What a `done` line says of the request before it: that job or goal, not the request. Nothing in the records tells that a
/// request is done (a model can answer half-way, and a goal or queued crafting runs on unseen).
fn finished_note(done: &str) -> String {
    match done.strip_prefix("goal_done: ") {
        Some(goal) => format!("goal reached: {}", clip_to(goal, NOTE_CHARS)),
        None => {
            let job = done.strip_prefix("job_done: ").unwrap_or(done);
            format!("last job finished: {}", clip_to(job, NOTE_CHARS))
        }
    }
}

fn render(list: &[HandoffEntry], why: Why, live: Option<&str>, cut: bool) -> String {
    // A stop closes what was asked before it, as a finished job does.
    let closes = |e: &HandoffEntry| e.kind == "done" || e.kind == STOP_KIND;
    let stopped = |i: usize| {
        list[i + 1..]
            .iter()
            .find(|e| closes(e))
            .is_some_and(|e| e.kind == STOP_KIND)
    };
    let last_done = list
        .iter()
        .rposition(closes)
        .map(|i| i as isize)
        .unwrap_or(-1);
    let section = |title: &str, items: Vec<&HandoffEntry>| -> Vec<String> {
        if items.is_empty() {
            vec![]
        } else {
            std::iter::once(format!("{title}:"))
                .chain(items.iter().map(|e| format!("- {}", e.text)))
                .collect()
        }
    };
    // A shortened conversation's older requests are all past: the live ones are still in the conversation itself, and
    // a request listed as open would be done again by a small model.
    let past = why == Why::Shortened;
    // The last word on a request (a step that was done and a later one that failed is a request that failed).
    let outcome = |i: usize| {
        let mine = list[i + 1..].iter().take_while(|e| e.kind != "request");
        mine.filter(|e| e.kind == "done" || e.kind == "failed")
            .last()
    };
    // The newest request stays maybe open whatever finished for it, unless a Stop came since.
    let newest = list.iter().rposition(|e| e.kind == "request");
    let maybe_open = |i: usize| {
        i as isize > last_done
            || Some(i) == newest && !list[i..].iter().any(|e| e.kind == STOP_KIND)
    };
    let labelled = |i: usize, e: &HandoffEntry| {
        let note = if stopped(i) {
            "stopped by your owner".to_string()
        } else {
            match outcome(i) {
                Some(done) if done.kind == "done" => finished_note(&done.text),
                _ => return e.clone(),
            }
        };
        HandoffEntry::new("request", format!("{} [{note}]", e.text))
    };
    let requests = |open: bool| -> Vec<HandoffEntry> {
        let all = list.iter().enumerate();
        all.filter(|(i, e)| e.kind == "request" && maybe_open(*i) == open && !past)
            .map(|(i, e)| labelled(i, e))
            .collect()
    };
    let (open, marked) = (requests(true), requests(false));
    let mut lines = vec![header(why).to_string()];
    // A resumed session remembers what was asked before: a stop since is said, whether or not the request is in these lines.
    if why == Why::Missed {
        if cut {
            lines.push("(The oldest of it is left out.)".into());
        }
        if list.iter().any(|e| e.kind == STOP_KIND) {
            lines.push("Your owner pressed Stop in this time: what was asked before the Stop is over, your own unfinished plans too; don't go on with it unless asked again.".into());
        }
    }
    // In a shortened conversation every request here is closed: done, failed or replaced by a newer one, and only the owner's
    // newest request (in the conversation itself) is current. A closed request says how it ended, and its failures are left
    // out unless the same request is asked again now (the model would try the same call).
    let ending = |i: usize| match outcome(i) {
        Some(e) if e.kind == "done" => finished_note(&e.text),
        Some(_) => "failed".into(),
        None if stopped(i) => "stopped".into(),
        None => "replaced".into(),
    };
    let mut asked: Vec<HandoffEntry> = vec![];
    let mut again = false;
    let mut kept_failures: Vec<&HandoffEntry> = vec![];
    for (i, e) in list.iter().enumerate() {
        match e.kind.as_str() {
            "request" => {
                // (A request that repeats counts as asked again: "(x3)" is not part of what was said.)
                let said = rx!(r" \(x\d+\)$").replace(&e.text, "").to_string();
                again = live.is_some_and(|l| said == l);
                if past {
                    asked.push(HandoffEntry::new(
                        "request",
                        format!("{} [{}]", without_ping(&e.text), ending(i)),
                    ));
                }
            }
            "failed" if past && again => kept_failures.push(e),
            _ => {}
        }
    }
    lines.extend(section(
        if past {
            "Earlier requests (past: all closed, done, failed or replaced by a newer one; only your owner's newest request, further down, is current; never do one again unless your owner asks again now)"
        } else {
            "Requests"
        },
        if past {
            asked.iter().collect()
        } else {
            marked.iter().collect()
        },
    ));
    lines.extend(section(
        "What you said",
        list.iter().filter(|e| e.kind == "reply").collect(),
    ));
    // (The same one again is one line, counted.)
    let of = |kind: &str| {
        merge_same(
            list.iter().filter(|e| e.kind == kind).cloned().collect(),
            &[],
        )
    };
    let finished = of("done");
    lines.extend(section(
        "Finished",
        finished[finished.len().saturating_sub(DONE_SHOWN)..]
            .iter()
            .collect(),
    ));
    let did = of("did");
    lines.extend(section(
        "Changed with tools (a job among them was started, not surely finished)",
        did[did.len().saturating_sub(DID_SHOWN)..].iter().collect(),
    ));
    let failed: Vec<&HandoffEntry> = if past {
        kept_failures
    } else {
        list.iter().filter(|e| e.kind == "failed").collect()
    };
    lines.extend(section(
        if past {
            "Failed for the request asked again now, and why"
        } else {
            "Failed, and why"
        },
        failed[failed.len().saturating_sub(FAILED_SHOWN)..].to_vec(),
    ));
    lines.extend(section("May still be open", open.iter().collect()));
    lines.join("\n")
}

/// The handoff as the text a new backend gets before the conversation, marked as a prior conversation, within `chars`
/// (the oldest lines go first). The same lines always give the same text.
pub fn handoff_text(entries: &[HandoffEntry], chars: i64) -> String {
    summary_text(entries, chars, Why::Switched)
}

/// The summary for `why`, within `chars`: older replies go first, then the oldest line.
pub fn summary_text(entries: &[HandoffEntry], chars: i64, why: Why) -> String {
    summary_text_for(entries, chars, why, None)
}

/// `summary_text` for a conversation whose newest request is `live` ("Your owner: …"), as `request_entry` words it.
pub fn summary_text_for(
    entries: &[HandoffEntry],
    chars: i64,
    why: Why,
    live: Option<&str>,
) -> String {
    let keep = if why == Why::Shortened {
        SUMMARY_ENTRIES
    } else {
        HANDOFF_ENTRIES
    };
    let entries = thin(entries);
    let mut list: Vec<HandoffEntry> = entries[entries.len().saturating_sub(keep)..].to_vec();
    let cut = |list: &[HandoffEntry]| list.len() < entries.len();
    let mut text = render(&list, why, live, cut(&list));
    while !list.is_empty() && wire::len(&text) as i64 > chars {
        // Older replies go before any request; then the oldest line.
        let reply = list.iter().position(|e| e.kind == "reply");
        let drop = match reply {
            Some(r) if r < list.len() - 1 => r,
            _ => 0,
        };
        list.remove(drop);
        text = render(&list, why, live, cut(&list));
    }
    if list.is_empty() { String::new() } else { text }
}

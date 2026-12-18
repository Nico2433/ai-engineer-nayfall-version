//! The agent: prompts, persistent history, model requests and tool rounds. Messages stay `serde_json::Value`s in
//! Anthropic's format, so the requests and the conversation file keep the bytes earlier versions wrote. Lengths use
//! UTF-16 units (`wire::len`), as those files do.
use crate::api::{ApiError, MessagesApi, Signal};
use crate::config::*;
use crate::prompt::*;
use crate::tips::Tip;
use crate::tools::Catalog;
use crate::wire;
use async_trait::async_trait;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Compiles a regex written with JavaScript's ASCII `\b`, `\w`, `\d`.
fn jsre(pattern: &str, ignore_case: bool) -> Regex {
    let p = pattern
        .replace("\\b", "(?-u:\\b)")
        .replace("\\w", "[A-Za-z0-9_]")
        .replace("\\d", "[0-9]");
    regex::RegexBuilder::new(&p)
        .case_insensitive(ignore_case)
        .build()
        .unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

macro_rules! rx {
    ($p:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| jsre($p, false));
        &*R
    }};
    ($p:expr, i) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| jsre($p, true));
        &*R
    }};
}

/// What the agent reads of the settings: `provider` is "cli" for a coding CLI (never in config.json).
#[derive(Clone, Debug, Default)]
pub struct AgentConfig {
    pub provider: Option<String>,
    pub model: String,
    pub effort: String,
    pub local: Option<LocalModel>,
    pub openai: Option<LocalModel>,
    pub humor: Option<i64>,
    /// The profile's own cheats setting (any backend); a local or OpenAI-compatible one's block says the same.
    pub cheats: Option<bool>,
}

impl AgentConfig {
    pub fn from_config(c: &Config) -> AgentConfig {
        AgentConfig {
            provider: c.provider.clone(),
            model: c.model.clone(),
            effort: c.effort.clone(),
            local: c.local.clone(),
            openai: c.openai.clone(),
            humor: c.humor,
            cheats: None,
        }
    }
}

/// A coding CLI that plays the engineer instead of the API (cli/driver.rs).
#[async_trait(?Send)]
pub trait CliHandle {
    fn kind(&self) -> &str;
    /// Runs one turn; Err when the CLI failed.
    async fn run(
        &self,
        run: crate::cli::driver::CliRun<'_>,
    ) -> Result<crate::cli::driver::CliOutcome, crate::cli::driver::CliError>;
    /// Removes the CLI's private homes of a conversation (the owner cleared the chat).
    fn forget(&self, conversation: &str);
    /// The concrete driver (tests look at how it was configured).
    fn as_any(&self) -> &dyn std::any::Any;
}

pub type ToolOutcome = Result<ToolResult, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum ToolResult {
    Ok(Value),
    Err(String),
}

#[async_trait(?Send)]
pub trait Hooks {
    /// A reply for the owner (final), or a short progress note.
    async fn say(&self, text: &str, progress: bool);
    /// Err: the call itself failed (not a tool failure, which is `ToolResult::Err`).
    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome;
    /// Messages that arrived while the turn was running, labelled with who said them.
    fn take_messages(&self) -> Vec<String>;
    /// Estimated dollars spent on each response.
    fn cost(&self, _dollars: f64) {}
    /// How long each response took, and how many tokens it wrote.
    fn timing(&self, _seconds: f64, _output_tokens: u64) {}
}

#[derive(Debug)]
pub enum AgentError {
    Api(ApiError),
    /// A coding CLI failed: its text is for the log, the game's chat gets a fixed sentence.
    Cli(crate::cli::driver::CliError),
    Other(String),
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::Api(e) => e.fmt(f),
            AgentError::Cli(e) => e.fmt(f),
            AgentError::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AgentError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Claude,
    Plain,
}

impl Format {
    fn as_str(self) -> &'static str {
        match self {
            Format::Claude => "claude",
            Format::Plain => "plain",
        }
    }
}

pub fn format_of(provider: Option<&str>) -> Format {
    match provider {
        Some("local") | Some("openai") | Some("cli") => Format::Plain,
        _ => Format::Claude,
    }
}

/// One line of a handed-off conversation: who asked what, what the engineer said, what got done.
#[derive(Clone, Debug, PartialEq)]
pub struct HandoffEntry {
    /// "request" | "reply" | "done"
    pub kind: String,
    pub text: String,
}

impl HandoffEntry {
    fn new(kind: &str, text: String) -> HandoffEntry {
        HandoffEntry {
            kind: kind.into(),
            text,
        }
    }
    fn to_value(&self) -> Value {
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
    fn to_value(&self) -> Value {
        json!({"at": self.at, "text": self.text})
    }
}

/// What the runner knows a turn's input holds, from the game's own data.
#[derive(Clone, Debug, Default)]
pub struct TurnRecord {
    pub spoken: Vec<String>,
    pub done: Vec<String>,
}

// ---------------------------------------------------------------------------------------------------------------------
// Constants and text helpers

/// Tokens of conversation a local model needs at least.
pub const MIN_ROOM: i64 = 4000;
/// Conversation size (input tokens) at which the API summarizes it.
pub const COMPACT_AT: i64 = 80_000;
/// Tool calls kept from one reply of a local model.
const MAX_TOOL_CALLS: usize = 8;
const MAX_SAME_CALLS: usize = 2;
pub const MAX_SAME_FAILURES: usize = 3;
const MAX_NUDGES: usize = 3;
/// Failed job calls remembered across turns, and refused resends in a row before the turn ends.
const FAILED_JOBS: usize = 4;
const MAX_REFUSED_JOBS: usize = 2;
const REASON_CHARS: isize = 400;
/// Tools that change nothing: a failed job fails the same way after them.
const LOOKUPS: [&str; 9] = [
    "observe",
    "find",
    "marks",
    "recipes",
    "items",
    "inventory",
    "research",
    "plan",
    "remind_me",
];
pub const REPLY_EXCERPT: usize = 600;
const ENTRY_CHARS: usize = 200;
const HANDOFF_ENTRIES: usize = 60;
const DONE_SHOWN: usize = 12;
const HANDOFF_CHARS: i64 = 6000;
const LOCAL_HANDOFF_CHARS: i64 = 4500;
const MIN_HANDOFF_CHARS: i64 = 600;
const CURRENT: &str = "[Current request: act on this]\n";

pub const NUDGE: &str = "[App] You said what you'll do but called no tool, so nothing happened in the game. Call the tool for the first step now (one job), with at most one short sentence.";
pub const CUT_NUDGE: &str = "[App] Your reasoning ran too long and was cut off. Decide in a few sentences and call one tool now.";
pub const GIVE_NUDGE: &str = "[App] You said you gave your owner something, but you never called give, so it's still in your inventory. Call give now, with at most one short sentence.";
pub const REQUEST_NUDGE: &str = "[App] That was a request, but you only replied, so nothing happened in the game. Start it now: call the tool for the first step, with at most one short sentence.";
pub const SILENT_NUDGE: &str = "[App] Your reply was empty and nothing is running, so your owner's request stopped. Call the tool for the next step now, or tell your owner in one sentence why you can't.";
pub const INSERT_NUDGE: &str = "[App] You said you put items into a building or chest, but you never called insert, so nothing went in. Call insert with the requested item and count; report its result.";
pub const HAND_OVER_NUDGE: &str = "[App] Your owner asked you to give them something, and it isn't in their inventory yet. Call give with the requested item and count, even if you don't have them yet; report its result.";

pub const YOURS_NUDGE: &str = "[App] Your owner gave you something to keep, but you didn't save it: call memory now (action chest with x, y and role, or vehicle), then tell them in one short sentence.";

pub fn give_count_nudge(given: f64, item: &str) -> String {
    format!(
        "[App] Your give handed over only {} {item}, not what you said. Tell your owner the real number in one short sentence (and, if you can, get the rest and give it).",
        wire::show(Some(&json!(given)))
    )
}

/// A rough token count for local context budgeting (JSON-heavy text runs about 3 characters a token).
pub fn tokens(text: &str) -> i64 {
    (wire::len(text) as f64 / 3.0).ceil() as i64
}

/// `JSON.stringify(message, replacer)` where the replacer drops thinking blocks (an array element becomes `null`).
fn without_thinking(v: &Value) -> Value {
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

fn message_tokens(message: &Value) -> i64 {
    tokens(&wire::stringify(&without_thinking(message)))
}

pub fn blocks_of(message: &Value) -> Vec<Value> {
    match &message["content"] {
        Value::String(s) => vec![json!({"type": "text", "text": s})],
        Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

fn is_user(m: &Value) -> bool {
    m["role"] == "user"
}

fn text_of(b: &Value) -> Option<&str> {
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

fn straight(s: &str) -> String {
    s.replace(['‘', '’'], "'")
}

fn is_speaker_line(line: &str) -> bool {
    rx!(r"^\[(Your owner says|Player .+ says)\]").is_match(line)
}

fn spoken_lines(input: &str) -> Vec<&str> {
    input.split('\n').filter(|l| is_speaker_line(l)).collect()
}

fn strip_label(line: &str) -> String {
    straight(&rx!(r"^\[[^\]]+\]").replace(line, ""))
}

fn asks_for_action(input: &str) -> bool {
    let action = rx!(
        r"\b(collect|get|gather|mine|chop|cut|make|craft|build|place|put|insert|give|bring|fetch|go|set ?up|smelt|take|follow|fuel|fill|empty|pick|move|clear|find|explore|start|fix|feed|come|walk|stand|head|return|keep|defend|protect|fortify|destroy|kill)(s|es|ing|ting|ed)?\b|\b(equip(ped|ping)?|arm|wear)\b|\b(making|taking|giving|placing|coming|mining|moving|storing)\b|\bover here\b",
        i
    );
    let not_doing = rx!(
        r"\b(not doing|aren't doing|isn't doing|not moving|standing still|still waiting|nothing (is )?happening|are you stuck|you're stuck)\b",
        i
    );
    spoken_lines(input).iter().any(|line| {
        let t = strip_label(line);
        action.is_match(&t) || not_doing.is_match(&t)
    })
}

fn announces_action(text: &str, catalog: &Catalog) -> bool {
    rx!(r"\b(I'll|I will|I'm going to|I am going to|let me)\b", i).is_match(text)
        // (Said as already under way, with no tool called: "I'm fortifying the base right now".)
        || rx!(r"\b(I'm|I am|we're|we are)\s+(now\s+)?\w+ing\b[^.?!]*\b(right now|now|at once|immediately)\b", i).is_match(text)
        || rx!(r"^\W*(coming|following|heading|walking|on my way|omw)\b", i).is_match(text.trim())
        || catalog.tools.iter().any(|t| {
            let bare: String = text
                .trim()
                .chars()
                .filter(|c| !"`.!".contains(*c))
                .collect();
            t["name"] == bare.as_str()
        })
}

/// A reply that says the running job will be left to finish.
pub fn lets_job_finish(text: &str) -> bool {
    rx!(r"\b(let (it|that|the (job|mining|crafting|build|goal)) (finish|run|complete|go on|continue)|(wait|waiting) (for|until) (it|that|the (job|mining|crafting|build|goal))|once (it|that|the job) (finishes|is done|completes)|(it|that)'s (already )?(running|in progress))\b", i).is_match(text)
}

/// A reply that asks the owner a real choice.
pub fn asks_owner(text: &str) -> bool {
    rx!(r"\b(would you (like|prefer|rather)|do you want|which (one|would you|do you|should)|let me know (what|which)|or would you|shall I|should I)\b", i).is_match(text)
        || rx!(r"\bor\b[^.!?]*\?", i).is_match(text)
}

fn starts_goal(input: &Value) -> bool {
    let action = input.get("action").filter(|a| !a.is_null());
    let resolved = match action {
        Some(a) => a.as_str().map(String::from),
        None => Some(
            if input.get("item").is_some_and(|i| {
                !i.is_null() && i != &json!("") && i != &json!(0) && i != &json!(false)
            }) {
                "add"
            } else {
                "status"
            }
            .to_string(),
        ),
    };
    matches!(resolved.as_deref(), Some("add") | Some("resume"))
}

/// How long a goal the model added counts as just added: cancelling it then is refused once.
const FRESH_GOAL: Duration = Duration::from_secs(120);

/// Whether the owner's latest words in `input` ask to cancel or stop (None: the owner said nothing).
fn owner_cancels(input: &str) -> Option<bool> {
    let owner: Vec<&str> = spoken_lines(input)
        .into_iter()
        .filter(|l| l.starts_with("[Your owner says]"))
        .collect();
    (!owner.is_empty()).then(|| {
        owner.iter().any(|l| {
            rx!(r"\b(cancel\w*|stop\w*|abort|remove|delete|drop|scrap)\b", i)
                .is_match(&strip_label(l))
        })
    })
}

/// Whether the owner's latest words in `input` ask to take everything from somewhere (None: the owner said nothing).
fn owner_takes_all(input: &str) -> Option<bool> {
    let owner: Vec<&str> = spoken_lines(input)
        .into_iter()
        .filter(|l| l.starts_with("[Your owner says]"))
        .collect();
    (!owner.is_empty()).then(|| {
        owner.iter().any(|l| {
            rx!(r"\b(everything|all (of )?(it|the|its|that|those|them|items|stuff)|the whole|empty (it|the)|todo)\b", i)
                .is_match(&strip_label(l))
        })
    })
}

fn gives_ownership(text: &str) -> bool {
    rx!(r"\b(is|are) (now )?yours\b|\b(es|son) tuy[oa]s?\b", i).is_match(text)
}

fn claims_inserted(text: &str) -> bool {
    rx!(r"\b(filled|put|placed|inserted|stored|added|loaded)\b[^.]*\b(in|into|inside)\b[^.]*\b(chest|box|furnace|drill|machine|lab)\b", i).is_match(text)
        || rx!(r"\bfilled (the |a |your )?[\w-]*\s*(chest|box|furnace)", i).is_match(text)
}

fn claims_given(text: &str) -> bool {
    rx!(r"\b(gave|given|handed)\b[^.?!]{0,40}\byou\b|\b(here you go|here (are|is) your|in your inventory|you now have|you('ve| have) got)\b", i).is_match(text)
}

/// The last finished give in some text: `"given":N,"item":"x"`.
fn last_give(text: &str) -> Option<(f64, String)> {
    let m = rx!(r#""given":(\d+)"#).captures_iter(text).last()?;
    let at = m.get(0).unwrap().start();
    let open = text[..at].rfind('{')?;
    let close = text[at..]
        .find('}')
        .map(|c| at + c + 1)
        .unwrap_or(text.len());
    let result = &text[open..close];
    let item = rx!(r#""item":"([^"]+)""#)
        .captures(result)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| "items".into());
    Some((m[1].parse::<f64>().unwrap_or(0.0), item))
}

fn numbers_in(text: &str) -> Vec<f64> {
    rx!(r"\b(\d+)\b")
        .captures_iter(text)
        .filter_map(|m| m[1].parse::<f64>().ok())
        .collect()
}

/// A message that's only a greeting or thanks.
pub fn is_greeting(message: &str) -> bool {
    rx!(
        r"^\[[^\]]+\]\s*((ok(ay)?|alright|cool|nice|great|awesome|perfect|good job|well done|good|yes|yep)[,!. ]*)?(hi|hello|hey|hiya|yo|howdy|greetings|good (morning|afternoon|evening)|thanks|thank you|thx|ty|cheers|ok(ay)?|cool|nice|great|awesome|perfect|good job|well done)( again| so much| a lot| there| engineer| buddy| friend)?\s*[!.?]*\s*$",
        i
    )
    .is_match(&straight(message))
}

fn asks_for_items(input: &str) -> bool {
    spoken_lines(input).iter().any(|line| {
        rx!(r"\b(give|bring|get|fetch|hand|grab)\b[^.?!]*\b(me|us)\b|\bcan i (get|have)\b|\b(didn'?t|don'?t|did not|do not|haven'?t|never|still)\b[^.?!]*\b(get|got|have|received?)\b", i).is_match(&strip_label(line))
    })
}

/// An item name as a request and a goal both spell it: lowercase, hyphenated, singular.
fn item_name(words: &str) -> String {
    let name = words
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    if let Some(stem) = name.strip_suffix("ies") {
        format!("{stem}y")
    } else if ["sses", "xes", "ches", "shes"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        name[..name.len() - 2].to_string()
    } else if name.ends_with('s') && !name.ends_with("ss") {
        name[..name.len() - 1].to_string()
    } else {
        name
    }
}

/// The count and item of an owner's one-time "make me 10 stone bricks" (not a rate, not automation).
fn one_time_count(input: &str) -> Option<(String, String)> {
    spoken_lines(input).iter().rev().find_map(|line| {
        if !line.starts_with("[Your owner says]")
            || rx!(r"\bautomat(e|ed|es|ing)\b|\bkeep\b|\b(per|a|an|every|each) (second|sec|minute|min)\b|/\s*(s|sec|m|min)\b", i).is_match(line)
        {
            return None;
        }
        let text = strip_label(line).to_lowercase();
        let m = rx!(r"\b(?:make|craft|get|give|bring)\s+(?:(?:me|us)\s+)?(\d+)\s+(?:more\s+)?([a-z][a-z0-9 -]*)").captures(&text)?;
        let words: Vec<&str> = m[2]
            .split_whitespace()
            .take_while(|w| {
                !matches!(*w, "and" | "then" | "for" | "please" | "pls" | "in" | "into" | "to" | "from" | "now" | "so" | "with" | "on" | "by" | "before" | "thanks")
            })
            .collect();
        (!words.is_empty()).then(|| (m[1].to_string(), item_name(&words.join(" "))))
    })
}

/// The item an owner asked to keep producing: "automate X", "keep making X", "N X per minute".
fn automate_item(input: &str) -> Option<String> {
    spoken_lines(input).iter().rev().find_map(|line| {
        if !line.starts_with("[Your owner says]") {
            return None;
        }
        let text = strip_label(line).to_lowercase();
        let m = rx!(r"\b(?:automate|keep (?:making|producing|crafting))\s+([a-z][a-z0-9 -]*)")
            .captures(&text)
            .or_else(|| rx!(r"\b\d+(?:\.\d+)?\s+([a-z][a-z0-9 -]*?)\s*(?:(?:per|a|an|every|each) (?:second|sec|minute|min)\b|/\s*(?:s|sec|m|min)\b)").captures(&text))?;
        let words: Vec<&str> = m[1]
            .split_whitespace()
            .skip_while(|w| matches!(*w, "the" | "a" | "an" | "some" | "more" | "production" | "of" | "making" | "producing" | "crafting"))
            .take_while(|w| {
                !matches!(*w, "and" | "then" | "for" | "please" | "pls" | "in" | "into" | "to" | "from" | "now" | "so" | "with" | "on" | "by" | "before" | "thanks" | "at" | "using" | "near" | "here" | "automatically" | "per" | "every" | "each" | "a" | "an")
            })
            .collect();
        (!words.is_empty()).then(|| item_name(&words.join(" ")))
    })
}

/// What the owner asked to automate: an item they named, or some science pack ("the first science pack this planet
/// needs").
enum Target {
    Item(String),
    Pack,
}

impl Target {
    fn covers(&self, item: &str) -> bool {
        match self {
            // A name containing it counts: "iron" -> iron-plate.
            Target::Item(wanted) => format!("-{item}-").contains(&format!("-{wanted}-")),
            Target::Pack => item.ends_with("-science-pack"),
        }
    }

    fn name(&self) -> &str {
        match self {
            Target::Item(wanted) => wanted,
            Target::Pack => "a science pack",
        }
    }

    /// The argument of the goal call that would do it.
    fn goal_with(&self) -> String {
        match self {
            Target::Item(wanted) => format!("item {wanted}"),
            Target::Pack => {
                "the first science pack's item name (the research and plan results name it)".into()
            }
        }
    }
}

fn automate_target(input: &str) -> Option<Target> {
    let item = automate_item(input);
    let describes = |item: &str| {
        let generic = |w: &str| {
            matches!(
                w,
                "first"
                    | "next"
                    | "new"
                    | "basic"
                    | "starter"
                    | "any"
                    | "whatever"
                    | "this"
                    | "planet"
                    | "red"
                    | "green"
                    | "blue"
                    | "black"
                    | "purple"
                    | "yellow"
                    | "white"
            )
        };
        match item.strip_suffix("-science-pack") {
            Some(kind) => kind.split('-').any(generic),
            None => item
                .split('-')
                .any(|w| generic(w) || matches!(w, "science" | "research")),
        }
    };
    let science = || {
        spoken_lines(input).iter().any(|line| {
            line.starts_with("[Your owner says]")
                && rx!(
                    r"\b(automate|keep (making|producing|crafting))\b[^.?!]*\b(science|research)\b",
                    i
                )
                .is_match(&strip_label(line))
        })
    };
    match item {
        Some(item) if !describes(&item) => Some(Target::Item(item)),
        _ if science() => Some(Target::Pack),
        item => item.map(Target::Item),
    }
}

/// The owner's request to automate something, open until a goal for it is done.
struct Automate {
    target: Target,
    /// Ids of the goals for it that are being worked on.
    goals: Vec<String>,
    /// Another item a goal was added for while it had none, until nudged.
    other: Option<String>,
    /// Another item whose goal finished while it had none, until nudged.
    done_other: Option<String>,
    /// Hand crafting or mining refused so far (all of it once a goal for it was tried).
    hand_refusals: usize,
    /// A goal for it was tried.
    goal_tried: bool,
    /// Hand placing or steps refused so far.
    place_refusals: usize,
    cancel_refusals: usize,
}

impl Automate {
    fn new(target: Target) -> Self {
        Automate {
            target,
            goals: vec![],
            other: None,
            done_other: None,
            hand_refusals: 0,
            goal_tried: false,
            place_refusals: 0,
            cancel_refusals: 0,
        }
    }
}

/// How often cancelling the goal the owner asked for is refused before it's let through.
const MAX_CANCEL_REFUSALS: usize = 3;

/// How often hand crafting or mining is refused before the goal exists (a few: a model that was refused once crafted for 36 calls).
const MAX_HAND_REFUSALS: usize = 3;

/// How often hand placing (a machine away from where it works) or hand steps are refused before the goal exists.
const MAX_PLACE_REFUSALS: usize = 3;

/// A `steps` call that crafts, mines or places by hand.
/// The owner asked to defend, fortify or protect a place (or said it is about to be attacked).
fn asks_to_defend(input: &str) -> bool {
    rx!(r"\b(defend|fortify|protect|about to be attacked|under attack)\b")
        .is_match(&input.to_lowercase())
}

/// Placing a turret or a wall by hand.
fn defence_by_hand(name: &str, input: &Value) -> bool {
    name == "place"
        && input["item"]
            .as_str()
            .is_some_and(|i| i.contains("turret") || i.contains("wall"))
}

fn steps_by_hand(input: &Value) -> bool {
    input["steps"].as_array().is_some_and(|steps| {
        steps
            .iter()
            .any(|s| matches!(s["action"].as_str(), Some("craft" | "mine" | "place")))
    })
}

/// A turn starts with an input (owner message or events), never with tool results or a nudge.
fn starts_turn(m: &Value) -> bool {
    is_user(m)
        && match &m["content"] {
            Value::String(_) => true,
            Value::Array(a) => a.iter().all(|b| {
                b["type"] == "text" && !b["text"].as_str().unwrap_or("").starts_with("[App]")
            }),
            _ => false,
        }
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

fn owner_turn(m: &Value) -> bool {
    starts_turn(m)
        && blocks_of(m).iter().any(|b| {
            text_of(b)
                .is_some_and(|t| rx!(r"^\[(Your owner says|Player .+ says|Setting)\]").is_match(t))
        })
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

/// What a local model is sent: the turns since the owner's last two requests (within `budget` tokens), with earlier
/// talk-only replies and nudges left out; the current turn is sent whole.
pub fn local_history(messages: &[Value], budget: i64) -> Vec<Value> {
    let recent = recent_turns(messages, budget);
    let owners: Vec<usize> = recent
        .iter()
        .enumerate()
        .filter(|(_, m)| owner_turn(m))
        .map(|(i, _)| i)
        .collect();
    let mut current = recent.len().saturating_sub(1);
    while current > 0 && !starts_turn(&recent[current]) {
        current -= 1;
    }
    let from = if owners.len() >= 2 {
        owners[owners.len() - 2]
    } else {
        0
    };
    let mut out: Vec<Value> = vec![];
    for (i, message) in recent.iter().enumerate() {
        if i < from {
            continue;
        }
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
        if i == current && owner_turn(message) && out.last().is_some_and(is_user) {
            let upto = messages.len() - (recent.len() - current);
            if let Some(excerpt) = last_reply_excerpt(&messages[..upto]) {
                out.push(
                    json!({"role": "assistant", "content": [{"type": "text", "text": excerpt}]}),
                );
            }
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

// ---------------------------------------------------------------------------------------------------------------------
// Conversation files, handoff

fn tool_ids(blocks: &[Value]) -> Vec<&Value> {
    blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| &b["id"])
        .collect()
}

/// Tool calls and results pair exactly: every call id is unique and answered once, in the very next message, which
/// answers nothing else; no result without its call.
fn pairs_exact(messages: &[Value]) -> bool {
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

fn supported(to: Format, from: Option<Format>, block: &Value) -> bool {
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

fn results_lead(blocks: &[Value]) -> bool {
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

fn clip(text: &str) -> String {
    let one = rx!(r"\s+").replace_all(text, " ").trim().to_string();
    if wire::len(&one) > ENTRY_CHARS {
        format!("{}…", wire::slice(&one, 0, Some(ENTRY_CHARS as isize - 1)))
    } else {
        one
    }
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
        "job_done" => name(&data["job"], 40).map(|j| format!("job_done: {j}")),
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

/// A history as handoff lines, oldest first: the players' requests with who made them, the engineer's replies, and the
/// jobs and goals that finished. Never reasoning, observations, tool calls or results.
pub fn handoff_entries(
    messages: &[Value],
    spoken: Option<&[Spoken]>,
    spoken_from: Option<usize>,
    done: &[Spoken],
) -> Vec<HandoffEntry> {
    let spoken_from = spoken_from.unwrap_or(if spoken.is_some() { 0 } else { messages.len() });
    let mut out = vec![];
    for (i, message) in messages.iter().enumerate() {
        if i >= spoken_from {
            for s in spoken.unwrap_or(&[]) {
                if s.at == i {
                    out.extend(request_entry(&s.text));
                }
            }
            for d in done {
                if d.at == i {
                    out.push(HandoffEntry::new("done", clip(&d.text)));
                }
            }
        }
        for block in blocks_of(message) {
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
            if i < spoken_from {
                out.extend(legacy_requests(text));
            }
        }
    }
    out
}

/// The handoff as the text a new backend gets before the conversation, marked as a prior conversation, within `chars`
/// (the oldest lines go first). The same lines always give the same text.
pub fn handoff_text(entries: &[HandoffEntry], chars: i64) -> String {
    let render = |list: &[HandoffEntry]| -> String {
        let last_done = list
            .iter()
            .rposition(|e| e.kind == "done")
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
        let open: Vec<&HandoffEntry> = list
            .iter()
            .enumerate()
            .filter(|(i, e)| e.kind == "request" && *i as isize > last_done)
            .map(|(_, e)| e)
            .collect();
        let mut lines = vec!["[Prior conversation] Your owner switched you to another AI model. This is the app's summary of the conversation before that, not new requests; the game may have changed since, so check it before relying on this.".to_string()];
        lines.extend(section(
            "Requests",
            list.iter()
                .enumerate()
                .filter(|(i, e)| e.kind == "request" && *i as isize <= last_done)
                .map(|(_, e)| e)
                .collect(),
        ));
        lines.extend(section(
            "What you said",
            list.iter().filter(|e| e.kind == "reply").collect(),
        ));
        let finished: Vec<&HandoffEntry> = list.iter().filter(|e| e.kind == "done").collect();
        lines.extend(section(
            "Finished",
            finished[finished.len().saturating_sub(DONE_SHOWN)..].to_vec(),
        ));
        lines.extend(section(
            "Asked after the last finished job (may still be open)",
            open,
        ));
        lines.join("\n")
    };
    let mut list: Vec<HandoffEntry> =
        entries[entries.len().saturating_sub(HANDOFF_ENTRIES)..].to_vec();
    let mut text = render(&list);
    while !list.is_empty() && wire::len(&text) as i64 > chars {
        // Older replies go before any request; then the oldest line.
        let reply = list.iter().position(|e| e.kind == "reply");
        let drop = match reply {
            Some(r) if r < list.len() - 1 => r,
            _ => 0,
        };
        list.remove(drop);
        text = render(&list);
    }
    if list.is_empty() { String::new() } else { text }
}

/// What `Agent::snapshot` keeps.
#[derive(Clone)]
pub struct AgentSnapshot {
    api: Rc<dyn MessagesApi>,
    config: AgentConfig,
    cli: Option<Rc<dyn CliHandle>>,
    cli_sessions: IndexMap<String, String>,
    format: Option<Format>,
    world: String,
    handoff: Vec<HandoffEntry>,
    spoken: Vec<Spoken>,
    done: Vec<Spoken>,
    spoken_from: usize,
    messages: Vec<Value>,
}

struct State {
    api: Rc<dyn MessagesApi>,
    config: AgentConfig,
    cli: Option<Rc<dyn CliHandle>>,
    messages: Vec<Value>,
    format: Option<Format>,
    handoff: Vec<HandoffEntry>,
    spoken: Vec<Spoken>,
    done: Vec<Spoken>,
    spoken_from: usize,
    hand_over: bool,
    /// The owner said something is now the engineer's, and no memory call has saved it yet.
    yours: bool,
    /// The owner's open one-time count (count, item): a goal for that item is refused once. Kept across turns, since
    /// the mining or crafting before it ends the turn.
    one_time: Option<(String, String)>,
    automate: Option<Automate>,
    /// The owner asked to defend a place and no fortify call has come yet: how many hand-placed turrets or walls were refused.
    defend: Option<usize>,
    /// The owner's request for action that nothing has closed yet (true: it asks to put something somewhere), so a
    /// silent reply to a later wake is nudged too.
    open_request: Option<bool>,
    jobs: JobMemory,
    /// Goals the model added that nothing has reported on since, by id, with when.
    fresh_goals: HashMap<String, Instant>,
    /// The owner's latest message asks to cancel or stop.
    owner_cancels: bool,
    /// The owner's latest message asks to take everything (what `take` with all=true is for).
    owner_takes_all: bool,
    cli_sessions: IndexMap<String, String>,
    world: String,
    facts: Option<WorldFacts>,
    /// The poll's tools with nothing to do now, applied between turns (runner).
    unavailable_now: Vec<String>,
}

/// Failed jobs across turns: a job fails in a later turn than the one that started it, so the per-turn memory of
/// failed calls never sees it.
#[derive(Default)]
struct JobMemory {
    /// The job started and not yet reported.
    running: Option<String>,
    /// (call, why it failed), oldest first.
    failed: Vec<(String, String)>,
    refused: usize,
}

impl JobMemory {
    fn fail(&mut self, key: String, reason: &str) {
        self.failed.retain(|(k, _)| *k != key);
        // Something still in progress (a furnace making its first plate, a plant growing): the same call later can
        // succeed, so it isn't a loop. (Live Qwen: "I'm stuck" on a brick the furnace was still smelting.)
        if reason.contains(" yet")
            || reason.contains("still making")
            || reason.contains("still growing")
        {
            return;
        }
        if self.failed.len() >= FAILED_JOBS {
            self.failed.remove(0);
        }
        self.failed
            .push((key, wire::slice(reason, 0, Some(REASON_CHARS))));
    }

    fn changed(&mut self) {
        self.failed.clear();
        self.refused = 0;
    }

    /// A turn's input: only a job_failed wake keeps what failed; anything else may have changed the game.
    fn woken(&mut self, input: &str) {
        let failure = input.lines().find_map(|l| l.strip_prefix("job_failed: "));
        match failure {
            Some(line) if spoken_lines(input).is_empty() => {
                if let Some(key) = self.running.take() {
                    let reason = line.split_once(" -> ").map_or(line, |(_, r)| r);
                    self.fail(key, reason);
                }
            }
            _ => {
                self.changed();
                if failure.is_some() || input.lines().any(|l| l.starts_with("job_done: ")) {
                    self.running = None;
                }
            }
        }
    }
}

/// A call as text with its object keys sorted, so the same arguments in another order are the same call.
fn call_key(name: &str, input: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                Value::Object(
                    keys.iter()
                        .map(|k| ((*k).clone(), sorted(&o[*k])))
                        .collect(),
                )
            }
            other => other.clone(),
        }
    }
    format!("{name} {}", stringify_input(&sorted(input)))
}

pub struct Agent {
    st: RefCell<State>,
    file: PathBuf,
    key: String,
    pub catalog: Catalog,
    /// The app stopped in the middle of a turn last time (tool calls were left unanswered).
    pub interrupted: bool,
    /// Whether the engineer had a job running at the last poll (set by the runner).
    pub job_running: Cell<bool>,
    /// Set for the one request sent after a local model's reasoning was cut off twice on an open owner request: thinking off.
    no_think: Cell<bool>,
    map_cheats: Cell<bool>,
}

/// A turn that has begun: its input is in the conversation.
#[derive(Clone, Debug)]
pub struct TurnStart {
    input: String,
    turn_start: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SwitchOutcome {
    Reused,
    Summarized,
}

fn prefix_value(p: &Prefix) -> Value {
    json!({"model": p.model, "max_tokens": p.max_tokens, "system": p.system, "tools": p.tools, "thinking": p.thinking})
}

struct Prefix {
    model: String,
    max_tokens: i64,
    system: String,
    tools: Vec<Value>,
    thinking: Value,
}

/// A local request without its messages: the same for every request, so Ollama can reuse it from its cache.
fn local_prefix(
    local: &LocalModel,
    humor: Option<i64>,
    catalog: &Catalog,
    world: &str,
    cheats: bool,
) -> Prefix {
    let think = local.think != Some(false);
    let context = local.context.unwrap_or(LOCAL_CONTEXT);
    // Room for the reasoning too; it can run to a few thousand tokens.
    let output = 8192.min(context * if think { 3 } else { 1 } / 8);
    Prefix {
        model: local.model.clone().unwrap_or_default(),
        max_tokens: output,
        system: format!(
            "{}{world}{}{}",
            SYSTEM_PROMPT.as_str(),
            personality(humor),
            local_options(cheats)
        ),
        tools: catalog.local_tools(cheats),
        // budget_tokens is required by the format; Ollama ignores it.
        thinking: if think {
            json!({"type": "enabled", "budget_tokens": output - 1024})
        } else {
            json!({"type": "disabled"})
        },
    }
}

/// Identifies the system prompt (with the chosen personality) and tools. Thinking blocks are bound to the exact prompt
/// and tools they were made with.
pub fn prompt_fingerprint(humor: Option<i64>, catalog: &Catalog, world: &str) -> String {
    let head = format!("{}{world}{}", SYSTEM_PROMPT.as_str(), personality(humor));
    wire::digest16(&[
        &head,
        &wire::stringify(&Value::Array(catalog.claude_tools(false))),
    ])
}

impl Agent {
    pub fn new(
        api: Rc<dyn MessagesApi>,
        config: AgentConfig,
        directory: &std::path::Path,
        session: &str,
        catalog: Catalog,
        world: Option<WorldFacts>,
        cli: Option<Rc<dyn CliHandle>>,
    ) -> Result<Agent, String> {
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let key: String = session
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let file = directory.join(format!("{key}.json"));
        let mut agent = Agent {
            st: RefCell::new(State {
                api,
                format: Some(format_of(config.provider.as_deref())),
                config: config.clone(),
                cli,
                messages: vec![],
                handoff: vec![],
                spoken: vec![],
                done: vec![],
                spoken_from: 0,
                hand_over: false,
                yours: false,
                one_time: None,
                automate: None,
                defend: None,
                open_request: None,
                jobs: JobMemory::default(),
                fresh_goals: HashMap::new(),
                owner_cancels: false,
                owner_takes_all: false,
                cli_sessions: IndexMap::new(),
                world: String::new(),
                facts: world.clone(),
                unavailable_now: Vec::new(),
            }),
            file,
            key,
            catalog,
            interrupted: false,
            job_running: Cell::new(false),
            no_think: Cell::new(false),
            map_cheats: Cell::new(false),
        };
        let notes = agent.fit_notes(world.as_ref());
        agent.st.borrow_mut().world = notes;
        if agent.file.exists()
            && let Some(saved) = std::fs::read_to_string(&agent.file)
                .ok()
                .and_then(|t| wire::parse(&t).ok())
        {
            agent.load(saved, &config)?;
        }
        agent.interrupted = agent.repair()?;
        // Settings changed since it was saved (setup, a hand edit) to a backend that can't take this history.
        let (messages, format) = {
            let s = agent.st.borrow();
            (s.messages.clone(), s.format)
        };
        if !messages.is_empty()
            && !accepts(format_of(config.provider.as_deref()), format, &messages)
        {
            agent.hand_off(format_of(config.provider.as_deref()));
            agent.write_hand_off(&messages)?;
        } else if messages.is_empty() {
            agent.st.borrow_mut().format = Some(format_of(config.provider.as_deref()));
        }
        Ok(agent)
    }

    fn load(&self, saved: Value, config: &AgentConfig) -> Result<(), String> {
        let (fingerprint, messages, object) = match &saved {
            Value::Array(a) => (None, a.clone(), None),
            Value::Object(o) => match o.get("messages").and_then(Value::as_array) {
                Some(m) => (
                    o.get("fingerprint")
                        .and_then(Value::as_str)
                        .map(String::from),
                    m.clone(),
                    Some(o),
                ),
                None => return Ok(()),
            },
            _ => return Ok(()),
        };
        let mut s = self.st.borrow_mut();
        s.messages = messages;
        // Files from before the tag: unknown, so every block is checked against the backend in use.
        s.format = match object.and_then(|o| o.get("format")).and_then(Value::as_str) {
            Some("claude") => Some(Format::Claude),
            Some("plain") => Some(Format::Plain),
            _ => None,
        };
        if let Some(o) = object {
            if let Some(h) = o.get("handoff").and_then(Value::as_array) {
                s.handoff = h
                    .iter()
                    .filter_map(|e| {
                        Some(HandoffEntry {
                            kind: e["kind"].as_str()?.into(),
                            text: e["text"].as_str()?.into(),
                        })
                    })
                    .collect();
            }
            if let Some(c) = o.get("cliSessions").and_then(Value::as_object) {
                s.cli_sessions = c
                    .iter()
                    .filter_map(|(k, v)| {
                        v.as_str()
                            .filter(|v| !v.is_empty())
                            .map(|v| (k.clone(), v.to_string()))
                    })
                    .collect();
            }
        }
        let spoken_of = |v: &Value| -> Vec<Spoken> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            Some(Spoken {
                                at: usize::try_from(
                                    x.get("at").filter(|a| wire::is_integer(a))?.as_f64()? as i64,
                                )
                                .ok()?,
                                text: x.get("text")?.as_str()?.into(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        match object
            .and_then(|o| o.get("spoken"))
            .filter(|v| v.is_array())
        {
            Some(sp) => {
                s.spoken = spoken_of(sp);
                s.spoken_from = object
                    .and_then(|o| o.get("spokenFrom"))
                    .filter(|v| wire::is_integer(v))
                    .and_then(Value::as_f64)
                    .map(|f| f as usize)
                    .unwrap_or(0);
                if let Some(d) = object.and_then(|o| o.get("done")).filter(|v| v.is_array()) {
                    s.done = spoken_of(d);
                }
            }
            None => s.spoken_from = s.messages.len(),
        }
        let stale = fingerprint.as_deref()
            != Some(prompt_fingerprint(config.humor, &self.catalog, &s.world).as_str());
        let has = !s.messages.is_empty();
        drop(s);
        if stale && has {
            self.forget_thinking();
            self.save()?;
        }
        Ok(())
    }

    /// After an update changed the system prompt or tools, the saved thinking can no longer be replayed. Remove it once,
    /// keeping every message and its text and tool calls. A message that is only thinking keeps its blocks.
    fn forget_thinking(&self) {
        for message in self.st.borrow_mut().messages.iter_mut() {
            if message["role"] != "assistant" {
                continue;
            }
            let Some(content) = message["content"].as_array() else {
                continue;
            };
            let kept: Vec<Value> = content
                .iter()
                .filter(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking")
                .cloned()
                .collect();
            if !kept.is_empty() {
                message["content"] = Value::Array(kept);
            }
        }
    }

    fn facts(&self) -> Option<WorldFacts> {
        self.st.borrow().facts.clone()
    }

    /// The catalog as offered to the model here: without the tools this world has no use for.
    /// Only a small local model gets the filtered offer; Claude, the coding CLIs and OpenAI-compatible models always get it whole, so
    /// their prompt prefix never moves with the planet or a corpse.
    fn offered(&self) -> Catalog {
        if self.provider().as_deref() == Some("local") {
            self.catalog.hiding(&hidden_tools_now(
                self.facts().as_ref(),
                &self.st.borrow().unavailable_now,
            ))
        } else {
            self.catalog.clone()
        }
    }

    /// The world notes as sent in the system prompt (for warming up a local model).
    pub fn world_text(&self) -> String {
        self.st.borrow().world.clone()
    }

    /// worldKey of the facts in the system prompt: the runner fetches tips again only when it changes.
    pub fn world_key(&self) -> String {
        world_key(self.st.borrow().facts.as_ref())
    }

    /// The notes for `facts`. A local model needs MIN_ROOM for the conversation: while the notes leave less, the tips go
    /// first (last ones first); the planet's pack and the brief stay.
    fn fit_notes(&self, facts: Option<&WorldFacts>) -> String {
        let mut notes = world_notes(facts);
        let Some(local) = self.local() else {
            return notes;
        };
        let Some(facts) = facts.filter(|f| f.tips.as_ref().is_some_and(|t| !t.is_empty())) else {
            return notes;
        };
        let mut tips: Vec<Tip> = facts.tips.clone().unwrap();
        while !tips.is_empty() && self.local_room_with(&local, &notes) < MIN_ROOM {
            tips.pop();
            notes = world_notes(Some(&WorldFacts {
                tips: Some(tips.clone()),
                ..facts.clone()
            }));
        }
        notes
    }

    /// Sets what the system prompt says about the engineer's world (on pairing, and when it changes planet or the mods
    /// change). A change invalidates saved thinking like an app update does: removed once, as on load.
    /// The tools the poll says have nothing to do now (only a local model's offer follows them); the runner calls it between turns.
    pub fn set_unavailable(&self, ids: Vec<String>) {
        self.st.borrow_mut().unavailable_now = ids;
    }

    pub fn set_world(&self, facts: WorldFacts) -> Result<(), String> {
        self.st.borrow_mut().facts = Some(facts.clone());
        let notes = self.fit_notes(Some(&facts));
        if notes == self.st.borrow().world {
            return Ok(());
        }
        self.st.borrow_mut().world = notes;
        if !self.st.borrow().messages.is_empty() {
            self.forget_thinking();
            self.save()?;
        }
        Ok(())
    }

    pub fn history(&self) -> Vec<Value> {
        self.st.borrow().messages.clone()
    }

    pub fn history_len(&self) -> usize {
        self.st.borrow().messages.len()
    }

    /// Start a new conversation (the owner cleared the chat). Only call between turns.
    pub fn reset(&self) -> Result<(), String> {
        {
            let mut s = self.st.borrow_mut();
            s.messages.clear();
            s.handoff.clear();
            s.spoken.clear();
            s.done.clear();
            s.spoken_from = 0;
            s.hand_over = false;
            s.one_time = None;
            s.automate = None;
            s.open_request = None;
            s.jobs = JobMemory::default();
            s.fresh_goals.clear();
            s.owner_cancels = false;
            s.owner_takes_all = false;
            // The CLIs' own sessions, with their private homes, go with the conversation.
            match &s.cli {
                Some(cli) => cli.forget(&self.key),
                None if !s.cli_sessions.is_empty() => {
                    if let Ok(root) = crate::cli::driver::cli_root() {
                        crate::cli::driver::forget_conversation(&self.key, &root);
                    }
                }
                None => {}
            }
            s.cli_sessions.clear();
            s.format = Some(format_of(s.config.provider.as_deref()));
        }
        self.save()
    }

    /// The owner pressed stop: nothing is left open.
    pub fn stopped(&self) {
        let mut s = self.st.borrow_mut();
        s.open_request = None;
        s.automate = None;
        s.jobs = JobMemory::default();
    }

    /// Continues the conversation on another backend (only between turns): the history as it is when the new backend
    /// takes its blocks and tool pairs, else a summary of it and a fresh history. The world notes are fitted to the new
    /// backend's context. One conversation per session, whichever model speaks.
    pub fn switch_backend(
        &self,
        api: Rc<dyn MessagesApi>,
        config: AgentConfig,
        cli: Option<Rc<dyn CliHandle>>,
    ) -> Result<SwitchOutcome, String> {
        // A call left unanswered gets its result first (appended, as on load; valid for either backend).
        self.repair()?;
        let before = self.snapshot();
        let result = (|| -> Result<SwitchOutcome, String> {
            // Everything is prepared in memory first; the conversation is written once, at the end.
            let to = format_of(config.provider.as_deref());
            let mut outcome = SwitchOutcome::Reused;
            let old = self.st.borrow().messages.clone();
            let format = self.st.borrow().format;
            if !old.is_empty() && !accepts(to, format, &old) {
                self.hand_off(to);
                outcome = SwitchOutcome::Summarized;
            }
            if self.st.borrow().messages.is_empty() {
                self.st.borrow_mut().format = Some(to);
            }
            {
                let mut s = self.st.borrow_mut();
                s.api = api;
                s.config = config;
                s.cli = cli;
            }
            let facts = self.facts();
            let notes = self.fit_notes(facts.as_ref());
            if notes != self.st.borrow().world {
                self.st.borrow_mut().world = notes;
                if !self.st.borrow().messages.is_empty() {
                    self.forget_thinking();
                }
            }
            if outcome == SwitchOutcome::Summarized {
                self.write_hand_off(&old)?;
            } else {
                self.save()?;
            }
            Ok(outcome)
        })();
        if result.is_err() {
            // The history couldn't be written: everything stays as it was, on the old backend.
            let _ = self.restore(before, false);
        }
        result
    }

    /// Everything a switch changes, to undo it.
    pub fn snapshot(&self) -> AgentSnapshot {
        let s = self.st.borrow();
        AgentSnapshot {
            api: s.api.clone(),
            config: s.config.clone(),
            cli: s.cli.clone(),
            cli_sessions: s.cli_sessions.clone(),
            format: s.format,
            world: s.world.clone(),
            handoff: s.handoff.clone(),
            spoken: s.spoken.clone(),
            done: s.done.clone(),
            spoken_from: s.spoken_from,
            messages: s.messages.clone(),
        }
    }

    /// Undoes a switch (the runner, when saving the new active profile failed): the old backend and history, written
    /// back when `write` (the history file had already been switched).
    pub fn restore(&self, state: AgentSnapshot, write: bool) -> Result<(), String> {
        {
            let mut s = self.st.borrow_mut();
            s.api = state.api;
            s.config = state.config;
            s.cli = state.cli;
            s.cli_sessions = state.cli_sessions;
            s.format = state.format;
            s.world = state.world;
            s.handoff = state.handoff;
            s.spoken = state.spoken;
            s.done = state.done;
            s.spoken_from = state.spoken_from;
            s.messages = state.messages;
        }
        if write {
            self.save()?;
        }
        Ok(())
    }

    /// Replaces the history with handoff lines for a backend that can't take it (in memory: write_hand_off saves it).
    fn hand_off(&self, to: Format) {
        let mut s = self.st.borrow_mut();
        let mut all = s.handoff.clone();
        all.extend(handoff_entries(
            &s.messages,
            Some(&s.spoken),
            Some(s.spoken_from),
            &s.done,
        ));
        s.handoff = all[all.len().saturating_sub(HANDOFF_ENTRIES)..].to_vec();
        s.messages.clear();
        s.spoken.clear();
        s.done.clear();
        s.spoken_from = 0;
        s.format = Some(to);
    }

    /// Writes a handoff: the old history next to the conversation (the last one handed over), then the conversation, once.
    fn write_hand_off(&self, old: &[Value]) -> Result<(), String> {
        let name = self.file.display().to_string();
        let prev = format!("{}.prev.json", name.strip_suffix(".json").unwrap_or(&name));
        crate::fsx::write_atomic(
            std::path::Path::new(&prev),
            wire::stringify(&Value::Array(old.to_vec())).as_bytes(),
            crate::fsx::Mode::Private,
        )?;
        self.save()
    }

    /// The summary of what came before the last handoff, fitted to the backend in use ("" when there's none).
    pub fn handoff_summary(&self) -> String {
        let handoff = self.st.borrow().handoff.clone();
        if handoff.is_empty() {
            return String::new();
        }
        let chars = match self.local() {
            Some(local) => MIN_HANDOFF_CHARS.max(
                LOCAL_HANDOFF_CHARS.min(self.local_room_with(&local, &self.world_text()) / 4 * 3),
            ),
            None => HANDOFF_CHARS,
        };
        handoff_text(&handoff, chars)
    }

    /// The history as sent: the handoff summary first, when there is one.
    fn with_handoff(&self, messages: Vec<Value>) -> Vec<Value> {
        let summary = self.handoff_summary();
        if summary.is_empty() {
            return messages;
        }
        let block = json!({"type": "text", "text": summary});
        match messages.first() {
            Some(first) if is_user(first) => {
                let mut content = vec![block];
                content.extend(blocks_of(first));
                let mut out = vec![json!({"role": "user", "content": content})];
                out.extend(messages[1..].iter().cloned());
                out
            }
            _ => {
                let mut out = vec![json!({"role": "user", "content": [block]})];
                out.extend(messages);
                out
            }
        }
    }

    /// Run one turn: the input, then as many tool rounds as the model needs. `record`: what the runner knows the input
    /// holds from the game's own data, kept for a later handoff.
    pub async fn run(
        &self,
        input: &str,
        hooks: &dyn Hooks,
        signal: &Signal,
        record: TurnRecord,
    ) -> Result<(), AgentError> {
        let start = self.begin(input, record).map_err(AgentError::Other)?;
        self.run_turn(start, hooks, signal).await
    }

    /// The synchronous start of a turn (what `run` does before its first await): the turn's records and its input
    /// appended to the conversation. The runner calls it, then notes that the conversation has the input.
    pub fn begin(&self, input: &str, record: TurnRecord) -> Result<TurnStart, String> {
        let turn_start = self.history_len();
        {
            let mut s = self.st.borrow_mut();
            for text in &record.spoken {
                s.spoken.push(Spoken {
                    at: turn_start,
                    text: text.clone(),
                });
            }
            for text in &record.done {
                s.done.push(Spoken {
                    at: turn_start,
                    text: text.clone(),
                });
            }
        }
        self.append(json!({"role": "user", "content": [{"type": "text", "text": input}]}))?;
        Ok(TurnStart {
            input: input.to_string(),
            turn_start,
        })
    }

    /// The input of a turn cut off before its first response: the history ends with it, alone (one text block).
    pub fn unanswered(&self) -> Option<String> {
        let s = self.st.borrow();
        let last = s.messages.last()?;
        let content = last["content"].as_array().filter(|c| c.len() == 1)?;
        if !is_user(last) {
            return None;
        }
        text_of(&content[0])
            .filter(|t| !t.starts_with("[App]"))
            .map(String::from)
    }

    /// The turn whose input is already the history's last message (`unanswered`), not appended again.
    pub fn begin_resume(&self) -> Result<TurnStart, String> {
        let input = self
            .unanswered()
            .ok_or_else(|| "There's no unanswered input to resume.".to_string())?;
        Ok(TurnStart {
            input,
            turn_start: self.history_len() - 1,
        })
    }

    /// Runs the turn whose input is already the history's last message (`unanswered`), without appending it again.
    pub async fn resume(&self, hooks: &dyn Hooks, signal: &Signal) -> Result<(), AgentError> {
        let start = self.begin_resume().map_err(AgentError::Other)?;
        self.run_turn(start, hooks, signal).await
    }

    fn push_tool_error(results: &mut Vec<Value>, id: &Value, content: String) {
        results.push(
            json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": content}),
        );
    }

    pub async fn run_turn(
        &self,
        start: TurnStart,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Result<(), AgentError> {
        let other = |e: String| AgentError::Other(e);
        let TurnStart { input, turn_start } = start;
        let input = input.as_str();
        let cli = self.st.borrow().cli.clone();
        if let Some(cli) = cli {
            return self.cli_turn(cli, input, turn_start, hooks, signal).await;
        }
        let mut json_retries = 0;
        let mut nudged = false;
        let mut cut_retried = false;
        self.no_think.set(false);
        let mut nudges = 0;
        // This turn's failed calls (tool and input) with their errors, and how often one was repeated anyway.
        let mut failed: HashMap<String, String> = HashMap::new();
        let mut failure_counts: HashMap<String, usize> = HashMap::new();
        // Calls that worked, by tool and input.
        let mut succeeded: HashMap<String, usize> = HashMap::new();
        let mut repeats = 0;
        // Whether the owner got anything this turn: a give job finished (alone or as a steps job's step) or was started.
        let mut gave = input.contains("\"given\":");
        let mut inserted = input.contains("\"inserted\":");
        // Something will wake the AI later (a reminder, crafting or an active goal), so "I'll wait for it" is fine.
        let mut waking = false;
        // A request that so far got only words.
        let mut unanswered = asks_for_action(input);
        // Only thanks or a greeting: "I gave you 9 plates" is about earlier, not a claim to check.
        let spoken = spoken_lines(input);
        let greeting = !spoken.is_empty() && spoken.iter().all(|l| is_greeting(l));
        {
            let mut s = self.st.borrow_mut();
            s.jobs.woken(input);
            if let Some(cancels) = owner_cancels(input) {
                s.owner_cancels = cancels;
            }
            if let Some(all) = owner_takes_all(input) {
                s.owner_takes_all = all;
            }
            for line in input.lines() {
                let done = line.strip_prefix("goal_done: ");
                if let Some(event) = done.or_else(|| line.strip_prefix("goal_blocked: ")) {
                    let goal_id = event.split_whitespace().next().unwrap_or("");
                    s.fresh_goals.remove(goal_id);
                    let Some(a) = &mut s.automate else { continue };
                    let ours = a.goals.iter().any(|g| g == goal_id);
                    a.goals.retain(|g| g != goal_id);
                    if done.is_some()
                        && let Some((item, _)) = event
                            .split_once('(')
                            .and_then(|(_, rest)| rest.split_once(')'))
                    {
                        if ours || a.target.covers(item) {
                            s.automate = None;
                        } else if a.goals.is_empty() {
                            a.done_other = Some(item.to_string());
                        }
                    }
                }
            }
            // A finished give closes the request; an insert only one that asked for it (smelting inserts on the way).
            if gave || (inserted && s.open_request == Some(true)) {
                s.open_request = None;
            }
        }
        // The latest give that finished, from this turn's events or tool results.
        let mut given = last_give(input);
        // "This chest is yours": nudged until memory saves it (small models move the items and say it is theirs).
        if spoken
            .iter()
            .any(|l| l.starts_with("[Your owner says]") && gives_ownership(&strip_label(l)))
        {
            self.st.borrow_mut().yours = true;
        }
        // An owner's "give me ..." stays open across turns until a give job runs.
        if !spoken.is_empty() && !greeting {
            if asks_for_items(input) {
                self.st.borrow_mut().hand_over = true;
            } else if asks_for_action(input) {
                self.st.borrow_mut().hand_over = false;
            }
            let count = one_time_count(input);
            if count.is_some() || asks_for_action(input) {
                self.st.borrow_mut().one_time = count;
            }
            if asks_to_defend(input) {
                self.st.borrow_mut().defend = Some(0);
            } else if asks_for_action(input) {
                self.st.borrow_mut().defend = None;
            }
            let automate = automate_target(input);
            if automate.is_some() || asks_for_action(input) {
                self.st.borrow_mut().automate = automate.map(Automate::new);
            }
            if asks_for_action(input) {
                let puts = spoken.iter().any(|l| {
                    rx!(
                        r"\b(put|insert|fill|feed|fuel|store|load)(s|ing|ting|ed)?\b",
                        i
                    )
                    .is_match(&strip_label(l))
                });
                self.st.borrow_mut().open_request = Some(puts);
            }
        }
        loop {
            if signal.aborted() {
                return Ok(());
            }
            let started = std::time::Instant::now();
            let request = self.request();
            let api = self.st.borrow().api.clone();
            let reply = tokio::select! {
                r = api.create(&request, signal) => r,
                _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
            };
            let mut message = match reply {
                Ok(m) => m,
                Err(error) => {
                    if signal.aborted() {
                        return Ok(());
                    }
                    // A tool input that isn't valid JSON rejects the stream before anything was appended.
                    let retry = !error.is_api() && {
                        json_retries += 1;
                        json_retries - 1 < 2
                    };
                    if retry {
                        continue;
                    }
                    return Err(AgentError::Api(error));
                }
            };
            json_retries = 0;
            if message["stop_reason"] != "max_tokens" {
                self.no_think.set(false);
            }
            let usage_tokens = message["usage"]["output_tokens"].as_u64().unwrap_or(0);
            hooks.timing(started.elapsed().as_secs_f64(), usage_tokens);
            let is_local = self.local().is_some();
            if is_local {
                let content: Vec<Value> =
                    message["content"].as_array().cloned().unwrap_or_default();
                message["content"] = Value::Array(text_tool_call(
                    &without_repeats(&without_reasoning(&content)),
                    &self.catalog,
                ));
            } else {
                let config = self.st.borrow().config.clone();
                hooks.cost(cost_of(
                    message["model"].as_str().unwrap_or(""),
                    &config.model,
                    message.get("usage"),
                ));
            }
            if message["stop_reason"] == "refusal" {
                hooks.say("Sorry, I can't help with that one.", false).await;
                return Ok(());
            }
            let content: Vec<Value> = message["content"].as_array().cloned().unwrap_or_default();
            // Qwen3.5-9B sent ~290 identical calls in one reply: keep each distinct call once, and a few at most.
            let cut_id = (message["stop_reason"] == "max_tokens")
                .then(|| content.last().filter(|b| b["type"] == "tool_use"))
                .flatten()
                .map(|b| b["id"].clone());
            let (content, ignored) = limit_tool_calls(&content, is_local.then_some(MAX_TOOL_CALLS));
            let cut_id = cut_id.filter(|id| {
                content
                    .iter()
                    .any(|b| b["type"] == "tool_use" && &b["id"] == id)
            });
            if ignored > 0 {
                repeats += 1;
            }
            // Appended whole and never edited: thinking, compaction and fallback blocks included.
            self.append(json!({"role": "assistant", "content": content}))
                .map_err(other)?;
            let tool_uses: Vec<&Value> =
                content.iter().filter(|b| b["type"] == "tool_use").collect();
            for block in &content {
                // A local model's thinking is its full raw reasoning, far too long for the chat window.
                if block["type"] == "thinking"
                    && !is_local
                    && let Some(t) = block["thinking"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                {
                    hooks.say(t, true).await;
                }
                if let Some(t) = text_of(block).map(str::trim).filter(|t| !t.is_empty()) {
                    hooks.say(t, !tool_uses.is_empty()).await;
                }
            }
            if tool_uses.is_empty() {
                // Out of reply space before any text or tool call: say so, not nothing.
                let spoke = content
                    .iter()
                    .any(|b| text_of(b).is_some_and(|t| !t.trim().is_empty()));
                if !spoke && message["stop_reason"] == "max_tokens" {
                    // Qwen3.5-9B once spent all its output on reasoning: try once more, shorter.
                    if is_local && !cut_retried && !signal.aborted() {
                        cut_retried = true;
                        self.append(json!({"role": "user", "content": [{"type": "text", "text": CUT_NUDGE}]}))
                            .map_err(other)?;
                        continue;
                    }
                    // Cut again with the owner's request still open: one more try with thinking off for this request.
                    if is_local
                        && !self.no_think.get()
                        && !signal.aborted()
                        && (unanswered || self.st.borrow().open_request.is_some())
                    {
                        self.no_think.set(true);
                        self.append(json!({"role": "user", "content": [{"type": "text", "text": CUT_NUDGE}]}))
                            .map_err(other)?;
                        continue;
                    }
                    self.no_think.set(false);
                    hooks.say("I ran out of room while thinking and didn't get to act. Try a simpler request.", false).await;
                }
                // Small local models often describe their plan and stop there, every turn. Remind them once to act.
                let said = straight(
                    &content
                        .iter()
                        .map(|b| text_of(b).unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                // They also claim to have handed items over after only gathering them.
                let counts = numbers_in(&said);
                let overclaimed = given.as_ref().is_some_and(|(g, _)| {
                    claims_given(&said) && !counts.contains(g) && counts.iter().any(|n| n > g)
                });
                // A job is running and the reply says it will be left to finish: neither nudge applies.
                let lets_finish = self.job_running.get() && lets_job_finish(&said);
                let hand_over = self.st.borrow().hand_over;
                // Qwen3.5-9B automated an ingredient (lumber) and left the item asked for without a goal.
                let missing_goal = match &self.st.borrow().automate {
                    Some(a) if a.goals.is_empty() && !said.contains('?') && !asks_owner(&said) => {
                        let wanted = a.target.name();
                        if let Some(done) = &a.done_other {
                            let wanted = match a.target {
                                Target::Item(_) => wanted.to_string(),
                                Target::Pack => {
                                    format!("{wanted} (goal with the pack's item name)")
                                }
                            };
                            Some(format!(
                                "[App] {done} is automated, but your owner asked to automate {wanted}: add a goal for {wanted} now."
                            ))
                        } else {
                            a.other.as_ref().map(|other| {
                                format!(
                                    "[App] Your owner asked to automate {wanted}, but your goal is for {other}. Call goal with {} (it researches and builds what {wanted} needs itself). If {other} is what they meant, just tell them.",
                                    a.target.goal_with()
                                )
                            })
                        }
                    }
                    _ => None,
                };
                let mut asks_goal = false;
                let nudge: Option<String> = if greeting {
                    None
                } else if overclaimed {
                    let (g, item) = given.clone().unwrap();
                    Some(give_count_nudge(g, &item))
                } else if claims_given(&said) && !gave {
                    Some(GIVE_NUDGE.into())
                } else if hand_over && !gave && !said.contains('?') {
                    Some(HAND_OVER_NUDGE.into())
                } else if claims_inserted(&said) && !inserted {
                    Some(INSERT_NUDGE.into())
                } else if self.st.borrow().yours && self.catalog.find("memory").is_some() {
                    self.st.borrow_mut().yours = false;
                    Some(YOURS_NUDGE.into())
                } else if missing_goal.is_some() {
                    asks_goal = true;
                    missing_goal
                } else if said.trim().is_empty()
                    && (!spoken.is_empty() || self.st.borrow().open_request.is_some())
                    && !waking
                    && !self.job_running.get()
                {
                    // Qwen3.5-9B ended an owner's request after a lookup with only reasoning: nothing said, nothing running.
                    Some(SILENT_NUDGE.into())
                } else if announces_action(&said, &self.catalog)
                    && !waking
                    && !asks_owner(&said)
                    && !lets_finish
                {
                    Some(NUDGE.into())
                } else if unanswered && !said.contains('?') && !asks_owner(&said) && !lets_finish {
                    Some(REQUEST_NUDGE.into())
                } else {
                    None
                };
                // One nudge per reply streak without a tool call, a few per turn.
                if is_local
                    && !nudged
                    && nudges < MAX_NUDGES
                    && !signal.aborted()
                    && let Some(nudge) = nudge
                {
                    nudged = true;
                    nudges += 1;
                    if asks_goal && let Some(a) = &mut self.st.borrow_mut().automate {
                        // Said once; the request itself stays open.
                        a.done_other = None;
                        a.other = None;
                    }
                    self.append(
                        json!({"role": "user", "content": [{"type": "text", "text": nudge}]}),
                    )
                    .map_err(other)?;
                    continue;
                }
                // Told the owner something with nothing left to wake it: the request is closed.
                if !said.trim().is_empty() && !waking && !self.job_running.get() {
                    self.st.borrow_mut().open_request = None;
                }
                return Ok(());
            }
            unanswered = false;
            nudged = false;
            let mut results: Vec<Value> = vec![];
            let mut job_started = false;
            // Why the job it keeps resending failed, once refusing it hasn't helped.
            let mut stuck: Option<String> = None;
            for block in tool_uses {
                let name = block["name"].as_str().unwrap_or("");
                let id = &block["id"];
                let tool_input = block.get("input").cloned().unwrap_or(Value::Null);
                if job_started && self.catalog.job_names.contains(name) {
                    Self::push_tool_error(&mut results, id, "Not started: you already started a job in this response, and only one runs at a time. Start this one after its job_done.".into());
                    continue;
                }
                // Qwen3.5-9B made things by hand for 36 calls instead of adding the goal, never replying so as to be
                // nudged. Refused once, like the goal below.
                if is_local && matches!(name, "craft" | "mine") {
                    let refusal = match &mut self.st.borrow_mut().automate {
                        Some(a) if a.hand_refusals < MAX_HAND_REFUSALS => {
                            a.hand_refusals += 1;
                            let wanted = a.target.name();
                            Some(format!(
                                "Your owner asked to automate {wanted}: call goal with {} first (it researches, builds and feeds what {wanted} needs itself); don't make it by hand.",
                                a.target.goal_with()
                            ))
                        }
                        _ => None,
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                // Qwen3.5-9B hand-placed a foundry away from the lava, then crafted boilers, never adding the goal.
                // Refused a few times while no goal for the request exists.
                if is_local && (name == "place" || (name == "steps" && steps_by_hand(&tool_input)))
                {
                    let refusal = match &mut self.st.borrow_mut().automate {
                        Some(a) if !a.goal_tried && a.place_refusals < MAX_PLACE_REFUSALS => {
                            a.place_refusals += 1;
                            let wanted = a.target.name();
                            Some(format!(
                                "Your owner asked to automate {wanted}: call goal with {} first (it researches, builds, places and feeds what {wanted} needs itself); don't build it by hand.",
                                a.target.goal_with()
                            ))
                        }
                        _ => None,
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                // Qwen3.5-9B placed gun turrets one by one (three of five overlapped) and said they were set up, never calling
                // fortify, which plans the ring, the ammo and the walls. Refused once while no fortify call has come.
                if name == "fortify" {
                    self.st.borrow_mut().defend = None;
                }
                if is_local && defence_by_hand(name, &tool_input) {
                    let refused = {
                        let mut s = self.st.borrow_mut();
                        match s.defend {
                            Some(n) if n < 1 => {
                                s.defend = Some(n + 1);
                                true
                            }
                            _ => false,
                        }
                    };
                    if refused {
                        Self::push_tool_error(&mut results, id, "Your owner asked you to defend a place: call fortify with its x, y first (it plans the ring of turrets, loads them and puts walls in front; don't place turrets by hand).".into());
                        continue;
                    }
                }
                // Small local models automate "make me 10 bricks" instead of making them. Refused once, and kept out of
                // `failed` so that insisting goes through.
                if is_local
                    && name == "goal"
                    && matches!(tool_input["action"].as_str(), None | Some("add"))
                    && let Some(item) = tool_input["item"].as_str()
                {
                    let refused = self
                        .st
                        .borrow_mut()
                        .one_time
                        .take_if(|(_, wanted)| *wanted == item_name(item));
                    if let Some((count, wanted)) = refused {
                        Self::push_tool_error(
                            &mut results,
                            id,
                            format!(
                                "Your owner asked for {count} {wanted} once, not automation: make them and hand them over with give (or insert into a chest), item and count."
                            ),
                        );
                        continue;
                    }
                }
                // Qwen3.5-9B cancelled its goal 30 seconds after adding it, and added it again. Refused once per goal; the
                // goal the owner asked for, a few times.
                if is_local && name == "goal" && tool_input["action"] == "cancel" {
                    let refusal = {
                        let s = &mut *self.st.borrow_mut();
                        let goal_id = tool_input["id"].as_str().unwrap_or("");
                        let fresh = s
                            .fresh_goals
                            .remove(goal_id)
                            .is_some_and(|added| added.elapsed() < FRESH_GOAL);
                        match &mut s.automate {
                            _ if s.owner_cancels => None,
                            Some(a) if a.goals.iter().any(|g| g == goal_id) => {
                                (a.cancel_refusals < MAX_CANCEL_REFUSALS).then(|| {
                                    a.cancel_refusals += 1;
                                    format!("That goal is what your owner asked for ({}); goals take minutes. Check it with goal status instead of cancelling; cancel only if your owner asks or it's BLOCKED.", a.target.name())
                                })
                            }
                            _ => fresh.then(|| "That goal was added moments ago and is still being planned and built; goals take minutes. Check it with goal status instead of cancelling; cancel only if your owner asks or it's BLOCKED.".to_string()),
                        }
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                // `take` with all=true empties a chest: its own text says only when the owner explicitly asked. Qwen3.5-9B emptied a
                // chest of armors, capsules and ammo it had no use for. Refused unless the owner's latest words ask for everything.
                if name == "take" && tool_input["all"] == true && !self.st.borrow().owner_takes_all
                {
                    Self::push_tool_error(
                        &mut results,
                        id,
                        "Your owner didn't ask you to take everything: name the items you need with item and count. To equip yourself, call defense arm: it takes what the plan uses by itself.".into(),
                    );
                    continue;
                }
                // A call that failed fails the same way again within a turn.
                let key = format!("{name} {}", stringify_input(&tool_input));
                if !self.catalog.job_names.contains(name)
                    && succeeded.get(&key).copied().unwrap_or(0) >= MAX_SAME_CALLS
                {
                    Self::push_tool_error(
                        &mut results,
                        id,
                        format!(
                            "You already called {name} with these arguments {MAX_SAME_CALLS} times this turn, and nothing has changed since: its result is above. Act on it (start a job, queue work) or reply to your owner."
                        ),
                    );
                    repeats += 1;
                    continue;
                }
                if let Some(before) = failed.get(&key) {
                    Self::push_tool_error(
                        &mut results,
                        id,
                        format!(
                            "You already tried exactly this and it failed: {before} Don't repeat it: try something different, or tell your owner what's blocking you."
                        ),
                    );
                    repeats += 1;
                    continue;
                }
                // Small local models resend a failed job unchanged every time its job_failed wakes them. Capable models
                // don't, and may know the game changed, so they're left alone.
                let is_job = self.catalog.job_names.contains(name);
                let job_key = call_key(name, &tool_input);
                if is_local && is_job {
                    let mut s = self.st.borrow_mut();
                    let before = s.jobs.failed.iter().find(|(k, _)| *k == job_key);
                    if let Some(reason) = before.map(|(_, r)| r.clone()) {
                        s.jobs.refused += 1;
                        Self::push_tool_error(
                            &mut results,
                            id,
                            format!(
                                "You already sent exactly this call and it failed: {}. Change the arguments (see the error) or do something else.",
                                reason.trim_end_matches('.')
                            ),
                        );
                        if s.jobs.refused >= MAX_REFUSED_JOBS {
                            stuck = Some(reason);
                        }
                        continue;
                    }
                }
                let mut result = self.run_tool(block, cut_id.as_ref(), hooks, signal).await;
                // "Bring me 20 iron ore": small models mine it, get told to call give over 10, and go off adding goals
                // instead. With the owner waiting for items, the give runs in its place.
                let is_error = result
                    .get("is_error")
                    .is_some_and(|e| e == &Value::Bool(true));
                let content_text = result["content"].as_str().unwrap_or("").to_string();
                if name == "mine"
                    && is_error
                    && self.st.borrow().hand_over
                    && rx!(r"^Not more than \d+ ").is_match(&content_text)
                    && tool_input["name"].is_string()
                {
                    let mut give_input = Map::new();
                    give_input.insert("item".into(), tool_input["name"].clone());
                    if let Some(c) = tool_input.get("count") {
                        give_input.insert("count".into(), c.clone());
                    }
                    let mut give_block = block.clone();
                    give_block["name"] = json!("give");
                    give_block["input"] = Value::Object(give_input);
                    let give = self
                        .run_tool(&give_block, cut_id.as_ref(), hooks, signal)
                        .await;
                    let give_text = match &give["content"] {
                        Value::String(s) => s.clone(),
                        other => wire::stringify(other),
                    };
                    let mut merged = give.clone();
                    merged["content"] = json!(format!(
                        "That's more than you mine by hand, so you called give instead: {give_text}"
                    ));
                    result = merged;
                    if !give
                        .get("is_error")
                        .is_some_and(|e| e == &Value::Bool(true))
                    {
                        gave = true;
                    }
                    self.st.borrow_mut().hand_over = false;
                }
                let is_error = result
                    .get("is_error")
                    .is_some_and(|e| e == &Value::Bool(true));
                // A stop changes what can work (a refusal for being busy): earlier failures are asked again.
                if name == "stop" && !is_error {
                    failed.clear();
                    self.st.borrow_mut().jobs = JobMemory::default();
                }
                {
                    let mut s = self.st.borrow_mut();
                    let text = result["content"].as_str().unwrap_or("");
                    if is_job && is_error {
                        if !signal.aborted() && !text.starts_with("The game didn't respond") {
                            s.jobs.fail(job_key.clone(), text);
                        }
                    } else if is_job {
                        s.jobs.running = Some(job_key);
                        s.jobs.refused = 0;
                    } else if !is_error
                        && !LOOKUPS.contains(&name)
                        && (name != "goal" || starts_goal(&tool_input))
                    {
                        s.jobs.changed();
                    }
                }
                if name == "goal"
                    && matches!(tool_input["action"].as_str(), None | Some("add"))
                    && let Some(item) = tool_input["item"].as_str()
                {
                    let goal: Value = result["content"]
                        .as_str()
                        .and_then(|t| serde_json::from_str(t).ok())
                        .unwrap_or_default();
                    let item = item_name(item);
                    let s = &mut *self.st.borrow_mut();
                    if let Some(a) = &mut s.automate {
                        let pack = matches!(a.target, Target::Pack) && goal["lab_input"] == true;
                        if pack || a.target.covers(&item) {
                            a.hand_refusals = MAX_HAND_REFUSALS;
                            a.goal_tried = true;
                            if !is_error && goal["status"] == "COMPLETE" {
                                s.automate = None;
                            } else if !is_error && goal["status"] != "BLOCKED" {
                                a.other = None;
                                a.done_other = None;
                                a.goals.extend(goal["id"].as_str().map(str::to_string));
                            }
                        } else if !is_error {
                            a.other = Some(item);
                        }
                    }
                }
                if name == "goal"
                    && !is_error
                    && tool_input["action"] == "cancel"
                    && let Some(a) = &mut self.st.borrow_mut().automate
                {
                    a.goals.retain(|g| tool_input["id"] != g.as_str());
                }
                if name == "goal"
                    && !is_error
                    && let Some(goal) = result["content"]
                        .as_str()
                        .and_then(|t| serde_json::from_str::<Value>(t).ok())
                    && let Some(goal_id) = goal["id"].as_str()
                {
                    let mut s = self.st.borrow_mut();
                    if goal["status"] != "ACTIVE" {
                        s.fresh_goals.remove(goal_id);
                    } else if matches!(tool_input["action"].as_str(), None | Some("add"))
                        && tool_input["item"].is_string()
                        && goal["already_planned"] != true
                    {
                        s.fresh_goals.insert(goal_id.to_string(), Instant::now());
                    }
                }
                if is_error && result["content"].is_string() {
                    let text = result["content"].as_str().unwrap().to_string();
                    failed.insert(key.clone(), text.clone());
                    if let Some(more) = failure_guard(&mut failure_counts, name, &text) {
                        result["content"] = json!(format!("{text}{more}"));
                    }
                } else if !is_error {
                    *succeeded.entry(key.clone()).or_insert(0) += 1;
                }
                if self.catalog.job_names.contains(name) && !is_error {
                    job_started = true;
                }
                let input_text = stringify_input(&tool_input);
                let gives = name == "give"
                    || (name == "steps" && input_text.contains("\"action\":\"give\""));
                if gives && !is_error {
                    gave = true;
                }
                // Tried, even if refused: its error says what's missing, and nudging it to retry would loop.
                if gives {
                    let mut s = self.st.borrow_mut();
                    s.hand_over = false;
                    s.one_time = None;
                }
                if name == "memory" && !is_error {
                    self.st.borrow_mut().yours = false;
                }
                let inserts = name == "insert"
                    || (name == "steps" && input_text.contains("\"action\":\"insert\""));
                if inserts && !is_error {
                    inserted = true;
                }
                if let Some(text) = result["content"].as_str() {
                    given = last_give(text).or(given);
                }
                if (name == "remind_me" || name == "craft") && !is_error {
                    waking = true;
                }
                // A goal that was started or resumed runs on its own and reports with goal_done or goal_blocked.
                let active = rx!(r#""status":"ACTIVE""#).is_match(&match &result["content"] {
                    Value::String(s) => s.clone(),
                    Value::Null => "undefined".into(),
                    other => wire::stringify(other),
                });
                if ((name == "goal" && starts_goal(&tool_input)) || name == "mine_patch")
                    && !is_error
                    && active
                {
                    waking = true;
                }
                results.push(result);
            }
            let news = hooks.take_messages();
            {
                let at = self.history_len();
                let mut s = self.st.borrow_mut();
                for text in &news {
                    if let Some(cancels) = owner_cancels(text) {
                        s.owner_cancels = cancels;
                    }
                    if let Some(all) = owner_takes_all(text) {
                        s.owner_takes_all = all;
                    }
                    s.spoken.push(Spoken {
                        at,
                        text: text.clone(),
                    });
                }
            }
            // Owner first in priority: their latest is the current request, other players' come before it.
            let ordered = by_priority(&news);
            for (i, text) in ordered.iter().enumerate() {
                let label = if i == ordered.len() - 1 {
                    "[New message: the current request]"
                } else {
                    "[New message]"
                };
                results.push(json!({"type": "text", "text": format!("{label} {text}")}));
            }
            if ignored > 0 {
                results.push(json!({"type": "text", "text": format!("[App] {ignored} of your tool calls in that reply were ignored (repeats, or more than {MAX_TOOL_CALLS}): one job at a time, one call per step.")}));
            }
            self.append(json!({"role": "user", "content": results}))
                .map_err(other)?;
            // A started job ends the turn: the job's event wakes the AI.
            if job_started && news.is_empty() {
                return Ok(());
            }
            if let Some(reason) = stuck
                && !job_started
                && news.is_empty()
            {
                self.st.borrow_mut().open_request = None;
                let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
                hooks
                    .say(&format!("I'm stuck, so I stopped trying: {reason}"), false)
                    .await;
                return Ok(());
            }
            // Still repeating after being told twice: end the turn rather than loop on.
            if repeats >= 3 && news.is_empty() {
                return Ok(());
            }
            // A local model's turn is always sent whole: one that has filled most of its context ends here.
            if let Some(local) = self.local() {
                let used: i64 = self.st.borrow().messages[turn_start..]
                    .iter()
                    .map(message_tokens)
                    .sum();
                if used as f64 > self.local_budget(&local) as f64 * 0.8 {
                    let text = if self.local_room() < MIN_ROOM {
                        "My context filled up before I finished: my model has too little context for my instructions. Ask your owner to raise it (see the app's terminal). What should I do next?"
                    } else {
                        "This took so many steps that my context filled up before I finished, so I stopped. What should I do next?"
                    };
                    hooks.say(text, false).await;
                    return Ok(());
                }
            }
        }
    }

    /// The summary of the conversation before this turn, for a CLI session that starts fresh.
    fn cli_summary(&self, turn_start: usize) -> String {
        let s = self.st.borrow();
        let mut entries = s.handoff.clone();
        entries.extend(handoff_entries(
            &s.messages[..turn_start.min(s.messages.len())],
            Some(&s.spoken),
            Some(s.spoken_from),
            &s.done,
        ));
        let from = entries.len().saturating_sub(HANDOFF_ENTRIES);
        handoff_text(&entries[from..], HANDOFF_CHARS)
    }

    /// One turn through a coding CLI (cli/driver.rs): the CLI has its own session (kept per CLI and conversation, so its
    /// context carries), the game's tools reach it over MCP and come back here to be checked and run like a model's tool
    /// calls, one at a time. A started job ends the turn (the CLI is told to stop). Its words go to the owner as they
    /// come; the conversation file keeps the input and the final words.
    async fn cli_turn(
        &self,
        cli: Rc<dyn CliHandle>,
        input: &str,
        turn_start: usize,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Result<(), AgentError> {
        let cheats_now = self.cheats();
        let summary = self.cli_summary(turn_start);
        let with_summary = if summary.is_empty() {
            input.to_string()
        } else {
            format!("{summary}\n\n{input}")
        };
        let kind = cli.kind().to_string();
        let session = self.cli_session(&kind);
        let mut tools = self.offered().tools.clone();
        if cheats_now {
            tools.extend(self.catalog.cheats.iter().cloned());
        }
        let (system, humor) = {
            let s = self.st.borrow();
            (
                format!(
                    "{}{}{}{}{CLI_NOTES}",
                    SYSTEM_PROMPT.as_str(),
                    s.world,
                    personality(s.config.humor),
                    local_options(cheats_now)
                ),
                s.config.humor,
            )
        };
        let _ = humor;
        let game = CliTurn {
            agent: self,
            hooks,
            signal,
            cheats_now,
            tools,
            state: RefCell::new(CliTurnState::default()),
            queue: tokio::sync::Mutex::new(()),
        };
        let run = crate::cli::driver::CliRun {
            system,
            prompt: if session.is_some() {
                input.to_string()
            } else {
                with_summary.clone()
            },
            fresh_prompt: Some(with_summary),
            conversation: self.key.clone(),
            session,
            effort: None,
            signal,
            game: &game,
        };
        match cli.run(run).await {
            Ok(outcome) => {
                if let Some(id) = &outcome.session {
                    self.st.borrow_mut().cli_sessions.insert(kind, id.clone());
                }
                if outcome.texts.is_empty() {
                    self.save().map_err(AgentError::Other)
                } else {
                    self.append(json!({"role": "assistant", "content": [{"type": "text", "text": outcome.texts.join("\n\n")}]}))
                        .map_err(AgentError::Other)
                }
            }
            Err(error) => {
                // The session it started before failing is still the conversation's.
                if let Some(lost) = &error.session {
                    self.st.borrow_mut().cli_sessions.insert(kind, lost.clone());
                    let _ = self.save();
                }
                Err(AgentError::Cli(error))
            }
        }
    }

    async fn run_tool(
        &self,
        block: &Value,
        cut: Option<&Value>,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Value {
        let id = &block["id"];
        let name = block["name"].as_str().unwrap_or("");
        let error = |content: String| json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": content});
        if signal.aborted() {
            return error("Stopped by your owner before this ran.".into());
        }
        if cut == Some(id) {
            return error("Your tool call was cut off; try again with less text.".into());
        }
        if self.catalog.cheat_names.contains(name) && !self.cheats() {
            return error(format!("Unknown tool {name}"));
        }
        let input = block.get("input").cloned().unwrap_or(Value::Null);
        if let Some(invalid) = self.catalog.validate(name, &input) {
            return error(format!("Invalid input: {invalid}"));
        }
        match hooks.tool(name, &input).await {
            Ok(ToolResult::Ok(result)) => {
                let r = if result.is_null() { json!({}) } else { result };
                json!({"type": "tool_result", "tool_use_id": id, "content": wire::stringify(&r)})
            }
            Ok(ToolResult::Err(e)) => error(e),
            Err(caught) => error(format!("The game didn't respond: {caught}")),
        }
    }

    /// The model sent plain requests (no Anthropic extensions), when the owner chose one instead of Claude.
    pub fn local(&self) -> Option<LocalModel> {
        let s = self.st.borrow();
        match s.config.provider.as_deref() {
            Some("local") => s.config.local.clone(),
            Some("openai") => s.config.openai.clone(),
            _ => None,
        }
    }

    pub fn provider(&self) -> Option<String> {
        self.st.borrow().config.provider.clone()
    }

    pub fn config(&self) -> AgentConfig {
        self.st.borrow().config.clone()
    }

    /// Sets what the map allows (the runner, from every poll).
    pub fn set_map_cheats(&self, allowed: bool) {
        self.map_cheats.set(allowed);
    }

    /// The cheat tools are offered only when the app's settings and the map's setting both allow them.
    pub fn cheats(&self) -> bool {
        self.cheats_setting() && self.map_cheats.get()
    }

    /// The active profile's own setting (off unless the owner turned cheats on for it in setup).
    pub fn cheats_setting(&self) -> bool {
        let own = self.st.borrow().config.cheats;
        own.or_else(|| self.local().and_then(|l| l.cheats))
            .unwrap_or(false)
    }

    /// Every response costs the owner money: Claude, or an OpenAI-compatible API with a key.
    pub fn paid(&self) -> bool {
        let s = self.st.borrow();
        match s.config.provider.as_deref() {
            Some("openai") => s
                .config
                .openai
                .as_ref()
                .and_then(|o| o.api_key.as_ref())
                .is_some_and(|k| !k.is_empty()),
            p => p != Some("local") && s.cli.is_none(),
        }
    }

    /// A coding CLI plays the engineer.
    pub fn uses_cli(&self) -> bool {
        self.st.borrow().cli.is_some()
    }

    /// Automatic turns are limited per owner message: paid models and coding CLIs.
    pub fn metered(&self) -> bool {
        self.paid() || self.uses_cli()
    }

    /// Each coding CLI's session for this conversation (kept so its context carries from turn to turn).
    pub fn cli_session(&self, kind: &str) -> Option<String> {
        self.st.borrow().cli_sessions.get(kind).cloned()
    }

    pub fn set_cli_session(&self, kind: &str, session: &str) -> Result<(), String> {
        self.st
            .borrow_mut()
            .cli_sessions
            .insert(kind.into(), session.into());
        self.save()
    }

    /// The request the next response is asked for (what the provider receives).
    pub fn request(&self) -> Value {
        if let Some(local) = self.local() {
            return self.local_request(&local);
        }
        let (config, world) = {
            let s = self.st.borrow();
            (s.config.clone(), s.world.clone())
        };
        let model = model_info(&config.model);
        let mut betas = vec!["compact-2026-01-12", "thinking-binding-controls-2026-08-01"];
        if model.updates {
            betas.push("thinking-display-updates-2026-08-18");
        }
        if model.fallback {
            betas.push("server-side-fallback-2026-07-01");
        }
        let mut thinking = Map::new();
        thinking.insert("type".into(), json!("adaptive"));
        if model.updates {
            thinking.insert("display".into(), json!("updates"));
        }
        thinking.insert(
            "block_binding".into(),
            json!({"prefix_mismatch_behavior": "drop_block"}),
        );
        let mut request = Map::new();
        request.insert("model".into(), json!(model.id));
        request.insert("max_tokens".into(), json!(32000));
        // The tools and system prompt never change, so they're cached for an hour.
        request.insert(
            "system".into(),
            json!([{"type": "text", "text": format!("{}{world}{}{}", SYSTEM_PROMPT.as_str(), personality(config.humor), local_options(self.cheats())), "cache_control": {"type": "ephemeral", "ttl": "1h"}}]),
        );
        request.insert(
            "tools".into(),
            Value::Array(self.offered().claude_tools(self.cheats())),
        );
        request.insert(
            "messages".into(),
            Value::Array(self.with_handoff(self.history())),
        );
        request.insert("thinking".into(), Value::Object(thinking));
        request.insert("output_config".into(), json!({"effort": config.effort}));
        // The growing conversation uses the default 5-minute cache (it must come after the 1-hour one).
        request.insert("cache_control".into(), json!({"type": "ephemeral"}));
        // Every request resends the whole conversation, so summarize it well before the 150K default.
        request.insert("context_management".into(), json!({"edits": [{"type": "compact_20260112", "trigger": {"type": "input_tokens", "value": COMPACT_AT}}]}));
        if model.fallback {
            request.insert("fallbacks".into(), json!("default"));
        }
        request.insert("betas".into(), json!(betas));
        Value::Object(request)
    }

    /// A plain request: no caching, betas or compaction. Thinking is the player's choice (`local.think`).
    fn local_request(&self, local: &LocalModel) -> Value {
        let (humor, world) = {
            let s = self.st.borrow();
            (s.config.humor, s.world.clone())
        };
        let mut request = prefix_value(&local_prefix(
            local,
            humor,
            &self.offered(),
            &world,
            self.cheats(),
        ));
        let budget = (self.local_budget(local) - tokens(&self.handoff_summary())).max(MIN_ROOM / 2);
        let history = self.with_handoff(local_history(&self.history(), budget));
        request["messages"] = Value::Array(history);
        if self.no_think.get() {
            request["thinking"] = json!({"type": "disabled"});
        }
        request
    }

    /// Loads a local model on this computer's server and caches its prompt and tools; None for other backends.
    pub fn warm_up_request(&self) -> Option<Value> {
        let local = if self.provider().as_deref() == Some("local") {
            self.local()
        } else {
            None
        }?;
        let (humor, world) = {
            let s = self.st.borrow();
            (s.config.humor, s.world.clone())
        };
        let mut request = prefix_value(&local_prefix(
            &local,
            humor,
            &self.offered(),
            &world,
            self.cheats(),
        ));
        request["max_tokens"] = json!(1);
        request["messages"] = json!([{"role": "user", "content": "hi"}]);
        Some(request)
    }

    pub async fn warm_up(&self) -> Option<Result<(), ApiError>> {
        let request = self.warm_up_request()?;
        let api = self.st.borrow().api.clone();
        Some(api.create(&request, &Signal::new()).await.map(|_| ()))
    }

    /// The tokens a local model has for the conversation, never under MIN_ROOM.
    fn local_budget(&self, local: &LocalModel) -> i64 {
        self.local_room_with(local, &self.world_text())
            .max(MIN_ROOM)
    }

    /// The estimated room for the conversation, which can be tiny or negative with a small context and thinking on.
    pub fn local_room(&self) -> i64 {
        match self.local() {
            Some(l) => self.local_room_with(&l, &self.world_text()),
            None => i64::MAX,
        }
    }

    pub fn local_room_with(&self, local: &LocalModel, world: &str) -> i64 {
        let humor = self.st.borrow().config.humor;
        let p = local_prefix(local, humor, &self.offered(), world, self.cheats());
        local.context.unwrap_or(LOCAL_CONTEXT)
            - p.max_tokens
            - tokens(&p.system)
            - tokens(&wire::stringify(&Value::Array(p.tools)))
    }

    fn append(&self, message: Value) -> Result<(), String> {
        {
            let mut s = self.st.borrow_mut();
            let assistant = message["role"] == "assistant";
            s.messages.push(message);
            if assistant {
                s.format = Some(format_of(s.config.provider.as_deref()));
            }
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let s = self.st.borrow();
        let mut saved = Map::new();
        if let Some(f) = s.format {
            saved.insert("format".into(), json!(f.as_str()));
        }
        saved.insert(
            "fingerprint".into(),
            json!(prompt_fingerprint(
                s.config.humor,
                &self.offered_for(&s),
                &s.world
            )),
        );
        saved.insert("messages".into(), Value::Array(s.messages.clone()));
        if !s.handoff.is_empty() {
            saved.insert(
                "handoff".into(),
                Value::Array(s.handoff.iter().map(HandoffEntry::to_value).collect()),
            );
        }
        saved.insert(
            "spoken".into(),
            Value::Array(s.spoken.iter().map(Spoken::to_value).collect()),
        );
        if !s.done.is_empty() {
            saved.insert(
                "done".into(),
                Value::Array(s.done.iter().map(Spoken::to_value).collect()),
            );
        }
        if s.spoken_from != 0 {
            saved.insert("spokenFrom".into(), json!(s.spoken_from));
        }
        if !s.cli_sessions.is_empty() {
            saved.insert(
                "cliSessions".into(),
                Value::Object(
                    s.cli_sessions
                        .iter()
                        .map(|(k, v)| (k.clone(), json!(v)))
                        .collect(),
                ),
            );
        }
        let text = wire::stringify(&Value::Object(saved));
        drop(s);
        crate::fsx::write_atomic(&self.file, text.as_bytes(), crate::fsx::Mode::Private)
    }

    fn offered_for(&self, s: &State) -> Catalog {
        if s.config.provider.as_deref() == Some("local") {
            self.catalog
                .hiding(&hidden_tools_now(s.facts.as_ref(), &s.unavailable_now))
        } else {
            self.catalog.clone()
        }
    }

    /// A turn cut short (stop, crash) can leave tool calls without results, which the API rejects. Answer them by
    /// appending, never by editing earlier messages.
    pub fn repair(&self) -> Result<bool, String> {
        let pending: Vec<Value> = {
            let s = self.st.borrow();
            let Some(last) = s.messages.last().filter(|m| m["role"] == "assistant") else {
                return Ok(false);
            };
            let Some(content) = last["content"].as_array() else {
                return Ok(false);
            };
            content
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| b["id"].clone())
                .collect()
        };
        if pending.is_empty() {
            return Ok(false);
        }
        let results: Vec<Value> = pending.iter().map(|id| json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "Interrupted."})).collect();
        self.append(json!({"role": "user", "content": results}))?;
        Ok(true)
    }

    /// The conversation's name for the coding CLIs' private homes (its saved file's name).
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn file(&self) -> &std::path::Path {
        &self.file
    }
}

/// `JSON.stringify(input)` of a tool call's input; a missing one prints as `undefined`.
fn stringify_input(v: &Value) -> String {
    if v.is_null() {
        "undefined".into()
    } else {
        wire::stringify(v)
    }
}

#[derive(Default)]
struct CliTurnState {
    failed: HashMap<String, String>,
    failure_counts: HashMap<String, usize>,
    succeeded: HashMap<String, usize>,
    job_started: bool,
    after_job: usize,
}

/// What a CLI's turn sees of the game: the offered tools, each call checked like a model's (cheats, one job, valid input,
/// no repeats of what worked or failed), run one at a time.
struct CliTurn<'a> {
    agent: &'a Agent,
    hooks: &'a dyn Hooks,
    signal: &'a Signal,
    cheats_now: bool,
    tools: Vec<Value>,
    state: RefCell<CliTurnState>,
    queue: tokio::sync::Mutex<()>,
}

impl CliTurn<'_> {
    async fn checked(
        &self,
        name: &str,
        args: &Value,
    ) -> Result<crate::cli::mcp::McpResult, String> {
        use crate::cli::mcp::McpResult;
        let error = |t: String| Ok(McpResult::error(t));
        if self.signal.aborted() {
            return error("Stopped by your owner before this ran.".into());
        }
        let catalog = &self.agent.catalog;
        if catalog.cheat_names.contains(name) && !self.cheats_now {
            return error(format!("Unknown tool {name}"));
        }
        let is_job = catalog.job_names.contains(name);
        {
            let mut st = self.state.borrow_mut();
            if st.job_started && is_job {
                return error("Not started: you already started a job in this turn, and only one runs at a time. Start this one after its job_done.".into());
            }
            if st.job_started {
                let over = st.after_job >= 2;
                st.after_job += 1;
                if over {
                    return error("Your turn is over: a job is running. Tell your owner what you started, in a sentence, and stop.".into());
                }
            }
        }
        if let Some(invalid) = catalog.validate(name, args) {
            return error(format!("Invalid input: {invalid}"));
        }
        let key = format!("{name} {}", stringify_input(args));
        {
            let st = self.state.borrow();
            if !is_job && st.succeeded.get(&key).copied().unwrap_or(0) >= MAX_SAME_CALLS {
                return error(format!(
                    "You already called {name} with these arguments {MAX_SAME_CALLS} times this turn, and nothing has changed since: its result is above. Act on it (start a job, queue work) or reply to your owner."
                ));
            }
            if let Some(before) = st.failed.get(&key) {
                return error(format!(
                    "You already tried exactly this and it failed: {before} Don't repeat it: try something different, or tell your owner what's blocking you."
                ));
            }
        }
        let mut text = match self.hooks.tool(name, args).await {
            Ok(ToolResult::Ok(result)) => {
                wire::stringify(&if result.is_null() { json!({}) } else { result })
            }
            Ok(ToolResult::Err(e)) => {
                let mut st = self.state.borrow_mut();
                st.failed.insert(key, e.clone());
                let more = failure_guard(&mut st.failure_counts, name, &e).unwrap_or_default();
                return error(format!("{e}{more}"));
            }
            Err(caught) => return Err(caught),
        };
        {
            let mut st = self.state.borrow_mut();
            if name == "stop" {
                st.failed.clear();
            }
            *st.succeeded.entry(key).or_insert(0) += 1;
            if is_job {
                st.job_started = true;
                text.push_str("\n[Job started: it runs in the game and you'll be woken with job_done or job_failed. Tell your owner what you started in one short sentence and stop.]");
            }
        }
        // Messages that arrived meanwhile ride along with the result, the owner's latest as the current request.
        let news = self.hooks.take_messages();
        {
            let mut s = self.agent.st.borrow_mut();
            let at = s.messages.len();
            for said in &news {
                s.spoken.push(Spoken {
                    at,
                    text: said.clone(),
                });
            }
        }
        let ordered = by_priority(&news);
        for (i, said) in ordered.iter().enumerate() {
            let label = if i == ordered.len() - 1 {
                "[New message: the current request]"
            } else {
                "[New message]"
            };
            text.push_str(&format!("\n{label} {said}"));
        }
        Ok(McpResult::ok(text))
    }
}

#[async_trait(?Send)]
impl crate::cli::mcp::Tools for CliTurn<'_> {
    fn tools(&self) -> Vec<Value> {
        self.tools.clone()
    }
    async fn call(&self, name: &str, args: &Value) -> Result<crate::cli::mcp::McpResult, String> {
        // Calls are run one at a time (a model may send several at once; only one job may start).
        let _turn = self.queue.lock().await;
        self.checked(name, args).await
    }
}

#[async_trait(?Send)]
impl crate::cli::driver::CliGame for CliTurn<'_> {
    async fn say(&self, text: &str, progress: bool) {
        self.hooks.say(text, progress).await;
    }
    fn started(&self, seconds: f64) {
        self.hooks.timing(seconds, 0);
    }
}

#[cfg(test)]
mod defend_guard_tests {
    use super::*;

    #[test]
    fn defend_requests_are_recognised() {
        assert!(asks_to_defend(
            "the base at (27.5,0.5) is about to be attacked by biters, defend it"
        ));
        assert!(asks_to_defend("Fortify the north gate"));
        assert!(!asks_to_defend("mine 20 iron plates"));
    }

    #[test]
    fn turrets_and_walls_by_hand_are_defence_by_hand() {
        assert!(defence_by_hand(
            "place",
            &json!({"item": "gun-turret", "x": 1, "y": 2})
        ));
        assert!(defence_by_hand("place", &json!({"item": "stone-wall"})));
        assert!(!defence_by_hand("place", &json!({"item": "wooden-chest"})));
        assert!(!defence_by_hand("fortify", &json!({"item": "gun-turret"})));
    }
}

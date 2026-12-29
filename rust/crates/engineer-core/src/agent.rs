//! The agent: prompts, persistent history, model requests and tool rounds. Messages stay `serde_json::Value`s in
//! Anthropic's format, so the requests and the conversation file keep the bytes earlier versions wrote. Lengths use
//! UTF-16 units (`wire::len`), as those files do.
use crate::api::{ApiError, MessagesApi, Signal};
pub use crate::backend::Format;
pub use crate::cli::driver::CliHandle;
use crate::compaction::{self, Compaction};
pub use crate::compaction::{local_history, recent_turns};
pub use crate::config::AgentConfig;
use crate::config::*;
use crate::failure::FailureKind;
use crate::handoff::{
    CALLS_HEADER, HANDOFF_ENTRIES, STOP_KIND, STOP_NOTE, TOOL_DID, TOOL_FAILED, Why, after_stop,
    calls_made, record_entry, summary_text, thin,
};
pub use crate::handoff::{
    Detail, HandoffEntry, Spoken, completion, handoff_entries, handoff_entries_with, handoff_text,
};
use crate::inference::small_model;
use crate::prompt::*;
use crate::rewound::Rewound;
use crate::room;
use crate::tips::Tip;
use crate::tools::{Catalog, started_job};
pub(crate) use crate::tools::{NO_ANSWER, no_answer};
pub use crate::tools::{ToolOutcome, ToolResult};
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

mod words;
use words::*;
pub use words::{
    CUT_NUDGE, GIVE_NUDGE, HAND_OVER_NUDGE, INSERT_NUDGE, NUDGE, REQUEST_NUDGE, SILENT_NUDGE,
    YOURS_NUDGE, asks_owner, give_count_nudge, is_greeting, lets_job_finish,
};
pub(crate) use words::{guests_words, starts_goal};
mod blocks;
pub use blocks::{
    accepts, blocks_of, error_class, failure_guard, limit_tool_calls, text_tool_call, tokens,
    without_reasoning, without_repeats,
};
use blocks::{call_ids, own_ids, says_nothing};
pub(crate) use blocks::{is_user, message_tokens, text_of};
mod history;
mod request;
pub use crate::room::local_output_tokens;
use request::*;
mod answer;
mod cli_turn;
mod guards;
use guards::*;
pub(crate) use guards::{
    CHEATS_NOT_THE_OWNERS, CHEATS_WITH_A_GUEST, GREETING_ONLY, NOT_ASKED_TO_SAVE, calls_in,
    is_refusal,
};
mod run;
pub use answer::ANSWER_NUDGE;
use answer::End;
use cli_turn::*;

/// Compiles a regex written with JavaScript's ASCII `\b`, `\w`, `\d`.
pub(crate) fn jsre(pattern: &str, ignore_case: bool) -> Regex {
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
pub(crate) use rx;

#[async_trait(?Send)]
pub trait Hooks {
    /// A reply for the owner (final), or a short progress note.
    async fn say(&self, text: &str, progress: bool);
    /// Err: the call itself failed (not a tool failure, which is `ToolResult::Err`).
    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome;
    /// Messages that arrived while the turn was running, labelled with who said them.
    fn take_messages(&self) -> Vec<String>;
    /// Messages taken that couldn't be put in the conversation: still to be answered.
    fn give_back(&self, _messages: Vec<String>) {}
    /// Estimated dollars spent on each response.
    fn cost(&self, _dollars: f64) {}
    /// How long each response took, and how many tokens it wrote.
    fn timing(&self, _seconds: f64, _output_tokens: u64) {}
    /// A line for the app's log (never the game's chat).
    fn log(&self, _line: &str) {}
    /// A turn ended with no answer, after waiting for the model this long.
    fn waited(&self, _seconds: f64) {}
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

impl AgentError {
    pub fn kind(&self) -> FailureKind {
        match self {
            AgentError::Api(e) => e.kind(),
            AgentError::Cli(e) => e.kind,
            AgentError::Other(_) => FailureKind::Other,
        }
    }

    /// How long the provider asks to be left alone.
    pub fn wait(&self) -> Option<Duration> {
        match self {
            AgentError::Api(ApiError::Failed(f)) => f.wait,
            _ => None,
        }
    }
}

pub fn format_of(provider: Option<&str>) -> Format {
    match ProviderKind::of(provider) {
        ProviderKind::Local | ProviderKind::Openai | ProviderKind::Cli => Format::Plain,
        ProviderKind::Anthropic => Format::Claude,
    }
}

/// What the runner knows a turn's input holds, from the game's own data.
#[derive(Clone, Debug, Default)]
pub struct TurnRecord {
    pub spoken: Vec<String>,
    pub done: Vec<String>,
    /// The failed job of this input is still under way in the game: the same call may be sent again.
    pub again: bool,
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
pub const REPLY_EXCERPT: usize = 600;
const HANDOFF_CHARS: i64 = 6000;
const LOCAL_HANDOFF_CHARS: i64 = 4500;
const MIN_HANDOFF_CHARS: i64 = 600;

/// A coding CLI's session for this conversation, and how many of the messages it has heard. What it hasn't is said at the
/// start of its next turn (`Agent::unheard`).
#[derive(Clone)]
struct CliSession {
    id: String,
    heard: usize,
}

/// What `Agent::snapshot` keeps.
#[derive(Clone)]
pub struct AgentSnapshot {
    api: Rc<dyn MessagesApi>,
    config: AgentConfig,
    cli: Option<Rc<dyn CliHandle>>,
    cli_sessions: IndexMap<String, CliSession>,
    format: Option<Format>,
    world: String,
    handoff: Vec<HandoffEntry>,
    spoken: Vec<Spoken>,
    done: Vec<Spoken>,
    spoken_from: usize,
    compaction: Compaction,
    rewound: Rewound,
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
    /// What of a long conversation a local model is sent (compaction.rs); the messages themselves stay whole.
    compaction: Compaction,
    /// The turns that didn't happen because an older save of the game was loaded after them (rewound.rs).
    rewound: Rewound,
    asked: Asked,
    /// A guest's words the model has read or will read and no turn has got to its end since: whichever turn runs next may carry them
    /// out, so it has the guest's rights. Kept with the conversation; a Stop doesn't take the words out of it.
    guest_open: bool,
    /// The owner stopped the engineer and no input has said so yet.
    stopped: bool,
    jobs: JobMemory,
    /// Goals the model added that nothing has reported on since, by id, with when.
    fresh_goals: HashMap<String, Instant>,
    cli_sessions: IndexMap<String, CliSession>,
    world: String,
    facts: Option<WorldFacts>,
    /// The poll's tools with nothing to do now, applied between turns (runner).
    unavailable_now: Vec<String>,
}

/// What the players' requests leave open across turns. A Stop or a cleared chat replaces it whole.
#[derive(Default)]
struct Asked {
    /// Items are to be handed over, and no give has run yet.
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
    /// The owner's latest message asks to cancel or stop.
    owner_cancels: bool,
    /// The owner's latest message asks to take everything (what `take` with all=true is for).
    owner_takes_all: bool,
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
    /// This turn's failed job may succeed later (the game's own word, TurnRecord::again).
    again: bool,
}

impl JobMemory {
    fn fail(&mut self, key: String, reason: &str) {
        self.failed.retain(|(k, _)| *k != key);
        // Something still in progress (a furnace making its first plate, a plant growing): the same call later can
        // succeed, so it isn't a loop. (Live Qwen: "I'm stuck" on a brick the furnace was still smelting.)
        if self.again {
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

pub struct Agent {
    st: RefCell<State>,
    file: PathBuf,
    key: String,
    pub catalog: Catalog,
    /// Said when the saved conversation couldn't be read: where it was kept.
    pub lost: Option<String>,
    /// The app stopped in the middle of a turn last time (tool calls were left unanswered).
    pub interrupted: bool,
    /// Whether the engineer had a job running at the last poll (set by the runner).
    pub job_running: Cell<bool>,
    /// Whether the mod had anything under way for it at the last whole round, its own build order included (set by the runner).
    pub working: Cell<bool>,
    /// Set for the one request sent after a local model's reasoning was cut off twice on an open owner request: thinking off.
    no_think: Cell<bool>,
    /// Why the model's saved effort isn't sent: the line last noted, and whether it is still to be logged.
    effort_line: RefCell<(Option<String>, bool)>,
    /// The level the API refused: not sent again while it is the one chosen.
    effort_refused: RefCell<Option<String>>,
    map_cheats: Cell<bool>,
    /// The log line of the last time the conversation was shortened, until the turn loop takes it.
    shortened: RefCell<Option<String>>,
    /// How many times more tokens this model counted than estimated, as far as its refusals tell (1: none).
    dense: Cell<f64>,
    /// A turn is running, and the owner stopped it: it says so at its end.
    running: Cell<bool>,
    stop_due: Cell<bool>,
}

mod turns;

pub use turns::TurnStart;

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

/// The part of the system prompt every backend shares; what follows it differs between them.
fn prompt_head(world: &str, humor: Option<i64>) -> String {
    format!("{}{world}{}", SYSTEM_PROMPT.as_str(), personality(humor))
}

/// The system prompt of an API or CLI backend (a CLI adds its notes).
fn system_prompt(world: &str, humor: Option<i64>, cheats: bool) -> String {
    format!("{}{}", prompt_head(world, humor), local_options(cheats))
}

/// Identifies the system prompt (with the chosen personality) and tools. Thinking blocks are bound to the exact prompt
/// and tools they were made with.
pub fn prompt_fingerprint(humor: Option<i64>, catalog: &Catalog, world: &str) -> String {
    let head = prompt_head(world, humor);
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
        let key = crate::paths::file_safe(session);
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
                compaction: Compaction::default(),
                rewound: Rewound::default(),
                asked: Asked::default(),
                guest_open: false,
                stopped: false,
                jobs: JobMemory::default(),
                fresh_goals: HashMap::new(),
                cli_sessions: IndexMap::new(),
                world: String::new(),
                facts: world.clone(),
                unavailable_now: Vec::new(),
            }),
            file,
            key,
            catalog,
            lost: None,
            interrupted: false,
            job_running: Cell::new(false),
            working: Cell::new(false),
            no_think: Cell::new(false),
            effort_line: Default::default(),
            effort_refused: Default::default(),
            map_cheats: Cell::new(false),
            shortened: RefCell::new(None),
            dense: Cell::new(1.0),
            running: Cell::new(false),
            stop_due: Cell::new(false),
        };
        let notes = agent.fit_notes(world.as_ref());
        agent.st.borrow_mut().world = notes;
        let (saved, lost) = crate::fsx::read_or_set_aside(&agent.file, |t| {
            let saved = wire::parse(t).ok()?;
            (saved.is_array() || saved["messages"].is_array()).then_some(saved)
        })?;
        agent.lost = lost;
        if let Some(saved) = saved {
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

    fn facts(&self) -> Option<WorldFacts> {
        self.st.borrow().facts.clone()
    }

    /// The catalog as offered to the model here: without the tools this world has no use for.
    /// Only a small local model gets the filtered offer; Claude, the coding CLIs and OpenAI-compatible models always get it whole, so
    /// their prompt prefix never moves with the planet or a corpse.
    fn offered(&self) -> Catalog {
        self.offered_for(&self.st.borrow())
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
        let Some(local) = self.plain_model() else {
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

    /// Whether the conversation holds a guest's words that no turn has finished with (`guest_open`).
    pub fn guest_unanswered(&self) -> bool {
        self.st.borrow().guest_open
    }

    /// A turn got to its end by itself: what was asked before it is dealt with.
    pub fn answered(&self) {
        if std::mem::take(&mut self.st.borrow_mut().guest_open) {
            let _ = self.save();
        }
    }

    /// Whether the conversation ends with something the model hasn't answered: an input, or the results of its calls.
    pub fn unfinished(&self) -> bool {
        self.st.borrow().messages.last().is_some_and(is_user)
    }

    /// What people said in the turn the conversation ends with: its input and what came while it ran.
    pub fn turn_words(&self) -> Vec<String> {
        let s = self.st.borrow();
        let Some(start) = s.messages.iter().rposition(compaction::starts_turn) else {
            return vec![];
        };
        let said = s.spoken.iter().filter(|x| x.at >= start);
        said.map(|x| x.text.clone()).collect()
    }

    /// The turn the conversation ends in the middle of (`unfinished`): nothing is appended again.
    pub fn begin_resume(&self) -> Result<TurnStart, String> {
        if !self.unfinished() {
            return Err("There's no unanswered input to resume.".into());
        }
        // (Past its first calls its input has been read: nothing in it is asked for anew.)
        let input = self.unanswered().unwrap_or_default();
        let started = self
            .st
            .borrow()
            .messages
            .iter()
            .rposition(compaction::starts_turn);
        Ok(TurnStart {
            shown: input.clone(),
            input,
            turn_start: started.unwrap_or(0),
        })
    }

    fn push_tool_error(results: &mut Vec<Value>, id: &Value, content: String) {
        results.push(
            json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": content}),
        );
    }

    /// The model that takes plain requests (no Anthropic extensions), its own context and no known price: any but Claude and the
    /// coding CLIs, wherever it runs. What it can be trusted with is `small_model`.
    pub fn plain_model(&self) -> Option<LocalModel> {
        let s = self.st.borrow();
        match ProviderKind::of(s.config.provider.as_deref()).server()? {
            Backend::Local => s.config.local.clone(),
            Backend::Openai => s.config.openai.clone(),
        }
    }

    /// A small model on the owner's own computers: it needs the rules, refusals and nudges a capable one is only held back by.
    pub fn small_model(&self) -> bool {
        small_model(&self.st.borrow().config)
    }

    pub fn provider(&self) -> Option<String> {
        self.st.borrow().config.provider.clone()
    }

    pub fn config(&self) -> AgentConfig {
        self.st.borrow().config.clone()
    }

    /// The owner's humor and effort as saved now. Only call between turns (a request's prompt stays one through a turn).
    pub fn take_manner(&self, manner: &Manner) {
        self.st.borrow_mut().config.manner = manner.clone();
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
        own.or_else(|| self.plain_model().and_then(|l| l.cheats))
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
        let s = self.st.borrow();
        s.cli_sessions.get(kind).map(|c| c.id.clone())
    }

    fn offered_for(&self, s: &State) -> Catalog {
        if small_model(&s.config) {
            self.catalog
                .hiding(&hidden_tools_now(s.facts.as_ref(), &s.unavailable_now))
        } else {
            self.catalog.clone()
        }
    }

    /// The conversation's name for the coding CLIs' private homes (its saved file's name).
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn file(&self) -> &std::path::Path {
        &self.file
    }
}

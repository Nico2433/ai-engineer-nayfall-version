//! Connects one paired game to the agent: polls for messages and events, runs turns.
//! Single-threaded: the turn is a local task sharing the runner through `Rc`, so a tick can run while a turn waits on a
//! tool. Run it inside a `tokio::task::LocalSet`.
use crate::agent::*;
use crate::api::{ApiError, MessagesApi, Signal};
use crate::config::redact_url;
use crate::game::{Game, Poll, PollItem, PollOptions};
use crate::prompt::{WorldFacts, by_priority, world_facts, world_key};
use crate::tips::{TIP_MAX, TIPS_MAX, fit_tips};
use crate::tools::started_job;
use crate::wire;
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::task::Context;
use tokio::sync::Notify;

/// A backend ready to use: its client and the agent's settings for it.
#[derive(Clone)]
pub struct Backend {
    pub name: String,
    pub label: String,
    pub family: Format,
    pub api: Rc<dyn MessagesApi>,
    pub settings: AgentConfig,
    pub cli: Option<Rc<dyn CliHandle>>,
    /// Something the owner should be told when this backend is activated.
    pub notice: Option<String>,
    /// The key the profile was prepared with (for the commit).
    pub key: Option<String>,
}

impl std::fmt::Debug for Backend {
    // Never prints the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Backend({} {:?})", self.name, self.family)
    }
}

/// A model the owner can switch to: public names, labels and grouping only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalogEntry {
    pub name: String,
    pub label: String,
    pub provider: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub model_label: Option<String>,
}

/// How the runner switches models: `prepare` reads the key and builds the backend without changing anything, `commit`
/// saves it as the active one, `switched` runs once the agent uses it. Either of the first two failing leaves the old
/// model in place.
#[async_trait(?Send)]
pub trait ProfileSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String>;
    async fn commit(&self, backend: &Backend) -> Result<(), String>;
    fn switched(&self, _backend: &Backend, _agent: &Rc<Agent>) {}
    /// Where config.json is, for the context warning.
    fn settings_path(&self) -> Option<String> {
        None
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        None
    }
    fn active(&self) -> Option<String> {
        None
    }
    /// The current name of the one profile an older name (from a dropdown made before an update) stood for, if exactly one.
    fn alias(&self, _old: &str) -> Option<String> {
        None
    }
    /// The first look at the machine is done: a name the catalog lacks before it may just not be found yet.
    fn detection_ready(&self) -> bool {
        true
    }
    /// The settings saved in config.json (Save in Model & keys) are taken now: the active profile and the profiles that
    /// changed. None: nothing changed.
    fn reload(&self) -> Option<crate::catalog::SavedChange> {
        None
    }
}

/// At most this many models are published per provider, and this many in all.
pub const MODELS_PER_PROVIDER: usize = 25;
pub const MODELS_TOTAL: usize = 150;

/// The catalog as published: bounded per provider and in all, always keeping the entries named in `keep`, in the order
/// given; a provider with models left out says so in its label ("Codex (+12 more)").
pub fn bound_catalog(list: &[CatalogEntry], keep: &[Option<String>]) -> Vec<CatalogEntry> {
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for (i, e) in list.iter().enumerate() {
        let key = e.provider.clone().unwrap_or_default();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    let cap = MODELS_PER_PROVIDER.min(1.max(MODELS_TOTAL / 1.max(groups.len())));
    let keep_names: Vec<&String> = keep.iter().flatten().collect();
    let mut shown: Vec<bool> = vec![false; list.len()];
    let mut hidden: HashMap<String, usize> = HashMap::new();
    for (key, entries) in &groups {
        let mut room = cap as i64;
        let must: Vec<usize> = entries
            .iter()
            .copied()
            .filter(|i| keep_names.contains(&&list[*i].name))
            .collect();
        for i in &must {
            shown[*i] = true;
        }
        room -= must.len() as i64;
        for i in entries {
            if room > 0 && !shown[*i] {
                shown[*i] = true;
                room -= 1;
            }
        }
        hidden.insert(key.clone(), entries.iter().filter(|i| !shown[**i]).count());
    }
    list.iter()
        .enumerate()
        .filter(|(i, _)| shown[*i])
        .map(|(_, e)| {
            let more = hidden
                .get(&e.provider.clone().unwrap_or_default())
                .copied()
                .unwrap_or(0);
            match (&e.provider_label, more) {
                (Some(l), m) if m > 0 => CatalogEntry {
                    provider_label: Some(format!("{} (+{m} more)", wire::slice(l, 0, Some(40)))),
                    ..e.clone()
                },
                _ => e.clone(),
            }
        })
        .collect()
}

/// Turns the AI may take on its own (reacting to finished jobs) per owner message.
pub const AUTO_TURNS: i64 = 12;
/// After a restart, messages and events newer than this (5 game minutes) are still handled; older ones are skipped.
pub const RESUME_TICKS: i64 = 5 * 60 * 60;
/// The most of the engineer's memory put in one turn's input (the mod already keeps it shorter).
pub const MEMORY_CHARS: usize = 1200;

/// The `[Memory]` part of a turn's input: what the mod remembers for this engineer, cut at a line past `MEMORY_CHARS`.
pub fn memory_block(memory: &str) -> String {
    let mut text = String::new();
    for line in memory.lines() {
        if text.chars().count() + line.chars().count() + 1 > MEMORY_CHARS {
            text.push_str("\n(more: memory action list)");
            break;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
    }
    format!("[Memory] (saved in the game; the latest one is the current one)\n{text}")
}

/// Keep-busy: once the mod's build order is done, game ticks with nothing running before the AI is woken (3 s).
pub const IDLE_NUDGE_TICKS: i64 = 3 * 60;
/// The wait doubles each time a wake-up starts nothing, up to this (2 game minutes).
pub const IDLE_NUDGE_MAX_TICKS: i64 = 2 * 60 * 60;
/// Hours of play between the AI being told how long its owner has been playing.
pub const PLAY_HOURS: u64 = 2;

const BUSY_ON: &str = "Autopilot is on. Between requests the game runs the engineer; observe reports its current work. Don't start work on your own; just handle your owner's requests.";
const IDLE: &str = "idle: autopilot mode is on, but the game's own build order, research and goals (engineer.goals) have nothing left they can do, and nothing is running. Never redo what they built (observe shows it). Call plan now and start what its next says, instead of waiting. If you asked your owner something, answer it yourself and act on it.";
const BUSY_OFF: &str =
    "Autopilot mode is now OFF: finish your current task, then stop and wait for your owner.";
const REQUESTS_ONLY: &str = "Autopilot mode is off: do what was asked (start it now with a tool), then stop. Only a greeting, thanks or chat gets just a short reply and no work.";

/// A turn's player messages, put after everything else in its input, other players' before the owner's: with anything
/// before them, the last is marked as the current request.
pub fn current_request(messages: &[String], others: bool) -> Vec<String> {
    let ordered = by_priority(messages);
    if !others {
        return ordered;
    }
    let n = ordered.len();
    ordered
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            if i == n - 1 {
                format!("[Current request: act on this]\n{m}")
            } else {
                m
            }
        })
        .collect()
}

fn dollars(n: f64) -> String {
    if n < 10.0 {
        format!("${}", to_fixed(n, 2))
    } else {
        format!("${}", to_fixed(n, 1))
    }
}

/// `Number.prototype.toFixed` (round half away from zero on the decimal expansion, like JS for these magnitudes).
fn to_fixed(n: f64, digits: usize) -> String {
    format!("{n:.digits$}")
}

/// What the app tells the mod about its models: the bounded catalog (always with the active and the pending ones), the
/// active name when it is in the catalog and the pending switch.
pub fn models_payload(
    catalog: &[CatalogEntry],
    active: &str,
    pending: Option<&str>,
) -> Map<String, Value> {
    models_payload_with(catalog, active, pending, &[])
}

/// `models_payload`, also keeping in the bounded catalog every name in `extra` (each engineer's model and the one it is switching
/// to, the requests waiting): the game must be able to show and acknowledge them whatever the bounds cut.
pub fn models_payload_with(
    catalog: &[CatalogEntry],
    active: &str,
    pending: Option<&str>,
    extra: &[String],
) -> Map<String, Value> {
    let mut keep = vec![Some(active.to_string()), pending.map(String::from)];
    keep.extend(extra.iter().map(|n| Some(n.clone())));
    let bounded = bound_catalog(catalog, &keep);
    let mut payload = Map::new();
    payload.insert(
        "catalog".into(),
        Value::Array(
            bounded
                .iter()
                .map(|p| {
                    let mut e = Map::new();
                    e.insert("name".into(), json!(p.name));
                    e.insert("label".into(), json!(wire::slice(&p.label, 0, Some(120))));
                    if let Some(provider) = &p.provider {
                        e.insert("provider".into(), json!(provider));
                        e.insert(
                            "provider_label".into(),
                            json!(wire::slice(
                                p.provider_label.as_deref().unwrap_or(provider),
                                0,
                                Some(60)
                            )),
                        );
                        e.insert(
                            "model".into(),
                            json!(wire::slice(
                                p.model.as_deref().unwrap_or(&p.name),
                                0,
                                Some(80)
                            )),
                        );
                        e.insert(
                            "model_label".into(),
                            json!(wire::slice(
                                p.model_label.as_deref().unwrap_or(&p.label),
                                0,
                                Some(80)
                            )),
                        );
                    }
                    Value::Object(e)
                })
                .collect(),
        ),
    );
    if catalog.iter().any(|p| p.name == active) {
        payload.insert("active".into(), json!(active));
    }
    if let Some(p) = pending.filter(|p| !p.is_empty()) {
        payload.insert("pending".into(), json!(p));
    }
    payload
}

pub trait StateStore {
    fn load(&self) -> Option<Value>;
    fn save(&self, state: &Value) -> Result<(), String>;
}

pub struct FileStore(pub std::path::PathBuf);

impl StateStore for FileStore {
    fn load(&self) -> Option<Value> {
        let state = wire::parse(&std::fs::read_to_string(&self.0).ok()?).ok()?;
        (state["after"].is_number() && state["autoTurns"].is_number()).then_some(state)
    }
    fn save(&self, state: &Value) -> Result<(), String> {
        crate::fsx::write_atomic(
            &self.0,
            wire::stringify(state).as_bytes(),
            crate::fsx::Mode::Private,
        )
    }
}

fn describe_event(item: &PollItem) -> String {
    let data = if item.data.is_null() {
        json!({})
    } else {
        item.data.clone()
    };
    let d = |k: &str| wire::display(data.get(k));
    let truthy = |k: &str| {
        data.get(k).is_some_and(|v| {
            !v.is_null() && v != &json!(false) && v != &json!("") && v != &json!(0)
        })
    };
    let or = |k: &str, default: Value| match data.get(k) {
        Some(v) if !v.is_null() => v.clone(),
        _ => default,
    };
    match item.kind.as_str() {
        "job_done" => format!(
            "job_done: {} -> {}",
            d("job"),
            wire::stringify(&or("result", json!({})))
        ),
        "job_failed" => format!("job_failed: {} -> {}", d("job"), d("reason")),
        "crafting_done" => format!(
            "crafting_done: inventory now {}{}",
            wire::stringify(&or("inventory", json!([]))),
            match data.get("unlocked").and_then(Value::as_array) {
                Some(a) => format!(
                    ". Research unlocked: {}",
                    a.iter()
                        .map(|e| wire::display(Some(e)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => String::new(),
            }
        ),
        "engineer_died" => format!(
            "engineer_died at {}{}. {}",
            wire::stringify_opt(data.get("position")),
            if truthy("cause") {
                format!(" (killed by {})", d("cause"))
            } else {
                String::new()
            },
            match data.get("note") {
                Some(v) if !v.is_null() => wire::display(Some(v)),
                _ => String::new(),
            }
        ),
        "reminder" => format!(
            "reminder: Reminder fired; this timer is no longer pending. Use the current observation and act on the note.{}",
            if truthy("note") {
                format!(" Note: {}", d("note"))
            } else {
                String::new()
            }
        ),
        "engineer_respawned" => format!(
            "engineer_respawned at {} with an empty inventory",
            wire::stringify_opt(data.get("position"))
        ),
        "research_finished" => format!(
            "research_finished: {}. A step closer to getting off this planet: mention it in a few words next time you speak. Say only that it's researched (its recipes are unlocked); nothing is built or running because of it.",
            d("name")
        ),
        "owner_died" => format!(
            "owner_died: your owner was killed{}. They respawn at the start, their items in their corpse. Say something kind and steadying in a sentence.",
            if truthy("cause") {
                format!(" by {}", d("cause"))
            } else {
                String::new()
            }
        ),
        "goal_done" => format!(
            "goal_done: {} ({}): {}. Tell your owner in a sentence.",
            d("goal"),
            d("item"),
            d("result")
        ),
        "goal_blocked" => format!(
            "goal_blocked: {} ({}): {}. Tell your owner what's blocking it in a sentence.",
            d("goal"),
            d("item"),
            d("result")
        ),
        "base_attacked" => format!(
            "base_attacked at {}: {} attacker(s) near, {} was hit. You have {} turret(s) ({} loaded), {}. {}",
            wire::stringify_opt(data.get("position")),
            d("attackers"),
            d("what"),
            d("turrets"),
            d("turrets_loaded"),
            if truthy("armed") {
                "you are armed"
            } else {
                "you are unarmed"
            },
            match data.get("note") {
                Some(v) if !v.is_null() => wire::display(Some(v)),
                _ => String::new(),
            }
        ),
        "engineer_attacked" => format!(
            "engineer_attacked: {} hit you at {} (health {}/{}, {} hostile near, you are {}). {}",
            d("attacker"),
            wire::stringify_opt(data.get("position")),
            d("health"),
            d("max_health"),
            d("attackers"),
            if truthy("armed") { "armed" } else { "unarmed" },
            match data.get("note") {
                Some(v) if !v.is_null() => wire::display(Some(v)),
                _ => String::new(),
            }
        ),
        "defense_ammo_short" => format!(
            "defense_ammo_short: {} turret(s) are low on ammo and I can't get more: {}. Tell your owner in a sentence what to bring.",
            d("turrets_low"),
            d("reason")
        ),
        "keep_busy_needs_owner" => {
            if truthy("told_owner") {
                format!(
                    "keep_busy_needs_owner: autopilot already asked your owner in the chat window: {}. Don't repeat the request; autopilot carries on by itself once it's here. Answer only if they ask, and don't start other work.",
                    d("reason")
                )
            } else {
                format!(
                    "keep_busy_needs_owner: autopilot can't go further on this planet without your owner: {}. Tell your owner in a sentence what to bring; autopilot carries on by itself once it's here. Don't start other work.",
                    d("reason")
                )
            }
        }
        "keep_busy_done" => format!(
            "keep_busy_done: autopilot has nothing left it can do on this planet by itself: {}. Tell your owner in a sentence. Don't start other work unless they ask.",
            d("reason")
        ),
        kind => format!("{kind}: {}", wire::stringify(&data)),
    }
}

/// Events that never start a turn: they're news for the next one.
const RIDE_ALONG: [&str; 6] = [
    "research_finished",
    "corpse_recovered",
    "corpse_unsafe",
    "corpse_failed",
    "task_started",
    "task_done",
];

/// What to tell the owner when a request fails. `server`: the address of a model that isn't Claude.
pub fn friendly(error: &AgentError, server: Option<&str>) -> String {
    // A coding CLI's failure text (its stderr, its error messages) stays in the app's log: the game's chat, which other
    // players read, gets a fixed message.
    if let AgentError::Cli(e) = error {
        return e
            .chat
            .clone()
            .unwrap_or_else(|| crate::cli::driver::CHAT_FAILURE.into());
    }
    let AgentError::Api(e) = error else {
        return format!("Something went wrong: {error}");
    };
    match e {
        ApiError::Authentication(_) => match server {
            Some(s) => format!("The model server at {s} rejected my API key. Restart the AI Engineer app with --setup and enter the right one."),
            None => "My Anthropic API key was rejected. Restart the AI Engineer app with --setup and enter a new one.".into(),
        },
        ApiError::PermissionDenied(_) => "My API key isn't allowed to use this model.".into(),
        ApiError::RateLimit(_) => "I'm being rate limited by my model's API. Try again in a minute.".into(),
        ApiError::Connection(_) => match server {
            Some(s) => format!("I can't reach my AI model at {s}. Check that its server (llama-server, Ollama...) is running there."),
            None => "I can't reach my AI model. Check this computer's internet connection.".into(),
        },
        ApiError::NotFound(_) => match server {
            Some(s) => format!("My model wasn't found at {s}. Check the model's name (and, with Ollama, that it's downloaded)."),
            None => "My AI model wasn't found. Restart the app with --setup and pick another.".into(),
        },
        ApiError::Status(s, _) => format!("My model's API answered with an error ({s}). Try again shortly."),
        ApiError::Other(m) => format!("Something went wrong: {m}"),
    }
}

/// Starts a future now and, if it can't finish without waiting, lets it carry on in the background (a `void promise`).
fn fire<F: Future<Output = Result<(), String>> + 'static>(fut: F) {
    let mut fut = Box::pin(fut);
    let mut cx = Context::from_waker(std::task::Waker::noop());
    if fut.as_mut().poll(&mut cx).is_pending() {
        tokio::task::spawn_local(async move {
            let _ = fut.await;
        });
    }
}

/// A one-shot "this turn is over" signal many callers can wait on.
#[derive(Default)]
struct Latch {
    done: Cell<bool>,
    notify: Notify,
}

impl Latch {
    async fn wait(&self) {
        loop {
            let n = self.notify.notified();
            if self.done.get() {
                return;
            }
            n.await;
        }
    }
    fn finish(&self) {
        self.done.set(true);
        self.notify.notify_waiters();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct QueuedEvent {
    text: String,
    /// Whether the event starts a turn on its own (others wait for the next turn).
    wake: bool,
    routine: bool,
    /// A finished job or goal, by name.
    done: Option<String>,
}

impl QueuedEvent {
    fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("text".into(), json!(self.text));
        m.insert("wake".into(), json!(self.wake));
        m.insert("routine".into(), json!(self.routine));
        if let Some(d) = &self.done {
            m.insert("done".into(), json!(d));
        }
        Value::Object(m)
    }
    fn from_value(v: &Value) -> Option<QueuedEvent> {
        Some(QueuedEvent {
            text: v["text"].as_str()?.into(),
            wake: v["wake"] == true,
            routine: v["routine"] == true,
            done: v["done"].as_str().map(String::from),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Awaiting {
    at: usize,
    hash: String,
    tick: i64,
    resumed: bool,
}

impl Awaiting {
    fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("at".into(), json!(self.at));
        m.insert("hash".into(), json!(self.hash));
        m.insert("tick".into(), json!(self.tick));
        if self.resumed {
            m.insert("resumed".into(), json!(true));
        }
        Value::Object(m)
    }
}

struct InFlight {
    messages: Vec<String>,
    events: Vec<QueuedEvent>,
}

struct Inner {
    after: i64,
    started: bool,
    messages: Vec<String>,
    events: Vec<QueuedEvent>,
    in_flight: Option<InFlight>,
    last_tick: i64,
    awaiting: Option<Awaiting>,
    resume_pending: bool,
    /// An older save was loaded while a turn ran: a coding CLI's session it leaves behind is dropped when it has ended.
    cli_stale: bool,
    spent: f64,
    owner_asked_last: bool,
    /// What the mod remembers for this engineer, from the last poll.
    memory: Option<String>,
    keep_busy: bool,
    busy_notice: Option<String>,
    name: Option<String>,
    name_notice: bool,
    surface: Option<String>,
    world_rev: Option<i64>,
    world_status: Option<String>,
    world_told: Option<String>,
    pending_world: Option<WorldFacts>,
    reset_pending: bool,
    /// The chat's clear generation the mod last reported (durable: a clear whose event was lost still shows).
    clear_gen: Option<i64>,
    pending_profile: Option<String>,
    pending_pairing: Option<i64>,
    published_models: String,
    taken_request: Option<i64>,
    models_error: String,
    closed: bool,
    auto_turns: i64,
    turn: Option<Rc<Latch>>,
    abort: Option<Signal>,
    last_status: Option<String>,
    /// Lines noted for the chat window and not sent yet.
    notes: Vec<String>,
    paused_notice: bool,
    idle_since: Option<i64>,
    idle_nudges: u32,
    saved_state: String,
    next_play_hours: u64,
    build_seen: Option<i64>,
}

pub type Log = Rc<dyn Fn(&str)>;

#[derive(Default)]
pub struct RunnerOptions {
    pub log: Option<Log>,
    /// Told the engineer's status as it changes ("Thinking...", what it is doing): the desktop window's "doing now".
    pub on_status: Option<Log>,
    pub store: Option<Box<dyn StateStore>>,
    pub profiles: Option<Rc<dyn ProfileSwitcher>>,
    /// The app's models are the supervisor's to publish and take requests for (one catalog for every engineer): this runner
    /// neither publishes them nor acts on a model request of its own poll.
    pub app_models: bool,
}

pub struct Runner {
    game: Rc<dyn Game>,
    agent: Rc<Agent>,
    log: Log,
    on_status: Option<Log>,
    store: Option<Box<dyn StateStore>>,
    profiles: Option<Rc<dyn ProfileSwitcher>>,
    app_models: bool,
    /// While held no new turn starts (the supervisor is switching the app's model: every engineer drains first).
    held: Cell<bool>,
    inner: RefCell<Inner>,
    play_start: std::time::Instant,
}

/// What the turn's hooks track: whether the owner got anything, greetings-only, whether a job or reminder is under way.
struct TurnState {
    owner_spoke: Cell<bool>,
    greeted_only: Cell<bool>,
    continuing: Cell<bool>,
    turn_cost: Cell<f64>,
    turn_seconds: Cell<f64>,
}

struct RunnerHooks {
    runner: Rc<Runner>,
    turn: Rc<TurnState>,
}

#[async_trait(?Send)]
impl Hooks for RunnerHooks {
    async fn say(&self, text: &str, progress: bool) {
        let quiet = progress || (!self.turn.owner_spoke.get() && self.turn.continuing.get());
        (self.runner.log)(&format!(
            "{} {text}",
            if quiet { "  ..." } else { "engineer:" }
        ));
        self.runner.flush_notes();
        let _ = self.runner.game.say(text, quiet).await;
    }

    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome {
        let r = &self.runner;
        r.note(&format!(
            "  tool {name} {}",
            wire::stringify_opt(Some(input))
        ));
        let catalog = &r.agent.catalog;
        if self.turn.greeted_only.get()
            && (catalog.is_job(name, input)
                || name == "craft"
                || catalog.cheat_names.contains(name))
        {
            return Ok(ToolResult::Err("Not started: that was only a greeting or thanks, not a request. Just reply briefly.".into()));
        }
        if catalog.cheat_names.contains(name) && !r.inner.borrow().owner_asked_last {
            return Ok(ToolResult::Err("Cheats only work on your owner's requests, and the latest request is from another player. Do it the normal way.".into()));
        }
        // What the engineer remembers is set on a person's word: anyone who may talk to it (the game checks who is asking and tells the owner when
        // it isn't them). An order or a forget needs somebody's message in this very turn, so the model never makes one up or drops one by itself;
        // a note of its own is the exception.
        if name == "memory" {
            let action = input["action"].as_str().unwrap_or("list");
            if matches!(action, "order" | "forget") && !self.turn.owner_spoke.get() {
                return Ok(ToolResult::Err("Not saved: an order or a forget has to be asked for in somebody's message this turn, not made on your own. A fact you learned goes in action note.".into()));
            }
        }
        let result = r.game.tool(name, input).await?;
        if matches!(&result, ToolResult::Ok(r) if started_job(r) || name == "remind_me") {
            self.turn.continuing.set(true);
        }
        Ok(result)
    }

    fn take_messages(&self) -> Vec<String> {
        // (A turn that is being ended takes nothing: what was said stays queued for the next one.)
        if self
            .runner
            .inner
            .borrow()
            .abort
            .as_ref()
            .is_some_and(|a| a.aborted())
        {
            return vec![];
        }
        let taken: Vec<String> = std::mem::take(&mut self.runner.inner.borrow_mut().messages);
        if !taken.is_empty() {
            self.turn.owner_spoke.set(true);
        }
        if !taken.iter().all(|m| is_greeting(m)) {
            self.turn.greeted_only.set(false);
        }
        taken
    }

    fn log(&self, line: &str) {
        (self.runner.log)(line);
    }

    // (`awaiting` stays: nothing came, so a turn the lost connection cut is still resumed once, as after any other failure.)
    fn waited(&self, seconds: f64) {
        self.turn
            .turn_seconds
            .set(self.turn.turn_seconds.get() + seconds);
        self.runner
            .note(&format!("  no answer after {}s", to_fixed(seconds, 1)));
    }

    fn cost(&self, amount: f64) {
        self.turn.turn_cost.set(self.turn.turn_cost.get() + amount);
        self.runner.inner.borrow_mut().spent += amount;
    }

    fn timing(&self, seconds: f64, tokens: u64) {
        // The first response is in: nothing to resume any more.
        self.runner.inner.borrow_mut().awaiting = None;
        self.turn
            .turn_seconds
            .set(self.turn.turn_seconds.get() + seconds);
        self.runner.note(&if tokens > 0 {
            format!(
                "  reply took {}s ({tokens} tokens, {}/s)",
                to_fixed(seconds, 1),
                to_fixed(tokens as f64 / seconds.max(0.1), 1)
            )
        } else {
            format!("  first words after {}s", to_fixed(seconds, 1))
        });
    }
}

impl Runner {
    pub fn new(game: Rc<dyn Game>, agent: Rc<Agent>, options: RunnerOptions) -> Rc<Runner> {
        Rc::new(Runner {
            game,
            agent,
            log: options.log.unwrap_or_else(|| Rc::new(|_| {})),
            on_status: options.on_status,
            store: options.store,
            profiles: options.profiles,
            app_models: options.app_models,
            held: Cell::new(false),
            play_start: std::time::Instant::now(),
            inner: RefCell::new(Inner {
                after: 0,
                started: false,
                messages: vec![],
                events: vec![],
                in_flight: None,
                last_tick: 0,
                awaiting: None,
                resume_pending: false,
                cli_stale: false,
                spent: 0.0,
                owner_asked_last: false,
                memory: None,
                keep_busy: false,
                busy_notice: None,
                name: None,
                name_notice: false,
                surface: None,
                world_rev: None,
                world_status: None,
                world_told: None,
                pending_world: None,
                reset_pending: false,
                clear_gen: None,
                pending_profile: None,
                pending_pairing: None,
                published_models: String::new(),
                taken_request: None,
                models_error: String::new(),
                closed: false,
                auto_turns: 0,
                turn: None,
                abort: None,
                last_status: None,
                notes: vec![],
                paused_notice: false,
                idle_since: None,
                idle_nudges: 0,
                saved_state: String::new(),
                next_play_hours: PLAY_HOURS,
                build_seen: None,
            }),
        })
    }

    /// Switch to another model (profile name) at the next turn boundary: after the running turn and its finalizer have
    /// ended, before the next turn starts. A later request replaces this one.
    pub fn request_profile(&self, name: &str, pairing: Option<i64>) {
        let mut i = self.inner.borrow_mut();
        i.pending_profile = Some(name.trim().to_string());
        i.pending_pairing = pairing;
    }

    /// The model asked for and not switched to yet.
    pub fn pending_model(&self) -> Option<String> {
        self.inner.borrow().pending_profile.clone()
    }

    /// The pending switch with the pairing an in-game choice was made under, for the next runner.
    pub fn pending_request(&self) -> Option<(String, Option<i64>)> {
        let i = self.inner.borrow();
        i.pending_profile.clone().map(|n| (n, i.pending_pairing))
    }

    /// A line for the app's log and, with the next round's others, the chat window (one `log` call, not one a line).
    fn note(&self, line: &str) {
        (self.log)(line);
        self.inner.borrow_mut().notes.push(line.replace('\n', " "));
    }

    /// Sends the lines noted since the last time, in order: at every tick, before anything is said, when a turn or a model
    /// switch ends and at shutdown.
    fn flush_notes(&self) {
        let lines = std::mem::take(&mut self.inner.borrow_mut().notes);
        if !lines.is_empty() {
            let (game, text) = (self.game.clone(), lines.join("\n"));
            fire(async move { game.log(&text).await });
        }
    }

    /// The chat was cleared: the running turn is dropped with everything queued or in flight, and the conversation starts again at
    /// the next turn boundary.
    fn apply_reset(&self) {
        if let Some(a) = self.inner.borrow().abort.clone() {
            a.abort();
        }
        let mut i = self.inner.borrow_mut();
        i.messages.clear();
        i.events.clear();
        i.in_flight = None;
        i.awaiting = None;
        i.resume_pending = false;
        i.auto_turns = 0;
        i.reset_pending = true;
    }

    /// While held no new turn starts (a running one goes on to its end).
    pub fn hold(&self, on: bool) {
        self.held.set(on);
    }

    /// The game tick of the last poll.
    pub fn last_tick(&self) -> i64 {
        self.inner.borrow().last_tick
    }

    /// The first half of an app-wide model switch: the agent takes the backend (its history written or handed over), keeping what
    /// is needed to put it back. Only between turns (the supervisor holds and drains first).
    pub fn begin_switch(
        &self,
        backend: &Backend,
    ) -> Result<(crate::agent::AgentSnapshot, SwitchOutcome), String> {
        if self.inner.borrow().turn.is_some() {
            return Err("a turn is running".into());
        }
        let before = self.agent.snapshot();
        let outcome = self.agent.switch_backend(
            backend.api.clone(),
            backend.settings.clone(),
            backend.cli.clone(),
        )?;
        Ok((before, outcome))
    }

    /// Puts the engineer back as it was before `begin_switch` (another engineer's switch or the commit failed).
    pub fn rollback_switch(&self, before: crate::agent::AgentSnapshot) -> Result<(), String> {
        self.agent.restore(before, true)
    }

    /// The second half, once the profile is committed: what the owner is told and what the new backend needs.
    pub fn finish_switch(&self, backend: &Backend, outcome: SwitchOutcome) {
        self.note(&format!(
            "model: now {}{}",
            backend.label,
            if outcome == SwitchOutcome::Summarized {
                " (the earlier conversation was handed over as a summary)"
            } else {
                ""
            }
        ));
        if let Some(profiles) = self.profiles.clone() {
            if let Some(warning) = room_warning(
                &self.agent,
                &profiles
                    .settings_path()
                    .unwrap_or_else(|| "config.json".into()),
            ) {
                self.note(&warning);
            }
            if let Some(notice) = &backend.notice {
                (self.log)(&format!("warning: {notice}"));
            }
            profiles.switched(backend, &self.agent);
        }
        self.flush_notes();
        self.inner.borrow_mut().last_status = None;
    }

    pub fn busy(&self) -> bool {
        self.inner.borrow().turn.is_some()
    }

    /// Whether the running turn's request waits for the model server (another engineer's request holds its slot).
    pub fn waiting(&self) -> bool {
        self.inner
            .borrow()
            .abort
            .as_ref()
            .is_some_and(|a| a.waiting())
    }

    /// Wait for the running turn (tests, shutdown).
    pub async fn idle(&self) {
        loop {
            let turn = self.inner.borrow().turn.clone();
            match turn {
                Some(t) => t.wait().await,
                None => return,
            }
            tokio::task::yield_now().await;
        }
    }

    /// Stops this runner for good (the connection dropped, before the next session opens): aborts the running turn and
    /// waits for it and its finalizer, then applies a clear the mod already reported. A pending model switch stays in
    /// `pending_model` for the next runner.
    pub async fn shutdown(&self) -> Result<(), String> {
        self.inner.borrow_mut().closed = true;
        if let Some(a) = self.inner.borrow().abort.clone() {
            a.abort();
        }
        self.idle().await;
        self.flush_notes();
        // The first poll never answered: nothing was loaded, so nothing is saved over what's there.
        if !self.inner.borrow().started {
            return Ok(());
        }
        let reset = std::mem::take(&mut self.inner.borrow_mut().reset_pending);
        if reset {
            self.agent.reset()?;
            (self.log)("chat cleared: new conversation");
            self.inner.borrow_mut().world_told = None;
        }
        self.save_state()
    }

    pub async fn tick(self: &Rc<Self>) -> Result<(), String> {
        self.flush_notes();
        if self.inner.borrow().closed {
            return Ok(());
        }
        let saved = if self.inner.borrow().started {
            None
        } else {
            self.store.as_ref().and_then(|s| s.load())
        };
        if let Some(s) = &saved {
            self.inner.borrow_mut().after = s["after"].as_i64().unwrap_or(0);
        }
        let (after, build_seen, thinking) = {
            let i = self.inner.borrow();
            (i.after, i.build_seen.unwrap_or(0), i.turn.is_some())
        };
        let ask = |turn: Option<i64>| PollOptions {
            cheats: self.agent.cheats_setting(),
            thinking,
            build_after: build_seen,
            turn,
        };
        let sent = self.agent.turn_stamp();
        let mut poll = self.game.poll(after, ask(sent)).await?;
        if !poll.paired {
            return Err("This game isn't paired with the app anymore".into());
        }
        // The save says which turn of this conversation it is at (rewound.rs): an older one loaded is found out here, at once. The
        // turn running is of a line that didn't happen: it ends, and the save is told the corrected stamp before anything else.
        if let Some(line) = self.agent.turn_answered(sent, poll.turn) {
            self.note(&line);
            self.older_save_found();
            let corrected = self.agent.turn_stamp();
            poll = self.game.poll(after, ask(corrected)).await?;
            if !poll.paired {
                return Err("This game isn't paired with the app anymore".into());
            }
            self.agent.turn_answered(corrected, poll.turn);
        }
        // The tools with nothing to do for this engineer now: taken between turns (a turn keeps the offer it started with).
        if !thinking {
            self.agent.set_unavailable(poll.unavailable_tools.clone());
        }
        // A model chosen in game under another pairing (the app was paired again, maybe by another player) is dropped.
        {
            let mut i = self.inner.borrow_mut();
            if let (Some(p), Some(pp)) = (i.pending_profile.clone(), i.pending_pairing)
                && poll.pairing != Some(pp)
            {
                (self.log)(&format!(
                    "model: dropped {p}, chosen in game before the app was paired again"
                ));
                i.pending_profile = None;
                i.pending_pairing = None;
            }
            i.last_tick = poll.tick.unwrap_or(i.last_tick);
            i.memory = poll.memory.clone();
        }
        // Cheat tools are offered only while the map allows them too (admins change it in game).
        self.agent.set_map_cheats(poll.cheats_allowed);
        // Whether a job was running at this poll (a reply that says it will let it finish isn't nudged to act).
        self.agent.job_running.set(poll.busy);
        // The mod's build order works without AI turns: show what it does in the terminal too.
        {
            let seen = self.inner.borrow().build_seen;
            for (n, text) in &poll.build_log {
                if seen.is_some_and(|s| *n > s) {
                    (self.log)(&format!("build order: {text}"));
                }
            }
            let mut i = self.inner.borrow_mut();
            match poll.build_log.last() {
                Some((n, _)) => i.build_seen = Some(i.build_seen.unwrap_or(0).max(*n)),
                None => {
                    i.build_seen.get_or_insert(0);
                }
            }
        }
        let mut items = poll.items.clone();
        if !self.inner.borrow().started {
            self.inner.borrow_mut().started = true;
            // A save loaded from before the saved point reuses event ids: start fresh then.
            if saved
                .as_ref()
                .is_none_or(|s| s["after"].as_i64().unwrap_or(0) > poll.seq.unwrap_or(0))
            {
                // First run for this save: don't replay anything from before the app started.
                self.inner.borrow_mut().after = poll.seq.unwrap_or(0);
                self.inner.borrow_mut().clear_gen = poll.clear_generation;
                self.save_state()?;
                return Ok(());
            }
            let saved = saved.unwrap();
            // Restarted: carry on from where the last run stopped, skipping anything stale.
            let saved_after = saved["after"].as_i64().unwrap_or(0);
            let recent = poll.tick.unwrap_or(0) - RESUME_TICKS;
            {
                let mut i = self.inner.borrow_mut();
                i.after = saved_after;
                i.auto_turns = saved["autoTurns"].as_i64().unwrap_or(0);
                i.spent = saved["spent"].as_f64().unwrap_or(0.0);
                i.keep_busy = saved["keepBusy"] == true;
                // (The generation the saved conversation was at: a clear made while the app was away shows in the poll.)
                i.clear_gen = saved["clearGen"].as_i64().or(poll.clear_generation);
                i.name = saved["name"].as_str().map(String::from);
                i.world_told = saved["world"].as_str().map(String::from);
                i.owner_asked_last = saved["ownerAsked"] == true;
                // Work taken past the cursor but not into the conversation before the stop, unless it's gone stale.
                if let Some(q) = saved["queued"].as_object().filter(|q| {
                    let t = q.get("tick").and_then(Value::as_i64).unwrap_or(i64::MIN);
                    t >= recent && t <= poll.tick.unwrap_or(i64::MAX)
                }) {
                    i.messages = q
                        .get("messages")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|m| m.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    i.events = q
                        .get("events")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(QueuedEvent::from_value).collect())
                        .unwrap_or_default();
                    if let Some(last) = i.messages.last() {
                        i.owner_asked_last = last.starts_with("[Your owner says]");
                        i.auto_turns = AUTO_TURNS;
                    }
                }
            }
            // (Fresh from both sides: not older than the resume window and not from a future the game has since rewound.)
            let now = poll.tick.unwrap_or(i64::MAX);
            items.retain(|item| item.id > saved_after && item.tick >= recent && item.tick <= now);
            // A turn cut off before its first response is resumed once, only if the conversation still ends with exactly
            // that input and it isn't stale. Already resumed once: dropped.
            if let Some(marker) = saved["awaiting"].as_object() {
                let input = self.agent.unanswered();
                let resumed = marker.get("resumed") == Some(&json!(true));
                let at = marker.get("at").and_then(Value::as_u64).unwrap_or(u64::MAX) as usize;
                let hash = marker.get("hash").and_then(Value::as_str).unwrap_or("");
                let mtick = marker
                    .get("tick")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MIN);
                if let Some(input) = input
                    && !resumed
                    && mtick >= recent
                    && mtick <= poll.tick.unwrap_or(i64::MAX)
                    && self.agent.history_len() - 1 == at
                    && wire::digest16(&[&input]) == hash
                {
                    let mut i = self.inner.borrow_mut();
                    i.awaiting = Some(Awaiting {
                        at,
                        hash: hash.to_string(),
                        tick: mtick,
                        resumed: false,
                    });
                    i.resume_pending = true;
                }
            }
            let mut i = self.inner.borrow_mut();
            if self.agent.interrupted && i.auto_turns > 0 {
                i.events.push(QueuedEvent {
                    text: "app_restarted: the AI Engineer app restarted in the middle of your turn. Check where things stand and carry on.".into(),
                    wake: true,
                    routine: false,
                    done: None,
                });
            }
        }
        // The chat's clear generation is durable in the poll: a clear whose event was never seen (the stream overflowed, the app
        // was away) still drops the conversation.
        // A `reset` event in this batch is an ordered boundary (below: what came before it is dropped, what came after it stays);
        // the generation only stands in for one that was lost.
        let has_reset_event = items.iter().any(|i| i.kind == "reset");
        if let Some(g) = poll.clear_generation {
            let seen = self.inner.borrow().clear_gen;
            if seen.is_some_and(|s| g > s) && !has_reset_event {
                (self.log)("chat cleared in game while the app wasn't looking");
                self.apply_reset();
            }
            self.inner.borrow_mut().clear_gen = Some(g);
        }
        // Events were dropped after the cursor (the engineer's stream is bounded): what is queued or running was made from a stream
        // with a hole in it. It is dropped, and the engineer goes on from what the game still holds (these items, its view).
        if poll.overflow {
            (self.log)(
                "the game dropped events this engineer hadn't read: starting again from what is left",
            );
            if let Some(a) = self.inner.borrow().abort.clone() {
                a.abort();
            }
            let mut i = self.inner.borrow_mut();
            i.messages.clear();
            i.events.clear();
            i.in_flight = None;
            i.awaiting = None;
            i.resume_pending = false;
            i.world_told = None;
        }
        for item in &items {
            match item.kind.as_str() {
                "message" => {
                    // Other players' messages (when the map settings let them talk to the engineer) carry their name.
                    let from = item.data.get("from").and_then(Value::as_str);
                    let text = match item.data.get("text") {
                        None | Some(Value::Null) => String::new(),
                        Some(v) => wire::display(Some(v)),
                    };
                    let mut i = self.inner.borrow_mut();
                    i.messages.push(format!(
                        "{} {text}",
                        from.map(|f| format!("[Player {f} says]"))
                            .unwrap_or_else(|| "[Your owner says]".into())
                    ));
                    i.owner_asked_last = from.is_none();
                    i.auto_turns = AUTO_TURNS;
                }
                "stop" => self.stop(),
                // Where it stands in the batch: everything queued before it (this batch's earlier items too) goes, what follows stays.
                "reset" => {
                    (self.log)("chat cleared in game");
                    self.apply_reset();
                }
                "paired" => {}
                kind => {
                    // Crafting finishing while a job still runs can wait for that job's event; finished research and the
                    // mod's own corpse trips ride along with the next turn.
                    let wake =
                        !(kind == "crafting_done" && poll.busy) && !RIDE_ALONG.contains(&kind);
                    let mut i = self.inner.borrow_mut();
                    i.events.push(QueuedEvent {
                        text: describe_event(item),
                        wake,
                        routine: kind == "job_done" || kind == "crafting_done",
                        done: completion(
                            kind,
                            &if item.data.is_null() {
                                json!({})
                            } else {
                                item.data.clone()
                            },
                        ),
                    });
                    // Hours of keep-busy research between owner messages: only the latest few are news.
                    let research: Vec<usize> = i
                        .events
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.text.starts_with("research_finished"))
                        .map(|(n, _)| n)
                        .collect();
                    if research.len() > 3 {
                        i.events.remove(research[0]);
                    }
                }
            }
        }
        // Keep-busy mode: tell the AI when it changes, on its next turn. The mod runs the build order itself.
        {
            let mut i = self.inner.borrow_mut();
            if poll.keep_busy != i.keep_busy {
                i.keep_busy = poll.keep_busy;
                i.busy_notice = Some(if poll.keep_busy { BUSY_ON } else { BUSY_OFF }.to_string());
                if poll.keep_busy {
                    i.paused_notice = false;
                }
            }
        }
        // The world's facts, fetched again when the engineer changes surface or poll's world_rev moves. Recorded only once
        // the world op answered, so a failed fetch is tried again on the next poll.
        let (cur_surface, cur_rev) = {
            let i = self.inner.borrow();
            (i.surface.clone(), i.world_rev)
        };
        if (poll
            .surface
            .as_ref()
            .is_some_and(|s| Some(s) != cur_surface.as_ref())
            || poll.world_rev.is_some_and(|r| Some(r) != cur_rev))
            && self.fetch_world().await
        {
            let mut i = self.inner.borrow_mut();
            i.surface = poll.surface.clone().or(i.surface.take());
            i.world_rev = poll.world_rev;
        }
        // A new name (/ai name) is told on the next turn, without starting one.
        {
            let mut i = self.inner.borrow_mut();
            if let Some(n) = poll.name.as_ref().filter(|n| Some(*n) != i.name.as_ref()) {
                i.name = Some(n.clone());
                i.name_notice = true;
            }
        }
        if !self.app_models {
            self.sync_models(&poll).await;
        }
        {
            let mut i = self.inner.borrow_mut();
            for item in &poll.items {
                i.after = i.after.max(item.id); // skipped ones too
            }
            if !i.messages.is_empty() {
                i.paused_notice = false;
            }
        }
        let apply_world = {
            let i = self.inner.borrow();
            i.pending_world.is_some() && i.turn.is_none()
        };
        if apply_world {
            let w = self.inner.borrow_mut().pending_world.take().unwrap();
            self.agent.set_world(w)?;
        }
        let do_reset = {
            let i = self.inner.borrow();
            i.reset_pending && i.turn.is_none()
        };
        if do_reset {
            self.inner.borrow_mut().reset_pending = false;
            self.agent.reset()?;
            (self.log)("chat cleared: new conversation");
            // The new conversation hasn't heard about keep-busy; tell it on its first turn without starting one.
            let mut i = self.inner.borrow_mut();
            if i.keep_busy && i.busy_notice.is_none() {
                i.busy_notice = Some(BUSY_ON.into());
            }
            if i.name.is_some() {
                i.name_notice = true;
            }
            i.world_told = None;
        }
        // A new model between turns: after a clear (so nothing is handed over), before the next turn starts. No work starts
        // in the tick that switched.
        let switch = {
            let i = self.inner.borrow();
            if i.turn.is_none() && !i.reset_pending {
                i.pending_profile.clone()
            } else {
                None
            }
        };
        if let Some(name) = switch.filter(|n| !n.is_empty()) {
            self.switch_profile(&name).await;
            self.flush_notes();
            self.save_state()?;
            return Ok(());
        }
        // Keep-busy: the game keeps progressing. While the mod's build order has work, it picks the jobs. After that,
        // nothing running for a while wakes the AI to pick the next job.
        let told = matches!(
            poll.keep_busy_state.as_deref(),
            Some("needs_owner") | Some("nothing_left")
        );
        let running = poll.busy || poll.crafting || poll.autopilot || told;
        {
            let mut i = self.inner.borrow_mut();
            let pending = !i.messages.is_empty() || i.events.iter().any(|e| e.wake);
            if running || pending {
                i.idle_nudges = 0;
            }
            // A small local model woken with nothing to do improvises, so only Claude is.
            if !i.keep_busy
                || self.agent.local().is_some()
                || i.turn.is_some()
                || i.reset_pending
                || running
                || pending
                || poll.alive == Some(false)
            {
                i.idle_since = None;
            } else {
                let now = poll.tick.unwrap_or(0);
                let since = *i.idle_since.get_or_insert(now);
                // (The exponent is bounded: the count isn't, and past the cap it changes nothing.)
                let wait = IDLE_NUDGE_TICKS * 2i64.pow(i.idle_nudges.min(16));
                if now - since >= wait.min(IDLE_NUDGE_MAX_TICKS) {
                    i.events.push(QueuedEvent {
                        text: IDLE.into(),
                        wake: true,
                        routine: false,
                        done: None,
                    });
                    i.idle_nudges += 1;
                    i.idle_since = None;
                }
            }
        }
        let (waking, no_turn, reset_pending, resume_pending) = {
            let i = self.inner.borrow();
            (
                i.events.iter().any(|e| e.wake),
                i.turn.is_none(),
                i.reset_pending,
                i.resume_pending,
            )
        };
        if no_turn && !reset_pending && self.held.get() {
            // (Held for a model switch: events wait in the queue.)
        } else if no_turn && !reset_pending && resume_pending {
            self.inner.borrow_mut().resume_pending = false;
            self.start_turn(true);
        } else if no_turn && !reset_pending {
            let asked = !self.inner.borrow().messages.is_empty();
            // Automatic turns are limited per owner message to bound API costs, except in keep-busy mode, which the owner
            // chose. A model without a key is free.
            let unlimited = self.inner.borrow().keep_busy || !self.agent.metered();
            let auto = self.inner.borrow().auto_turns;
            if asked || (waking && (unlimited || auto > 0)) {
                if !asked && !unlimited {
                    self.inner.borrow_mut().auto_turns -= 1;
                }
                self.start_turn(false);
            } else {
                let say_paused = {
                    let mut i = self.inner.borrow_mut();
                    if waking && !i.paused_notice {
                        // Out of automatic turns: say so once instead of going quiet. The events wait for the next message.
                        i.paused_notice = true;
                        let n = i.events.len();
                        i.events = i.events.split_off(n.saturating_sub(20));
                        true
                    } else {
                        false
                    }
                };
                if say_paused {
                    let text = if self.agent.paid() {
                        "I've paused to keep API costs in check. Send me a message to keep going."
                    } else if self.agent.uses_cli() {
                        "I've paused to keep my use of the coding CLI's quota in check. Send me a message to keep going."
                    } else {
                        "I've stopped here. Send me a message to keep going."
                    };
                    self.game.say(text, false).await?;
                }
                self.set_status(if poll.busy { "Working..." } else { "" })
                    .await?;
            }
        }
        self.save_state()
    }

    /// Switches the agent to profile `name`: the backend is built and checked (its key read), the agent's history is
    /// switched (written first: a summary when the new backend can't take it), then the profile is saved as the active
    /// one. Any failure keeps the old model, its history and settings, and says why.
    async fn switch_profile(&self, name: &str) {
        {
            let mut i = self.inner.borrow_mut();
            i.pending_profile = None;
            i.pending_pairing = None;
        }
        let Some(profiles) = self.profiles.clone() else {
            return;
        };
        let failed = |error: &str| {
            self.note(&format!(
                "model: couldn't switch to {name}, still on the previous one: {error}"
            ))
        };
        let backend = match profiles.prepare(name).await {
            Ok(b) => b,
            Err(e) => return failed(&e),
        };
        if self.inner.borrow().pending_profile.is_some() || self.inner.borrow().closed {
            self.note(&format!(
                "model: {name} was replaced by a newer request before it was switched to"
            ));
            return;
        }
        let before = self.agent.snapshot();
        let outcome = match self.agent.switch_backend(
            backend.api.clone(),
            backend.settings.clone(),
            backend.cli.clone(),
        ) {
            Ok(o) => o,
            Err(e) => return failed(&e),
        };
        if let Err(error) = profiles.commit(&backend).await {
            if let Err(undo) = self.agent.restore(before, true) {
                self.note(&format!("model: the conversation file couldn't be put back ({undo}); the previous model goes on with it in memory"));
            }
            return failed(&error);
        }
        self.note(&format!(
            "model: now {}{}",
            backend.label,
            if outcome == SwitchOutcome::Summarized {
                " (the earlier conversation was handed over as a summary)"
            } else {
                ""
            }
        ));
        if let Some(warning) = room_warning(
            &self.agent,
            &profiles
                .settings_path()
                .unwrap_or_else(|| "config.json".into()),
        ) {
            self.note(&warning);
        }
        if let Some(notice) = &backend.notice {
            (self.log)(&format!("warning: {notice}"));
        }
        profiles.switched(&backend, &self.agent);
        // The status shows the spend only for paid models.
        self.inner.borrow_mut().last_status = None;
    }

    /// The owner's model choice in game becomes a request at the next turn boundary like the terminal's, taken once per
    /// id and acknowledged; it's never a message or event for the model. Then the models are published when they
    /// changed or the mod doesn't hold them. A failed publish is tried again on the next tick.
    async fn sync_models(&self, poll: &Poll) {
        let Some(profiles) = self.profiles.clone() else {
            return;
        };
        let (Some(catalog), Some(active)) = (profiles.catalog(), profiles.active()) else {
            return;
        };
        let mut ack: Option<i64> = None;
        if let Some((id, name)) = &poll.model_request {
            ack = Some(*id);
            if self.inner.borrow().taken_request != Some(*id) {
                self.inner.borrow_mut().taken_request = Some(*id);
                // (Bound to this pairing: a re-pair before it's applied drops it.)
                if catalog.iter().any(|p| &p.name == name) && poll.pairing.is_some() {
                    self.request_profile(name, poll.pairing);
                    (self.log)(&format!(
                        "model: {name} chosen in game{}",
                        if self.inner.borrow().turn.is_some() {
                            "; switching once the current turn ends"
                        } else {
                            ""
                        }
                    ));
                }
            }
        }
        let pending = self.inner.borrow().pending_profile.clone();
        let payload = models_payload(&catalog, &active, pending.as_deref());
        let key = wire::stringify(&Value::Object(payload.clone()));
        if key == self.inner.borrow().published_models && poll.models_known && ack.is_none() {
            return;
        }
        let mut sent = payload;
        if let Some(a) = ack {
            sent.insert("ack".into(), json!(a));
        }
        match self.game.models(&Value::Object(sent)).await {
            Ok(()) => {
                let mut i = self.inner.borrow_mut();
                i.published_models = key;
                i.models_error = String::new();
            }
            Err(error) => {
                self.inner.borrow_mut().published_models = String::new();
                // (Said once per distinct error: it's tried again every tick.)
                let message = format!("model: couldn't tell the game the models: {error}");
                if message != self.inner.borrow().models_error {
                    (self.log)(&message);
                }
                self.inner.borrow_mut().models_error = message;
            }
        }
    }

    fn state_value(&self) -> Value {
        let i = self.inner.borrow();
        let mut messages: Vec<String> = i
            .in_flight
            .as_ref()
            .map(|f| f.messages.clone())
            .unwrap_or_default();
        messages.extend(i.messages.iter().cloned());
        let mut events: Vec<QueuedEvent> = i
            .in_flight
            .as_ref()
            .map(|f| f.events.clone())
            .unwrap_or_default();
        events.extend(i.events.iter().cloned());
        let mut m = Map::new();
        m.insert("after".into(), json!(i.after));
        m.insert("autoTurns".into(), json!(i.auto_turns));
        m.insert("spent".into(), wire::num(i.spent));
        m.insert("keepBusy".into(), json!(i.keep_busy));
        if let Some(g) = i.clear_gen {
            m.insert("clearGen".into(), json!(g));
        }
        if let Some(n) = &i.name {
            m.insert("name".into(), json!(n));
        }
        if let Some(w) = &i.world_told {
            m.insert("world".into(), json!(w));
        }
        if i.owner_asked_last {
            m.insert("ownerAsked".into(), json!(true));
        }
        if let Some(a) = &i.awaiting {
            m.insert("awaiting".into(), a.to_value());
        }
        if !messages.is_empty() || !events.is_empty() {
            m.insert("queued".into(), json!({"messages": messages, "events": events.iter().map(QueuedEvent::to_value).collect::<Vec<_>>(), "tick": i.last_tick}));
        }
        Value::Object(m)
    }

    fn save_state(&self) -> Result<(), String> {
        let state = self.state_value();
        let text = wire::stringify(&state);
        if text == self.inner.borrow().saved_state {
            return Ok(());
        }
        self.inner.borrow_mut().saved_state = text;
        match &self.store {
            Some(s) => s.save(&state),
            None => Ok(()),
        }
    }

    /// What main's connect-time world op found, so the first poll doesn't ask again: the engineer's surface, the revision
    /// the op answered for, and the status (told on the first turn).
    pub fn seed_world(&self, surface: Option<String>, rev: Option<i64>, status: Option<String>) {
        let mut i = self.inner.borrow_mut();
        i.surface = surface;
        i.world_rev = rev;
        i.world_status = Some(status.unwrap_or_default());
    }

    /// The world op again; false when it failed. The system prompt's notes change only when the planet or brief does; the
    /// tips are fetched only then, and applied between turns. A new status (an empty one too) waits for the next turn.
    async fn fetch_world(&self) -> bool {
        let Ok(w) = self.game.world().await else {
            return false;
        };
        let facts = world_facts(&w.world, w.brief.clone(), None);
        let key = world_key(Some(&facts));
        let pending_key = world_key(self.inner.borrow().pending_world.as_ref());
        if key != pending_key && key != self.agent.world_key() {
            let tips = self.game.tips().await.unwrap_or_default();
            let next = WorldFacts {
                tips: Some(fit_tips(&tips, TIP_MAX, TIPS_MAX)),
                ..facts
            };
            if self.inner.borrow().turn.is_some() {
                self.inner.borrow_mut().pending_world = Some(next);
            } else {
                let _ = self.agent.set_world(next);
            }
        } else if self.inner.borrow().pending_world.is_some() && key == self.agent.world_key() {
            // Back where the prompt already is before the turn ended: nothing to apply.
            self.inner.borrow_mut().pending_world = None;
        }
        self.inner.borrow_mut().world_status = Some(w.status.unwrap_or_default());
        true
    }

    /// An older save was loaded: a running turn belongs to what didn't happen and ends (what is queued is kept: it was said now),
    /// and a coding CLI's session, which saw it, is dropped once the turn is over.
    fn older_save_found(&self) {
        let abort = self.inner.borrow().abort.clone();
        if let Some(a) = abort {
            a.abort();
            self.inner.borrow_mut().cli_stale = true;
            self.agent.stopped();
        }
    }

    fn stop(&self) {
        if let Some(a) = self.inner.borrow().abort.clone() {
            a.abort();
        }
        {
            let mut i = self.inner.borrow_mut();
            i.messages.clear();
            i.events.clear();
            i.in_flight = None;
            i.awaiting = None;
            i.resume_pending = false;
            i.auto_turns = 0;
        }
        self.agent.stopped();
        let _ = self.save_state();
        let game = self.game.clone();
        fire(async move { game.say("Stopped.", false).await });
    }

    /// `resume`: run the cut-off turn whose input ends the conversation (once), instead of a new one.
    fn start_turn(self: &Rc<Self>, resume: bool) {
        let (messages, events, busy_notice, name, world_new) = {
            let mut i = self.inner.borrow_mut();
            let messages: Vec<String> = if resume {
                vec![]
            } else {
                std::mem::take(&mut i.messages)
            };
            let events: Vec<QueuedEvent> = if resume {
                vec![]
            } else {
                std::mem::take(&mut i.events)
            };
            // Saved as queued until the turn's input is in the conversation.
            if !resume {
                i.in_flight = Some(InFlight {
                    messages: messages.clone(),
                    events: events.clone(),
                });
            }
            let busy_notice = if resume { None } else { i.busy_notice.take() };
            let name = if i.name_notice && !resume {
                i.name.clone()
            } else {
                None
            };
            if !resume {
                i.name_notice = false;
            }
            // The world's status once per change, and on a conversation's first turn. It counts as told once the turn's
            // input is in the conversation; an emptied status is only noted.
            let world_new = if !resume
                && i.world_status.is_some()
                && (i.world_status != i.world_told || self.agent.history_len() == 0)
            {
                i.world_status.clone()
            } else {
                None
            };
            i.idle_since = None;
            (messages, events, busy_notice, name, world_new)
        };
        let abort = Signal::new();
        let latch = Rc::new(Latch::default());
        {
            let mut i = self.inner.borrow_mut();
            i.abort = Some(abort.clone());
            i.turn = Some(latch.clone());
        }
        let me = self.clone();
        tokio::task::spawn_local(async move {
            let result = me
                .clone()
                .run_turn_task(
                    resume,
                    messages,
                    events,
                    busy_notice,
                    name,
                    world_new,
                    abort.clone(),
                )
                .await;
            if let Err(error) = result
                && !abort.aborted()
            {
                // A coding CLI's failure text (its stderr, its error messages) stays in the app's log: the game's log,
                // which other players can read, gets nothing of it.
                if matches!(error, AgentError::Cli(_)) {
                    (me.log)(&format!("error: {error}"));
                } else {
                    me.note(&format!("error: {error}"));
                }
                let server = me.agent.local().and_then(|l| l.url).map(|u| redact_url(&u));
                let _ = me
                    .game
                    .say(&friendly(&error, server.as_deref()), false)
                    .await;
            }
            // Finalizer
            me.inner.borrow_mut().abort = None;
            if std::mem::take(&mut me.inner.borrow_mut().cli_stale) {
                me.agent.forget_cli_sessions();
            }
            // Answered, failed or stopped: nothing to resume. Only a shutdown (a dropped connection) keeps the marker.
            let clear = {
                let i = me.inner.borrow();
                !i.closed && i.awaiting.is_some()
            };
            if clear {
                me.inner.borrow_mut().awaiting = None;
                let _ = me.save_state();
            }
            // A turn that ended before its input reached the conversation: its work goes back to the front of the queue,
            // still saved with the cursor. Only a Stop or a clear drops it (they empty in_flight themselves).
            let back = me.inner.borrow_mut().in_flight.take();
            if let Some(f) = back {
                {
                    let mut i = me.inner.borrow_mut();
                    let mut m = f.messages;
                    m.extend(std::mem::take(&mut i.messages));
                    i.messages = m;
                    let mut e = f.events;
                    e.extend(std::mem::take(&mut i.events));
                    i.events = e;
                }
                let _ = me.save_state();
            }
            me.flush_notes();
            // Still the running turn until its last status write is done: nothing else starts (or shuts down) before.
            let _ = me.set_status("").await;
            me.inner.borrow_mut().turn = None;
            latch.finish();
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_turn_task(
        self: Rc<Self>,
        resume: bool,
        messages: Vec<String>,
        events: Vec<QueuedEvent>,
        busy_notice: Option<String>,
        name: Option<String>,
        world_new: Option<String>,
        abort: Signal,
    ) -> Result<(), AgentError> {
        let other = |e: String| AgentError::Other(e);
        self.set_status("Thinking...").await.map_err(other)?;
        let world = world_new.clone().filter(|w| !w.is_empty());
        let mut parts: Vec<String> = vec![];
        if let Some(n) = &name {
            parts.push(format!(
                "[Setting] Your name is {n}: your owner chose it. Answer to it."
            ));
        }
        if let Some(w) = &world {
            parts.push(format!("[World] {w}"));
        }
        if let Some(m) = self.inner.borrow().memory.as_deref() {
            parts.push(memory_block(m));
        }
        let keep_busy = self.inner.borrow().keep_busy;
        if let Some(b) = &busy_notice {
            parts.push(format!("[Setting] {b}"));
        } else if !messages.is_empty() && !keep_busy && self.agent.local().is_some() {
            parts.push(format!("[Setting] {REQUESTS_ONLY}"));
        }
        // A companion notices when its human has been at it a long time.
        let hours = self.play_start.elapsed().as_secs() / 3600;
        if !messages.is_empty() && hours >= self.inner.borrow().next_play_hours {
            self.inner.borrow_mut().next_play_hours = hours + PLAY_HOURS;
            parts.push(format!("[Setting] Your owner has been playing for about {hours} hours. If it fits, suggest a stretch or a drink of water, once, in a few words."));
        }
        if !events.is_empty() {
            parts.push(format!(
                "[Game events]\n{}",
                events
                    .iter()
                    .map(|e| e.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }
        // A fresh look around for requests and surprises; routine progress events carry their own results.
        if (!messages.is_empty() || busy_notice.is_some() || events.iter().any(|e| !e.routine))
            && let Ok(ToolResult::Ok(seen)) =
                self.game.tool("observe", &json!({"radius": 16})).await
        {
            parts.push(format!("[What you see now]\n{}", wire::stringify(&seen)));
        }
        // The players' messages last, the latest marked as the request to act on now.
        if !messages.is_empty() {
            parts.extend(current_request(&messages, !parts.is_empty()));
        }
        if resume {
            self.note("resuming the turn the dropped connection cut off");
        } else if !messages.is_empty() {
            (self.log)(&messages.join(" / "));
        } else if let Some(b) = &busy_notice {
            (self.log)(b);
        } else {
            self.note(&format!(
                "woken by {}",
                events
                    .iter()
                    .map(|e| e
                        .text
                        .split(|c: char| c == ':' || c.is_whitespace())
                        .next()
                        .unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        // Why a job failed or a goal blocked, so a log the owner sends shows it.
        for e in &events {
            if e.text.starts_with("job_failed") || e.text.starts_with("goal_blocked") {
                self.note(&format!("  {}", wire::slice(&e.text, 0, Some(300))));
            }
        }
        let turn_started = std::time::Instant::now();
        let state = Rc::new(TurnState {
            owner_spoke: Cell::new(!messages.is_empty()),
            // A local model told only "hello" with keep-busy off isn't allowed to start work (it tends to).
            greeted_only: Cell::new(
                self.agent.local().is_some()
                    && !keep_busy
                    && busy_notice.is_none()
                    && !messages.is_empty()
                    && messages.iter().all(|m| is_greeting(m)),
            ),
            continuing: Cell::new(false),
            turn_cost: Cell::new(0.0),
            turn_seconds: Cell::new(0.0),
        });
        let hooks = RunnerHooks {
            runner: self.clone(),
            turn: state.clone(),
        };
        let before = self.agent.history_len();
        let input = parts.join("\n\n");
        if resume {
            // Spent before the call: a resumed turn is never resumed again, whatever happens to it.
            {
                let mut i = self.inner.borrow_mut();
                if let Some(a) = i.awaiting.as_mut() {
                    a.resumed = true;
                }
            }
            self.save_state().map_err(other)?;
        }
        let begun = if resume {
            self.agent.begin_resume()
        } else {
            self.agent.begin(
                &input,
                TurnRecord {
                    spoken: messages.clone(),
                    done: events.iter().filter_map(|e| e.done.clone()).collect(),
                },
            )
        };
        let start = match begun {
            Ok(s) => s,
            Err(e) => {
                self.finish_turn_notes(&state, turn_started);
                return Err(AgentError::Other(e));
            }
        };
        // `begin` appends the input before anything is awaited: from here the conversation has it, waiting for its first
        // response (resumed once after a reconnect if that never comes).
        {
            let mut i = self.inner.borrow_mut();
            i.in_flight = None;
            if !resume {
                i.awaiting = Some(Awaiting {
                    at: before,
                    // (What the conversation holds, the paragraph about an older save included: after a restart it is
                    // `unanswered()` that is compared with this.)
                    hash: wire::digest16(&[start.appended()]),
                    tick: i.last_tick,
                    resumed: false,
                });
            }
            if let Some(w) = &world_new
                && self.agent.history_len() > before
            {
                i.world_told = Some(w.clone());
            }
        }
        if let Err(e) = self.save_state() {
            // The turn has started: never leave it running unwatched. Stop it and wait for it before reporting.
            self.note(&format!("error: {e}"));
            abort.abort();
            let _ = self.agent.run_turn(start, &hooks, &abort).await;
            return Err(AgentError::Other(e));
        }
        let result = self.agent.run_turn(start, &hooks, &abort).await;
        self.finish_turn_notes(&state, turn_started);
        let _ = self.save_state();
        result
    }

    fn finish_turn_notes(&self, state: &TurnState, started: std::time::Instant) {
        self.note(&format!(
            "  turn took {}s, {}s of it waiting for the model",
            to_fixed(started.elapsed().as_secs_f64(), 1),
            to_fixed(state.turn_seconds.get(), 1)
        ));
        if state.turn_cost.get() > 0.0 {
            let spent = self.inner.borrow().spent;
            self.note(&format!(
                "  cost about {} ({} so far on this save)",
                dollars(state.turn_cost.get()),
                dollars(spent)
            ));
        }
    }

    /// The chat window's status, with the estimated spend for this save (local models are free: no spend shown).
    async fn set_status(&self, base: &str) -> Result<(), String> {
        let spent = self.inner.borrow().spent;
        let text = if self.agent.local().is_some() || self.agent.uses_cli() {
            base.to_string()
        } else if !base.is_empty() {
            format!("{base} · {}", dollars(spent))
        } else {
            format!("{} spent", dollars(spent))
        };
        if self.inner.borrow().last_status.as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        self.inner.borrow_mut().last_status = Some(text.clone());
        if let Some(f) = &self.on_status {
            f(base);
        }
        self.game.status(&text).await
    }
}

/// What to tell the owner when a local model's context leaves too little room for the conversation, or None.
pub fn room_warning(agent: &Agent, settings: &str) -> Option<String> {
    let think = agent.local()?.think == Some(true);
    let (room, context) = agent.small_room()?;
    Some(crate::room::warning(room, context, think, settings))
}

//! Connects one paired game to the agent: polls for messages and events, runs turns.
//! Single-threaded: the turn is a local task sharing the runner through `Rc`, so a tick can run while a turn waits on a
//! tool. Run it inside a `tokio::task::LocalSet`.
use crate::agent::*;
use crate::api::{ApiError, MessagesApi, Signal};
use crate::config::redact_url;
use crate::game::{Game, PollItem, PollOptions};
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

mod models;
pub use models::{
    Backend, CatalogEntry, MODELS_PER_PROVIDER, MODELS_TOTAL, ProfileSwitcher, bound_catalog,
    models_payload_with,
};
mod state;
use state::*;
pub use state::{FileStore, StateStore};
mod turn;
use turn::*;
pub use turn::{current_request, friendly};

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
}

pub struct Runner {
    game: Rc<dyn Game>,
    agent: Rc<Agent>,
    log: Log,
    on_status: Option<Log>,
    store: Option<Box<dyn StateStore>>,
    profiles: Option<Rc<dyn ProfileSwitcher>>,
    /// While held no new turn starts (the supervisor is switching the app's model: every engineer drains first).
    held: Cell<bool>,
    inner: RefCell<Inner>,
    play_start: std::time::Instant,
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
        {
            let mut i = self.inner.borrow_mut();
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
                "stop" => self.stop(&item.data),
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

    fn stop(&self, data: &Value) {
        // (What the mod says of who and how; its event has been empty, and the button and the word arrive alike.)
        let how = match data.as_object().filter(|d| !d.is_empty()) {
            Some(_) => wire::stringify(data),
            None => "the Stop button or \"stop\" in chat".into(),
        };
        (self.log)(&format!("stopped from the game: {how}"));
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
        let (game, log) = (self.game.clone(), self.log.clone());
        log("engineer: Stopped.");
        fire(async move {
            let sent = game.say("Stopped.", false).await;
            if let Err(e) = &sent {
                log(&format!("couldn't say \"Stopped.\" in the game: {e}"));
            }
            sent
        });
    }
}

/// What to tell the owner when a local model's context leaves too little room for the conversation, or None.
pub fn room_warning(agent: &Agent, settings: &str) -> Option<String> {
    let think = agent.local()?.think == Some(true);
    let (room, context) = agent.small_room()?;
    Some(crate::room::warning(room, context, think, settings))
}

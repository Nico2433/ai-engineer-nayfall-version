//! Connects one paired game to the agent: polls for messages and events, runs turns.
//! Single-threaded: the turn is a local task sharing the runner through `Rc`, so a tick can run while a turn waits on a
//! tool. Run it inside a `tokio::task::LocalSet`.
use crate::agent::*;
use crate::api::Signal;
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

mod models;
pub use crate::backend::Backend;
pub use models::{
    CatalogEntry, MODELS_PER_PROVIDER, MODELS_TOTAL, ProfileSwitcher, SavedChange, bound_catalog,
    models_payload_with,
};
mod state;
use state::*;
pub use state::{FileStore, StateStore};
mod pause;
mod words;
use pause::Pause;
pub use pause::{PAUSE_FIRST, PAUSE_LAST};
pub use words::friendly;
mod events;
mod status;
use events::describe_event;
use status::Busy;

mod turn;
pub use turn::current_request;
use turn::*;

mod tick;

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

/// What the player is told when a turn ended by a bug in the app (the details are in its log).
pub const CRASHED: &str = "Something broke inside my app and I lost what I was doing. Ask me again; if it keeps happening, send the app's log to its author.";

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

/// The running turn: over when this is dropped, however the turn ended.
struct TurnGuard {
    runner: Rc<Runner>,
    latch: Rc<Latch>,
    /// It reached its end: only a panic leaves it false.
    ended: bool,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        if let Ok(mut i) = self.runner.inner.try_borrow_mut() {
            i.abort = None;
            i.turn = None;
            if !self.ended {
                // (Not asked again by itself: the same words would break it again.)
                i.in_flight = None;
                i.awaiting = None;
                i.pause = None;
                i.crashed = true;
            }
        }
        self.runner.agent.turn_over();
        self.latch.finish();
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
    /// The last turn never got to its end (a panic): said at the next round.
    crashed: bool,
    /// The last turn failed: nothing starts by itself for a while (pause.rs).
    pause: Option<Pause>,
    abort: Option<Signal>,
    last_status: Option<String>,
    /// Replies the game couldn't take (out of reach for a moment), the newest few: said at the next round, by the next run too.
    unsaid: Vec<String>,
    /// Lines noted for the chat window and not sent yet.
    notes: Vec<String>,
    paused_notice: bool,
    idle_since: Option<i64>,
    idle_nudges: u32,
    saved_state: String,
    /// This engineer's own trouble as last logged ("" once a round went well): said once, not twice a second.
    trouble: String,
    next_play_hours: u64,
    build_seen: Option<i64>,
}

impl Inner {
    /// Forgets what is queued, running or waited for.
    fn drop_queued(&mut self) {
        self.messages.clear();
        self.events.clear();
        self.in_flight = None;
        self.awaiting = None;
        self.resume_pending = false;
        self.pause = None;
    }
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
                crashed: false,
                pause: None,
                unsaid: vec![],
                abort: None,
                last_status: None,
                notes: vec![],
                paused_notice: false,
                idle_since: None,
                idle_nudges: 0,
                saved_state: String::new(),
                trouble: String::new(),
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
        i.drop_queued();
        i.unsaid.clear();
        i.auto_turns = 0;
        i.reset_pending = true;
    }

    /// Says something to the players: at once, or, when the game can't take it, at a later round, in its order.
    async fn reply(&self, text: &str) {
        const KEPT: usize = 5;
        let waits = !self.inner.borrow().unsaid.is_empty();
        if waits || self.game.say(text, false).await.is_err() {
            let mut i = self.inner.borrow_mut();
            i.unsaid.push(text.into());
            let over = i.unsaid.len().saturating_sub(KEPT);
            i.unsaid.drain(..over);
        }
    }

    /// Says what waits (`reply`), as far as the game takes it.
    async fn say_waiting(&self) {
        loop {
            let Some(text) = self.inner.borrow().unsaid.first().cloned() else {
                return;
            };
            if self.game.say(&text, false).await.is_err() {
                return;
            }
            let unsaid = &mut self.inner.borrow_mut().unsaid;
            if unsaid.first() == Some(&text) {
                unsaid.remove(0);
            }
        }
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
        self.end_wait();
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

    /// No turn starts any more and the running one is told to end (`shutdown` waits for it).
    pub fn close(&self) {
        self.inner.borrow_mut().closed = true;
        if let Some(a) = self.inner.borrow().abort.clone() {
            a.abort();
        }
    }

    /// Stops this runner for good (the connection dropped, before the next session opens): aborts the running turn and
    /// waits for it and its finalizer, then applies a clear the mod already reported. A pending model switch stays in
    /// `pending_model` for the next runner.
    pub async fn shutdown(&self) -> Result<(), String> {
        self.close();
        self.idle().await;
        self.flush_notes();
        // The first poll never answered: nothing was loaded, so nothing is saved over what's there.
        if !self.inner.borrow().started {
            return Ok(());
        }
        let cleared = self.clear_if_asked();
        self.save_state().and(cleared.map(|_| ()))
    }

    /// The clear the chat asked for (between turns): still asked for when it couldn't be written. Whether one was made.
    fn clear_if_asked(&self) -> Result<bool, String> {
        if !self.inner.borrow().reset_pending {
            return Ok(false);
        }
        self.agent.reset()?;
        let mut i = self.inner.borrow_mut();
        i.reset_pending = false;
        i.world_told = None;
        (self.log)("chat cleared: new conversation");
        Ok(true)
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
        self.inner.borrow_mut().pause = None;
        if let Some(a) = abort {
            a.abort();
            self.inner.borrow_mut().cli_stale = true;
            self.agent.drop_open();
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
            i.drop_queued();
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
    let think = agent.plain_model()?.think == Some(true);
    let (room, context) = agent.small_room()?;
    Some(crate::room::warning(room, context, think, settings))
}

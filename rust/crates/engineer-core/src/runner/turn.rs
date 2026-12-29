//! A turn: what the model is told, what its hooks do and how it ends.
use super::*;
use crate::agent::{calls_in, starts_goal};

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

pub(super) fn dollars(n: f64) -> String {
    if n < 10.0 {
        format!("${}", to_fixed(n, 2))
    } else {
        format!("${}", to_fixed(n, 1))
    }
}

/// `Number.prototype.toFixed` (round half away from zero on the decimal expansion, like JS for these magnitudes).
pub(super) fn to_fixed(n: f64, digits: usize) -> String {
    format!("{n:.digits$}")
}

/// Events that never start a turn: they're news for the next one.
pub(super) const RIDE_ALONG: [&str; 6] = [
    "research_finished",
    "corpse_recovered",
    "corpse_unsafe",
    "corpse_failed",
    "task_started",
    "task_done",
];

/// Whether the text has a line of the owner's own.
fn owners_words(text: &str) -> bool {
    text.lines().any(|l| l.starts_with("[Your owner says]"))
}

/// What the turn's hooks track: whether the owner got anything, greetings-only, whether a job or reminder is under way.
pub(super) struct TurnState {
    pub(super) owner_spoke: Cell<bool>,
    /// The turn's input has the owner's own words (`owner_spoke`: anyone's).
    pub(super) owner_wrote: Cell<bool>,
    pub(super) greeted_only: Cell<bool>,
    pub(super) continuing: Cell<bool>,
    pub(super) turn_cost: Cell<f64>,
    pub(super) turn_seconds: Cell<f64>,
}

pub(super) struct RunnerHooks {
    pub(super) runner: Rc<Runner>,
    pub(super) turn: Rc<TurnState>,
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
        if quiet {
            let _ = self.runner.game.say(text, true).await;
        } else {
            self.runner.reply(text).await;
        }
    }

    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome {
        let r = &self.runner;
        r.note(&format!(
            "  tool {name} {}",
            wire::stringify_opt(Some(input))
        ));
        let catalog = &r.agent.catalog;
        let works = |(name, input): &(&str, &Value)| {
            catalog.is_job(name, input)
                || matches!(*name, "craft" | "mine_patch")
                || catalog.cheat_names.contains(*name)
                || (*name == "goal" && starts_goal(input))
        };
        if self.turn.greeted_only.get() && calls_in(name, input).iter().any(works) {
            return Ok(ToolResult::Err(crate::agent::GREETING_ONLY.into()));
        }
        if catalog.cheat_names.contains(name) {
            // Once a guest has written here, a turn takes cheats only on the owner's own words with no guest's beside them,
            // one still unanswered included: a turn after a job may be going on with the guest's request.
            if r.agent.guest_wrote() && (r.agent.guest_unanswered() || !self.turn.owner_wrote.get())
            {
                return Ok(ToolResult::Err(crate::agent::CHEATS_WITH_A_GUEST.into()));
            }
            if !r.inner.borrow().owner_asked_last {
                return Ok(ToolResult::Err(crate::agent::CHEATS_NOT_THE_OWNERS.into()));
            }
        }
        // What the engineer remembers is set on a person's word: anyone who may talk to it (the game checks who is asking and tells the owner when
        // it isn't them). An order or a forget needs somebody's message in this very turn, so the model never makes one up or drops one by itself;
        // a note of its own is the exception.
        if name == "memory" {
            let action = input["action"].as_str().unwrap_or("list");
            if matches!(action, "order" | "forget") && !self.turn.owner_spoke.get() {
                return Ok(ToolResult::Err(crate::agent::NOT_ASKED_TO_SAVE.into()));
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
        if taken.iter().any(|m| owners_words(m)) {
            self.turn.owner_wrote.set(true);
        }
        if !taken.iter().all(|m| is_greeting(m)) {
            self.turn.greeted_only.set(false);
        }
        taken
    }

    fn give_back(&self, mut messages: Vec<String>) {
        let queued = &mut self.runner.inner.borrow_mut().messages;
        messages.append(queued);
        *queued = messages;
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
    /// `resume`: run the cut-off turn whose input ends the conversation (once), instead of a new one.
    pub(super) fn start_turn(self: &Rc<Self>, resume: bool) {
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
        self.agent.turn_begins();
        let me = self.clone();
        tokio::task::spawn_local(async move {
            let mut guard = TurnGuard {
                runner: me.clone(),
                latch,
                ended: false,
            };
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
            let failed = result.err().filter(|_| !abort.aborted());
            // Asked again after the wait, by this run or, restarted meanwhile, by the next.
            let asks_again = failed.as_ref().is_some_and(|e| e.kind().passes());
            if let Some(error) = failed {
                // A coding CLI's failure text (its stderr, its error messages) stays in the app's log: the game's log,
                // which other players can read, gets nothing of it.
                if matches!(error, AgentError::Cli(_)) {
                    (me.log)(&format!("error: {error}"));
                } else {
                    me.note(&format!("error: {error}"));
                }
                if let Some(words) = me.turn_failed(&error) {
                    me.reply(&words).await;
                }
            } else if !abort.aborted() {
                me.inner.borrow_mut().pause = None;
                me.agent.answered();
            }
            // Finalizer
            me.inner.borrow_mut().abort = None;
            if std::mem::take(&mut me.inner.borrow_mut().cli_stale) {
                me.agent.forget_cli_sessions();
            }
            // Answered, refused or stopped: nothing to resume. A shutdown (a dropped connection) and a failure that passes keep
            // the marker.
            let clear = {
                let i = me.inner.borrow();
                !i.closed && i.awaiting.is_some()
            };
            if clear {
                {
                    let mut i = me.inner.borrow_mut();
                    match &mut i.awaiting {
                        Some(a) if asks_again => a.resumed = false,
                        a => *a = None,
                    }
                }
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
            guard.ended = true;
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn run_turn_task(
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
        } else if !messages.is_empty() && !keep_busy && self.agent.small_model() {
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
            self.note("asking again for the turn that was cut off");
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
        // What people said this turn: a resumed one goes on with what was said when it began and while it ran.
        let mut said = messages.clone();
        if resume {
            said.extend(self.agent.turn_words());
        }
        let state = Rc::new(TurnState {
            owner_spoke: Cell::new(!said.is_empty()),
            owner_wrote: Cell::new(said.iter().any(|m| owners_words(m))),
            // A local model told only "hello" with keep-busy off isn't allowed to start work (it tends to).
            greeted_only: Cell::new(
                self.agent.small_model()
                    && !keep_busy
                    && busy_notice.is_none()
                    && !said.is_empty()
                    && said.iter().all(|m| is_greeting(m)),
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

    pub(super) fn finish_turn_notes(&self, state: &TurnState, started: std::time::Instant) {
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

    /// The chat window's status, with the estimated spend for this save (only Claude has a price here: no spend shown for others).
    pub(super) async fn set_status(&self, base: &str) -> Result<(), String> {
        let spent = self.inner.borrow().spent;
        let text = if self.agent.plain_model().is_some() || self.agent.uses_cli() {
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
        let sent = self.game.status(&text).await;
        if sent.is_err() {
            self.inner.borrow_mut().last_status = None;
        }
        sent
    }
}

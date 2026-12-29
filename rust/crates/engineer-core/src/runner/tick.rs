//! One poll: what is new in the game and whether a turn starts.
use super::*;
use crate::agent::guests_words;

/// Why a round failed, by whose trouble it is.
enum RoundError {
    Connection(String),
    /// This engineer's alone: a file that can't be written, a line the game refused.
    Own(String),
}

impl Runner {
    /// Whether a guest's words still wait for their answer: queued (a model switch holds them), saved by the run before this one, or left
    /// at the conversation's end by a turn that was cut off. The mod keeps that guest as who is asking, so the owner's next message
    /// doesn't put them under the owner's rights.
    fn guest_waits(&self, saved: Option<&Value>) -> bool {
        let saved = saved.and_then(|s| s["queued"]["messages"].as_array());
        self.inner.borrow().messages.iter().any(|m| guests_words(m))
            || saved
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(guests_words)
            || self.agent.guest_unanswered()
    }

    /// One poll of the game: without it nothing can go on.
    async fn look(&self, after: i64, options: PollOptions) -> Result<Poll, RoundError> {
        let poll = self.game.poll(after, options).await;
        let poll = poll.map_err(RoundError::Connection)?;
        if !poll.paired {
            return Err(RoundError::Connection(
                "This game isn't paired with the app anymore".into(),
            ));
        }
        Ok(poll)
    }

    /// One round. Err: the game can't be reached or let the app go, which is every engineer's trouble; this one's own is logged
    /// once and the next round goes on from it.
    pub async fn tick(self: &Rc<Self>) -> Result<(), String> {
        match self.round().await {
            Ok(()) => self.inner.borrow_mut().trouble.clear(),
            Err(RoundError::Own(e)) => {
                if self.inner.borrow().trouble != e {
                    (self.log)(&format!("error: {e}"));
                }
                self.inner.borrow_mut().trouble = e;
            }
            Err(RoundError::Connection(e)) => return Err(e),
        }
        Ok(())
    }

    async fn round(self: &Rc<Self>) -> Result<(), RoundError> {
        self.flush_notes();
        if self.inner.borrow().closed {
            return Ok(());
        }
        if std::mem::take(&mut self.inner.borrow_mut().crashed) {
            // (Kept, as any reply is, when the game can't take it now.)
            self.reply(CRASHED).await;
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
            unanswered: self.guest_waits(saved.as_ref()),
        };
        let sent = self.agent.turn_stamp();
        let mut poll = self.look(after, ask(sent)).await?;
        // The save says which turn of this conversation it is at (rewound.rs): an older one loaded is found out here, at once. The
        // turn running is of a line that didn't happen: it ends, and the save is told the corrected stamp before anything else.
        if let Some(line) = self.agent.turn_answered(sent, poll.turn) {
            self.note(&line);
            self.older_save_found();
            let corrected = self.agent.turn_stamp();
            poll = self.look(after, ask(corrected)).await?;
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
                return self.save_state().map_err(RoundError::Own);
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
                i.reset_pending = saved["clearing"] == true;
                // (The generation the saved conversation was at: a clear made while the app was away shows in the poll.)
                i.clear_gen = saved["clearGen"].as_i64().or(poll.clear_generation);
                i.name = saved["name"].as_str().map(String::from);
                i.world_told = saved["world"].as_str().map(String::from);
                i.owner_asked_last = saved["ownerAsked"] == true;
                i.unsaid = (saved["unsaid"].as_array().into_iter().flatten())
                    .filter_map(|t| t.as_str().map(String::from))
                    .collect();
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
                i.events.push(cut_off_event("app_restarted: the AI Engineer app restarted in the middle of your turn. Check where things stand and carry on."));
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
        // Events were dropped after the cursor (the engineer's stream is bounded), a Stop perhaps among them: the running turn ends and
        // the queued events go, and the engineer goes on from what the game still holds (these items, its view). What players said was
        // read before the hole and stays: queued, or in the conversation of the turn that ends here.
        if poll.overflow {
            (self.log)(
                "the game dropped events this engineer hadn't read: starting again from what is left",
            );
            let mut i = self.inner.borrow_mut();
            i.events.clear();
            if let Some(f) = &mut i.in_flight {
                f.events.clear();
            }
            if let Some(a) = i.abort.clone() {
                a.abort();
                i.events.push(cut_off_event("events_lost: so much happened that the game dropped events, and your turn was cut off. Check where things stand and carry on with what you were asked last."));
            }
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
                    i.pause = None;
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
                    // What the owner has read in the window doesn't wake the model either, unless there is something to do about it.
                    let is = |k: &str| item.data.get(k) == Some(&Value::Bool(true));
                    let read = is("told_owner") && !is("act");
                    let wake = !read
                        && !(kind == "crafting_done" && poll.busy)
                        && !RIDE_ALONG.contains(&kind);
                    let mut i = self.inner.borrow_mut();
                    let event = QueuedEvent {
                        text: describe_event(item),
                        wake,
                        routine: kind == "job_done" || kind == "crafting_done",
                        again: item.data["again"] == true,
                        done: completion(
                            kind,
                            &if item.data.is_null() {
                                json!({})
                            } else {
                                item.data.clone()
                            },
                        ),
                    };
                    queue_event(&mut i.events, event);
                }
            }
        }
        self.say_waiting().await;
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
            self.agent.set_world(w).map_err(RoundError::Own)?;
        }
        if !self.busy() && self.clear_if_asked().map_err(RoundError::Own)? {
            // The new conversation hasn't heard about keep-busy; tell it on its first turn without starting one.
            let mut i = self.inner.borrow_mut();
            if i.keep_busy && i.busy_notice.is_none() {
                i.busy_notice = Some(BUSY_ON.into());
            }
            if i.name.is_some() {
                i.name_notice = true;
            }
        }
        // Keep-busy: the game keeps progressing. While the mod's build order has work, it picks the jobs. After that,
        // nothing running for a while wakes the AI to pick the next job.
        let told = matches!(
            poll.keep_busy_state.as_deref(),
            Some("needs_owner") | Some("nothing_left")
        );
        let working = poll.busy || poll.crafting || poll.autopilot;
        // (Set after this poll's events: a Stop among them asks what was under way before it.)
        self.agent.working.set(working);
        let running = working || told;
        let paused = self.paused();
        {
            let mut i = self.inner.borrow_mut();
            let pending = !i.messages.is_empty() || i.events.iter().any(|e| e.wake);
            if running || pending {
                i.idle_nudges = 0;
            }
            // A small local model woken with nothing to do improvises, so only a capable one is.
            if !i.keep_busy
                || self.agent.small_model()
                || i.turn.is_some()
                || i.reset_pending
                || running
                || pending
                || paused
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
                        again: false,
                    });
                    i.idle_nudges += 1;
                    i.idle_since = None;
                }
            }
        }
        let (asked, waking, no_turn, reset_pending, resume_pending) = {
            let i = self.inner.borrow();
            (
                !i.messages.is_empty(),
                i.events.iter().any(|e| e.wake),
                i.turn.is_none(),
                i.reset_pending,
                i.resume_pending,
            )
        };
        if no_turn && !reset_pending && self.held.get() {
            // (Held for a model switch: events wait in the queue.)
        } else if no_turn && paused {
            // (The last turn failed: what comes meanwhile waits with it.)
        } else if no_turn
            && !reset_pending
            && (resume_pending || (!waking && !asked && self.asks_again()))
        {
            self.inner.borrow_mut().resume_pending = false;
            self.start_turn(true);
        } else if no_turn && !reset_pending {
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
                    if let Err(e) = self.game.say(text, false).await {
                        self.inner.borrow_mut().paused_notice = false;
                        return Err(RoundError::Own(e));
                    }
                }
                self.set_status(if poll.busy { Busy::Working } else { Busy::No })
                    .await
                    .map_err(RoundError::Own)?;
            }
        }
        self.save_state().map_err(RoundError::Own)
    }
}

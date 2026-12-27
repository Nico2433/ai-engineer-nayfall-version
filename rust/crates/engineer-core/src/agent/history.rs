//! The conversation on disk and across models: load, save, hand-off, switch and repair.
use super::*;

impl Agent {
    pub(super) fn load(&self, saved: Value, config: &AgentConfig) -> Result<(), String> {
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
            s.guest_open = o.get("guestOpen") == Some(&json!(true));
            s.stopped = o.get("stopped") == Some(&json!(true));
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
                // (No mark, as in a file of 0.2.79, or one that doesn't fit: it has heard nothing.)
                let heard = |kind: &str| {
                    let n = o.get("cliHeard").and_then(|h| h[kind].as_u64());
                    n.map_or(0, |n| n as usize)
                };
                let len = s.messages.len();
                s.cli_sessions = c
                    .iter()
                    .filter_map(|(k, v)| {
                        let id = v.as_str().filter(|v| !v.is_empty())?.to_string();
                        let heard = Some(heard(k)).filter(|n| *n <= len).unwrap_or(0);
                        Some((k.clone(), CliSession { id, heard }))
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
        s.rewound = Rewound::load_from(object, s.messages.len());
        s.compaction = object
            .and_then(|o| o.get("compaction"))
            .map(|c| Compaction::from_value(c, &s.messages))
            .unwrap_or_default();
        let stale = fingerprint.as_deref()
            != Some(prompt_fingerprint(config.manner.humor, &self.catalog, &s.world).as_str());
        let has = !s.messages.is_empty();
        drop(s);
        let mended = self.mend();
        // (Saved reasoning is bound to the messages before it: a mend changes those, as an update changes the prompt.)
        if mended || (stale && has) {
            self.forget_thinking();
            self.save()?;
        }
        Ok(())
    }

    /// What a conversation may hold that a server refuses (earlier versions wrote it, or another model did): a reply with
    /// nothing to send goes, and whatever counts messages moves with it; a call id used twice is renamed, with its result.
    fn mend(&self) -> bool {
        let mut s = self.st.borrow_mut();
        let s = &mut *s;
        let mut mended = false;
        let mut taken = HashSet::new();
        for i in 0..s.messages.len() {
            if s.messages[i]["role"] != "assistant" {
                continue;
            }
            let Some(content) = s.messages[i]["content"].as_array_mut() else {
                continue;
            };
            let renamed = own_ids(content, &mut taken);
            mended |= !renamed.is_empty();
            let Some(results) = s.messages.get_mut(i + 1) else {
                continue;
            };
            let Some(results) = results["content"].as_array_mut() else {
                continue;
            };
            // (Last first: a renamed result no longer counts among those of its old id.)
            for (old, nth, new) in renamed.into_iter().rev() {
                let mut same = results
                    .iter_mut()
                    .filter(|b| b["type"] == "tool_result" && b["tool_use_id"] == old.as_str());
                if let Some(result) = same.nth(nth) {
                    result["tool_use_id"] = json!(new);
                }
            }
        }
        for i in (0..s.messages.len()).rev() {
            let m = &s.messages[i];
            if m["role"] != "assistant" || !says_nothing(&blocks_of(m)) {
                continue;
            }
            s.messages.remove(i);
            mended = true;
            let back = |at: &mut usize| *at -= usize::from(*at > i);
            s.spoken.iter_mut().for_each(|x| back(&mut x.at));
            s.done.iter_mut().for_each(|x| back(&mut x.at));
            back(&mut s.spoken_from);
            back(&mut s.compaction.cut);
            back(&mut s.compaction.slim);
            s.cli_sessions.values_mut().for_each(|c| back(&mut c.heard));
            s.rewound.removed(i);
        }
        mended
    }

    /// After an update changed the system prompt or tools, the saved thinking can no longer be replayed. Remove it once,
    /// keeping every message and its text and tool calls. A message that is only thinking keeps its blocks.
    pub(super) fn forget_thinking(&self) {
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

    /// The CLIs' own sessions, with their private homes, go with the conversation.
    pub fn forget_cli_homes(&self) {
        let s = self.st.borrow();
        match &s.cli {
            Some(cli) => cli.forget(&self.key),
            None if !s.cli_sessions.is_empty() => {
                if let Ok(root) = crate::cli::driver::cli_root() {
                    crate::cli::driver::forget_conversation(&self.key, &root);
                }
            }
            None => {}
        }
    }

    /// Start a new conversation (the owner cleared the chat). Only call between turns.
    pub fn reset(&self) -> Result<(), String> {
        self.forget_cli_homes();
        {
            let mut s = self.st.borrow_mut();
            s.messages.clear();
            s.handoff.clear();
            s.spoken.clear();
            s.done.clear();
            s.spoken_from = 0;
            s.compaction = Compaction::default();
            s.rewound.clear();
            s.asked = Asked::default();
            s.guest_open = false;
            s.stopped = false;
            s.jobs = JobMemory::default();
            s.fresh_goals.clear();
            s.cli_sessions.clear();
            s.format = Some(format_of(s.config.provider.as_deref()));
        }
        self.save()
    }

    /// A `goal` call's result: the goal it added is under way until something reports on it.
    pub(super) fn note_goal(&self, input: &Value, result: &str) {
        let Ok(goal) = serde_json::from_str::<Value>(result) else {
            return;
        };
        let Some(id) = goal["id"].as_str() else {
            return;
        };
        let mut s = self.st.borrow_mut();
        if !goal_is_active(&goal) {
            s.fresh_goals.remove(id);
        } else if goal_add_item("goal", input).is_some() && goal["already_planned"] != true {
            s.fresh_goals.insert(id.to_string(), Instant::now());
        }
    }

    /// Nothing asked before is waited for any more.
    pub fn drop_open(&self) {
        let mut s = self.st.borrow_mut();
        s.asked = Asked::default();
        s.jobs = JobMemory::default();
    }

    /// The owner pressed stop: nothing is left open, and the next input says so to the model (else the request above still
    /// reads as the one to act on). A turn that is running marks it at its end, so that its own input doesn't take it.
    pub fn stopped(&self) {
        // (A job that still runs, a goal the model added that nothing has reported on, work the mod does by itself, or an
        // input still unanswered: with none of them and no turn, there is nothing to stop.)
        let going = {
            let s = self.st.borrow();
            s.jobs.running.is_some() || !s.fresh_goals.is_empty()
        } || self.working.get()
            || self.unfinished();
        self.drop_open();
        // (The mod's Stop pauses the goals.)
        self.st.borrow_mut().fresh_goals.clear();
        if self.running.get() {
            self.stop_due.set(true);
        } else if going {
            self.mark_stopped();
        }
    }

    /// The runner's turn, from before its input is in the conversation to after whatever ends it.
    pub(crate) fn turn_begins(&self) {
        self.running.set(true);
        self.stop_due.set(false);
    }

    pub(crate) fn turn_over(&self) {
        self.running.set(false);
        if self.stop_due.take() {
            self.mark_stopped();
        }
    }

    fn mark_stopped(&self) {
        {
            let mut s = self.st.borrow_mut();
            // (Nothing was ever said: nothing to stop.)
            if s.messages.is_empty() && s.handoff.is_empty() {
                return;
            }
            s.stopped = true;
        }
        let _ = self.save();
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
            self.mend();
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
                // A model with at least twice the context doesn't keep the smaller one's cut (the summary and the live
                // part stay; the batches decide again for its own room).
                if let (Some(was), Some(now)) = (context_of(&s.config), context_of(&config))
                    && now >= was * 2
                {
                    s.compaction.cut = 0;
                }
                s.api = api;
                s.config = config;
                s.cli = cli;
            }
            self.dense.set(1.0);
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
            compaction: s.compaction,
            rewound: s.rewound.clone(),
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
            s.compaction = state.compaction;
            s.rewound = state.rewound;
            s.messages = state.messages;
        }
        if write {
            self.save()?;
        }
        Ok(())
    }

    /// Replaces the history with handoff lines for a backend that can't take it (in memory: write_hand_off saves it).
    pub(super) fn hand_off(&self, to: Format) {
        let (messages, spoken, done) = self.seen();
        let mut s = self.st.borrow_mut();
        let mut all = s.handoff.clone();
        all.extend(handoff_entries(
            &messages,
            Some(&spoken),
            Some(s.spoken_from),
            &done,
        ));
        if s.stopped {
            all.push(HandoffEntry::new(STOP_KIND, String::new()));
        }
        let all = thin(&all);
        s.handoff = all[all.len().saturating_sub(HANDOFF_ENTRIES)..].to_vec();
        s.messages.clear();
        s.spoken.clear();
        s.done.clear();
        s.spoken_from = 0;
        s.compaction = Compaction::default();
        s.rewound.clear();
        // (Its marks counted the messages that are gone: the next turn of each is told the summary and what follows it.)
        s.cli_sessions.values_mut().for_each(|c| c.heard = 0);
        s.format = Some(to);
    }

    /// Writes a handoff: the old history next to the conversation (the last one handed over), then the conversation, once.
    pub(super) fn write_hand_off(&self, old: &[Value]) -> Result<(), String> {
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
        handoff_text(&handoff, self.handoff_chars())
    }

    /// The most characters of a summary the model in use is given.
    fn handoff_chars(&self) -> i64 {
        match self.plain_model() {
            Some(local) => MIN_HANDOFF_CHARS.max(
                LOCAL_HANDOFF_CHARS.min(self.local_room_with(&local, &self.world_text()) / 4 * 3),
            ),
            None => HANDOFF_CHARS,
        }
    }

    /// What the calls of a coding CLI did that no input has said yet, for a model that reads the conversation: it holds
    /// none of them. None while a CLI plays (each is told what it missed: `unheard`), or when there is nothing.
    pub(super) fn unsaid_calls(&self, turn_start: usize) -> Option<String> {
        if self.uses_cli() {
            return None;
        }
        let (messages, _, done) = self.seen();
        let said = |m: &Value| {
            let of_app = |b: &Value| text_of(b).is_some_and(|t| t.contains(CALLS_HEADER));
            is_user(m) && blocks_of(m).iter().any(of_app)
        };
        // (The newest input that said some: what was recorded before it is in the conversation.)
        let from = messages.iter().rposition(said).unwrap_or(0);
        let detail = Detail::CatchUp(&self.catalog.reads);
        let entries: Vec<HandoffEntry> = done
            .iter()
            .filter(|d| d.at >= from && d.at < turn_start)
            .filter(|d| d.text.starts_with(TOOL_DID) || d.text.starts_with(TOOL_FAILED))
            .filter_map(|d| record_entry(&d.text, detail))
            .collect();
        let text = summary_text(&entries, self.handoff_chars(), Why::Calls);
        (!text.is_empty()).then_some(text)
    }

    /// The history as sent: the handoff summary first, when there is one.
    pub(super) fn with_handoff(&self, messages: Vec<Value>) -> Vec<Value> {
        Self::with_summary(messages, self.handoff_summary())
    }

    /// `messages` with `summary` (when there is one) as the first block of the first user message.
    pub(super) fn with_summary(messages: Vec<Value>, summary: String) -> Vec<Value> {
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

    /// One more message, in memory and in the file: in neither when the file can't be written.
    pub(super) fn append(&self, message: Value) -> Result<(), String> {
        let format = self.st.borrow().format;
        {
            let mut s = self.st.borrow_mut();
            let assistant = message["role"] == "assistant";
            s.messages.push(message);
            if assistant {
                s.format = Some(format_of(s.config.provider.as_deref()));
            }
        }
        self.save().inspect_err(|_| {
            let mut s = self.st.borrow_mut();
            s.messages.pop();
            s.format = format;
        })
    }

    pub(super) fn save(&self) -> Result<(), String> {
        let s = self.st.borrow();
        let mut saved = Map::new();
        if let Some(f) = s.format {
            saved.insert("format".into(), json!(f.as_str()));
        }
        saved.insert(
            "fingerprint".into(),
            // (The whole catalog, as `load` compares it: what a small model is offered now follows the game, not an update.)
            json!(prompt_fingerprint(
                s.config.manner.humor,
                &self.catalog,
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
        if let Some(c) = s.compaction.to_value() {
            saved.insert("compaction".into(), c);
        }
        s.rewound.save_into(&mut saved);
        if s.guest_open {
            saved.insert("guestOpen".into(), json!(true));
        }
        if s.stopped {
            saved.insert("stopped".into(), json!(true));
        }
        if !s.cli_sessions.is_empty() {
            let each = |of: fn(&CliSession) -> Value| {
                let all = s.cli_sessions.iter().map(|(k, v)| (k.clone(), of(v)));
                Value::Object(all.collect())
            };
            saved.insert("cliSessions".into(), each(|c| json!(c.id)));
            saved.insert("cliHeard".into(), each(|c| json!(c.heard)));
        }
        let text = wire::stringify(&Value::Object(saved));
        drop(s);
        crate::fsx::write_atomic(&self.file, text.as_bytes(), crate::fsx::Mode::Private)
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
}

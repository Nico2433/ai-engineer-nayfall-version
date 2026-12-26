//! One turn of a coding CLI, its tool calls, and the running of any call.
use super::*;
use crate::tools::unknown_tool;

/// `JSON.stringify(input)` of a tool call's input; a missing one prints as `undefined`.
pub(super) fn stringify_input(v: &Value) -> String {
    if v.is_null() {
        "undefined".into()
    } else {
        wire::stringify(v)
    }
}

#[derive(Default)]
pub(super) struct CliTurnState {
    pub(super) repeated: Repeats,
    pub(super) job_started: bool,
    pub(super) after_job: usize,
    /// Something came from the model: the session has heard what it was sent.
    pub(super) answered: bool,
    /// Messages that arrived while it ran.
    pub(super) news: Vec<String>,
}

/// What a CLI's turn sees of the game: the offered tools, each call checked like a model's (cheats, one job, valid input,
/// no repeats of what worked or failed), run one at a time.
pub(super) struct CliTurn<'a> {
    pub(super) agent: &'a Agent,
    pub(super) hooks: &'a dyn Hooks,
    pub(super) signal: &'a Signal,
    pub(super) cheats_now: bool,
    /// The turn is only being asked for its answer: the tools stay offered (the CLI's session is the same) and are refused.
    pub(super) answer_only: bool,
    /// The turn's input: what arrives while it runs, and what it is refused, is recorded there.
    pub(super) turn_start: usize,
    pub(super) tools: Vec<Value>,
    pub(super) state: RefCell<CliTurnState>,
    pub(super) queue: tokio::sync::Mutex<()>,
}

impl CliTurn<'_> {
    /// What a call did, kept with the turn: a CLI's calls aren't in the conversation.
    fn record(&self, records: impl IntoIterator<Item = String>) {
        let at = self.turn_start;
        let records = records.into_iter().map(|text| Spoken { at, text });
        self.agent.st.borrow_mut().done.extend(records);
    }

    pub(super) async fn checked(
        &self,
        name: &str,
        args: &Value,
    ) -> Result<crate::cli::mcp::McpResult, String> {
        use crate::cli::mcp::McpResult;
        let error = |t: String| Ok(McpResult::error(t));
        if self.signal.aborted() {
            return error(STOPPED.into());
        }
        if self.answer_only {
            return error(NO_MORE_TOOLS.into());
        }
        let catalog = &self.agent.catalog;
        if catalog.cheat_names.contains(name) && !self.cheats_now {
            return error(unknown_tool(name));
        }
        let is_job = catalog.is_job(name, args);
        {
            let mut st = self.state.borrow_mut();
            if st.job_started && is_job {
                return error(ONE_JOB_A_TURN.into());
            }
            if st.job_started {
                let over = st.after_job >= 2;
                st.after_job += 1;
                if over {
                    return error(TURN_OVER.into());
                }
            }
        }
        let refusal = self.agent.st.borrow().refused_take_all(name, args);
        if let Some(refusal) = refusal {
            return error(refusal.into());
        }
        if let Some(invalid) = catalog.validate(name, args) {
            return error(invalid_input(&invalid));
        }
        if let Some(refusal) = self.state.borrow().repeated.refused(name, args, is_job) {
            return error(refusal);
        }
        let started;
        let mut text = match self.hooks.tool(name, args).await {
            Ok(ToolResult::Ok(result)) => {
                started = started_job(&result);
                self.record(
                    calls_made(name, args, &self.agent.catalog.reads)
                        .into_iter()
                        .map(|c| format!("{TOOL_DID}{c}")),
                );
                let text = wire::stringify(&if result.is_null() { json!({}) } else { result });
                if name == "goal" {
                    self.agent.note_goal(args, &text);
                }
                text
            }
            Ok(ToolResult::Err(e)) => {
                self.record([format!("{TOOL_FAILED}{name}: {e}")]);
                let mut st = self.state.borrow_mut();
                let more = st.repeated.failed(name, args, &e).unwrap_or_default();
                return error(format!("{e}{more}"));
            }
            Err(caught) => return Err(caught),
        };
        {
            let mut st = self.state.borrow_mut();
            if name == "stop" {
                st.repeated.stopped();
            }
            st.repeated.worked(name, args);
            if started {
                st.job_started = true;
                self.agent.st.borrow_mut().jobs.running = Some(call_key(name, args));
                text.push_str("\n[Job started: it runs in the game and you'll be woken with job_done or job_failed. Tell your owner what you started in one short sentence and stop.]");
            }
        }
        // Messages that arrived meanwhile ride along with the result, the owner's latest as the current request.
        let news = self.hooks.take_messages();
        {
            let mut s = self.agent.st.borrow_mut();
            for said in &news {
                s.heard(said);
                s.spoken.push(Spoken {
                    at: self.turn_start,
                    text: said.clone(),
                });
            }
        }
        self.state.borrow_mut().news.extend(news.iter().cloned());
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
        self.state.borrow_mut().answered = true;
        self.hooks.timing(seconds, 0);
    }
    fn waited(&self, seconds: f64) {
        self.hooks.waited(seconds);
    }
    fn log(&self, line: &str) {
        self.hooks.log(line);
    }
}

impl Agent {
    /// What a CLI session that has heard `heard` messages hasn't, before the turn whose input is message `turn_start`, as the
    /// text its turn begins with ("" when nothing). 0: a session that starts fresh, or one with no mark: everything, the
    /// summary a model switch handed over included. Past the input: what the turn did before it was cut off.
    pub(super) fn unheard(&self, heard: usize, turn_start: usize, why: Why) -> String {
        let (messages, spoken, done) = self.seen();
        let s = self.st.borrow();
        let between = |from: usize, to: usize| {
            let (from, to) = (from.min(messages.len()), to.min(messages.len()));
            if from >= to {
                return vec![];
            }
            let shift = |all: &[Spoken]| -> Vec<Spoken> {
                let inside = all.iter().filter(|x| x.at >= from && x.at < to);
                inside
                    .map(|x| Spoken {
                        at: x.at - from,
                        text: x.text.clone(),
                    })
                    .collect()
            };
            handoff_entries_with(
                &messages[from..to],
                Some(&shift(&spoken)),
                Some(s.spoken_from.saturating_sub(from)),
                &shift(&done),
                Detail::CatchUp(&self.catalog.reads),
            )
        };
        let mut entries = if heard == 0 {
            s.handoff.clone()
        } else {
            vec![]
        };
        entries.extend(between(heard, turn_start));
        // (The stop this turn's input says.)
        if !entries.is_empty() && messages.get(turn_start).is_some_and(after_stop) {
            entries.push(HandoffEntry::new(STOP_KIND, String::new()));
        }
        // (A turn asked again: what a CLI's calls did in it is recorded at its input, which is in neither part.)
        if heard <= turn_start {
            let calls = done.iter().filter(|d| {
                d.at == turn_start
                    && (d.text.starts_with(TOOL_DID) || d.text.starts_with(TOOL_FAILED))
            });
            let detail = Detail::CatchUp(&self.catalog.reads);
            entries.extend(calls.filter_map(|d| record_entry(&d.text, detail)));
        }
        entries.extend(between(heard.max(turn_start + 1), messages.len()));
        summary_text(&entries, HANDOFF_CHARS, why)
    }

    /// The input of a turn asked again after it was cut off part way: its first message, for a model that wasn't in it.
    fn cut_off_input(&self, turn_start: usize) -> String {
        let messages = self.seen().0;
        let first = messages.get(turn_start).map(blocks_of).unwrap_or_default();
        let text: Vec<&str> = first.iter().filter_map(text_of).collect();
        format!(
            "[App] Your turn was cut off part way. Carry on with what it was asked:\n{}",
            text.join("\n")
        )
    }

    /// One turn through a coding CLI (cli/driver.rs): the CLI has its own session (kept per CLI and conversation, so its
    /// context carries), the game's tools reach it over MCP and come back here to be checked and run like a model's tool
    /// calls, one at a time. A started job ends the turn (the CLI is told to stop). Its words go to the owner as they
    /// come; the conversation file keeps the input and the final words.
    pub(super) async fn cli_turn(
        &self,
        cli: Rc<dyn CliHandle>,
        input: &str,
        turn_start: usize,
        answer_only: bool,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Result<(), AgentError> {
        // (A turn asked again past its first reply has no input of its own: `begin_resume`.)
        let cut_off;
        let input = if input.is_empty() {
            cut_off = self.cut_off_input(turn_start);
            &cut_off
        } else {
            input
        };
        self.st.borrow_mut().heard(input);
        let cheats_now = self.cheats();
        let after = |summary: String| match summary.is_empty() {
            true => input.to_string(),
            false => format!("{summary}\n\n{input}"),
        };
        let kind = cli.kind().to_string();
        let known = self.st.borrow().cli_sessions.get(&kind).cloned();
        let fresh = after(self.unheard(0, turn_start, Why::Switched));
        let prompt = match &known {
            Some(c) => after(self.unheard(c.heard, turn_start, Why::Missed)),
            None => fresh.clone(),
        };
        let spoken_before = self.st.borrow().spoken.len();
        let mut tools = self.offered().tools.clone();
        if cheats_now {
            tools.extend(self.catalog.cheats.iter().cloned());
        }
        let system = {
            let s = self.st.borrow();
            format!(
                "{}{CLI_NOTES}",
                system_prompt(&s.world, s.config.manner.humor, cheats_now)
            )
        };
        let game = CliTurn {
            agent: self,
            hooks,
            signal,
            cheats_now,
            answer_only,
            turn_start,
            tools,
            state: RefCell::new(CliTurnState::default()),
            queue: tokio::sync::Mutex::new(()),
        };
        let run = crate::cli::driver::CliRun {
            system,
            prompt,
            fresh_prompt: Some(fresh),
            conversation: self.key.clone(),
            session: known.as_ref().map(|c| c.id.clone()),
            // (For a profile without an effort of its own. OpenCode's is a variant only some models have: its profile's only.)
            effort: (kind != CliKind::OpenCode.as_str())
                .then(|| self.st.borrow().config.manner.effort.clone()),
            signal,
            game: &game,
        };
        match cli.run(run).await {
            Ok(outcome) => {
                let silent = outcome.texts.iter().all(|t| t.trim().is_empty());
                if let Some(id) = &outcome.session {
                    // (Stopped before anything came, it may not have read what it was sent.)
                    let heard = if game.state.borrow().answered {
                        self.history_len() + usize::from(!silent)
                    } else {
                        let same = known.as_ref().filter(|c| c.id == *id);
                        same.map_or(0, |c| c.heard)
                    };
                    let session = CliSession {
                        id: id.clone(),
                        heard,
                    };
                    self.st.borrow_mut().cli_sessions.insert(kind, session);
                }
                if silent {
                    self.save().map_err(AgentError::Other)
                } else {
                    self.append(json!({"role": "assistant", "content": [{"type": "text", "text": outcome.texts.join("\n\n")}]}))
                        .map_err(AgentError::Other)
                }
            }
            Err(error) => {
                // The session it started before failing is still the conversation's, and has heard this turn.
                if let Some(id) = &error.session {
                    let session = CliSession {
                        id: id.clone(),
                        heard: self.history_len(),
                    };
                    self.st.borrow_mut().cli_sessions.insert(kind, session);
                    let _ = self.save();
                }
                // What arrived while it ran is in no message another model is sent: asked again as new.
                let news = std::mem::take(&mut game.state.borrow_mut().news);
                if !signal.aborted() && !news.is_empty() {
                    self.st.borrow_mut().spoken.truncate(spoken_before);
                    let _ = self.save();
                    hooks.give_back(news);
                }
                Err(AgentError::Cli(error))
            }
        }
    }

    pub(super) async fn run_tool(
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
            return error(STOPPED.into());
        }
        if cut == Some(id) {
            return error(CUT_OFF.into());
        }
        if self.catalog.cheat_names.contains(name) && !self.cheats() {
            return error(unknown_tool(name));
        }
        let input = block.get("input").cloned().unwrap_or(Value::Null);
        if let Some(invalid) = self.catalog.validate(name, &input) {
            return error(invalid_input(&invalid));
        }
        match hooks.tool(name, &input).await {
            Ok(ToolResult::Ok(result)) => {
                let r = if result.is_null() { json!({}) } else { result };
                json!({"type": "tool_result", "tool_use_id": id, "content": wire::stringify(&r)})
            }
            Ok(ToolResult::Err(e)) => error(e),
            Err(caught) => error(no_answer(&caught)),
        }
    }
}

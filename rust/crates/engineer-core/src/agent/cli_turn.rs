//! One turn of a coding CLI, its tool calls, and the running of any call.
use super::*;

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
    pub(super) failed: HashMap<String, String>,
    pub(super) failure_counts: HashMap<String, usize>,
    pub(super) succeeded: HashMap<String, usize>,
    pub(super) job_started: bool,
    pub(super) after_job: usize,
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
    pub(super) tools: Vec<Value>,
    pub(super) state: RefCell<CliTurnState>,
    pub(super) queue: tokio::sync::Mutex<()>,
}

impl CliTurn<'_> {
    pub(super) async fn checked(
        &self,
        name: &str,
        args: &Value,
    ) -> Result<crate::cli::mcp::McpResult, String> {
        use crate::cli::mcp::McpResult;
        let error = |t: String| Ok(McpResult::error(t));
        if self.signal.aborted() {
            return error("Stopped by your owner before this ran.".into());
        }
        if self.answer_only {
            return error("No more tools this turn: answer your owner now, in words.".into());
        }
        let catalog = &self.agent.catalog;
        if catalog.cheat_names.contains(name) && !self.cheats_now {
            return error(format!("Unknown tool {name}"));
        }
        let is_job = catalog.is_job(name, args);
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
        let refusal = self.agent.st.borrow().refused_take_all(name, args);
        if let Some(refusal) = refusal {
            return error(refusal.into());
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
        let started;
        let mut text = match self.hooks.tool(name, args).await {
            Ok(ToolResult::Ok(result)) => {
                started = started_job(&result);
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
            if started {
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
                s.heard(said);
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
    fn waited(&self, seconds: f64) {
        self.hooks.waited(seconds);
    }
    fn log(&self, line: &str) {
        self.hooks.log(line);
    }
}

impl Agent {
    /// The summary of the conversation before this turn, for a CLI session that starts fresh.
    pub(super) fn cli_summary(&self, turn_start: usize) -> String {
        let (messages, spoken, done) = self.seen();
        let s = self.st.borrow();
        let mut entries = s.handoff.clone();
        entries.extend(handoff_entries_with(
            &messages[..turn_start.min(messages.len())],
            Some(&spoken),
            Some(s.spoken_from),
            &done,
            Detail::Full,
        ));
        let from = entries.len().saturating_sub(HANDOFF_ENTRIES);
        handoff_text(&entries[from..], HANDOFF_CHARS)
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
        self.st.borrow_mut().heard(input);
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
            answer_only,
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
            Err(caught) => error(no_answer(&caught)),
        }
    }
}

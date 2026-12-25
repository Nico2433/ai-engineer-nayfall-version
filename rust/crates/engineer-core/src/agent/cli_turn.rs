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
                wire::stringify(&if result.is_null() { json!({}) } else { result })
            }
            Ok(ToolResult::Err(e)) => {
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
        // (A CLI reads only what it is given: a stop before this turn is said with the input.)
        let before = turn_start.checked_sub(1);
        let stopped = before.is_some_and(|i| {
            text_of(&self.st.borrow().messages[i]["content"][0]) == Some(STOP_NOTE)
        });
        let input = if stopped && !answer_only {
            format!("{STOP_NOTE}\n\n{input}")
        } else {
            input.to_string()
        };
        let with_summary = if summary.is_empty() {
            input.clone()
        } else {
            format!("{summary}\n\n{input}")
        };
        let kind = cli.kind().to_string();
        let session = self.cli_session(&kind);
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
            tools,
            state: RefCell::new(CliTurnState::default()),
            queue: tokio::sync::Mutex::new(()),
        };
        let run = crate::cli::driver::CliRun {
            system,
            prompt: if session.is_some() {
                input
            } else {
                with_summary.clone()
            },
            fresh_prompt: Some(with_summary),
            conversation: self.key.clone(),
            session,
            // (For a profile without an effort of its own. OpenCode's is a variant only some models have: its profile's only.)
            effort: (kind != CliKind::OpenCode.as_str())
                .then(|| self.st.borrow().config.manner.effort.clone()),
            signal,
            game: &game,
        };
        match cli.run(run).await {
            Ok(outcome) => {
                if let Some(id) = &outcome.session {
                    self.st.borrow_mut().cli_sessions.insert(kind, id.clone());
                }
                if outcome.texts.iter().all(|t| t.trim().is_empty()) {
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

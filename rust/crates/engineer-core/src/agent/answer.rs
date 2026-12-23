//! A turn a person started never ends in silence, over an API or a coding CLI; and the log says how every turn ended.
use super::*;

pub const ANSWER_NUDGE: &str = "[App] You ended without answering. Answer your owner now in a sentence or two, without calling any tool.";

/// Why a turn's loop stopped, past what was said in it.
pub(super) enum End {
    Done,
    /// Out of reply space.
    Cut,
    /// A guard ended it: repeated calls, a job that keeps failing, a full context.
    Limit,
}

/// The turn's hooks, noting what was asked, done and said.
struct Heard<'a> {
    hooks: &'a dyn Hooks,
    signal: &'a Signal,
    asked: Cell<bool>,
    spoke: Cell<bool>,
    /// Words that weren't progress, with no tool run after them.
    answered: Cell<bool>,
    /// What the job this turn started says of itself.
    started: RefCell<Option<String>>,
}

#[async_trait(?Send)]
impl Hooks for Heard<'_> {
    async fn say(&self, text: &str, progress: bool) {
        // (Stopped: the only words are the "Stopped." that answered it.)
        if self.signal.aborted() {
            return;
        }
        self.spoke.set(true);
        if !progress {
            self.answered.set(true);
        }
        self.hooks.say(text, progress).await;
    }
    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome {
        self.answered.set(false);
        let outcome = self.hooks.tool(name, input).await;
        if let Ok(ToolResult::Ok(result)) = &outcome
            && started_job(result)
        {
            *self.started.borrow_mut() = result["started"].as_str().map(String::from);
        }
        outcome
    }
    fn take_messages(&self) -> Vec<String> {
        let taken = self.hooks.take_messages();
        if !taken.is_empty() {
            self.asked.set(true);
        }
        taken
    }
    fn cost(&self, dollars: f64) {
        self.hooks.cost(dollars);
    }
    fn timing(&self, seconds: f64, output_tokens: u64) {
        self.hooks.timing(seconds, output_tokens);
    }
    fn log(&self, line: &str) {
        self.hooks.log(line);
    }
    fn waited(&self, seconds: f64) {
        self.hooks.waited(seconds);
    }
}

impl Agent {
    pub async fn run_turn(
        &self,
        start: TurnStart,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Result<(), AgentError> {
        let heard = Heard {
            hooks,
            signal,
            asked: Cell::new(!spoken_lines(&start.input).is_empty()),
            spoke: Cell::new(false),
            answered: Cell::new(false),
            started: RefCell::new(None),
        };
        let cli = self.st.borrow().cli.clone();
        let result = match &cli {
            Some(cli) => self
                .cli_turn(
                    cli.clone(),
                    &start.shown,
                    start.turn_start,
                    false,
                    &heard,
                    signal,
                )
                .await
                .map(|()| End::Done),
            None => self.api_turn(start, &heard, signal).await,
        };
        let end = match result {
            Ok(end) => end,
            Err(e) => {
                hooks.log("turn ended: error");
                return Err(e);
            }
        };
        if signal.aborted() {
            hooks.log("turn ended: stopped");
            return Ok(());
        }
        // (A job announced in words is an answer: its own event reports the rest.)
        let announced = heard.started.borrow().is_some() && heard.spoke.get();
        let mut how = if heard.answered.get() {
            "words"
        } else if announced {
            "job started"
        } else {
            "no words"
        }
        .to_string();
        how.push_str(match end {
            End::Done => "",
            End::Cut => ", cut",
            End::Limit => ", limit",
        });
        if heard.asked.get() && !heard.answered.get() && !announced {
            let asked = match cli {
                Some(cli) => {
                    let at = self.history_len();
                    self.cli_turn(cli, ANSWER_NUDGE, at, true, &heard, signal)
                        .await
                }
                None => self.ask_for_words(&heard, signal).await,
            };
            if let Err(e) = asked {
                hooks.log(&format!("asking for the answer failed: {e}"));
            }
            if signal.aborted() {
                hooks.log("turn ended: stopped");
                return Ok(());
            }
            if heard.answered.get() {
                how = how.replacen("no words", "words", 1);
            } else {
                let line = self.own_line(heard.started.borrow().as_deref());
                hooks.say(&line, false).await;
                self.append(
                    json!({"role": "assistant", "content": [{"type": "text", "text": line}]}),
                )
                .map_err(AgentError::Other)?;
            }
            how.push_str(", asked again");
        }
        hooks.log(&format!("turn ended: {how}"));
        Ok(())
    }

    /// One more request of the same conversation with no tool to call. A tool call it sends anyway isn't run or kept.
    async fn ask_for_words(&self, hooks: &dyn Hooks, signal: &Signal) -> Result<(), AgentError> {
        self.append(json!({"role": "user", "content": [{"type": "text", "text": ANSWER_NUDGE}]}))
            .map_err(AgentError::Other)?;
        let local = self.local().is_some();
        // (A local model's reasoning is what makes it slow, and what ran out before.)
        self.no_think.set(local);
        let mut request = self.request();
        self.no_think.set(false);
        request["tool_choice"] = json!({"type": "none"});
        let api = self.st.borrow().api.clone();
        let started = Instant::now();
        let message = tokio::select! {
            r = api.create(&request, signal) => r,
            _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
        }
        .map_err(AgentError::Api)?;
        hooks.timing(
            started.elapsed().as_secs_f64(),
            message["usage"]["output_tokens"].as_u64().unwrap_or(0),
        );
        let mut content = message["content"].as_array().cloned().unwrap_or_default();
        if local {
            content = without_reasoning(&content);
        } else {
            let config = self.st.borrow().config.clone();
            hooks.cost(cost_of(
                message["model"].as_str().unwrap_or(""),
                &config.model,
                message.get("usage"),
            ));
        }
        content.retain(|b| b["type"] != "tool_use");
        let words: Vec<&str> = content
            .iter()
            .filter_map(|b| text_of(b).map(str::trim).filter(|t| !t.is_empty()))
            .collect();
        if words.is_empty() {
            return Ok(());
        }
        let words = words.join("\n\n");
        self.append(json!({"role": "assistant", "content": content}))
            .map_err(AgentError::Other)?;
        hooks.say(&words, false).await;
        Ok(())
    }

    /// What the app says when the model won't.
    fn own_line(&self, started: Option<&str>) -> String {
        match started {
            Some(job) => format!("I'm on it: {job}. I'll tell you when it's done."),
            None if self.job_running.get() => "I looked into it but didn't come up with an answer. The job I was on is still running; ask me again.".into(),
            None => "I looked into it but didn't come up with an answer. Please ask me again.".into(),
        }
    }
}

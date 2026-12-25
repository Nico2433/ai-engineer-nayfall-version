//! One turn of a model reached over an API.
use super::*;

impl Agent {
    pub(super) async fn api_turn(
        &self,
        start: TurnStart,
        hooks: &dyn Hooks,
        signal: &Signal,
    ) -> Result<End, AgentError> {
        let other = |e: String| AgentError::Other(e);
        let TurnStart {
            input, turn_start, ..
        } = start;
        let input = input.as_str();
        let mut json_retries = 0;
        let mut nudged = false;
        let mut cut_retried = false;
        // The request made shorter after the model called it too long: tried once a turn.
        let (mut shorter, mut cut_down) = (None, false);
        self.no_think.set(false);
        let mut nudges = 0;
        // This turn's calls that worked and failed, and how often one was repeated anyway.
        let mut repeated = Repeats::default();
        let mut repeats = 0;
        // Whether the owner got anything this turn: a give job finished (alone or as a steps job's step) or was started.
        let mut gave = input.contains("\"given\":");
        let mut inserted = input.contains("\"inserted\":");
        // Something will wake the AI later (a reminder, crafting or an active goal), so "I'll wait for it" is fine.
        let mut waking = false;
        // A request that so far got only words.
        let mut unanswered = asks_for_action(input);
        // Only thanks or a greeting: "I gave you 9 plates" is about earlier, not a claim to check.
        let spoken = spoken_lines(input);
        let greeting = !spoken.is_empty() && spoken.iter().all(|l| is_greeting(l));
        {
            let mut s = self.st.borrow_mut();
            s.jobs.woken(input);
            s.heard(input);
            for line in input.lines() {
                let done = line.strip_prefix("goal_done: ");
                if let Some(event) = done.or_else(|| line.strip_prefix("goal_blocked: ")) {
                    let goal_id = event.split_whitespace().next().unwrap_or("");
                    s.fresh_goals.remove(goal_id);
                    let Some(a) = &mut s.asked.automate else {
                        continue;
                    };
                    let ours = a.goals.iter().any(|g| g == goal_id);
                    a.goals.retain(|g| g != goal_id);
                    if done.is_some()
                        && let Some((item, _)) = event
                            .split_once('(')
                            .and_then(|(_, rest)| rest.split_once(')'))
                    {
                        if ours || a.target.covers(item) {
                            s.asked.automate = None;
                        } else if a.goals.is_empty() {
                            a.done_other = Some(item.to_string());
                        }
                    }
                }
            }
            // A finished give closes the request; an insert only one that asked for it (smelting inserts on the way).
            if gave || (inserted && s.asked.open_request == Some(true)) {
                s.asked.open_request = None;
            }
        }
        // The latest give that finished, from this turn's events or tool results.
        let mut given = last_give(input);
        // "This chest is yours": nudged until memory saves it (small models move the items and say it is theirs).
        if spoken
            .iter()
            .any(|l| l.starts_with("[Your owner says]") && gives_ownership(&strip_label(l)))
        {
            self.st.borrow_mut().asked.yours = true;
        }
        // An owner's "give me ..." stays open across turns until a give job runs.
        if !spoken.is_empty() && !greeting {
            if asks_for_items(input) {
                self.st.borrow_mut().asked.hand_over = true;
            } else if asks_for_action(input) {
                self.st.borrow_mut().asked.hand_over = false;
            }
            let count = one_time_count(input);
            if count.is_some() || asks_for_action(input) {
                self.st.borrow_mut().asked.one_time = count;
            }
            if asks_to_defend(input) {
                self.st.borrow_mut().asked.defend = Some(0);
            } else if asks_for_action(input) {
                self.st.borrow_mut().asked.defend = None;
            }
            let automate = automate_target(input);
            if automate.is_some() || asks_for_action(input) {
                self.st.borrow_mut().asked.automate = automate.map(Automate::new);
            }
            if asks_for_action(input) {
                let puts = spoken.iter().any(|l| {
                    rx!(
                        r"\b(put|insert|fill|feed|fuel|store|load)(s|ing|ting|ed)?\b",
                        i
                    )
                    .is_match(&strip_label(l))
                });
                self.st.borrow_mut().asked.open_request = Some(puts);
            }
        }
        loop {
            if signal.aborted() {
                return Ok(End::Done);
            }
            let started = std::time::Instant::now();
            let request = shorter.take().unwrap_or_else(|| self.request());
            if let Some(line) = self.take_shortened() {
                hooks.log(&line);
            }
            let api = self.st.borrow().api.clone();
            let reply = tokio::select! {
                r = api.create(&request, signal) => r,
                _ = signal.cancelled() => Err(ApiError::Other("aborted".into())),
            };
            let mut message = match reply {
                Ok(m) => m,
                Err(error) => {
                    if signal.aborted() {
                        return Ok(End::Done);
                    }
                    if error.kind() == FailureKind::Refused {
                        self.leave_out();
                    }
                    if error.kind() == FailureKind::TooLong && !cut_down {
                        cut_down = true;
                        shorter = self.shorter(&request);
                        if shorter.is_some() {
                            continue;
                        }
                    }
                    // A tool input that isn't valid JSON rejects the stream before anything was appended.
                    let retry = matches!(error, ApiError::Other(_)) && {
                        json_retries += 1;
                        json_retries - 1 < 2
                    };
                    if retry {
                        continue;
                    }
                    return Err(AgentError::Api(error));
                }
            };
            json_retries = 0;
            if message["stop_reason"] != "max_tokens" {
                self.no_think.set(false);
            }
            let usage_tokens = message["usage"]["output_tokens"].as_u64().unwrap_or(0);
            hooks.timing(started.elapsed().as_secs_f64(), usage_tokens);
            let (plain, small) = (self.plain_model().is_some(), self.small_model());
            if plain {
                let content: Vec<Value> =
                    message["content"].as_array().cloned().unwrap_or_default();
                message["content"] = Value::Array(text_tool_call(
                    &without_repeats(&without_reasoning(&content)),
                    &self.catalog,
                ));
            } else {
                let config = self.st.borrow().config.clone();
                hooks.cost(cost_of(
                    message["model"].as_str().unwrap_or(""),
                    &config.model,
                    message.get("usage"),
                ));
            }
            if message["stop_reason"] == "refusal" {
                self.leave_out();
                hooks.say("Sorry, I can't help with that one.", false).await;
                return Ok(End::Done);
            }
            let mut content: Vec<Value> =
                message["content"].as_array().cloned().unwrap_or_default();
            own_ids(&mut content, &mut call_ids(&self.st.borrow().messages));
            // Qwen3.5-9B sent ~290 identical calls in one reply: keep each distinct call once, and a few at most.
            let cut_id = (message["stop_reason"] == "max_tokens")
                .then(|| content.last().filter(|b| b["type"] == "tool_use"))
                .flatten()
                .map(|b| b["id"].clone());
            let (content, ignored) = limit_tool_calls(&content, small.then_some(MAX_TOOL_CALLS));
            let cut_id = cut_id.filter(|id| {
                content
                    .iter()
                    .any(|b| b["type"] == "tool_use" && &b["id"] == id)
            });
            if ignored > 0 {
                repeats += 1;
            }
            // Appended whole and never edited: thinking, compaction and fallback blocks included. A reply with nothing in
            // it isn't one.
            if !says_nothing(&content, self.st.borrow().config.sends_thinking()) {
                self.append(json!({"role": "assistant", "content": content}))
                    .map_err(other)?;
            }
            let tool_uses: Vec<&Value> =
                content.iter().filter(|b| b["type"] == "tool_use").collect();
            for block in &content {
                // A local model's thinking is its full raw reasoning, far too long for the chat window.
                if block["type"] == "thinking"
                    && !plain
                    && let Some(t) = block["thinking"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                {
                    hooks.say(t, true).await;
                }
                if let Some(t) = text_of(block).map(str::trim).filter(|t| !t.is_empty()) {
                    hooks.say(t, !tool_uses.is_empty()).await;
                }
            }
            if tool_uses.is_empty() {
                // Out of reply space before any text or tool call: say so, not nothing.
                let spoke = content
                    .iter()
                    .any(|b| text_of(b).is_some_and(|t| !t.trim().is_empty()));
                if !spoke && message["stop_reason"] == "max_tokens" {
                    // Qwen3.5-9B once spent all its output on reasoning: try once more, shorter.
                    if plain && !cut_retried && !signal.aborted() {
                        cut_retried = true;
                        self.append(json!({"role": "user", "content": [{"type": "text", "text": CUT_NUDGE}]}))
                            .map_err(other)?;
                        continue;
                    }
                    // Cut again with the owner's request still open: one more try with thinking off for this request.
                    if plain
                        && !self.no_think.get()
                        && !signal.aborted()
                        && (unanswered || self.st.borrow().asked.open_request.is_some())
                    {
                        self.no_think.set(true);
                        self.append(json!({"role": "user", "content": [{"type": "text", "text": CUT_NUDGE}]}))
                            .map_err(other)?;
                        continue;
                    }
                    self.no_think.set(false);
                    hooks.say("I ran out of room while thinking and didn't get to act. Try a simpler request.", false).await;
                }
                // Small local models often describe their plan and stop there, every turn. Remind them once to act.
                let said = straight(
                    &content
                        .iter()
                        .map(|b| text_of(b).unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                // They also claim to have handed items over after only gathering them.
                let counts = numbers_in(&said);
                let overclaimed = given.as_ref().is_some_and(|(g, _)| {
                    claims_given(&said) && !counts.contains(g) && counts.iter().any(|n| n > g)
                });
                // A job is running and the reply says it will be left to finish: neither nudge applies.
                let lets_finish = self.job_running.get() && lets_job_finish(&said);
                let hand_over = self.st.borrow().asked.hand_over;
                // Qwen3.5-9B automated an ingredient (lumber) and left the item asked for without a goal.
                let missing_goal = match &self.st.borrow().asked.automate {
                    Some(a) if a.goals.is_empty() && !said.contains('?') && !asks_owner(&said) => {
                        let wanted = a.target.name();
                        if let Some(done) = &a.done_other {
                            let wanted = match a.target {
                                Target::Item(_) => wanted.to_string(),
                                Target::Pack => {
                                    format!("{wanted} (goal with the pack's item name)")
                                }
                            };
                            Some(format!(
                                "[App] {done} is automated, but your owner asked to automate {wanted}: add a goal for {wanted} now."
                            ))
                        } else {
                            a.other.as_ref().map(|other| {
                                format!(
                                    "[App] Your owner asked to automate {wanted}, but your goal is for {other}. Call goal with {} (it researches and builds what {wanted} needs itself). If {other} is what they meant, just tell them.",
                                    a.target.goal_with()
                                )
                            })
                        }
                    }
                    _ => None,
                };
                let mut asks_goal = false;
                let nudge: Option<String> = if greeting {
                    None
                } else if overclaimed {
                    let (g, item) = given.clone().unwrap();
                    Some(give_count_nudge(g, &item))
                } else if claims_given(&said) && !gave {
                    Some(GIVE_NUDGE.into())
                } else if hand_over && !gave && !said.contains('?') {
                    Some(HAND_OVER_NUDGE.into())
                } else if claims_inserted(&said) && !inserted {
                    Some(INSERT_NUDGE.into())
                } else if self.st.borrow().asked.yours && self.catalog.find("memory").is_some() {
                    self.st.borrow_mut().asked.yours = false;
                    Some(YOURS_NUDGE.into())
                } else if missing_goal.is_some() {
                    asks_goal = true;
                    missing_goal
                } else if said.trim().is_empty()
                    && (!spoken.is_empty() || self.st.borrow().asked.open_request.is_some())
                    && !waking
                    && !self.job_running.get()
                {
                    // Qwen3.5-9B ended an owner's request after a lookup with only reasoning: nothing said, nothing running.
                    Some(SILENT_NUDGE.into())
                } else if announces_action(&said, &self.catalog)
                    && !waking
                    && !asks_owner(&said)
                    && !lets_finish
                {
                    Some(NUDGE.into())
                } else if unanswered && !said.contains('?') && !asks_owner(&said) && !lets_finish {
                    Some(REQUEST_NUDGE.into())
                } else {
                    None
                };
                // One nudge per reply streak without a tool call, a few per turn.
                if small
                    && !nudged
                    && nudges < MAX_NUDGES
                    && !signal.aborted()
                    && let Some(nudge) = nudge
                {
                    nudged = true;
                    nudges += 1;
                    if asks_goal && let Some(a) = &mut self.st.borrow_mut().asked.automate {
                        // Said once; the request itself stays open.
                        a.done_other = None;
                        a.other = None;
                    }
                    self.append(
                        json!({"role": "user", "content": [{"type": "text", "text": nudge}]}),
                    )
                    .map_err(other)?;
                    continue;
                }
                // Told the owner something with nothing left to wake it: the request is closed.
                if !said.trim().is_empty() && !waking && !self.job_running.get() {
                    self.st.borrow_mut().asked.open_request = None;
                }
                return Ok(if message["stop_reason"] == "max_tokens" {
                    End::Cut
                } else {
                    End::Done
                });
            }
            unanswered = false;
            nudged = false;
            let mut results: Vec<Value> = vec![];
            let mut job_started = false;
            // Why the job it keeps resending failed, once refusing it hasn't helped.
            let mut stuck: Option<String> = None;
            for block in tool_uses {
                let name = block["name"].as_str().unwrap_or("");
                let id = &block["id"];
                let tool_input = block.get("input").cloned().unwrap_or(Value::Null);
                if job_started && self.catalog.is_job(name, &tool_input) {
                    Self::push_tool_error(&mut results, id, ONE_JOB_A_REPLY.into());
                    continue;
                }
                // Qwen3.5-9B made things by hand for 36 calls instead of adding the goal, never replying so as to be
                // nudged. Refused once, like the goal below.
                if small && matches!(name, "craft" | "mine") {
                    let refusal = match &mut self.st.borrow_mut().asked.automate {
                        Some(a) if a.hand_refusals < MAX_HAND_REFUSALS => {
                            a.hand_refusals += 1;
                            let wanted = a.target.name();
                            Some(automate_by_hand(wanted, &a.target.goal_with(), false))
                        }
                        _ => None,
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                // Qwen3.5-9B hand-placed a foundry away from the lava, then crafted boilers, never adding the goal.
                // Refused a few times while no goal for the request exists.
                if small && builds_by_hand(name, &tool_input) {
                    let refusal = match &mut self.st.borrow_mut().asked.automate {
                        Some(a) if !a.goal_tried && a.place_refusals < MAX_PLACE_REFUSALS => {
                            a.place_refusals += 1;
                            let wanted = a.target.name();
                            Some(automate_by_hand(wanted, &a.target.goal_with(), true))
                        }
                        _ => None,
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                // Qwen3.5-9B placed gun turrets one by one (three of five overlapped) and said they were set up, never calling
                // fortify, which plans the ring, the ammo and the walls. Refused once while no fortify call has come.
                if name == "fortify" {
                    self.st.borrow_mut().asked.defend = None;
                }
                if small && defence_by_hand(name, &tool_input) {
                    let refused = {
                        let mut s = self.st.borrow_mut();
                        match s.asked.defend {
                            Some(n) if n < 1 => {
                                s.asked.defend = Some(n + 1);
                                true
                            }
                            _ => false,
                        }
                    };
                    if refused {
                        Self::push_tool_error(&mut results, id, DEFEND_BY_HAND.into());
                        continue;
                    }
                }
                // Small local models automate "make me 10 bricks" instead of making them. Refused once, and kept out of
                // `failed` so that insisting goes through.
                if small && let Some(item) = goal_add_item(name, &tool_input) {
                    let refused = self
                        .st
                        .borrow_mut()
                        .asked
                        .one_time
                        .take_if(|(_, wanted)| *wanted == item_name(item));
                    if let Some((count, wanted)) = refused {
                        Self::push_tool_error(&mut results, id, wanted_once(count, &wanted));
                        continue;
                    }
                }
                // Qwen3.5-9B cancelled its goal 30 seconds after adding it, and added it again. Refused once per goal; the
                // goal the owner asked for, a few times.
                if small && name == "goal" && tool_input["action"] == "cancel" {
                    let refusal = {
                        let s = &mut *self.st.borrow_mut();
                        let goal_id = tool_input["id"].as_str().unwrap_or("");
                        let fresh = s
                            .fresh_goals
                            .remove(goal_id)
                            .is_some_and(|added| added.elapsed() < FRESH_GOAL);
                        match &mut s.asked.automate {
                            _ if s.asked.owner_cancels => None,
                            Some(a) if a.goals.iter().any(|g| g == goal_id) => {
                                (a.cancel_refusals < MAX_CANCEL_REFUSALS).then(|| {
                                    a.cancel_refusals += 1;
                                    cancel_of_asked_goal(a.target.name())
                                })
                            }
                            _ => fresh.then(|| CANCEL_OF_FRESH_GOAL.to_string()),
                        }
                    };
                    if let Some(refusal) = refusal {
                        Self::push_tool_error(&mut results, id, refusal);
                        continue;
                    }
                }
                let refusal = self.st.borrow().refused_take_all(name, &tool_input);
                if let Some(refusal) = refusal {
                    Self::push_tool_error(&mut results, id, refusal.into());
                    continue;
                }
                // A call that failed fails the same way again within a turn.
                let is_job = self.catalog.is_job(name, &tool_input);
                if let Some(refusal) = repeated.refused(name, &tool_input, is_job) {
                    Self::push_tool_error(&mut results, id, refusal);
                    repeats += 1;
                    continue;
                }
                // Small local models resend a failed job unchanged every time its job_failed wakes them. Capable models
                // don't, and may know the game changed, so they're left alone.
                let job_key = call_key(name, &tool_input);
                if small && is_job {
                    let mut s = self.st.borrow_mut();
                    let before = s.jobs.failed.iter().find(|(k, _)| *k == job_key);
                    if let Some(reason) = before.map(|(_, r)| r.clone()) {
                        s.jobs.refused += 1;
                        Self::push_tool_error(
                            &mut results,
                            id,
                            already_sent(reason.trim_end_matches('.')),
                        );
                        if s.jobs.refused >= MAX_REFUSED_JOBS {
                            stuck = Some(reason);
                        }
                        continue;
                    }
                }
                let mut result = self.run_tool(block, cut_id.as_ref(), hooks, signal).await;
                // "Bring me 20 iron ore": small models mine it, get told to call give over 10, and go off adding goals
                // instead. With the owner waiting for items, the give runs in its place.
                let is_error = result
                    .get("is_error")
                    .is_some_and(|e| e == &Value::Bool(true));
                let content_text = result["content"].as_str().unwrap_or("").to_string();
                if name == "mine"
                    && is_error
                    && self.st.borrow().asked.hand_over
                    && rx!(r"^Not more than \d+ ").is_match(&content_text)
                    && tool_input["name"].is_string()
                {
                    let mut give_input = Map::new();
                    give_input.insert("item".into(), tool_input["name"].clone());
                    if let Some(c) = tool_input.get("count") {
                        give_input.insert("count".into(), c.clone());
                    }
                    let mut give_block = block.clone();
                    give_block["name"] = json!("give");
                    give_block["input"] = Value::Object(give_input);
                    let give = self
                        .run_tool(&give_block, cut_id.as_ref(), hooks, signal)
                        .await;
                    let give_text = match &give["content"] {
                        Value::String(s) => s.clone(),
                        other => wire::stringify(other),
                    };
                    let mut merged = give.clone();
                    merged["content"] = json!(format!(
                        "That's more than you mine by hand, so you called give instead: {give_text}"
                    ));
                    result = merged;
                    if !give
                        .get("is_error")
                        .is_some_and(|e| e == &Value::Bool(true))
                    {
                        gave = true;
                    }
                    self.st.borrow_mut().asked.hand_over = false;
                }
                let is_error = result
                    .get("is_error")
                    .is_some_and(|e| e == &Value::Bool(true));
                // A stop changes what can work (a refusal for being busy): earlier failures are asked again.
                if name == "stop" && !is_error {
                    repeated.stopped();
                    self.st.borrow_mut().jobs = JobMemory::default();
                }
                // (The mod's result says whether a job began, whatever the catalog expected of the call.)
                let started = !is_error
                    && result["content"]
                        .as_str()
                        .and_then(|t| serde_json::from_str::<Value>(t).ok())
                        .is_some_and(|r| started_job(&r));
                // A call the game never answered may have run: it isn't a failure to remember.
                let unheard = is_error
                    && result["content"]
                        .as_str()
                        .is_some_and(|t| t.starts_with(NO_ANSWER));
                {
                    let mut s = self.st.borrow_mut();
                    let text = result["content"].as_str().unwrap_or("");
                    if is_job && is_error {
                        if !signal.aborted() && !unheard {
                            s.jobs.fail(job_key.clone(), text);
                        }
                    } else if started {
                        s.jobs.running = Some(job_key);
                        s.jobs.refused = 0;
                    } else if !is_error
                        && !self.catalog.reads.contains(name)
                        && (name != "goal" || starts_goal(&tool_input))
                    {
                        s.jobs.changed();
                    }
                }
                if let Some(item) = goal_add_item(name, &tool_input) {
                    let goal: Value = result["content"]
                        .as_str()
                        .and_then(|t| serde_json::from_str(t).ok())
                        .unwrap_or_default();
                    let item = item_name(item);
                    let s = &mut *self.st.borrow_mut();
                    if let Some(a) = &mut s.asked.automate {
                        let pack = matches!(a.target, Target::Pack) && goal["lab_input"] == true;
                        if pack || a.target.covers(&item) {
                            a.hand_refusals = MAX_HAND_REFUSALS;
                            a.goal_tried = true;
                            if !is_error && goal["status"] == "COMPLETE" {
                                s.asked.automate = None;
                            } else if !is_error && goal["status"] != "BLOCKED" {
                                a.other = None;
                                a.done_other = None;
                                a.goals.extend(goal["id"].as_str().map(str::to_string));
                            }
                        } else if !is_error {
                            a.other = Some(item);
                        }
                    }
                }
                if name == "goal"
                    && !is_error
                    && tool_input["action"] == "cancel"
                    && let Some(a) = &mut self.st.borrow_mut().asked.automate
                {
                    a.goals.retain(|g| tool_input["id"] != g.as_str());
                }
                if name == "goal"
                    && !is_error
                    && let Some(goal) = result["content"]
                        .as_str()
                        .and_then(|t| serde_json::from_str::<Value>(t).ok())
                    && let Some(goal_id) = goal["id"].as_str()
                {
                    let mut s = self.st.borrow_mut();
                    if !goal_is_active(&goal) {
                        s.fresh_goals.remove(goal_id);
                    } else if goal_add_item(name, &tool_input).is_some()
                        && goal["already_planned"] != true
                    {
                        s.fresh_goals.insert(goal_id.to_string(), Instant::now());
                    }
                }
                if is_error && !unheard && result["content"].is_string() {
                    let text = result["content"].as_str().unwrap().to_string();
                    if let Some(more) = repeated.failed(name, &tool_input, &text) {
                        result["content"] = json!(format!("{text}{more}"));
                    }
                } else if !is_error {
                    repeated.worked(name, &tool_input);
                }
                if started {
                    job_started = true;
                }
                // (What is only queued hasn't happened.)
                let runs = |wanted: &str| {
                    let calls = calls_in(name, &tool_input);
                    name != "queue" && calls.iter().any(|(n, _)| *n == wanted)
                };
                let gives = runs("give");
                if gives && !is_error {
                    gave = true;
                }
                // Tried, even if refused: its error says what's missing, and nudging it to retry would loop.
                if gives {
                    let mut s = self.st.borrow_mut();
                    s.asked.hand_over = false;
                    s.asked.one_time = None;
                }
                if name == "memory" && !is_error {
                    self.st.borrow_mut().asked.yours = false;
                }
                if runs("insert") && !is_error {
                    inserted = true;
                }
                if let Some(text) = result["content"].as_str() {
                    given = last_give(text).or(given);
                }
                if (name == "remind_me" || name == "craft") && !is_error {
                    waking = true;
                }
                // A goal that was started or resumed runs on its own and reports with goal_done or goal_blocked.
                let active = result["content"]
                    .as_str()
                    .and_then(|t| serde_json::from_str(t).ok())
                    .is_some_and(|r: Value| goal_is_active(&r));
                if ((name == "goal" && starts_goal(&tool_input)) || name == "mine_patch")
                    && !is_error
                    && active
                {
                    waking = true;
                }
                results.push(result);
            }
            let news = hooks.take_messages();
            {
                let at = self.history_len();
                let mut s = self.st.borrow_mut();
                for text in &news {
                    s.heard(text);
                    s.spoken.push(Spoken {
                        at,
                        text: text.clone(),
                    });
                }
            }
            // Owner first in priority: their latest is the current request, other players' come before it.
            let ordered = by_priority(&news);
            for (i, text) in ordered.iter().enumerate() {
                let label = if i == ordered.len() - 1 {
                    "[New message: the current request]"
                } else {
                    "[New message]"
                };
                results.push(json!({"type": "text", "text": format!("{label} {text}")}));
            }
            if ignored > 0 {
                results.push(json!({"type": "text", "text": format!("[App] {ignored} of your tool calls in that reply were ignored (repeats, or more than {MAX_TOOL_CALLS}): one job at a time, one call per step.")}));
            }
            if let Err(e) = self.append(json!({"role": "user", "content": results})) {
                let mut s = self.st.borrow_mut();
                let heard = s.spoken.len() - news.len();
                s.spoken.truncate(heard);
                drop(s);
                hooks.give_back(news);
                return Err(other(e));
            }
            // A started job ends the turn: the job's event wakes the AI.
            if job_started && news.is_empty() {
                return Ok(End::Done);
            }
            if let Some(reason) = stuck
                && !job_started
                && news.is_empty()
            {
                self.st.borrow_mut().asked.open_request = None;
                let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
                hooks
                    .say(&format!("I'm stuck, so I stopped trying: {reason}"), false)
                    .await;
                return Ok(End::Limit);
            }
            // Still repeating after being told twice: end the turn rather than loop on.
            if repeats >= 3 && news.is_empty() {
                return Ok(End::Limit);
            }
            // A local model's turn is sent whole, except for the looks a newer one replaced: one that has filled most of its
            // context has those shortened in one batch (what is sent is what is counted), and ends only if that isn't enough.
            if let Some(local) = self.plain_model() {
                let limit = (self.local_budget(&local) as f64 * 0.8) as i64;
                let (mut used, batch) = {
                    let s = self.st.borrow();
                    compaction::in_turn(
                        &s.messages,
                        s.compaction,
                        turn_start,
                        limit,
                        &self.catalog.latest,
                    )
                };
                if let Some(b) = batch.filter(|b| b.after <= limit) {
                    self.st.borrow_mut().compaction = b.state;
                    *self.shortened.borrow_mut() = Some(format!(
                        "conversation shortened inside the turn: {} -> {} tokens (older looks left out, nothing deleted)",
                        b.before, b.after
                    ));
                    let _ = self.save();
                    used = b.after;
                }
                if used > limit {
                    let text = if self.local_room() < MIN_ROOM {
                        "My context filled up before I finished: my model has too little context for my instructions. Ask your owner to raise it (see the app's terminal). What should I do next?".to_string()
                    } else {
                        format!(
                            "This took so many steps that my context filled up before I finished, so I stopped.{} What should I do next?",
                            self.small_room()
                                .map(|(r, c)| room::hint(r, c))
                                .unwrap_or_default()
                        )
                    };
                    hooks.say(&text, false).await;
                    return Ok(End::Limit);
                }
            }
        }
    }
}

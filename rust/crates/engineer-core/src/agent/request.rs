//! What goes to the model: the request, a local model's window and its warm-up.
use super::*;

/// The context a local or OpenAI-compatible profile declares (None for any other backend or when it isn't set).
pub(super) fn context_of(config: &AgentConfig) -> Option<i64> {
    match ProviderKind::of(config.provider.as_deref()).server()? {
        Backend::Local => config.local.as_ref(),
        Backend::Openai => config.openai.as_ref(),
    }?
    .context
}

/// A local request without its messages: the same for every request, so Ollama can reuse it from its cache.
pub(super) fn local_prefix(
    local: &LocalModel,
    humor: Option<i64>,
    catalog: &Catalog,
    world: &str,
    cheats: bool,
) -> Prefix {
    let think = local.think != Some(false);
    let context = local.context.unwrap_or(LOCAL_CONTEXT);
    // Room for the reasoning too; it can run to a few thousand tokens.
    let output = local_output_tokens(context, think);
    Prefix {
        model: local.model.clone().unwrap_or_default(),
        max_tokens: output,
        system: system_prompt(world, humor, cheats),
        tools: catalog.local_tools(cheats),
        // budget_tokens is required by the format; Ollama ignores it.
        thinking: if think {
            json!({"type": "enabled", "budget_tokens": output - 1024})
        } else {
            json!({"type": "disabled"})
        },
    }
}

impl Agent {
    /// Whether `error` is the API's refusal of the effort `request` asked for: the next request leaves it out.
    pub(super) fn drop_refused_effort(&self, request: &Value, error: &ApiError) -> bool {
        let level = request["output_config"]["effort"].as_str();
        let (Some(level), ApiError::Failed(f)) = (level, error) else {
            return false;
        };
        if !crate::effort::refuses(&f.message) {
            return false;
        }
        *self.effort_refused.borrow_mut() = Some(level.to_string());
        true
    }

    pub(super) fn take_effort_line(&self) -> Option<String> {
        let mut held = self.effort_line.borrow_mut();
        std::mem::take(&mut held.1)
            .then(|| held.0.clone())
            .flatten()
    }

    /// The request the next response is asked for (what the provider receives).
    pub fn request(&self) -> Value {
        if let Some(local) = self.plain_model() {
            return self.local_request(&local);
        }
        let (config, world) = {
            let s = self.st.borrow();
            (s.config.clone(), s.world.clone())
        };
        let model = model_info(&config.model);
        let mut betas = vec!["compact-2026-01-12", "thinking-binding-controls-2026-08-01"];
        if model.updates {
            betas.push("thinking-display-updates-2026-08-18");
        }
        if model.fallback {
            betas.push("server-side-fallback-2026-07-01");
        }
        let mut thinking = Map::new();
        thinking.insert("type".into(), json!("adaptive"));
        if model.updates {
            thinking.insert("display".into(), json!("updates"));
        }
        thinking.insert(
            "block_binding".into(),
            json!({"prefix_mismatch_behavior": "drop_block"}),
        );
        let mut request = Map::new();
        request.insert("model".into(), json!(model.id));
        request.insert("max_tokens".into(), json!(32000));
        // The tools and system prompt never change, so they're cached for an hour.
        request.insert(
            "system".into(),
            json!([{"type": "text", "text": system_prompt(&world, config.manner.humor, self.cheats()), "cache_control": {"type": "ephemeral", "ttl": "1h"}}]),
        );
        request.insert(
            "tools".into(),
            Value::Array(self.offered().claude_tools(self.cheats())),
        );
        request.insert(
            "messages".into(),
            Value::Array(self.with_handoff(self.seen().0)),
        );
        request.insert("thinking".into(), Value::Object(thinking));
        // (Nothing: the model's own default.)
        let mut sent = crate::effort::decide(
            crate::effort::CLAUDE_API,
            model.id,
            config.effort.as_deref(),
        );
        if config.effort.is_some() && *self.effort_refused.borrow() == config.effort {
            sent.line = sent
                .level
                .take()
                .map(|l| crate::effort::refused_line(model.id, &l));
        }
        if sent.line != self.effort_line.borrow().0 {
            let fresh = sent.line.is_some();
            *self.effort_line.borrow_mut() = (sent.line.clone(), fresh);
        }
        if let Some(effort) = sent.level {
            request.insert("output_config".into(), json!({"effort": effort}));
        }
        // The growing conversation uses the default 5-minute cache (it must come after the 1-hour one).
        request.insert("cache_control".into(), json!({"type": "ephemeral"}));
        // Every request resends the whole conversation, so summarize it well before the 150K default.
        request.insert("context_management".into(), json!({"edits": [{"type": "compact_20260112", "trigger": {"type": "input_tokens", "value": COMPACT_AT}}]}));
        if model.fallback {
            request.insert("fallbacks".into(), json!("default"));
        }
        request.insert("betas".into(), json!(betas));
        Value::Object(request)
    }

    /// A plain request: no caching, betas or compaction. Thinking is the player's choice (`local.think`).
    pub(super) fn local_request(&self, local: &LocalModel) -> Value {
        let (humor, world) = {
            let s = self.st.borrow();
            (s.config.manner.humor, s.world.clone())
        };
        let mut request = prefix_value(&local_prefix(
            local,
            humor,
            &self.offered(),
            &world,
            self.cheats(),
        ));
        request["messages"] = Value::Array(self.local_messages(local));
        if self.no_think.get() {
            request["thinking"] = json!({"type": "disabled"});
        }
        request
    }

    /// What a local model is sent: the conversation from the compaction's cut, its older snapshots shortened, after the
    /// summary of what was cut (or of what a model switch handed over). Passing the high-water mark moves the cut and the
    /// shortening in one batch, saved with the conversation and logged once; until the next batch the bytes stay put.
    pub(super) fn local_messages(&self, local: &LocalModel) -> Vec<Value> {
        let context = local.context.unwrap_or(LOCAL_CONTEXT);
        let room = self.local_budget(local);
        let budget = (room - tokens(&self.handoff_summary())).max(MIN_ROOM / 2);
        let cap = compaction::summary_chars(context, room) / 3 + 1;
        // What didn't happen (an older save was loaded after it) is neither sent nor summarized.
        let (messages, spoken, done) = self.seen();
        let batch = compaction::plan(
            &messages,
            self.st.borrow().compaction,
            budget,
            cap,
            &self.catalog.latest,
        );
        if let Some(b) = batch {
            self.st.borrow_mut().compaction = b.state;
            *self.shortened.borrow_mut() = Some(format!(
                "conversation shortened: {} -> {} tokens (older part summarized, nothing deleted)",
                b.before, b.after
            ));
            let _ = self.save();
        }
        let state = self.st.borrow().compaction;
        let cut = compaction::cut_of(&messages, state);
        let summary = if cut == 0 {
            self.handoff_summary()
        } else {
            let s = self.st.borrow();
            let kept = compaction::Kept {
                handoff: &s.handoff,
                spoken: &spoken,
                spoken_from: s.spoken_from,
                done: &done,
            };
            compaction::shortened_summary(&messages, cut, &kept, context, room)
        };
        Self::with_summary(
            compaction::window(&messages, state, &self.catalog.latest),
            summary,
        )
    }

    /// The log line for the conversation having been shortened since the last call, if it was.
    pub fn take_shortened(&self) -> Option<String> {
        self.shortened.borrow_mut().take()
    }

    /// Loads a local model on this computer's server and caches its prompt and tools; None for other backends.
    pub fn warm_up_request(&self) -> Option<Value> {
        let local = self
            .plain_model()
            .filter(|_| self.small_model() && !self.paid())?;
        let (humor, world) = {
            let s = self.st.borrow();
            (s.config.manner.humor, s.world.clone())
        };
        let mut request = prefix_value(&local_prefix(
            &local,
            humor,
            &self.offered(),
            &world,
            self.cheats(),
        ));
        request["max_tokens"] = json!(1);
        request["messages"] = json!([{"role": "user", "content": "hi"}]);
        Some(request)
    }

    pub async fn warm_up(&self) -> Option<Result<(), ApiError>> {
        let request = self.warm_up_request()?;
        let api = self.st.borrow().api.clone();
        Some(api.create(&request, &Signal::new()).await.map(|_| ()))
    }

    /// The tokens a local model has for the conversation, never under MIN_ROOM.
    pub(super) fn local_budget(&self, local: &LocalModel) -> i64 {
        let context = local.context.unwrap_or(LOCAL_CONTEXT);
        let window = (context - local_output_tokens(context, local.think != Some(false))) as f64;
        let over = window - window / self.dense.get();
        (self.local_room_with(local, &self.world_text()) - over as i64).max(MIN_ROOM)
    }

    /// The model says `request` is too long: its tokens are taken to be more than estimated from now on. The shorter request, or
    /// None when nothing more can be left out.
    pub(super) fn shorter(&self, request: &Value) -> Option<Value> {
        self.plain_model()?;
        for _ in 0..4 {
            self.dense.set(self.dense.get() * 1.4);
            let next = self.request();
            if next["messages"] != request["messages"] {
                return Some(next);
            }
        }
        None
    }

    /// (room, context) of a local model whose room for the conversation is small (room.rs); None for any other backend.
    pub fn small_room(&self) -> Option<(i64, i64)> {
        let context = self.plain_model()?.context.unwrap_or(LOCAL_CONTEXT);
        let room = self.local_room();
        room::is_small(room, context).then_some((room.max(0), context))
    }

    /// The estimated room for the conversation, which can be tiny or negative with a small context and thinking on.
    pub fn local_room(&self) -> i64 {
        match self.plain_model() {
            Some(l) => self.local_room_with(&l, &self.world_text()),
            None => i64::MAX,
        }
    }

    pub fn local_room_with(&self, local: &LocalModel, world: &str) -> i64 {
        let humor = self.st.borrow().config.manner.humor;
        let p = local_prefix(local, humor, &self.offered(), world, self.cheats());
        local.context.unwrap_or(LOCAL_CONTEXT)
            - p.max_tokens
            - tokens(&p.system)
            - tokens(&wire::stringify(&Value::Array(p.tools)))
    }
}

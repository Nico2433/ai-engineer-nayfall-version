//! The engineers hosted as the mod's roster says: new, gone and shut down.
use super::*;

impl Supervisor {
    /// Notes a game tick seen in a response. The connection is ordered, so one lower than any seen before means an earlier point of
    /// the save was loaded, whichever response it came in.
    pub(super) fn observe(&self, tick: i64) {
        if tick < self.max_tick.get() {
            if self.rewound_to.get().is_none_or(|t| tick < t) {
                self.rewound_to.set(Some(tick));
            }
        } else if self.rewound_to.get().is_none() {
            self.max_tick.set(tick);
        }
    }

    pub(super) async fn reconcile(self: &Rc<Self>, roster: &Roster) {
        let wanted: Vec<i64> = roster.engineers.iter().map(|e| e.id).collect();
        let gone: Vec<i64> = self
            .ids()
            .into_iter()
            .filter(|id| !wanted.contains(id))
            .collect();
        for id in gone {
            self.remove(id, "removed").await;
        }
        for entry in &roster.engineers {
            if let Some(h) = self.host(entry.id) {
                *h.ident.borrow_mut() = (entry.number, entry.name.clone());
            }
            let waiting = (self.unmade.borrow().get(&entry.id))
                .is_some_and(|u| std::time::Instant::now() < u.again);
            if self.host(entry.id).is_none() && !waiting {
                match self.spawn(roster, entry).await {
                    Ok(()) => {
                        self.unmade.borrow_mut().remove(&entry.id);
                    }
                    Err(e) => self.put_off(entry, e),
                }
            }
        }
    }

    /// Making an engineer failed: the next try waits twice as long as the last, and the same reason is said once.
    fn put_off(&self, entry: &RosterEntry, why: String) {
        let (first, longest) = UNMADE_WAITS;
        let before = self.unmade.borrow_mut().remove(&entry.id);
        if before.as_ref().is_none_or(|u| u.why != why) {
            self.say(&format!(
                "engineer #{} {}: couldn't start: {why}",
                entry.number, entry.name
            ));
        }
        let wait = before.map_or(std::time::Duration::from_secs(first), |u| {
            (u.wait * 2).min(std::time::Duration::from_secs(longest))
        });
        let again = std::time::Instant::now() + wait;
        let unmade = Unmade { again, wait, why };
        self.unmade.borrow_mut().insert(entry.id, unmade);
    }

    pub(super) async fn spawn(
        self: &Rc<Self>,
        roster: &Roster,
        entry: &RosterEntry,
    ) -> Result<(), String> {
        let session = roster
            .session
            .clone()
            .unwrap_or_else(|| self.session.borrow().clone().unwrap_or_default());
        let key = engineer_key(&session, roster.owner, entry.id);
        // Its model first: a saved one that isn't found yet (the first look at the machine isn't done) holds the engineer back, with
        // nothing else made for it meanwhile.
        let (backend, own, missing) = match self.initial_backend(&key, entry).await {
            Start::Wait => return Ok(()),
            Start::Ready(b, own) => (b, own, None),
            Start::Unavailable(b, name) => (b, true, Some(name)),
        };
        self.spawn_wait.borrow_mut().remove(&entry.id);
        let game = self.bridge.engineer(entry.id, roster.pairing);
        if entry.number == 1 {
            let legacy = roster.engineers.iter().filter(|e| e.legacy).count();
            match adopt_legacy(
                &self.env.conversations,
                &session,
                roster.owner,
                &key,
                entry,
                legacy,
            ) {
                Adoption::Adopted => self.say(&format!(
                    "engineer #1 {}: took over the conversation of this save",
                    entry.name
                )),
                Adoption::Ambiguous(why) => self.say(&format!(
                    "engineer #1 {}: the old conversation of this save is left as it is: {why}",
                    entry.name
                )),
                Adoption::None => {}
            }
        }
        let world_game: Rc<dyn Game> = Rc::new(Observed {
            inner: game.clone(),
            sup: Rc::downgrade(self),
        });
        let here = world_game.world().await.ok();
        let world: Option<WorldFacts> = match &here {
            Some(w) => {
                let tips = world_game.tips().await.unwrap_or_default();
                Some(world_facts(
                    &w.world,
                    w.brief.clone(),
                    Some(fit_tips(&tips, TIP_MAX, TIPS_MAX)),
                ))
            }
            None => None,
        };
        let agent = Rc::new(Agent::new(
            backend.api.clone(),
            backend.settings.clone(),
            &self.env.conversations,
            &key,
            self.env.catalog.clone(),
            world,
            backend.cli.clone(),
        )?);
        let state_file = self.env.conversations.join(format!("{key}.state"));
        let (_, lost_state) = fsx::read_or_set_aside(&state_file, FileStore::read)?;
        if let Some(lost) = &agent.lost {
            let line = format!("{lost}. Its earlier conversation is there: it begins a new one.");
            self.say(&format!("#{} {}: {line}", entry.number, entry.name));
            let _ = world_game.log(&line).await;
        }
        if let Some(lost) = lost_state {
            self.say(&format!(
                "#{} {}: {lost}. What waited for its next turn is there, and isn't done.",
                entry.number, entry.name
            ));
        }
        agent.set_map_cheats(roster.cheats_allowed);
        let warm_task = self.env.warm.as_ref().and_then(|warm| warm(&agent));
        if !self.warned_room.get() {
            self.warned_room.set(true);
            if let Some(w) = room_warning(&agent, &self.env.settings_path) {
                self.say(&w);
                let _ = world_game.log(&w).await;
            }
        }
        let ident = Rc::new(RefCell::new((entry.number, entry.name.clone())));
        let prefix = {
            let (ident, id) = (ident.clone(), entry.id);
            let me = Rc::downgrade(self);
            move |line: &str| -> String {
                let size = me
                    .upgrade()
                    .map(|s| s.hosts.borrow().len().max(1))
                    .unwrap_or(1);
                let label = if size > 1 {
                    let (number, name) = &*ident.borrow();
                    crate::events::label(*number, name, id)
                } else {
                    String::new()
                };
                format!("{label}{line}")
            }
        };
        let log: Log = {
            let (out, prefix) = (self.env.log.clone(), prefix.clone());
            Rc::new(move |line: &str| out(&prefix(line)))
        };
        let doing: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let on_status: Option<Log> = {
            let (f, prefix, doing) = (self.env.on_status.clone(), prefix.clone(), doing.clone());
            Some(Rc::new(move |line: &str| {
                *doing.borrow_mut() = line.to_string();
                if let Some(f) = &f {
                    f(&prefix(line));
                }
            }))
        };
        let runner = Runner::new(
            world_game,
            agent.clone(),
            RunnerOptions {
                log: Some(log),
                on_status,
                store: Some(Box::new(FileStore(state_file))),
                profiles: Some(self.switcher.clone()),
            },
        );
        if let Some(w) = &here {
            runner.seed_world(
                w.world["surface"].as_str().map(String::from),
                w.world_rev,
                w.status.clone(),
            );
        }
        let model = backend.name.clone();
        if missing.is_some() {
            runner.hold(true);
        }
        self.hosts.borrow_mut().insert(
            entry.id,
            Rc::new(Host {
                id: entry.id,
                ident,
                game,
                agent,
                runner,
                key,
                warm: RefCell::new(warm_task),
                doing,
                model: RefCell::new(model),
                follows: Cell::new(!own),
                switch: RefCell::new(None),
                taken: Cell::new(None),
                deferred: Cell::new(None),
                model_error: RefCell::new(String::new()),
                missing: RefCell::new(missing.clone()),
            }),
        );
        self.say(&format!(
            "engineer #{} {} (id {}) is here",
            entry.number, entry.name, entry.id
        ));
        if let Some(name) = missing {
            // (Never the default in its place without a word: it waits, on hold, for the owner to choose.)
            let line = format!(
                "Its model {name} isn't available now (not found, or its key is gone), so it waits: choose another for it (/ai model <name>, or `model set --engineer {} <model>`), or `model set --engineer {} default`.",
                entry.id, entry.id
            );
            self.say(&format!("#{} {}: {line}", entry.number, entry.name));
            let h = self.hosts.borrow().get(&entry.id).cloned();
            if let Some(h) = h {
                self.tell_model(&h, None, Some(&line)).await;
            }
        }
        Ok(())
    }

    /// Lets one engineer go for good: the game scope is revoked first (nothing a late reply says reaches the game), its turn
    /// aborted (a request waiting for the model leaves the queue) and drained, and its conversation forgotten.
    pub async fn remove(&self, id: i64, why: &str) {
        self.spawn_wait.borrow_mut().remove(&id);
        self.unmade.borrow_mut().remove(&id);
        let Some(host) = self.hosts.borrow_mut().remove(&id) else {
            return;
        };
        host.game.revoke();
        host.set_warm(None);
        let _ = host.runner.shutdown().await;
        host.agent.forget_cli_homes();
        forget_files(&self.env.conversations, &host.key);
        self.say(&format!(
            "engineer #{} {} (id {}) {why}: its conversation is closed",
            host.number(),
            host.name(),
            host.id
        ));
        self.report();
    }

    /// Lets every engineer go but keeps their conversations (the pairing or the save changed, the session ended).
    pub async fn drop_all(&self, why: &str) {
        self.drop_all_with(why, false).await;
    }

    /// `forget_state`: their saved state goes too (cursors, queued work, resume markers), so none of it is believed again.
    pub(super) async fn drop_all_with(&self, why: &str, forget_state: bool) {
        self.spawn_wait.borrow_mut().clear();
        self.unmade.borrow_mut().clear();
        let hosts: Vec<Rc<Host>> = std::mem::take(&mut *self.hosts.borrow_mut())
            .into_values()
            .collect();
        for h in &hosts {
            h.game.revoke();
            h.set_warm(None);
            // (All of them now: none goes on asking its model while another one's turn is waited for.)
            h.runner.close();
        }
        for h in hosts {
            let _ = h.runner.shutdown().await;
            if forget_state {
                let _ =
                    std::fs::remove_file(self.env.conversations.join(format!("{}.state", h.key)));
            }
        }
        self.say(&format!("engineers let go: {why}"));
    }

    /// The session ends: every runner stopped, the pending switch kept for the next one.
    pub async fn shutdown(&self) {
        self.drop_all("the session ended").await;
    }

    /// A line in the owner's game log, through the first engineer hosted (no engineer: nothing to say it through).
    pub(super) async fn tell_owner(&self, text: &str) {
        let game = self.hosts.borrow().values().next().map(|h| h.game.clone());
        if let Some(g) = game {
            let _ = g.log(text).await;
        }
    }
}

/// An engineer's game as its runner sees it, with every poll's tick noted by the supervisor (a rewind can show in any engineer's poll).
pub(super) struct Observed {
    pub(super) inner: Rc<dyn EngineerGame>,
    pub(super) sup: std::rc::Weak<Supervisor>,
}

#[async_trait(?Send)]
impl Game for Observed {
    async fn poll(
        &self,
        after: i64,
        o: engineer_core::game::PollOptions,
    ) -> Result<engineer_core::game::Poll, String> {
        let poll = self.inner.poll(after, o).await?;
        if let (Some(t), Some(sup)) = (poll.tick, self.sup.upgrade()) {
            sup.observe(t);
        }
        Ok(poll)
    }
    async fn say(&self, text: &str, progress: bool) -> Result<(), String> {
        self.inner.say(text, progress).await
    }
    async fn status(&self, text: &str, busy: &str) -> Result<(), String> {
        self.inner.status(text, busy).await
    }
    async fn log(&self, text: &str) -> Result<(), String> {
        self.inner.log(text).await
    }
    async fn tool(
        &self,
        name: &str,
        args: &Value,
    ) -> Result<engineer_core::agent::ToolResult, String> {
        self.inner.tool(name, args).await
    }
    async fn world(&self) -> Result<engineer_core::game::WorldReply, String> {
        self.inner.world().await
    }
    async fn tips(&self) -> Result<Vec<engineer_core::tips::Tip>, String> {
        self.inner.tips().await
    }
}

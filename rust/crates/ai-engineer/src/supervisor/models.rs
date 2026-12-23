//! Which model each engineer runs: requests, saved settings and switches.
use super::*;

impl Supervisor {
    /// The new default asked for and not made yet.
    pub fn pending_model(&self) -> Option<String> {
        self.pending_model.borrow().clone()
    }

    /// A new default model asked for (the console's `model <name>`, the game's `/ai model default`): it is prepared and saved, and
    /// the engineers that follow it switch at their own turn boundaries (each history handed over by its own agent); the ones with
    /// a model of their own stay. `pairing`: an in-game choice, bound to the pairing it was made under.
    pub fn request_model(&self, name: &str, pairing: Option<i64>) {
        *self.pending_model.borrow_mut() = Some(name.to_string());
        self.pending_pairing.set(pairing);
        // (An in-game choice is also bound to the save it was made in.)
        *self.pending_session.borrow_mut() = pairing.and_then(|_| self.session.borrow().clone());
    }

    /// A request carried over from an earlier session (its pairing and save kept, checked against this one's first roster).
    pub fn restore_request(&self, name: &str, pairing: Option<i64>, session: Option<String>) {
        self.request_model(name, pairing);
        *self.pending_session.borrow_mut() = session;
    }

    /// The pending switch (the one a request typed meanwhile left behind), for the next session.
    pub fn pending_request(&self) -> Option<(String, Option<i64>, Option<String>)> {
        self.pending_model.borrow().clone().map(|n| {
            (
                n,
                self.pending_pairing.get(),
                self.pending_session.borrow().clone(),
            )
        })
    }
}

impl Supervisor {
    /// The settings of the model in use were saved in Model & keys (another process wrote config.json): the default is made again
    /// from them, and the engineers that run it take them at the end of their turn (the existing switch, its history handed
    /// over as for any switch). Another model chosen there becomes the default the usual way.
    pub(crate) async fn apply_saved_settings(&self) {
        let Some(change) = self.switcher.reload() else {
            return;
        };
        let default = self.switcher.default_name();
        // Another model chosen as the active one becomes the default the usual way (its followers switch with it).
        let default_moves = change.active != default;
        if default_moves && self.pending_model.borrow().as_deref() != Some(change.active.as_str()) {
            self.say(&format!(
                "model: {} was chosen in Model & keys; switching as each turn ends",
                change.active
            ));
            self.request_model(&change.active, None);
        }
        if !default_moves
            && change.changed.contains(&default)
            && let Err(e) = self.switcher.remake_current().await
        {
            self.say(&format!(
                "model: the saved settings changed but couldn't be applied ({e}); Stop and Start the app to apply them"
            ));
            return;
        }
        // Every engineer whose profile changed (its own or the default's it follows) takes the new settings as its turn ends; one
        // with a switch of its own already waiting keeps it (the switch makes its backend from the saved settings anyway).
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        let mut told = false;
        for h in hosts {
            let name = h.model.borrow().clone();
            let waiting = h.switch.borrow().as_ref().is_some_and(|s| !s.refresh);
            if !change.changed.contains(&name)
                || h.missing.borrow().is_some()
                || waiting
                || (default_moves && h.follows.get())
            {
                continue;
            }
            if !told {
                self.say("model: its saved settings (context, thinking, address) changed; each engineer takes them as its turn ends");
                told = true;
            }
            h.set_switch(HostSwitch {
                name,
                own: !h.follows.get(),
                request: None,
                refresh: true,
            });
        }
    }

    /// The default model asked for: prepared and saved now (no engineer's turn is needed for that); the engineers that follow the
    /// default then switch each at its own turn boundary. If it can't be prepared or saved, the old default stays and the owner is
    /// told why.
    pub(super) async fn drive_default(&self) {
        let Some(name) = self.pending_model.borrow().clone() else {
            return;
        };
        let clear = || {
            *self.pending_model.borrow_mut() = None;
            self.pending_pairing.set(None);
            *self.pending_session.borrow_mut() = None;
        };
        let backend = match self.switcher.prepare(&name).await {
            Ok(b) => b,
            Err(e) => {
                clear();
                self.say(&format!(
                    "model: couldn't make {name} the default, it stays {}: {e}",
                    self.switcher.default_name()
                ));
                return;
            }
        };
        if let Err(e) = self.switcher.commit(&backend).await {
            clear();
            self.say(&format!(
                "model: couldn't make {name} the default, it stays {}: {e}",
                self.switcher.default_name()
            ));
            return;
        }
        clear();
        self.say(&format!(
            "model: the default is now {}; engineers without a model of their own switch as each turn ends",
            backend.label
        ));
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        for h in hosts {
            if !h.follows.get() {
                continue;
            }
            let own_switch = h.switch.borrow().as_ref().is_some_and(|s| s.own);
            if own_switch {
                continue;
            }
            if *h.model.borrow() == name {
                // (Back to what it runs: a switch still waiting for its turn to end is no longer needed.)
                if h.switch.borrow().is_some() {
                    h.end_switch();
                    self.tell_model(&h, None, None).await;
                }
            } else {
                h.set_switch(HostSwitch {
                    name: name.clone(),
                    own: false,
                    request: None,
                    refresh: false,
                });
            }
        }
    }

    /// Every engineer with a switch asked for stops starting turns (from the moment it was asked), finishes the one it is in, and
    /// then, between turns, takes the backend (its history handed over by its own agent; the others' are not touched). Saving the
    /// choice is part of the switch: if it can't be saved the engineer is put back as it was. A failure keeps its old model, its
    /// history and settings, and says why. The game's request is acknowledged only now.
    pub(super) async fn drive_hosts(&self) {
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        for h in hosts {
            let Some(mut sw) = h.switch.borrow().clone() else {
                continue;
            };
            // What it follows is the default as it is now, whatever it was when the switch was asked.
            if !sw.own {
                sw.name = self.switcher.default_name();
                h.switch.borrow_mut().as_mut().unwrap().name = sw.name.clone();
            }
            let same_choice = h.follows.get() == !sw.own && h.missing.borrow().is_none();
            if *h.model.borrow() == sw.name && same_choice && !sw.refresh {
                // Nothing to change (A, then B, then A again while it was busy): no handoff, no wait.
                h.end_switch();
                self.tell_model(&h, sw.request, None).await;
                continue;
            }
            h.runner.hold(true);
            if h.runner.busy() {
                continue; // (drained in a later round)
            }
            // Already on it: only whose choice it is changes (its own, or the default's it follows), with no handoff at all.
            if *h.model.borrow() == sw.name && !sw.refresh {
                match self.persist_choice(&h, &sw) {
                    Ok(()) => {
                        h.follows.set(!sw.own);
                        *h.missing.borrow_mut() = None;
                        h.end_switch();
                        self.tell_model(&h, sw.request, None).await;
                    }
                    Err(e) => self.fail_switch(&h, &sw, &e).await,
                }
                continue;
            }
            let staged = match self.switcher.prepare(&sw.name).await {
                Ok(backend) => h
                    .runner
                    .begin_switch(&backend)
                    .map(|(before, outcome)| (backend, before, outcome)),
                Err(e) => Err(e),
            };
            match staged {
                Ok((backend, before, outcome)) => {
                    // (The choice is saved before the switch is believed: if it can't be, the history goes back as it was.)
                    if let Err(e) = self.persist_choice(&h, &sw) {
                        if let Err(undo) = h.runner.rollback_switch(before) {
                            self.say(&format!(
                                "model: #{} {}'s conversation file couldn't be put back ({undo}); it goes on with it in memory",
                                h.number(), h.name()
                            ));
                        }
                        self.fail_switch(&h, &sw, &e).await;
                        continue;
                    }
                    h.runner.finish_switch(&backend, outcome);
                    if let Some(warm) = &self.env.warm {
                        h.set_warm(warm(&h.agent));
                    }
                    *h.model.borrow_mut() = sw.name.clone();
                    h.follows.set(!sw.own);
                    *h.missing.borrow_mut() = None;
                    if sw.refresh {
                        let room = h.agent.local_room();
                        self.say(&format!(
                            "#{} {}: settings applied; about {} tokens of room for the conversation",
                            h.number(),
                            h.name(),
                            room.max(0)
                        ));
                    }
                    h.end_switch();
                    self.tell_model(&h, sw.request, None).await;
                }
                Err(e) => self.fail_switch(&h, &sw, &e).await,
            }
        }
    }

    /// Keeps an engineer's choice beside its conversation: its own model is written, following the default removes the file (a file
    /// that is already absent is fine; one that can't be removed or written is a failure).
    pub(super) fn persist_choice(&self, h: &Rc<Host>, sw: &HostSwitch) -> Result<(), String> {
        let path = model_file(&self.env.conversations, &h.key);
        if sw.own {
            fsx::write_atomic(&path, sw.name.as_bytes(), fsx::Mode::Private)
                .map_err(|e| format!("its choice couldn't be saved ({e})"))
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("its saved choice couldn't be removed ({e})")),
            }
        }
    }

    /// A switch that didn't happen: the engineer is as it was, the owner and the mod are told why, and the request is answered.
    pub(super) async fn fail_switch(&self, h: &Rc<Host>, sw: &HostSwitch, why: &str) {
        h.end_switch();
        let line = format!(
            "model: couldn't switch to {}, still on {}: {why}",
            sw.name,
            if h.missing.borrow().is_some() {
                "nothing (waiting for a choice)".to_string()
            } else {
                h.model.borrow().clone()
            }
        );
        self.say(&format!("#{} {}: {line}", h.number(), h.name()));
        self.tell_model(h, sw.request, Some(&line)).await;
    }

    /// Tells the mod what model engineer `h` runs on and what it is switching to (engineer scope), acknowledging the request
    /// `ack`; `error`: why a switch didn't happen (said in its chat). One failure is said once.
    pub(super) async fn tell_model(&self, h: &Rc<Host>, ack: Option<i64>, error: Option<&str>) {
        let mut p = serde_json::Map::new();
        // (A model that can't be made is told as it is, marked unavailable: never the default it waits on in its place.)
        if let Some(name) = h.missing.borrow().as_ref() {
            p.insert("active".into(), json!(name));
            p.insert("unavailable".into(), json!(true));
        } else if !h.follows.get() {
            p.insert("active".into(), json!(&*h.model.borrow()));
        }
        if let Some(s) = h.switch.borrow().as_ref() {
            p.insert("pending".into(), json!(s.name));
        }
        if let Some(a) = ack {
            p.insert("ack".into(), json!(a));
        }
        if let Some(e) = error {
            p.insert("error".into(), json!(e));
        }
        match self.bridge.engineer_model(h.id, &Value::Object(p)).await {
            Ok(()) => h.model_error.borrow_mut().clear(),
            Err(e) => {
                let message = format!(
                    "#{} {}: couldn't tell the game its model: {e}",
                    h.number(),
                    h.name()
                );
                if message != *h.model_error.borrow() {
                    self.say(&message);
                }
                *h.model_error.borrow_mut() = message;
            }
        }
    }

    /// Where engineer `entry` starts: the model it chose (kept beside its conversation) or the one the game last confirmed for it (if
    /// they differ, the game's: it is what the owner sees), else the app's default. A name from before an update is mapped to the
    /// model it stands for now. One that can't be made while the first look at the machine isn't done waits (bounded); after that it
    /// is unavailable: the engineer is made but stays on hold until it is given a model, never silently the default.
    pub(super) async fn initial_backend(&self, key: &str, entry: &RosterEntry) -> Start {
        let file = read_model(&self.env.conversations, key);
        let game = entry.model_active.clone();
        let wanted = match (&file, &game) {
            (Some(f), Some(g)) if f != g => {
                self.say(&format!(
                    "#{} {}: its saved model ({f}) and the game's ({g}) differ; the game's is used",
                    entry.number, entry.name
                ));
                game.clone()
            }
            (Some(f), _) => Some(f.clone()),
            (None, g) => g.clone(),
        };
        let Some(name) = wanted else {
            return Start::Ready(self.switcher.current(), false);
        };
        if name == self.switcher.default_name() {
            self.keep_choice(key, &name);
            return Start::Ready(self.switcher.current(), true);
        }
        let mut last = match self.switcher.prepare(&name).await {
            Ok(b) => {
                self.keep_choice(key, &name);
                return Start::Ready(b, true);
            }
            Err(e) => e,
        };
        // A name from before an update: the one model it stands for now.
        if let Some(now) = self.switcher.alias(&name)
            && self
                .switcher
                .catalog()
                .is_some_and(|c| c.iter().any(|p| p.name == now))
        {
            match self.switcher.prepare(&now).await {
                Ok(b) => {
                    self.keep_choice(key, &now);
                    return Start::Ready(b, true);
                }
                Err(e) => last = e,
            }
        }
        if !self.switcher.detection_ready() {
            let since = *self
                .spawn_wait
                .borrow_mut()
                .entry(entry.id)
                .or_insert_with(std::time::Instant::now);
            if since.elapsed() < self.defer_limit.get() {
                return Start::Wait;
            }
        }
        self.say(&format!(
            "#{} {}: its model {name} can't be used ({last})",
            entry.number, entry.name
        ));
        Start::Unavailable(self.switcher.current(), name)
    }

    /// Writes the choice beside the conversation when it isn't there (healing a lost file; a failure is not the start's to refuse).
    pub(super) fn keep_choice(&self, key: &str, name: &str) {
        if read_model(&self.env.conversations, key).as_deref() != Some(name) {
            let _ = fsx::write_atomic(
                &model_file(&self.env.conversations, key),
                name.as_bytes(),
                fsx::Mode::Private,
            );
        }
    }

    /// Asks that engineers switch to `name` (the console's `model set --engineer <id|#n>` and `--all`): each at its own turn
    /// boundary, the model its own from then on. Returns the engineers it was asked of; Err: there is none like that.
    pub fn request_engineer_model(
        &self,
        who: Who,
        name: &str,
    ) -> Result<Vec<(i64, i64, String)>, String> {
        self.ask_engineer_model(who, name, true)
    }

    /// Asks that engineers have no model of their own again: they run on the app's default (and follow it).
    pub fn follow_default(&self, who: Who) -> Result<Vec<(i64, i64, String)>, String> {
        let name = self.switcher.default_name();
        self.ask_engineer_model(who, &name, false)
    }

    pub(super) fn ask_engineer_model(
        &self,
        who: Who,
        name: &str,
        own: bool,
    ) -> Result<Vec<(i64, i64, String)>, String> {
        let hosts: Vec<Rc<Host>> = self
            .hosts
            .borrow()
            .values()
            .filter(|h| match who {
                Who::All => true,
                Who::Id(id) => h.id == id,
                Who::Number(n) => h.number() == n,
            })
            .cloned()
            .collect();
        if hosts.is_empty() {
            return Err(match who {
                Who::All => "There are no engineers yet.".into(),
                Who::Id(id) => format!("There's no engineer with id {id}. `status` lists them."),
                Who::Number(n) => format!("There's no engineer #{n}. `status` lists them."),
            });
        }
        let mut asked = vec![];
        for h in hosts {
            h.set_switch(HostSwitch {
                name: name.to_string(),
                own,
                request: None,
                refresh: false,
            });
            asked.push((h.id, h.number(), h.name()));
        }
        Ok(asked)
    }

    /// A new pairing, another save or an older one loaded: nothing from before may go on (the cursors, turns and replies of
    /// the old world), so every host is let go and made again from the roster.
    pub(super) async fn follow(&self, roster: &Roster) {
        let seen_pairing = self.pairing.get();
        let session_changed = {
            let s = self.session.borrow();
            s.is_some() && roster.session.is_some() && *s != roster.session
        };
        // (The connection is ordered: a tick that is lower than one already seen, by however little, is an earlier point of a save.)
        if let Some(t) = roster.tick {
            self.observe(t);
        }
        let rewound = self.rewound_to.get().is_some();
        if (seen_pairing != 0 && roster.pairing != seen_pairing) || session_changed || rewound {
            let why = if seen_pairing != 0 && roster.pairing != seen_pairing {
                "the app was paired again"
            } else if session_changed {
                "another save is loaded"
            } else {
                "an earlier point of the save was loaded"
            };
            // A rewind or another save makes the cursors, queued work and resume markers of every host untrue: its saved state goes.
            self.drop_all_with(why, rewound || session_changed).await;
            self.taken_request.set(None);
            self.published.borrow_mut().clear();
            *self.offered.borrow_mut() = None;
            // (An in-game model request belongs to the pairing it was made under.)
            let other_save = self
                .pending_session
                .borrow()
                .as_ref()
                .is_some_and(|s| roster.session.as_ref().is_some_and(|r| r != s));
            if let Some(p) = self.pending_pairing.get()
                && (p != roster.pairing || other_save)
            {
                if let Some(n) = self.pending_model.borrow_mut().take() {
                    self.say(&format!(
                        "model: dropped {n}, chosen in game before the app was paired again"
                    ));
                }
                self.pending_pairing.set(None);
                *self.pending_session.borrow_mut() = None;
            }
        }
        // An in-game model choice that was carried over (or made earlier) is bound to the pairing and save it was made under.
        {
            let wrong_pairing = self
                .pending_pairing
                .get()
                .is_some_and(|p| p != roster.pairing);
            let wrong_save = self
                .pending_session
                .borrow()
                .as_ref()
                .is_some_and(|s| roster.session.as_ref().is_some_and(|r| r != s));
            if wrong_pairing || wrong_save {
                if let Some(n) = self.pending_model.borrow_mut().take() {
                    self.say(&format!("model: dropped {n}, chosen in game before the app was paired again or another save was loaded"));
                }
                self.pending_pairing.set(None);
                *self.pending_session.borrow_mut() = None;
            }
        }
        self.pairing.set(roster.pairing);
        if roster.session.is_some() {
            *self.session.borrow_mut() = roster.session.clone();
        }
        // (Where the game is now: observations from here are compared with this.)
        if let Some(t) = self.rewound_to.take() {
            self.max_tick.set(t);
        }
    }
}

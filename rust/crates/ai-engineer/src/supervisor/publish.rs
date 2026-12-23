//! The model list the game shows and what a choice from it means.
use super::*;

/// What a model request from the game comes to (`resolve_request`).
pub(super) enum Resolution {
    /// Not decided yet (the first look at the machine isn't done): neither taken nor acknowledged.
    Wait,
    /// Taken earlier: only acknowledged again.
    Taken,
    /// Taken now: switch to this name (second: it was mapped from an older one).
    Take(String, bool),
    /// Not a model the app offers.
    Ignore,
}

impl Supervisor {
    /// What becomes of a model request from the game (the default's or an engineer's): a name the app offers is taken once; one the
    /// list doesn't have before the first look at the machine is done may only be one not found yet, so it waits (bounded) without
    /// being taken or acknowledged; a dropdown's name from before an update is mapped when exactly one current model is that one;
    /// anything else is ignored. `taken` and `deferred` are the target's own bookkeeping.
    pub(super) fn resolve_request(
        &self,
        roster: &Roster,
        catalog: &[engineer_core::runner::CatalogEntry],
        id: i64,
        name: &str,
        taken: &Cell<Option<i64>>,
        deferred: &Cell<Option<std::time::Instant>>,
    ) -> Resolution {
        let was_offered = self.offered.borrow().as_ref().is_some_and(|(p, s, names)| {
            *p == roster.pairing && *s == roster.session && names.iter().any(|n| n == name)
        });
        let offered_now = catalog.iter().any(|p| p.name == name);
        if taken.get() == Some(id) {
            return Resolution::Taken;
        }
        // A name the catalog doesn't have, before the first look at the machine is done, may only be one not found yet: the
        // request stays pending (not taken, not acknowledged) for a bounded time.
        let waiting = !(offered_now || was_offered) && !self.switcher.detection_ready() && {
            let since = deferred.get().unwrap_or_else(|| {
                let now = std::time::Instant::now();
                deferred.set(Some(now));
                now
            });
            since.elapsed() < self.defer_limit.get()
        };
        if waiting {
            return Resolution::Wait;
        }
        deferred.set(None);
        taken.set(Some(id));
        // (Whatever the dropdown held when the owner chose is a real choice, even when the list has moved on since: a look at the
        // machine that failed once must not make a choice vanish without a word.)
        if offered_now || was_offered {
            return Resolution::Take(name.to_string(), false);
        }
        if let Some(now) = self
            .switcher
            .alias(name)
            .filter(|n| catalog.iter().any(|p| &p.name == n))
        {
            // A dropdown from before an update named it the old way, and exactly one current model is that one.
            return Resolution::Take(now, true);
        }
        Resolution::Ignore
    }

    /// The app's models and every engineer's model: a request made in game is taken once (and acknowledged); the catalog is
    /// published when it changed or the mod doesn't hold it (a failed publish is tried again on the next round); each engineer's
    /// own request starts its own switch, and what the mod shows of each engineer's model is kept true.
    pub(super) async fn sync_models(&self, roster: &Roster) {
        let (Some(catalog), Some(active)) = (self.switcher.catalog(), self.switcher.active())
        else {
            return;
        };
        *self.labels.borrow_mut() = catalog
            .iter()
            .map(|c| (c.name.clone(), c.label.clone()))
            .collect();
        // The default's request.
        let mut ack = None;
        if roster.default_request.is_none() {
            self.deferred_since.set(None);
        }
        if let Some((id, name)) = &roster.default_request {
            match self.resolve_request(
                roster,
                &catalog,
                *id,
                name,
                &self.taken_request,
                &self.deferred_since,
            ) {
                Resolution::Wait => {}
                Resolution::Taken => ack = Some(*id),
                Resolution::Take(n, mapped) => {
                    ack = Some(*id);
                    self.request_model(&n, Some(roster.pairing));
                    if mapped {
                        self.say(&format!(
                            "model: request {id} used a model name from before the update; the default will be {n}"
                        ));
                    } else {
                        self.say(&format!("model: {n} chosen in game as the default"));
                    }
                }
                Resolution::Ignore => {
                    ack = Some(*id);
                    // (The name is the game's text: the request's number says which, the name stays out of the log.)
                    self.say(&format!(
                        "model: request {id} from the game isn't one the app offers; ignored"
                    ));
                    self.tell_owner("The model you chose is no longer in the list (the list changed). Choose it again from the dropdown.")
                        .await;
                }
            }
        }
        let pending = self.pending_model.borrow().clone();
        // (Every engineer's model and switch, and every request waiting, stay in the bounded list the game is shown.)
        let mut targets: Vec<String> = vec![];
        for h in self.hosts.borrow().values() {
            targets.push(h.model.borrow().clone());
            if let Some(sw) = h.switch.borrow().as_ref() {
                targets.push(sw.name.clone());
            }
        }
        for e in &roster.engineers {
            targets.extend(e.model_active.iter().cloned());
            targets.extend(e.model_pending.iter().cloned());
            targets.extend(e.model_request.iter().map(|(_, n)| n.clone()));
        }
        targets.extend(roster.default_request.iter().map(|(_, n)| n.clone()));
        let mut payload = models_payload_with(&catalog, &active, pending.as_deref(), &targets);
        // (The app's active model is the default of its engineers, in protocol 8.)
        if let Some(v) = payload.remove("active") {
            payload.insert("default".into(), v);
        }
        let key = engineer_core::wire::stringify(&Value::Object(payload.clone()));
        if key != *self.published.borrow() || !roster.models_known || ack.is_some() {
            let shown: Vec<String> = payload
                .get("catalog")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e["name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let mut sent = payload;
            if let Some(a) = ack {
                sent.insert("ack".into(), json!(a));
            }
            match self.bridge.models(&Value::Object(sent)).await {
                Ok(()) => {
                    self.publish_error.borrow_mut().clear();
                    *self.published.borrow_mut() = key;
                    *self.offered.borrow_mut() =
                        Some((roster.pairing, roster.session.clone(), shown));
                }
                Err(e) => {
                    self.published.borrow_mut().clear();
                    if *self.publish_error.borrow() != e {
                        self.say(&format!("model: couldn't tell the game the models: {e}"));
                        *self.publish_error.borrow_mut() = e;
                    }
                }
            }
        }
        // Each engineer's own request and what the mod shows of its model.
        for entry in &roster.engineers {
            let Some(h) = self.hosts.borrow().get(&entry.id).cloned() else {
                continue;
            };
            let mut ack = None;
            if entry.model_request.is_none() {
                h.deferred.set(None);
            }
            if let Some((rid, name)) = &entry.model_request {
                match self.resolve_request(roster, &catalog, *rid, name, &h.taken, &h.deferred) {
                    Resolution::Wait => {}
                    // (Taken: acknowledged once its switch is done, so the game keeps the request meanwhile and a reconnect takes
                    // it up again; a request already done is acknowledged again in case the answer was lost.)
                    Resolution::Taken => {
                        let working = h
                            .switch
                            .borrow()
                            .as_ref()
                            .is_some_and(|s| s.request == Some(*rid));
                        if !working {
                            ack = Some(*rid);
                        }
                    }
                    Resolution::Take(n, mapped) => {
                        h.set_switch(HostSwitch {
                            name: n.clone(),
                            own: true,
                            request: Some(*rid),
                            refresh: false,
                        });
                        self.say(&format!(
                            "#{} {}: model {n} chosen in game{}{}",
                            h.number(),
                            h.name(),
                            if mapped {
                                " (a name from before the update)"
                            } else {
                                ""
                            },
                            if h.runner.busy() {
                                "; switching once its turn ends"
                            } else {
                                ""
                            }
                        ));
                    }
                    Resolution::Ignore => {
                        ack = Some(*rid);
                        self.say(&format!(
                            "#{} {}: model request {rid} from the game isn't one the app offers; ignored",
                            h.number(), h.name()
                        ));
                        self.tell_model(
                            &h,
                            ack,
                            Some("The model you chose is no longer in the list (the list changed). Choose it again."),
                        )
                        .await;
                        continue;
                    }
                }
            }
            let own_name = h
                .missing
                .borrow()
                .clone()
                .or_else(|| (!h.follows.get()).then(|| h.model.borrow().clone()));
            let switching = h.switch.borrow().as_ref().map(|s| s.name.clone());
            if ack.is_some() || entry.model_active != own_name || entry.model_pending != switching {
                self.tell_model(&h, ack, None).await;
            }
        }
    }
}

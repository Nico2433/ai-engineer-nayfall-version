//! The host's roster supervisor (docs/plans/multi-engineer.md step 4): one connection to the game, one pairing, one profile
//! selector, and per engineer of the paired owner (by id) its own game scope, agent, runner, cursors, saved state and
//! conversation. The roster comes from the mod; the supervisor makes the hosts match it, and lets each go as it leaves:
//! a removed engineer's turn is aborted and its inference request leaves the queue, a re-pair or a loaded older save
//! rebuilds every host, and nothing that was abandoned can speak for it later.
//!
//! Models are the app's: the catalog is published and a request taken once here, a switch reaches every engineer at its own
//! turn boundary (each history handed over by its own agent), and the profile is committed once.
use async_trait::async_trait;
use engineer_core::agent::Agent;
use engineer_core::game::{Bridge, EngineerGame, Game, Roster, RosterEntry, is_foreign_engineer};
use engineer_core::inference::QueueSet;
use engineer_core::prompt::{WorldFacts, world_facts};
use engineer_core::runner::{
    Backend, CatalogEntry, FileStore, Log, ProfileSwitcher, Runner, RunnerOptions, models_payload, room_warning,
};
use engineer_core::tips::{TIP_MAX, TIPS_MAX, fit_tips};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What a runner's turn takes from the mod's tick: how far back a game tick may go before it's a loaded older save.
const REWIND_TICKS: i64 = 120;

/// The model switch of the app: every runner asks this, which prepares the backend once (behind its endpoint's inference
/// queue) and commits it once, whichever engineer's turn boundary comes first.
pub struct SharedSwitcher {
    inner: Rc<dyn ProfileSwitcher>,
    queues: Rc<QueueSet>,
    /// The backend in use (as prepared, not behind a queue): what an engineer made now starts with.
    current: RefCell<Backend>,
    round: RefCell<Round>,
}

#[derive(Default)]
struct Round {
    epoch: u64,
    name: String,
    /// The prepared backend as the profiles made it, and behind the queue.
    raw: Option<Backend>,
    gated: Option<Backend>,
    committed: bool,
}

impl SharedSwitcher {
    pub fn new(inner: Rc<dyn ProfileSwitcher>, queues: Rc<QueueSet>, current: Backend) -> Rc<SharedSwitcher> {
        Rc::new(SharedSwitcher {
            inner,
            queues,
            current: RefCell::new(current),
            round: RefCell::new(Round::default()),
        })
    }

    /// A model is asked for: a new round, prepared by the first engineer to get to it and shared by the rest.
    pub fn begin(&self, name: &str) {
        let mut r = self.round.borrow_mut();
        r.epoch += 1;
        *r = Round {
            epoch: r.epoch,
            name: name.to_string(),
            ..Default::default()
        };
    }

    /// The backend a new engineer starts with: the one in use, behind its endpoint's queue.
    pub fn current(&self) -> Backend {
        self.queues.gate(&self.current.borrow())
    }
}

#[async_trait(?Send)]
impl ProfileSwitcher for SharedSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        if let Some(b) = {
            let r = self.round.borrow();
            (r.name == name).then(|| r.gated.clone()).flatten()
        } {
            return Ok(b);
        }
        let epoch = self.round.borrow().epoch;
        let raw = self.inner.prepare(name).await?;
        let gated = self.queues.gate(&raw);
        let mut r = self.round.borrow_mut();
        // (Another engineer got there first, or a newer request began meanwhile: the first one's answer stands.)
        if r.epoch == epoch && r.name == name {
            if let Some(b) = r.gated.clone() {
                return Ok(b);
            }
            r.raw = Some(raw);
            r.gated = Some(gated.clone());
        }
        Ok(gated)
    }

    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        let raw = {
            let r = self.round.borrow();
            if r.committed && r.name == backend.name {
                return Ok(());
            }
            r.raw.clone().filter(|b| b.name == backend.name)
        };
        let raw = raw.unwrap_or_else(|| backend.clone());
        self.inner.commit(&raw).await?;
        *self.current.borrow_mut() = raw;
        let mut r = self.round.borrow_mut();
        if r.name == backend.name {
            r.committed = true;
        }
        Ok(())
    }

    fn switched(&self, backend: &Backend, agent: &Rc<Agent>) {
        self.inner.switched(backend, agent);
    }
    fn settings_path(&self) -> Option<String> {
        self.inner.settings_path()
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        self.inner.catalog()
    }
    fn active(&self) -> Option<String> {
        self.inner.active()
    }
}

/// What the supervisor needs besides the bridge: where conversations live, the tools, how to report.
pub struct Env {
    pub conversations: PathBuf,
    /// The save's session id (the mod's `storage.session`).
    pub session: String,
    pub catalog: Catalog,
    pub log: Log,
    /// What an engineer says it's doing (`#n` prefixed when it has siblings).
    pub on_status: Option<Rc<dyn Fn(&str)>>,
    /// Called with every new agent (a local model gets loaded and its prompt cached).
    pub warm: Option<Rc<dyn Fn(&Rc<Agent>)>>,
    /// The settings file's path, for the context warning.
    pub settings_path: String,
}

/// One engineer of the owner: its scope in the game and its own conversation.
pub struct Host {
    pub id: i64,
    pub number: i64,
    pub name: String,
    pub game: Rc<dyn EngineerGame>,
    pub agent: Rc<Agent>,
    pub runner: Rc<Runner>,
    key: String,
}

/// The file key of an engineer's conversation, under (save session, owner, engineer id).
pub fn engineer_key(session: &str, owner: i64, id: i64) -> String {
    let session: String = session
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    format!("{session}-o{owner}-e{id}")
}

fn session_key(session: &str) -> String {
    session
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// A conversation of the one-engineer app (files named for the save alone) belongs to the owner's first engineer, once: its
/// files are renamed to the engineer's key. Only when the save has no engineer's conversation yet and nobody adopted it
/// (`<session>.adopted`: the owner), so a second engineer or a second owner never inherits it. True when it was adopted.
pub fn adopt_legacy(dir: &Path, session: &str, owner: i64, key: &str) -> bool {
    let old = session_key(session);
    let marker = dir.join(format!("{old}.adopted"));
    if marker.exists() {
        return false;
    }
    let history = dir.join(format!("{old}.json"));
    let state = dir.join(format!("{old}.state"));
    if !history.exists() && !state.exists() {
        return false;
    }
    if dir.join(format!("{key}.json")).exists() {
        return false;
    }
    for (from, to) in [
        (history, dir.join(format!("{key}.json"))),
        (state, dir.join(format!("{key}.state"))),
    ] {
        if from.exists() {
            let _ = std::fs::rename(&from, &to);
        }
    }
    // (Anything else the old conversation kept beside it: the handoff of an earlier model.)
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = name.strip_prefix(&format!("{old}.")) {
                if rest != "adopted" && !rest.starts_with("json") && !rest.starts_with("state") {
                    let _ = std::fs::rename(e.path(), dir.join(format!("{key}.{rest}")));
                } else if rest.starts_with("json.") || rest.starts_with("state.") {
                    let _ = std::fs::rename(e.path(), dir.join(format!("{key}.{rest}")));
                }
            }
        }
    }
    let _ = std::fs::write(&marker, owner.to_string());
    true
}

/// Removes an engineer's conversation files (it was removed for good: ids are never given again).
pub fn forget_files(dir: &Path, key: &str) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{key}.")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub struct Supervisor {
    bridge: Rc<dyn Bridge>,
    env: Env,
    switcher: Rc<SharedSwitcher>,
    hosts: RefCell<BTreeMap<i64, Rc<Host>>>,
    /// The pairing generation and save the hosts were made under (0: none yet), and the last game tick seen.
    pairing: Cell<i64>,
    session: RefCell<Option<String>>,
    last_tick: Cell<i64>,
    owner: Cell<i64>,
    taken_request: Cell<Option<i64>>,
    pending_model: RefCell<Option<String>>,
    published: RefCell<String>,
    warned_room: Cell<bool>,
}

impl Supervisor {
    pub fn new(bridge: Rc<dyn Bridge>, env: Env, switcher: Rc<SharedSwitcher>) -> Rc<Supervisor> {
        Rc::new(Supervisor {
            bridge,
            env,
            switcher,
            hosts: RefCell::new(BTreeMap::new()),
            pairing: Cell::new(0),
            session: RefCell::new(None),
            last_tick: Cell::new(0),
            owner: Cell::new(0),
            taken_request: Cell::new(None),
            pending_model: RefCell::new(None),
            published: RefCell::new(String::new()),
            warned_room: Cell::new(false),
        })
    }

    fn say(&self, line: &str) {
        (self.env.log)(line);
    }

    /// The engineers being hosted, by id.
    pub fn ids(&self) -> Vec<i64> {
        self.hosts.borrow().keys().copied().collect()
    }

    pub fn host(&self, id: i64) -> Option<Rc<Host>> {
        self.hosts.borrow().get(&id).cloned()
    }

    /// Whether any engineer is in a turn.
    pub fn busy(&self) -> bool {
        self.hosts.borrow().values().any(|h| h.runner.busy())
    }

    /// The model asked for and not in use by every engineer yet.
    pub fn pending_model(&self) -> Option<String> {
        self.pending_model.borrow().clone()
    }

    /// A model asked for: every engineer switches at its own turn boundary (each history handed over by its own agent), the
    /// profile is committed once. `pairing`: an in-game choice, bound to the pairing it was made under.
    pub fn request_model(&self, name: &str, pairing: Option<i64>) {
        self.switcher.begin(name);
        *self.pending_model.borrow_mut() = Some(name.to_string());
        for h in self.hosts.borrow().values() {
            h.runner.request_profile(name, pairing);
        }
    }

    /// The pending switch (the one a request typed meanwhile left behind), for the next session.
    pub fn pending_request(&self) -> Option<(String, Option<i64>)> {
        self.pending_model.borrow().clone().map(|n| (n, None))
    }

    /// One round: the roster, the hosts made to match it, the models, then every engineer's runner. Err: the connection is
    /// lost or the pairing is gone (the caller opens the session again); an engineer's own trouble is its own.
    pub async fn tick(self: &Rc<Self>) -> Result<(), String> {
        let roster = self.bridge.roster().await?;
        self.follow(&roster).await;
        self.reconcile(&roster).await;
        self.sync_models(&roster).await;
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        for h in hosts {
            match h.runner.tick().await {
                Ok(()) => {}
                // Not in the roster any more: it goes at the next round (and now, so nothing more is sent for it).
                Err(e) if is_foreign_engineer(&e) => self.remove(h.id, "the game no longer lists it").await,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// A new pairing, another save or an older one loaded: nothing from before may go on (the cursors, turns and replies of
    /// the old world), so every host is let go and made again from the roster.
    async fn follow(&self, roster: &Roster) {
        let seen_pairing = self.pairing.get();
        let session_changed = {
            let s = self.session.borrow();
            s.is_some() && roster.session.is_some() && *s != roster.session
        };
        let rewound = roster.tick.is_some_and(|t| t + REWIND_TICKS < self.last_tick.get());
        if (seen_pairing != 0 && roster.pairing != seen_pairing) || session_changed || rewound {
            let why = if seen_pairing != 0 && roster.pairing != seen_pairing {
                "the app was paired again"
            } else if session_changed {
                "another save is loaded"
            } else {
                "an earlier point of the save was loaded"
            };
            self.drop_all(why).await;
            self.taken_request.set(None);
            self.published.borrow_mut().clear();
        }
        self.pairing.set(roster.pairing);
        self.owner.set(roster.owner);
        if roster.session.is_some() {
            *self.session.borrow_mut() = roster.session.clone();
        }
        if let Some(t) = roster.tick {
            self.last_tick.set(t);
        }
    }

    async fn reconcile(self: &Rc<Self>, roster: &Roster) {
        let wanted: Vec<i64> = roster.engineers.iter().map(|e| e.id).collect();
        let gone: Vec<i64> = self.ids().into_iter().filter(|id| !wanted.contains(id)).collect();
        for id in gone {
            self.remove(id, "removed").await;
        }
        for entry in &roster.engineers {
            if self.host(entry.id).is_none() {
                if let Err(e) = self.spawn(roster, entry).await {
                    self.say(&format!("engineer #{} {}: couldn't start: {e}", entry.number, entry.name));
                }
            }
        }
    }

    async fn spawn(self: &Rc<Self>, roster: &Roster, entry: &RosterEntry) -> Result<(), String> {
        let game = self.bridge.engineer(entry.id, roster.pairing);
        let session = roster.session.clone().unwrap_or_else(|| self.session.borrow().clone().unwrap_or_default());
        let key = engineer_key(&session, roster.owner, entry.id);
        if entry.number == 1 && adopt_legacy(&self.env.conversations, &session, roster.owner, &key) {
            self.say(&format!("engineer #1 {}: took over the conversation of this save", entry.name));
        }
        let world_game: Rc<dyn Game> = game.clone();
        let here = world_game.world().await.ok();
        let world: Option<WorldFacts> = match &here {
            Some(w) => {
                let tips = world_game.tips().await.unwrap_or_default();
                Some(world_facts(&w.world, w.brief.clone(), Some(fit_tips(&tips, TIP_MAX, TIPS_MAX))))
            }
            None => None,
        };
        let backend = self.switcher.current();
        let agent = Rc::new(Agent::new(
            backend.api.clone(),
            backend.settings.clone(),
            &self.env.conversations,
            &key,
            self.env.catalog.clone(),
            world,
            backend.cli.clone(),
        )?);
        agent.set_map_cheats(roster.cheats_allowed);
        if let Some(warm) = &self.env.warm {
            warm(&agent);
        }
        if !self.warned_room.get() {
            self.warned_room.set(true);
            if let Some(w) = room_warning(&agent, &self.env.settings_path) {
                self.say(&w);
                let _ = world_game.log(&w).await;
            }
        }
        let prefix = {
            let (number, name) = (entry.number, entry.name.clone());
            let me = Rc::downgrade(self);
            move |line: &str| -> String {
                let size = me.upgrade().map(|s| s.hosts.borrow().len().max(1)).unwrap_or(1);
                let label = if size > 1 { format!("#{number} {name}: ") } else { String::new() };
                format!("{label}{line}")
            }
        };
        let log: Log = {
            let (out, prefix) = (self.env.log.clone(), prefix.clone());
            Rc::new(move |line: &str| out(&prefix(line)))
        };
        let on_status = self.env.on_status.clone().map(|f| -> Log {
            let prefix = prefix.clone();
            Rc::new(move |line: &str| f(&prefix(line)))
        });
        let runner = Runner::new(
            world_game,
            agent.clone(),
            RunnerOptions {
                log: Some(log),
                on_status,
                store: Some(Box::new(FileStore(self.env.conversations.join(format!("{key}.state"))))),
                profiles: Some(self.switcher.clone()),
                app_models: true,
            },
        );
        if let Some(w) = &here {
            runner.seed_world(w.world["surface"].as_str().map(String::from), w.world_rev, w.status.clone());
        }
        if let Some(p) = self.pending_model.borrow().clone() {
            runner.request_profile(&p, Some(roster.pairing));
        }
        self.hosts.borrow_mut().insert(
            entry.id,
            Rc::new(Host {
                id: entry.id,
                number: entry.number,
                name: entry.name.clone(),
                game,
                agent,
                runner,
                key,
            }),
        );
        self.say(&format!("engineer #{} {} (id {}) is here", entry.number, entry.name, entry.id));
        Ok(())
    }

    /// Lets one engineer go for good: the game scope is revoked first (nothing a late reply says reaches the game), its turn
    /// aborted (a request waiting for the model leaves the queue) and drained, and its conversation forgotten.
    pub async fn remove(&self, id: i64, why: &str) {
        let Some(host) = self.hosts.borrow_mut().remove(&id) else { return };
        host.game.revoke();
        let _ = host.runner.shutdown().await;
        forget_files(&self.env.conversations, &host.key);
        self.say(&format!("engineer #{} {} {why}: its conversation is closed", host.number, host.name));
    }

    /// Lets every engineer go but keeps their conversations (the pairing or the save changed, the session ended).
    pub async fn drop_all(&self, why: &str) {
        let hosts: Vec<Rc<Host>> = std::mem::take(&mut *self.hosts.borrow_mut()).into_values().collect();
        for h in &hosts {
            h.game.revoke();
        }
        for h in hosts {
            let _ = h.runner.shutdown().await;
            if let Some(p) = h.runner.pending_request() {
                *self.pending_model.borrow_mut() = Some(p.0);
            }
        }
        self.say(&format!("engineers let go: {why}"));
    }

    /// The session ends: every runner stopped, the pending switch kept for the next one.
    pub async fn shutdown(&self) {
        self.drop_all("the session ended").await;
    }

    /// The app's models: a request made in game is taken once (and acknowledged) and becomes the app's switch; the catalog is
    /// published when it changed or the mod doesn't hold it. A failed publish is tried again on the next round.
    async fn sync_models(&self, roster: &Roster) {
        let (Some(catalog), Some(active)) = (self.switcher.catalog(), self.switcher.active()) else {
            return;
        };
        let mut ack = None;
        if let Some((id, name)) = &roster.model_request {
            ack = Some(*id);
            if self.taken_request.get() != Some(*id) {
                self.taken_request.set(Some(*id));
                if catalog.iter().any(|p| &p.name == name) {
                    self.request_model(name, Some(roster.pairing));
                    self.say(&format!(
                        "model: {name} chosen in game{}",
                        if self.busy() { "; switching as each turn ends" } else { "" }
                    ));
                }
            }
        }
        // A switch every engineer has made is over.
        let pending_now = self.pending_model.borrow().clone();
        if let Some(p) = pending_now {
            let done = !self.hosts.borrow().is_empty()
                && self.hosts.borrow().values().all(|h| h.runner.pending_model().is_none())
                && active == p;
            if done {
                *self.pending_model.borrow_mut() = None;
            }
        }
        let pending = self.pending_model.borrow().clone();
        let payload = models_payload(&catalog, &active, pending.as_deref());
        let key = engineer_core::js::stringify(&Value::Object(payload.clone()));
        if key == *self.published.borrow() && roster.models_known && ack.is_none() {
            return;
        }
        let mut sent = payload;
        if let Some(a) = ack {
            sent.insert("ack".into(), json!(a));
        }
        match self.bridge.models(&Value::Object(sent)).await {
            Ok(()) => *self.published.borrow_mut() = key,
            Err(e) => {
                self.published.borrow_mut().clear();
                self.say(&format!("model: couldn't tell the game the models: {e}"));
            }
        }
    }
}

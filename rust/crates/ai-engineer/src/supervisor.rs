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
    Backend, CatalogEntry, FileStore, Log, ProfileSwitcher, Runner, RunnerOptions, models_payload,
    room_warning,
};
use engineer_core::tips::{TIP_MAX, TIPS_MAX, fit_tips};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Receives what an engineer says it is doing.
pub type StatusFn = Rc<dyn Fn(&str)>;
/// Starts a new agent's warm-up task (None: nothing to warm).
pub type WarmFn = Rc<dyn Fn(&Rc<Agent>) -> Option<tokio::task::JoinHandle<()>>>;

/// The names the game was shown, with the pairing and the save they were shown under.
type Offered = (i64, Option<String>, Vec<String>);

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
    pub fn new(
        inner: Rc<dyn ProfileSwitcher>,
        queues: Rc<QueueSet>,
        current: Backend,
    ) -> Rc<SharedSwitcher> {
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
    fn alias(&self, old: &str) -> Option<String> {
        self.inner.alias(old)
    }
    fn detection_ready(&self) -> bool {
        self.inner.detection_ready()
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
    pub on_status: Option<StatusFn>,
    /// What every engineer is doing (called when anything in it changes; an empty list when none are hosted).
    pub on_engineers: Option<Rc<dyn Fn(Vec<crate::events::EngineerRow>)>>,
    /// Called with every new agent (a local model gets loaded and its prompt cached).
    /// A warm-up task for a new agent (a local model gets loaded and its prompt cached), owned by its host: cancelled when the
    /// engineer goes, so a request it holds in the inference queue goes with it.
    pub warm: Option<WarmFn>,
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
    warm: RefCell<Option<tokio::task::JoinHandle<()>>>,
    /// What it last said it was doing.
    doing: Rc<RefCell<String>>,
}

impl Host {
    /// Replaces the warm-up in flight (the old one is cancelled).
    fn set_warm(&self, task: Option<tokio::task::JoinHandle<()>>) {
        if let Some(old) = self.warm.replace(task) {
            old.abort();
        }
    }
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

/// What adopting the one-engineer app's conversation came to.
#[derive(Debug, PartialEq)]
pub enum Adoption {
    /// Nothing old to adopt (none, or already adopted).
    None,
    Adopted,
    /// There is an old conversation but whose it is can't be told: left untouched, with why.
    Ambiguous(String),
}

/// A conversation of the one-engineer app (files named for the save alone) goes to the owner's first engineer, once, and only with
/// trusted provenance: the old saved state itself records the owner index it was kept for (`"owner"`) and it is this owner's, and the
/// mod says this engineer is the one from before ids (`legacy`, the only one). The one-engineer app never wrote an owner, so its
/// files can't be matched to anyone: they are left exactly where they are, and the engineer starts clean (the log says so). The
/// files are renamed to the engineer's key, all or none; `<session>.adopted` is written only after they all moved.
pub fn adopt_legacy(
    dir: &Path,
    session: &str,
    owner: i64,
    key: &str,
    entry: &RosterEntry,
    legacy_engineers: usize,
) -> Adoption {
    let old = session_key(session);
    let marker = dir.join(format!("{old}.adopted"));
    if marker.exists() {
        return Adoption::None;
    }
    let history = dir.join(format!("{old}.json"));
    let state = dir.join(format!("{old}.state"));
    if !history.exists() && !state.exists() {
        return Adoption::None;
    }
    let recorded = std::fs::read_to_string(&state)
        .ok()
        .and_then(|t| engineer_core::js::parse(&t).ok())
        .and_then(|v| v["owner"].as_i64());
    match recorded {
        None => {
            return Adoption::Ambiguous(
                "the old saved conversation doesn't record whose it is, so it can't be given to anyone; this engineer starts clean".into(),
            );
        }
        Some(o) if o != owner => {
            return Adoption::Ambiguous(format!(
                "the old saved conversation was kept for player {o}, not for this owner ({owner})"
            ));
        }
        Some(_) => {}
    }
    if !entry.legacy || legacy_engineers != 1 {
        return Adoption::Ambiguous(format!(
            "#{} {} isn't the one engineer that existed before ids ({} of them)",
            entry.number, entry.name, legacy_engineers
        ));
    }
    if dir.join(format!("{key}.json")).exists() || dir.join(format!("{key}.state")).exists() {
        return Adoption::Ambiguous("this engineer already has a conversation of its own".into());
    }
    // Everything the old conversation kept: the history, the state and what hangs off them (a handoff of an earlier model).
    let mut moves: Vec<(PathBuf, PathBuf)> = vec![];
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = name.strip_prefix(&format!("{old}."))
                && rest != "adopted"
            {
                moves.push((e.path(), dir.join(format!("{key}.{rest}"))));
            }
        }
    }
    moves.sort();
    let mut done: Vec<(PathBuf, PathBuf)> = vec![];
    for (from, to) in &moves {
        if let Err(e) = std::fs::rename(from, to) {
            // (All or none: what moved goes back, no marker is written.)
            for (f, t) in done.iter().rev() {
                let _ = std::fs::rename(t, f);
            }
            return Adoption::Ambiguous(format!("the old files couldn't be moved ({e})"));
        }
        done.push((from.clone(), to.clone()));
    }
    if std::fs::write(&marker, owner.to_string()).is_err() {
        for (f, t) in done.iter().rev() {
            let _ = std::fs::rename(t, f);
        }
        return Adoption::Ambiguous("the adoption couldn't be recorded".into());
    }
    Adoption::Adopted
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
    /// The highest game tick seen on the (ordered) connection, from every response: roster and every engineer's polls.
    max_tick: Cell<i64>,
    /// What the window was last told about the engineers.
    reported: RefCell<Option<Vec<crate::events::EngineerRow>>>,
    /// A tick lower than `max_tick` was seen: an earlier point of the save was loaded; it is where the game is now.
    rewound_to: Cell<Option<i64>>,
    owner: Cell<i64>,
    taken_request: Cell<Option<i64>>,
    /// Since when a request is kept waiting for the first detection, and how long it may wait.
    deferred_since: Cell<Option<std::time::Instant>>,
    pub(crate) defer_limit: Cell<std::time::Duration>,
    pending_model: RefCell<Option<String>>,
    /// The pairing an in-game request was made under (kept across a reconnect: a request is dropped under another pairing).
    pending_pairing: Cell<Option<i64>>,
    pending_session: RefCell<Option<String>>,
    published: RefCell<String>,
    /// The names the game was last shown (what its dropdown holds): a choice made from it is the owner's even if the list moved on.
    /// (…and under which pairing and save: another one starts with nothing offered.)
    offered: RefCell<Option<Offered>>,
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
            max_tick: Cell::new(0),
            reported: RefCell::new(None),
            rewound_to: Cell::new(None),
            owner: Cell::new(0),
            taken_request: Cell::new(None),
            deferred_since: Cell::new(None),
            defer_limit: Cell::new(std::time::Duration::from_secs(30)),
            pending_model: RefCell::new(None),
            pending_pairing: Cell::new(None),
            pending_session: RefCell::new(None),
            published: RefCell::new(String::new()),
            offered: RefCell::new(None),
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

    /// Every hosted engineer's state, by id.
    pub fn rows(&self) -> Vec<crate::events::EngineerRow> {
        use crate::events::{EngineerRow, EngineerState};
        let mut rows: Vec<EngineerRow> = self
            .hosts
            .borrow()
            .values()
            .map(|h| EngineerRow {
                id: h.id,
                number: h.number,
                name: h.name.clone(),
                state: if !h.runner.busy() {
                    EngineerState::Idle
                } else if h.runner.waiting() {
                    EngineerState::Waiting
                } else {
                    EngineerState::Busy
                },
                doing: h.doing.borrow().clone(),
            })
            .collect();
        rows.sort_by_key(|r| r.id);
        rows
    }

    /// Tells the window what every engineer is doing, when it changed since the last time.
    fn report(&self) {
        let Some(f) = &self.env.on_engineers else {
            return;
        };
        let rows = self.rows();
        if self.reported.borrow().as_ref() != Some(&rows) {
            *self.reported.borrow_mut() = Some(rows.clone());
            f(rows);
        }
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

    /// One round: the roster, the hosts made to match it, the models, then every engineer's runner. Err: the connection is
    /// lost or the pairing is gone (the caller opens the session again); an engineer's own trouble is its own.
    pub async fn tick(self: &Rc<Self>) -> Result<(), String> {
        let mut roster = self.bridge.roster().await?;
        // (A name is the owner's text from the game: cleaned once here, so no line or row of the app can be forged with it.)
        for e in &mut roster.engineers {
            e.name = crate::events::clean_name(&e.name);
        }
        self.follow(&roster).await;
        self.reconcile(&roster).await;
        self.sync_models(&roster).await;
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        for h in hosts {
            match h.runner.tick().await {
                Ok(()) => {}
                // Not in the roster any more: it goes at the next round (and now, so nothing more is sent for it).
                Err(e) if is_foreign_engineer(&e) => {
                    self.remove(h.id, "the game no longer lists it").await
                }
                Err(e) => return Err(e),
            }
        }
        // A poll that went back in time (not the roster's): everything is made again from here, now.
        if self.rewound_to.get().is_some() {
            self.drop_all_with("an earlier point of the save was loaded", true)
                .await;
            if let Some(t) = self.rewound_to.take() {
                self.max_tick.set(t);
            }
            self.published.borrow_mut().clear();
            *self.offered.borrow_mut() = None;
            self.taken_request.set(None);
            return Ok(());
        }
        // The app's model switch, once every engineer has drained: all of them or none.
        self.drive_switch().await;
        self.report();
        Ok(())
    }

    /// Switches every engineer to the model asked for, atomically: each stops starting turns (`hold`) and finishes the one it is in;
    /// when all are between turns the backend is prepared once, every history is staged for it, the profile is committed once, and
    /// only then does any engineer use it. If any staging or the commit fails, every history is put back as it was and the old model
    /// stays; the owner is told why.
    async fn drive_switch(&self) {
        let Some(name) = self.pending_model.borrow().clone() else {
            return;
        };
        let hosts: Vec<Rc<Host>> = self.hosts.borrow().values().cloned().collect();
        if hosts.is_empty() {
            return;
        }
        for h in &hosts {
            h.runner.hold(true);
        }
        if hosts.iter().any(|h| h.runner.busy()) {
            return; // (drained next round)
        }
        let release = |hosts: &[Rc<Host>]| {
            for h in hosts {
                h.runner.hold(false);
            }
        };
        let fail = |why: String| {
            *self.pending_model.borrow_mut() = None;
            self.pending_pairing.set(None);
            *self.pending_session.borrow_mut() = None;
            self.say(&format!(
                "model: couldn't switch to {name}, every engineer stays on the previous one: {why}"
            ));
        };
        let backend = match self.switcher.prepare(&name).await {
            Ok(b) => b,
            Err(e) => {
                fail(e);
                release(&hosts);
                return;
            }
        };
        let mut staged = vec![];
        for h in &hosts {
            match h.runner.begin_switch(&backend) {
                Ok((before, outcome)) => staged.push((h.clone(), before, outcome)),
                Err(e) => {
                    self.roll_back(staged);
                    fail(format!("#{} {}: {e}", h.number, h.name));
                    release(&hosts);
                    return;
                }
            }
        }
        if let Err(e) = self.switcher.commit(&backend).await {
            self.roll_back(staged);
            fail(e);
            release(&hosts);
            return;
        }
        for (h, _, outcome) in staged {
            h.runner.finish_switch(&backend, outcome);
            // (Its warm-up, owned by the host: the old one is cancelled.)
            if let Some(warm) = &self.env.warm {
                h.set_warm(warm(&h.agent));
            }
        }
        *self.pending_model.borrow_mut() = None;
        self.pending_pairing.set(None);
        *self.pending_session.borrow_mut() = None;
        release(&hosts);
    }

    /// Puts every staged engineer back as it was.
    fn roll_back(
        &self,
        staged: Vec<(
            Rc<Host>,
            engineer_core::agent::AgentSnapshot,
            engineer_core::agent::SwitchOutcome,
        )>,
    ) {
        for (h, before, _) in staged.into_iter().rev() {
            if let Err(e) = h.runner.rollback_switch(before) {
                self.say(&format!("model: #{} {}'s conversation file couldn't be put back ({e}); it goes on with it in memory", h.number, h.name));
            }
        }
    }

    /// A new pairing, another save or an older one loaded: nothing from before may go on (the cursors, turns and replies of
    /// the old world), so every host is let go and made again from the roster.
    async fn follow(&self, roster: &Roster) {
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
        self.owner.set(roster.owner);
        if roster.session.is_some() {
            *self.session.borrow_mut() = roster.session.clone();
        }
        // (Where the game is now: observations from here are compared with this.)
        if let Some(t) = self.rewound_to.take() {
            self.max_tick.set(t);
        }
    }

    /// Notes a game tick seen in a response. The connection is ordered, so one lower than any seen before means an earlier point of
    /// the save was loaded, whichever response it came in.
    fn observe(&self, tick: i64) {
        if tick < self.max_tick.get() {
            if self.rewound_to.get().is_none_or(|t| tick < t) {
                self.rewound_to.set(Some(tick));
            }
        } else if self.rewound_to.get().is_none() {
            self.max_tick.set(tick);
        }
    }

    async fn reconcile(self: &Rc<Self>, roster: &Roster) {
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
            if self.host(entry.id).is_none()
                && let Err(e) = self.spawn(roster, entry).await
            {
                self.say(&format!(
                    "engineer #{} {}: couldn't start: {e}",
                    entry.number, entry.name
                ));
            }
        }
    }

    async fn spawn(self: &Rc<Self>, roster: &Roster, entry: &RosterEntry) -> Result<(), String> {
        let game = self.bridge.engineer(entry.id, roster.pairing);
        let session = roster
            .session
            .clone()
            .unwrap_or_else(|| self.session.borrow().clone().unwrap_or_default());
        let key = engineer_key(&session, roster.owner, entry.id);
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
        let warm_task = self.env.warm.as_ref().and_then(|warm| warm(&agent));
        if !self.warned_room.get() {
            self.warned_room.set(true);
            if let Some(w) = room_warning(&agent, &self.env.settings_path) {
                self.say(&w);
                let _ = world_game.log(&w).await;
            }
        }
        let prefix = {
            let (number, name, id) = (entry.number, entry.name.clone(), entry.id);
            let me = Rc::downgrade(self);
            move |line: &str| -> String {
                let size = me
                    .upgrade()
                    .map(|s| s.hosts.borrow().len().max(1))
                    .unwrap_or(1);
                let label = if size > 1 {
                    crate::events::label(number, &name, id)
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
                store: Some(Box::new(FileStore(
                    self.env.conversations.join(format!("{key}.state")),
                ))),
                profiles: Some(self.switcher.clone()),
                app_models: true,
            },
        );
        if let Some(w) = &here {
            runner.seed_world(
                w.world["surface"].as_str().map(String::from),
                w.world_rev,
                w.status.clone(),
            );
        }
        // (A model switch that is pending holds the new engineer too: it joins the switch at the next boundary.)
        if self.pending_model.borrow().is_some() {
            runner.hold(true);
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
                warm: RefCell::new(warm_task),
                doing,
            }),
        );
        self.say(&format!(
            "engineer #{} {} (id {}) is here",
            entry.number, entry.name, entry.id
        ));
        Ok(())
    }

    /// Lets one engineer go for good: the game scope is revoked first (nothing a late reply says reaches the game), its turn
    /// aborted (a request waiting for the model leaves the queue) and drained, and its conversation forgotten.
    pub async fn remove(&self, id: i64, why: &str) {
        let Some(host) = self.hosts.borrow_mut().remove(&id) else {
            return;
        };
        host.game.revoke();
        host.set_warm(None);
        let _ = host.runner.shutdown().await;
        forget_files(&self.env.conversations, &host.key);
        self.say(&format!(
            "engineer #{} {} (id {}) {why}: its conversation is closed",
            host.number, host.name, host.id
        ));
        self.report();
    }

    /// Lets every engineer go but keeps their conversations (the pairing or the save changed, the session ended).
    pub async fn drop_all(&self, why: &str) {
        self.drop_all_with(why, false).await;
    }

    /// `forget_state`: their saved state goes too (cursors, queued work, resume markers), so none of it is believed again.
    async fn drop_all_with(&self, why: &str, forget_state: bool) {
        let hosts: Vec<Rc<Host>> = std::mem::take(&mut *self.hosts.borrow_mut())
            .into_values()
            .collect();
        for h in &hosts {
            h.game.revoke();
            h.set_warm(None);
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
    async fn tell_owner(&self, text: &str) {
        let game = self.hosts.borrow().values().next().map(|h| h.game.clone());
        if let Some(g) = game {
            let _ = g.log(text).await;
        }
    }

    /// The app's models: a request made in game is taken once (and acknowledged) and becomes the app's switch; the catalog is
    /// published when it changed or the mod doesn't hold it. A failed publish is tried again on the next round.
    async fn sync_models(&self, roster: &Roster) {
        let (Some(catalog), Some(active)) = (self.switcher.catalog(), self.switcher.active())
        else {
            return;
        };
        let mut ack = None;
        if roster.model_request.is_none() {
            self.deferred_since.set(None);
        }
        if let Some((id, name)) = &roster.model_request {
            ack = Some(*id);
            let offered_known = catalog.iter().any(|p| &p.name == name)
                || self.offered.borrow().as_ref().is_some_and(|(p, s, names)| {
                    *p == roster.pairing && *s == roster.session && names.iter().any(|n| n == name)
                });
            // A name the catalog doesn't have, before the first look at the machine is done, may only be one not found yet: the
            // request stays pending (not taken, not acknowledged) for a bounded time.
            let waiting = self.taken_request.get() != Some(*id)
                && !offered_known
                && !self.switcher.detection_ready()
                && {
                    let since = self.deferred_since.get().unwrap_or_else(|| {
                        let now = std::time::Instant::now();
                        self.deferred_since.set(Some(now));
                        now
                    });
                    since.elapsed() < self.defer_limit.get()
                };
            if waiting {
                ack = None;
            } else if self.taken_request.get() != Some(*id) {
                self.deferred_since.set(None);
                self.taken_request.set(Some(*id));
                // (Whatever the dropdown held when the owner chose is a real choice, even when the list has moved on since: a look
                // at the machine that failed once must not make a choice vanish without a word.)
                let offered_now = catalog.iter().any(|p| &p.name == name);
                let was_offered = self.offered.borrow().as_ref().is_some_and(|(p, s, names)| {
                    *p == roster.pairing && *s == roster.session && names.iter().any(|n| n == name)
                });
                if offered_now || was_offered {
                    self.request_model(name, Some(roster.pairing));
                    self.say(&format!(
                        "model: {name} chosen in game{}",
                        if self.busy() {
                            "; switching as each turn ends"
                        } else {
                            ""
                        }
                    ));
                } else if let Some(now) = self
                    .switcher
                    .alias(name)
                    .filter(|n| catalog.iter().any(|p| &p.name == n))
                {
                    // A dropdown from before an update named it the old way, and exactly one current model is that one.
                    self.request_model(&now, Some(roster.pairing));
                    self.say(&format!(
                        "model: request {id} used a model name from before the update; switching to {now}{}",
                        if self.busy() { " as each turn ends" } else { "" }
                    ));
                } else {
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
        let payload = models_payload(&catalog, &active, pending.as_deref());
        let key = engineer_core::js::stringify(&Value::Object(payload.clone()));
        if key == *self.published.borrow() && roster.models_known && ack.is_none() {
            return;
        }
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
                *self.published.borrow_mut() = key;
                *self.offered.borrow_mut() = Some((roster.pairing, roster.session.clone(), shown));
            }
            Err(e) => {
                self.published.borrow_mut().clear();
                self.say(&format!("model: couldn't tell the game the models: {e}"));
            }
        }
    }
}

/// An engineer's game as its runner sees it, with every poll's tick noted by the supervisor (a rewind can show in any engineer's poll).
struct Observed {
    inner: Rc<dyn EngineerGame>,
    sup: std::rc::Weak<Supervisor>,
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
    async fn status(&self, text: &str) -> Result<(), String> {
        self.inner.status(text).await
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
    async fn models(&self, payload: &Value) -> Result<(), String> {
        self.inner.models(payload).await
    }
}

//! The host's roster supervisor: one connection to the game, one pairing, one profile
//! selector, and per engineer of the paired owner (by id) its own game scope, agent, runner, cursors, saved state and
//! conversation. The roster comes from the mod; the supervisor makes the hosts match it, and lets each go as it leaves:
//! a removed engineer's turn is aborted and its inference request leaves the queue, a re-pair or a loaded older save
//! rebuilds every host, and nothing that was abandoned can speak for it later.
//!
//! Models are the app's: the catalog is published and a request taken once here, a switch reaches every engineer at its own
//! turn boundary (each history handed over by its own agent), and the profile is committed once.
use async_trait::async_trait;
use engineer_core::agent::Agent;
use engineer_core::fsx;
use engineer_core::game::{Bridge, EngineerGame, Game, Roster, RosterEntry, is_foreign_engineer};
use engineer_core::inference::QueueSet;
use engineer_core::prompt::{WorldFacts, world_facts};
use engineer_core::runner::{
    Backend, CatalogEntry, FileStore, Log, ProfileSwitcher, Runner, RunnerOptions,
    models_payload_with, room_warning,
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

/// The app's models as the supervisor uses them: the default backend (what an engineer without a model of its own runs on, and
/// the one the settings keep), and a backend made for any listed model, behind its endpoint's inference queue. Each engineer
/// switches by itself; only a change of the default is committed (saved).
pub struct SharedSwitcher {
    inner: Rc<dyn ProfileSwitcher>,
    queues: Rc<QueueSet>,
    /// The default backend in use (as prepared, not behind a queue): what an engineer made now starts with.
    current: RefCell<Backend>,
    /// Backends prepared and not committed yet, as the profiles made them (a commit saves exactly what was prepared).
    prepared: RefCell<std::collections::HashMap<String, Backend>>,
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
            prepared: RefCell::new(Default::default()),
        })
    }

    /// The default backend, behind its endpoint's queue.
    pub fn current(&self) -> Backend {
        self.queues.gate(&self.current.borrow())
    }

    /// The default's backend made again from the settings as they are now (nothing is saved: they came from the file).
    pub async fn remake_current(&self) -> Result<Backend, String> {
        let name = self.default_name();
        let backend = self.prepare(&name).await?;
        let raw = self.prepared.borrow_mut().remove(&name);
        if let Some(raw) = raw {
            *self.current.borrow_mut() = raw;
        }
        Ok(backend)
    }

    /// The name of the default model.
    pub fn default_name(&self) -> String {
        self.current.borrow().name.clone()
    }
}

#[async_trait(?Send)]
impl ProfileSwitcher for SharedSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        let raw = self.inner.prepare(name).await?;
        self.prepared
            .borrow_mut()
            .insert(raw.name.clone(), raw.clone());
        Ok(self.queues.gate(&raw))
    }

    /// Saves `backend` as the default (config.json) and makes it the one new engineers start with.
    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        let raw = self
            .prepared
            .borrow_mut()
            .remove(&backend.name)
            .unwrap_or_else(|| backend.clone());
        self.inner.commit(&raw).await?;
        *self.current.borrow_mut() = raw;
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
    fn reload(&self) -> Option<engineer_core::catalog::SavedChange> {
        self.inner.reload()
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
    /// Its number and name as the roster last said (`/ai name` changes them), shared with its log prefix.
    ident: Rc<RefCell<(i64, String)>>,
    pub game: Rc<dyn EngineerGame>,
    pub agent: Rc<Agent>,
    pub runner: Rc<Runner>,
    key: String,
    warm: RefCell<Option<tokio::task::JoinHandle<()>>>,
    /// What it last said it was doing.
    doing: Rc<RefCell<String>>,
    /// The profile it runs on: its own choice, or the app's default it follows.
    pub model: RefCell<String>,
    /// Whether it follows the app's default (it has no choice of its own).
    follows: Cell<bool>,
    /// A switch asked for and not done yet (it is made between two turns).
    switch: RefCell<Option<HostSwitch>>,
    /// The id of the model request taken from the game, and since when one waits for the first look at the machine.
    taken: Cell<Option<i64>>,
    deferred: Cell<Option<std::time::Instant>>,
    /// What the mod was last refused when told its model (said once).
    model_error: RefCell<String>,
    /// The model it chose that can't be made now (nothing else is run in its place: it stays on hold until it is given another).
    missing: RefCell<Option<String>>,
}

/// A model switch of one engineer.
#[derive(Clone, Debug)]
pub struct HostSwitch {
    pub name: String,
    /// Its own choice (kept in its saved state, whatever the default becomes), else it follows the app's default.
    pub own: bool,
    /// The game's request (its id) it answers: acknowledged only when the switch is done (or refused), so the mod keeps it, and a
    /// reconnect takes it up again.
    pub request: Option<i64>,
    /// The same model with other settings (its context, thinking): made again though it is already the one it runs.
    pub refresh: bool,
}

/// Which engineers a console command means: one by id or by its number (#n), or all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Id(i64),
    Number(i64),
    All,
}

impl Who {
    /// `12`, `#2` or `all`.
    pub fn parse(text: &str) -> Option<Who> {
        let t = text.trim();
        if t.eq_ignore_ascii_case("all") {
            return Some(Who::All);
        }
        if let Some(n) = t.strip_prefix('#') {
            return n.parse().ok().map(Who::Number);
        }
        t.parse().ok().map(Who::Id)
    }
}

/// Where an engineer's host starts.
enum Start {
    /// On this backend (second: it is the engineer's own choice, else it follows the default).
    Ready(Backend, bool),
    /// Its model may only not be found yet: not made now.
    Wait,
    /// Its own model, which can't be made: the host is made on the default's backend but on hold.
    Unavailable(Backend, String),
}

/// The file an engineer's own model choice is kept in, beside its conversation (the name of a profile, nothing else).
fn model_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.model"))
}

fn read_model(dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(model_file(dir, key)).ok()?;
    let name = text.trim();
    (!name.is_empty() && name.len() <= 200).then(|| name.to_string())
}

impl Host {
    pub fn number(&self) -> i64 {
        self.ident.borrow().0
    }

    pub fn name(&self) -> String {
        self.ident.borrow().1.clone()
    }

    /// A switch is asked for: no new turn starts from now on (before the runner's next tick), until it is done or given up.
    fn set_switch(&self, sw: HostSwitch) {
        *self.switch.borrow_mut() = Some(sw);
        self.runner.hold(true);
    }

    /// The switch is over (done, refused or no longer needed): turns start again, unless it waits for a model to be chosen.
    fn end_switch(&self) {
        *self.switch.borrow_mut() = None;
        if self.missing.borrow().is_none() {
            self.runner.hold(false);
        }
    }

    /// Replaces the warm-up in flight (the old one is cancelled).
    fn set_warm(&self, task: Option<tokio::task::JoinHandle<()>>) {
        if let Some(old) = self.warm.replace(task) {
            old.abort();
        }
    }
}

pub use engineer_core::paths::engineer_key;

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
        .and_then(|t| engineer_core::wire::parse(&t).ok())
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
    if fsx::write_atomic(&marker, owner.to_string().as_bytes(), fsx::Mode::Private).is_err() {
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
    /// The labels of the models in the app's list, by name (the rows show them).
    labels: RefCell<std::collections::HashMap<String, String>>,
    /// Since when an engineer's saved model waits for the first look at the machine (its host isn't made until it is found, or the wait ends).
    spawn_wait: RefCell<std::collections::HashMap<i64, std::time::Instant>>,
    /// A tick lower than `max_tick` was seen: an earlier point of the save was loaded; it is where the game is now.
    rewound_to: Cell<Option<i64>>,
    owner: Cell<i64>,
    taken_request: Cell<Option<i64>>,
    /// Since when a request is kept waiting for the first detection, and how long it may wait.
    deferred_since: Cell<Option<std::time::Instant>>,
    pub(crate) defer_limit: Cell<std::time::Duration>,
    pending_model: RefCell<Option<String>>,
    /// Rounds so far: the saved settings are looked at every tenth.
    rounds: Cell<u32>,
    /// The pairing an in-game request was made under (kept across a reconnect: a request is dropped under another pairing).
    pending_pairing: Cell<Option<i64>>,
    pending_session: RefCell<Option<String>>,
    published: RefCell<String>,
    /// Why the last publish failed (said when it changes, not at every retry).
    publish_error: RefCell<String>,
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
            labels: RefCell::new(Default::default()),
            spawn_wait: RefCell::new(Default::default()),
            rewound_to: Cell::new(None),
            owner: Cell::new(0),
            taken_request: Cell::new(None),
            deferred_since: Cell::new(None),
            defer_limit: Cell::new(std::time::Duration::from_secs(30)),
            pending_model: RefCell::new(None),
            rounds: Cell::new(0),
            pending_pairing: Cell::new(None),
            pending_session: RefCell::new(None),
            published: RefCell::new(String::new()),
            publish_error: RefCell::new(String::new()),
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
                number: h.number(),
                name: h.name(),
                state: if !h.runner.busy() {
                    EngineerState::Idle
                } else if h.runner.waiting() {
                    EngineerState::Waiting
                } else {
                    EngineerState::Busy
                },
                doing: h.doing.borrow().clone(),
                model: h.model.borrow().clone(),
                model_label: match h.missing.borrow().as_ref() {
                    Some(n) => format!("{n} (not available: waiting for a choice)"),
                    None => self
                        .labels
                        .borrow()
                        .get(&*h.model.borrow())
                        .cloned()
                        .unwrap_or_else(|| h.model.borrow().clone()),
                },
                own_model: !h.follows.get(),
                switching: h.switch.borrow().as_ref().map(|s| s.name.clone()),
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
        // A new default is made, and the engineers that follow it are held, before any runner ticks: a message queued in the same
        // round must not start a turn on the model that is going.
        self.drive_default().await;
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
        // What Model & keys saved meanwhile (every tenth round, 5 seconds): taken between turns, like a switch.
        self.rounds.set(self.rounds.get().wrapping_add(1));
        if self.rounds.get() % 10 == 0 {
            self.apply_saved_settings().await;
        }
        // Each engineer's own switch, at its turn boundary.
        self.drive_hosts().await;
        self.report();
        Ok(())
    }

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
    async fn drive_default(&self) {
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
    async fn drive_hosts(&self) {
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
    fn persist_choice(&self, h: &Rc<Host>, sw: &HostSwitch) -> Result<(), String> {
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
    async fn fail_switch(&self, h: &Rc<Host>, sw: &HostSwitch, why: &str) {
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
    async fn tell_model(&self, h: &Rc<Host>, ack: Option<i64>, error: Option<&str>) {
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
    async fn initial_backend(&self, key: &str, entry: &RosterEntry) -> Start {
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
    fn keep_choice(&self, key: &str, name: &str) {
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

    fn ask_engineer_model(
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
            if let Some(h) = self.host(entry.id) {
                *h.ident.borrow_mut() = (entry.number, entry.name.clone());
            }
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
        let Some(host) = self.hosts.borrow_mut().remove(&id) else {
            return;
        };
        host.game.revoke();
        host.set_warm(None);
        let _ = host.runner.shutdown().await;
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
    async fn drop_all_with(&self, why: &str, forget_state: bool) {
        self.spawn_wait.borrow_mut().clear();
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

    /// What becomes of a model request from the game (the default's or an engineer's): a name the app offers is taken once; one the
    /// list doesn't have before the first look at the machine is done may only be one not found yet, so it waits (bounded) without
    /// being taken or acknowledged; a dropdown's name from before an update is mapped when exactly one current model is that one;
    /// anything else is ignored. `taken` and `deferred` are the target's own bookkeeping.
    fn resolve_request(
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
    async fn sync_models(&self, roster: &Roster) {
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

/// What a model request from the game comes to (`resolve_request`).
enum Resolution {
    /// Not decided yet (the first look at the machine isn't done): neither taken nor acknowledged.
    Wait,
    /// Taken earlier: only acknowledged again.
    Taken,
    /// Taken now: switch to this name (second: it was mapped from an older one).
    Take(String, bool),
    /// Not a model the app offers.
    Ignore,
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

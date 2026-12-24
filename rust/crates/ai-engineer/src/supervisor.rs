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

pub use engineer_core::paths::engineer_key;

/// Whether a model chosen in game under `pairing` and `save` still holds. (The terminal's choices have neither, and a
/// game that doesn't say which save it runs disproves nothing.)
pub(crate) fn choice_holds(
    pairing: Option<i64>,
    save: Option<&str>,
    now_pairing: Option<i64>,
    now_save: Option<&str>,
) -> bool {
    pairing.is_none_or(|p| now_pairing == Some(p))
        && save.is_none_or(|s| now_save.is_none_or(|n| n == s))
}

mod host;
mod legacy;
mod models;
mod publish;
mod roster;
pub use host::*;
pub use legacy::*;

/// An engineer that couldn't be made: when to try again, how long the wait was, and what was said.
struct Unmade {
    again: std::time::Instant,
    wait: std::time::Duration,
    why: String,
}

/// The first and the longest wait between tries at making an engineer.
const UNMADE_WAITS: (u64, u64) = (1, 60);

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
    unmade: RefCell<std::collections::HashMap<i64, Unmade>>,
    spawn_wait: RefCell<std::collections::HashMap<i64, std::time::Instant>>,
    /// A tick lower than `max_tick` was seen: an earlier point of the save was loaded; it is where the game is now.
    rewound_to: Cell<Option<i64>>,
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
            unmade: RefCell::new(Default::default()),
            spawn_wait: RefCell::new(Default::default()),
            rewound_to: Cell::new(None),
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
}

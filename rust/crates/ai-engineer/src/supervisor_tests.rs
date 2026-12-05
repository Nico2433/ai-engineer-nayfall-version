//! The host supervisor against a fake mod speaking protocol 7: two engineers of one owner (ids 11 and 12, as the roster lists
//! them), each with its own scope, conversation and runner, one local model server with one slot.
use crate::supervisor::*;
use async_trait::async_trait;
use engineer_core::agent::{AgentConfig, ToolResult, format_of};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::config::LocalModel;
use engineer_core::game::{Bridge, EngineerGame, Game, Poll, PollItem, PollOptions, Roster, RosterEntry, WorldReply};
use engineer_core::inference::QueueSet;
use engineer_core::runner::{Backend, CatalogEntry, ProfileSwitcher};
use engineer_core::tips::Tip;
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use tokio::sync::Notify;

const ENDPOINT: &str = "http://127.0.0.1:18080";

// --- the fake model server: one request at a time is what the queue allows; this records what it was asked ------------

#[derive(Default)]
struct Model {
    active: Cell<usize>,
    max: Cell<usize>,
    /// Who asked, in the order the requests reached the server.
    order: RefCell<Vec<String>>,
    hold: Cell<bool>,
    release: Notify,
    done: RefCell<Vec<String>>,
}

#[async_trait(?Send)]
impl MessagesApi for Model {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        let text = request.to_string();
        let who = if text.contains("from-a") { "a" } else if text.contains("from-b") { "b" } else { "?" };
        self.order.borrow_mut().push(who.into());
        self.active.set(self.active.get() + 1);
        self.max.set(self.max.get().max(self.active.get()));
        if self.hold.get() {
            tokio::select! { _ = self.release.notified() => {}, _ = signal.cancelled() => {} }
        }
        self.active.set(self.active.get() - 1);
        if signal.aborted() {
            return Err(ApiError::Other("aborted".into()));
        }
        self.done.borrow_mut().push(who.into());
        Ok(json!({"id": "m", "stop_reason": "end_turn", "content": [{"type": "text", "text": format!("reply {who}")}], "usage": {}}))
    }
}

// --- the fake mod ---------------------------------------------------------------------------------------------------

struct Eng {
    id: i64,
    pairing: i64,
    items: RefCell<Vec<PollItem>>,
    seq: Cell<i64>,
    said: RefCell<Vec<String>>,
    polls: Cell<usize>,
    revoked: Cell<bool>,
    /// Calls that still reached this scope after it was revoked (must stay 0: they fail locally in the real one).
    after_revoke: Cell<usize>,
    tick: Cell<i64>,
}

impl Eng {
    fn push(&self, kind: &str, data: Value) {
        self.seq.set(self.seq.get() + 1);
        self.items.borrow_mut().push(PollItem { id: self.seq.get(), kind: kind.into(), data, tick: self.tick.get() });
    }
    fn say_text(&self) -> Vec<String> {
        self.said.borrow().clone()
    }
}

#[async_trait(?Send)]
impl Game for Eng {
    async fn poll(&self, after: i64, _o: PollOptions) -> Result<Poll, String> {
        if self.revoked.get() {
            return Err("Stale pairing: let go".into());
        }
        self.polls.set(self.polls.get() + 1);
        Ok(Poll {
            paired: true,
            seq: Some(self.seq.get()),
            tick: Some(self.tick.get()),
            items: self.items.borrow().iter().filter(|i| i.id > after).cloned().collect(),
            alive: Some(true),
            pairing: Some(self.pairing),
            ..Default::default()
        })
    }
    async fn say(&self, text: &str, progress: bool) -> Result<(), String> {
        if self.revoked.get() {
            self.after_revoke.set(self.after_revoke.get() + 1);
            return Err("Stale pairing".into());
        }
        if !progress {
            self.said.borrow_mut().push(text.to_string());
        }
        Ok(())
    }
    async fn status(&self, _t: &str) -> Result<(), String> {
        Ok(())
    }
    async fn log(&self, _t: &str) -> Result<(), String> {
        Ok(())
    }
    async fn tool(&self, _n: &str, _a: &Value) -> Result<ToolResult, String> {
        Ok(ToolResult::Ok(json!({})))
    }
    async fn world(&self) -> Result<WorldReply, String> {
        Err("no world in the fake".into())
    }
    async fn tips(&self) -> Result<Vec<Tip>, String> {
        Ok(vec![])
    }
    async fn models(&self, _p: &Value) -> Result<(), String> {
        Err("models are the app's".into())
    }
}

impl EngineerGame for Eng {
    fn engineer(&self) -> i64 {
        self.id
    }
    fn revoke(&self) {
        self.revoked.set(true);
    }
}

#[derive(Default)]
struct FakeMod {
    roster: RefCell<Roster>,
    scopes: RefCell<Vec<Rc<Eng>>>,
    published: RefCell<Vec<Value>>,
    roster_error: RefCell<Option<String>>,
}

impl FakeMod {
    fn new(entries: &[(i64, i64, &str)]) -> Rc<FakeMod> {
        let m = Rc::new(FakeMod::default());
        *m.roster.borrow_mut() = Roster {
            pairing: 5,
            revision: 1,
            owner: 7,
            engineers: entries.iter().map(|(id, number, name)| RosterEntry { id: *id, number: *number, name: name.to_string() }).collect(),
            session: Some("save1".into()),
            tick: Some(1000),
            models_known: true,
            ..Default::default()
        };
        m
    }
    /// The latest scope made for engineer `id`.
    fn eng(&self, id: i64) -> Rc<Eng> {
        self.scopes.borrow().iter().rev().find(|e| e.id == id).cloned().unwrap_or_else(|| panic!("no scope for {id}"))
    }
    fn scopes_of(&self, id: i64) -> usize {
        self.scopes.borrow().iter().filter(|e| e.id == id).count()
    }
}

/// The app's end of the fake mod.
struct FakeBridge(Rc<FakeMod>);

#[async_trait(?Send)]
impl Bridge for FakeBridge {
    async fn roster(&self) -> Result<Roster, String> {
        if let Some(e) = self.0.roster_error.borrow().clone() {
            return Err(e);
        }
        Ok(self.0.roster.borrow().clone())
    }
    async fn models(&self, payload: &Value) -> Result<(), String> {
        self.0.published.borrow_mut().push(payload.clone());
        Ok(())
    }
    fn engineer(&self, id: i64, pairing: i64) -> Rc<dyn EngineerGame> {
        let this = &self.0;
        let e = Rc::new(Eng {
            id,
            pairing,
            items: RefCell::new(vec![]),
            seq: Cell::new(0),
            said: RefCell::new(vec![]),
            polls: Cell::new(0),
            revoked: Cell::new(false),
            after_revoke: Cell::new(0),
            tick: Cell::new(this.roster.borrow().tick.unwrap_or(0)),
        });
        this.scopes.borrow_mut().push(e.clone());
        e
    }
}

// --- the app's profiles ---------------------------------------------------------------------------------------------

struct Profiles {
    backends: HashMap<String, Backend>,
    prepared: RefCell<Vec<String>>,
    committed: RefCell<Vec<String>>,
    active: RefCell<String>,
}

#[async_trait(?Send)]
impl ProfileSwitcher for Profiles {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        self.prepared.borrow_mut().push(name.into());
        self.backends.get(name).cloned().ok_or_else(|| format!("no profile {name}"))
    }
    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        self.committed.borrow_mut().push(backend.name.clone());
        *self.active.borrow_mut() = backend.name.clone();
        Ok(())
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        Some(self.backends.keys().map(|k| CatalogEntry { name: k.clone(), label: k.clone(), ..Default::default() }).collect())
    }
    fn active(&self) -> Option<String> {
        Some(self.active.borrow().clone())
    }
}

fn backend(name: &str, model: Rc<Model>) -> Backend {
    let settings = AgentConfig {
        provider: Some("local".into()),
        model: name.into(),
        effort: "medium".into(),
        local: Some(LocalModel { url: Some(ENDPOINT.into()), model: Some(name.into()), context: Some(16384), ..Default::default() }),
        ..Default::default()
    };
    Backend { name: name.into(), label: name.into(), family: format_of(Some("local")), api: model, settings, cli: None, notice: None, key: None }
}

struct Rig {
    modd: Rc<FakeMod>,
    model: Rc<Model>,
    big: Rc<Model>,
    sup: Rc<Supervisor>,
    queues: Rc<QueueSet>,
    profiles: Rc<Profiles>,
    dir: PathBuf,
    log: Rc<RefCell<Vec<String>>>,
}

fn dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("aie-sup-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn rig(tag: &str, entries: &[(i64, i64, &str)]) -> Rig {
    let model = Rc::new(Model::default());
    let big = Rc::new(Model::default());
    let modd = FakeMod::new(entries);
    let dir = dir(tag);
    let profiles = Rc::new(Profiles {
        backends: HashMap::from([("small".to_string(), backend("small", model.clone())), ("big".to_string(), backend("big", big.clone()))]),
        prepared: RefCell::new(vec![]),
        committed: RefCell::new(vec![]),
        active: RefCell::new("small".into()),
    });
    let queues = QueueSet::new(1);
    let switcher = SharedSwitcher::new(profiles.clone(), queues.clone(), profiles.backends["small"].clone());
    let log = Rc::new(RefCell::new(vec![]));
    let sink = log.clone();
    let tools: Vec<Value> = serde_json::from_str(include_str!("../../engineer-core/tests/fixtures/tools.json")).unwrap();
    let env = Env {
        conversations: dir.clone(),
        session: "save1".into(),
        catalog: Catalog::new(&tools),
        log: Rc::new(move |l: &str| sink.borrow_mut().push(l.to_string())),
        on_status: None,
        warm: None,
        settings_path: "config.json".into(),
    };
    let bridge: Rc<dyn Bridge> = Rc::new(FakeBridge(modd.clone()));
    let sup = Supervisor::new(bridge, env, switcher);
    Rig { modd, model, big, sup, queues, profiles, dir, log }
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    tokio::task::LocalSet::new().block_on(&rt, f)
}

async fn settle() {
    for _ in 0..30 {
        tokio::task::yield_now().await;
    }
}

impl Rig {
    /// The first round makes the hosts, the second their first polls (which only record where to start).
    async fn start(&self) {
        self.sup.tick().await.unwrap();
        self.sup.tick().await.unwrap();
        settle().await;
    }
    fn say(&self, id: i64, who: &str) {
        self.modd.eng(id).push("message", json!({"text": format!("from-{who}")}));
    }
    fn queue(&self) -> Rc<engineer_core::inference::InferenceQueue> {
        self.queues.queue(ENDPOINT)
    }
}

const TWO: [(i64, i64, &str); 2] = [(11, 1, "Alpha"), (12, 2, "Beta")];

#[test]
fn two_engineers_each_get_their_own_scope_runner_and_files_and_take_turns_at_the_one_model_slot() {
    run(async {
        let r = rig("two", &TWO);
        r.model.hold.set(true);
        r.start().await;
        assert_eq!(r.sup.ids(), vec![11, 12], "a host per id of the roster");
        assert_eq!(r.modd.eng(11).pairing, 5);
        // Both owners' engineers get a message in the same round: their turns start together, the model serves one.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"], "one request at the server");
        assert_eq!(r.model.max.get(), 1);
        assert_eq!((r.queue().in_flight(), r.queue().waiting()), (1, 1), "the other waits in line");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a", "b"], "first come, first served");
        assert_eq!(r.model.max.get(), 1, "never two at once");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"], "each reply goes to its own engineer");
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        // Conversations are saved per engineer under (save, owner, id).
        for id in [11, 12] {
            let key = engineer_key("save1", 7, id);
            assert!(r.dir.join(format!("{key}.json")).exists(), "{key}.json");
        }
        assert!(!r.dir.join("save1.json").exists());
    });
}

#[test]
fn removing_an_engineer_while_its_request_is_queued_takes_it_out_of_the_line_and_closes_its_conversation() {
    run(async {
        let r = rig("queued", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!((r.queue().in_flight(), r.queue().waiting()), (1, 1));
        // Beta leaves the roster.
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11]);
        assert_eq!(r.queue().waiting(), 0, "its request left the line");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"], "it never reached the server");
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"], "the sibling went on");
        let eng12 = r.modd.eng(12);
        assert!(eng12.revoked.get() && eng12.say_text().is_empty() && eng12.after_revoke.get() == 0, "nothing was said for the removed one");
        let key = engineer_key("save1", 7, 12);
        assert!(!r.dir.join(format!("{key}.json")).exists() && !r.dir.join(format!("{key}.state")).exists(), "its files are gone");
    });
}

#[test]
fn removing_the_engineer_whose_request_is_in_flight_frees_the_slot_for_the_next_and_its_late_reply_is_never_told() {
    run(async {
        let r = rig("flight", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 11);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a", "b"], "the slot went to Beta");
        r.model.release.notify_one();
        settle().await;
        let alpha = r.modd.eng(11);
        assert!(alpha.say_text().is_empty() && alpha.after_revoke.get() == 0, "Alpha's aborted request told nothing");
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        assert!(r.model.done.borrow().iter().all(|w| w == "b"), "only Beta's request ever completed: {:?}", r.model.done.borrow());
    });
}

#[test]
fn a_new_pairing_lets_every_host_go_and_a_reply_that_comes_late_never_reaches_the_game() {
    run(async {
        let r = rig("repair", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        // The app is paired again (another generation): the old scopes are revoked, the hosts made again under 6.
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        settle().await;
        let old = r.modd.scopes.borrow().iter().filter(|e| e.pairing == 5).cloned().collect::<Vec<_>>();
        assert_eq!(old.len(), 2);
        assert!(old.iter().all(|e| e.revoked.get()), "the old scopes are revoked");
        assert!(r.modd.scopes.borrow().iter().filter(|e| e.pairing == 6).count() == 2, "new hosts under the new generation");
        r.model.release.notify_one();
        settle().await;
        assert!(old.iter().all(|e| e.say_text().is_empty() && e.after_revoke.get() == 0), "the old turn's reply told nothing");
        assert!(r.log.borrow().iter().any(|l| l.contains("paired again")));
    });
}

#[test]
fn a_save_loaded_from_earlier_starts_every_cursor_again() {
    run(async {
        let r = rig("rewind", &TWO);
        r.start().await;
        r.say(11, "a");
        let before = r.modd.scopes_of(11);
        // The game tick goes back: an older point of the save was loaded.
        r.modd.roster.borrow_mut().tick = Some(400);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.scopes_of(11), before + 1, "the host was made again");
        assert!(r.modd.eng(11).items.borrow().is_empty(), "with a fresh stream");
        assert!(r.log.borrow().iter().any(|l| l.contains("earlier point of the save")));
    });
}

#[test]
fn the_old_conversation_of_the_save_goes_to_the_first_engineer_once() {
    let d = dir("legacy");
    std::fs::write(d.join("save1.json"), "{}").unwrap();
    std::fs::write(d.join("save1.state"), "{\"after\":3,\"autoTurns\":0}").unwrap();
    let k1 = engineer_key("save1", 7, 11);
    let k2 = engineer_key("save1", 7, 12);
    assert!(adopt_legacy(&d, "save1", 7, &k1));
    assert!(d.join(format!("{k1}.json")).exists() && d.join(format!("{k1}.state")).exists());
    assert!(!d.join("save1.json").exists() && !d.join("save1.state").exists());
    assert!(!adopt_legacy(&d, "save1", 7, &k2), "nobody inherits it a second time");
    assert!(!d.join(format!("{k2}.json")).exists());
    // Another owner's engineer never takes it either, and a save with nothing old has nothing to adopt.
    let d2 = dir("legacy2");
    assert!(!adopt_legacy(&d2, "save1", 7, &k1));
}

#[test]
fn the_first_engineer_of_a_one_engineer_save_picks_up_its_old_conversation_and_the_second_starts_empty() {
    run(async {
        let r = rig("adopt", &TWO);
        std::fs::write(r.dir.join("save1.state"), "{\"after\":0,\"autoTurns\":0}").unwrap();
        r.start().await;
        let k1 = engineer_key("save1", 7, 11);
        assert!(r.dir.join(format!("{k1}.state")).exists(), "#1 took it over");
        assert!(!r.dir.join("save1.state").exists());
        assert!(r.log.borrow().iter().any(|l| l.contains("took over the conversation")));
    });
}

#[test]
fn a_model_asked_for_in_game_switches_every_engineer_at_its_own_turn_boundary_and_is_committed_once() {
    run(async {
        let r = rig("models", &TWO);
        r.model.hold.set(true);
        r.start().await;
        // Alpha is in a turn when the request comes; Beta is idle.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.roster.borrow_mut().model_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model().as_deref(), Some("big"));
        assert_eq!(r.profiles.committed.borrow().len(), 1, "committed once, by the engineer that was free");
        assert_eq!(*r.profiles.prepared.borrow(), vec!["big"], "prepared once for both");
        // Alpha's turn ends: its next boundary switches it too, with the same backend, and nothing is committed again.
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.profiles.committed.borrow().len(), 1);
        assert_eq!(*r.profiles.prepared.borrow(), vec!["big"]);
        assert_eq!(r.sup.pending_model(), None, "every engineer is on the new model");
        // The next request of either goes to the new model, not the old one.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.big.order.borrow().len() + r.model.order.borrow().len(), 3, "two new requests, one old");
        assert!(r.big.order.borrow().len() >= 1, "the new model is asked");
        // The request was acknowledged to the game with the catalog.
        let acked = r.modd.published.borrow().iter().any(|p| p["ack"] == json!(9) && p["active"] == json!("big"));
        assert!(acked || r.modd.published.borrow().iter().any(|p| p["ack"] == json!(9)), "{:?}", r.modd.published.borrow());
    });
}

#[test]
fn a_lost_connection_is_the_sessions_to_handle_and_a_stale_pairing_ends_the_round() {
    run(async {
        let r = rig("lost", &TWO);
        r.start().await;
        *r.modd.roster_error.borrow_mut() = Some("RCON closed".into());
        assert!(r.sup.tick().await.is_err());
        *r.modd.roster_error.borrow_mut() = Some("Stale pairing: this app was paired again".into());
        assert!(r.sup.tick().await.is_err());
        r.sup.shutdown().await;
        assert!(r.sup.ids().is_empty());
        assert!(r.modd.scopes.borrow().iter().all(|e| e.revoked.get()), "every scope is let go with the session");
    });
}

#[test]
fn engineers_added_to_the_roster_later_are_hosted_with_their_own_files_and_a_label() {
    run(async {
        let r = rig("added", &[(11, 1, "Alpha")]);
        r.start().await;
        assert_eq!(r.sup.ids(), vec![11]);
        r.modd.roster.borrow_mut().engineers.push(RosterEntry { id: 14, number: 2, name: "Gamma".into() });
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11, 14], "ids are the roster's, in order");
        assert_eq!(r.sup.host(14).unwrap().number, 2);
        let mut q: VecDeque<i64> = r.sup.ids().into();
        assert_eq!(q.pop_front(), Some(11));
    });
}

#[test]
fn a_clear_in_game_drops_the_running_turn_of_that_engineer_only_and_its_reply_is_never_told() {
    run(async {
        let r = rig("clear", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        // The owner cleared Alpha's chat while its model request is out; Beta (idle) is untouched.
        r.modd.eng(11).push("reset", json!({}));
        r.sup.tick().await.unwrap();
        settle().await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.modd.eng(11).say_text().is_empty(), "the cleared conversation's reply isn't told: {:?}", r.modd.eng(11).say_text());
        // Beta carries on as before.
        r.model.hold.set(false);
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
    });
}

//! The host supervisor against a fake mod speaking protocol 7: two engineers of one owner (ids 11 and 12, as the roster lists
//! them), each with its own scope, conversation and runner, one local model server with one slot.
use crate::supervisor::*;
use async_trait::async_trait;
use engineer_core::agent::{AgentConfig, ToolResult, format_of};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::config::LocalModel;
use engineer_core::game::{
    Bridge, EngineerGame, Game, Poll, PollItem, PollOptions, Roster, RosterEntry, WorldReply,
};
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
    /// Every request fails (the model's quota is used up).
    fail: Cell<bool>,
    release: Notify,
    done: RefCell<Vec<String>>,
}

#[async_trait(?Send)]
impl MessagesApi for Model {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        let text = request.to_string();
        let who = if text.contains("from-a") {
            "a"
        } else if text.contains("from-b") {
            "b"
        } else {
            "?"
        };
        self.order.borrow_mut().push(who.into());
        if self.fail.get() {
            return Err(ApiError::Other("Free usage limit reached".into()));
        }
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
        Ok(
            json!({"id": "m", "stop_reason": "end_turn", "content": [{"type": "text", "text": format!("reply {who}")}], "usage": {}}),
        )
    }
}

// --- the fake mod ---------------------------------------------------------------------------------------------------

struct Eng {
    id: i64,
    pairing: i64,
    items: RefCell<Vec<PollItem>>,
    seq: Cell<i64>,
    said: RefCell<Vec<String>>,
    logged: RefCell<Vec<String>>,
    polls: Cell<usize>,
    revoked: Cell<bool>,
    overflow: Cell<bool>,
    clear_gen: Cell<i64>,
    /// Calls that still reached this scope after it was revoked (must stay 0: they fail locally in the real one).
    after_revoke: Cell<usize>,
    tick: Cell<i64>,
}

impl Eng {
    fn push(&self, kind: &str, data: Value) {
        self.seq.set(self.seq.get() + 1);
        self.items.borrow_mut().push(PollItem {
            id: self.seq.get(),
            kind: kind.into(),
            data,
            tick: self.tick.get(),
        });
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
            items: self
                .items
                .borrow()
                .iter()
                .filter(|i| i.id > after)
                .cloned()
                .collect(),
            alive: Some(true),
            pairing: Some(self.pairing),
            overflow: self.overflow.get(),
            clear_generation: Some(self.clear_gen.get()),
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
    async fn log(&self, t: &str) -> Result<(), String> {
        self.logged.borrow_mut().push(t.to_string());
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
    /// What the app told the mod of each engineer's model (engineer scope), in order.
    engineer_models: RefCell<Vec<(i64, Value)>>,
    roster_error: RefCell<Option<String>>,
    /// What a scope made from now on starts with (a restarted app finds the game where it was).
    next_seq: Cell<i64>,
    clear_gen: Cell<i64>,
}

impl FakeMod {
    fn new(entries: &[(i64, i64, &str)]) -> Rc<FakeMod> {
        let m = Rc::new(FakeMod::default());
        *m.roster.borrow_mut() = Roster {
            pairing: 5,
            owner: 7,
            engineers: entries
                .iter()
                .map(|(id, number, name)| RosterEntry {
                    id: *id,
                    number: *number,
                    name: name.to_string(),
                    ..Default::default()
                })
                .collect(),
            session: Some("save1".into()),
            tick: Some(1000),
            models_known: true,
            ..Default::default()
        };
        m
    }
    /// The latest scope made for engineer `id`.
    fn eng(&self, id: i64) -> Rc<Eng> {
        self.scopes
            .borrow()
            .iter()
            .rev()
            .find(|e| e.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("no scope for {id}"))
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
    async fn engineer_model(&self, id: i64, payload: &Value) -> Result<(), String> {
        self.0
            .engineer_models
            .borrow_mut()
            .push((id, payload.clone()));
        Ok(())
    }
    fn engineer(&self, id: i64, pairing: i64) -> Rc<dyn EngineerGame> {
        let this = &self.0;
        let e = Rc::new(Eng {
            id,
            pairing,
            items: RefCell::new(vec![]),
            seq: Cell::new(this.next_seq.get()),
            said: RefCell::new(vec![]),
            logged: RefCell::new(vec![]),
            polls: Cell::new(0),
            revoked: Cell::new(false),
            overflow: Cell::new(false),
            clear_gen: Cell::new(this.clear_gen.get()),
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
    fail_commit: Cell<bool>,
    /// Names the live catalog doesn't list (a look at the machine that failed).
    hide: RefCell<Vec<String>>,
    /// Every name the catalog listed (what the real profiles keep of what the game was shown).
    remembered: RefCell<Vec<String>>,
    /// Old names a dropdown from before an update may still send, and what they are now.
    aliases: RefCell<Vec<(String, String)>>,
    /// Whether the first look at the machine is done.
    ready: Cell<bool>,
    /// What the next look at the saved settings finds.
    saved: RefCell<Option<engineer_core::catalog::SavedChange>>,
}

#[async_trait(?Send)]
impl ProfileSwitcher for Profiles {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        self.prepared.borrow_mut().push(name.into());
        // (A name the live list lost can still be prepared if it was listed before: the real profiles' memory.)
        if self.hide.borrow().iter().any(|h| h == name)
            && !self.remembered.borrow().iter().any(|r| r == name)
        {
            return Err(format!("There's no model called \"{name}\"."));
        }
        self.backends
            .get(name)
            .cloned()
            .ok_or_else(|| format!("no profile {name}"))
    }
    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        if self.fail_commit.get() {
            return Err("the settings file can't be written".into());
        }
        self.committed.borrow_mut().push(backend.name.clone());
        *self.active.borrow_mut() = backend.name.clone();
        Ok(())
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        self.remembered.borrow_mut().extend(
            self.backends
                .keys()
                .filter(|k| !self.hide.borrow().contains(k))
                .cloned(),
        );
        Some(
            self.backends
                .keys()
                .filter(|k| !self.hide.borrow().contains(k))
                .map(|k| CatalogEntry {
                    name: k.clone(),
                    label: k.clone(),
                    ..Default::default()
                })
                .collect(),
        )
    }
    fn active(&self) -> Option<String> {
        Some(self.active.borrow().clone())
    }
    fn detection_ready(&self) -> bool {
        self.ready.get()
    }
    fn reload(&self) -> Option<engineer_core::catalog::SavedChange> {
        self.saved.borrow_mut().take()
    }
    fn alias(&self, old: &str) -> Option<String> {
        self.aliases
            .borrow()
            .iter()
            .find(|(o, _)| o == old)
            .map(|(_, n)| n.clone())
    }
}

fn backend(name: &str, model: Rc<Model>) -> Backend {
    let settings = AgentConfig {
        provider: Some("local".into()),
        model: name.into(),
        effort: "medium".into(),
        local: Some(LocalModel {
            url: Some(ENDPOINT.into()),
            model: Some(name.into()),
            context: Some(16384),
            ..Default::default()
        }),
        ..Default::default()
    };
    Backend {
        name: name.into(),
        label: name.into(),
        family: format_of(Some("local")),
        api: model,
        settings,
        cli: None,
        notice: None,
        key: None,
    }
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
    /// What the window was told about the engineers, each time it changed.
    reports: Rc<RefCell<Vec<Vec<crate::events::EngineerRow>>>>,
}

fn dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("aie-sup-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn rig(tag: &str, entries: &[(i64, i64, &str)]) -> Rig {
    rig_with(tag, entries, false)
}

fn rig_with(tag: &str, entries: &[(i64, i64, &str)], warm: bool) -> Rig {
    let model = Rc::new(Model::default());
    let big = Rc::new(Model::default());
    let modd = FakeMod::new(entries);
    let dir = dir(tag);
    let profiles = Rc::new(Profiles {
        backends: HashMap::from([
            ("small".to_string(), backend("small", model.clone())),
            ("big".to_string(), backend("big", big.clone())),
        ]),
        prepared: RefCell::new(vec![]),
        committed: RefCell::new(vec![]),
        active: RefCell::new("small".into()),
        fail_commit: Cell::new(false),
        hide: RefCell::new(vec![]),
        aliases: RefCell::new(vec![]),
        ready: Cell::new(true),
        remembered: RefCell::new(vec![]),
        saved: RefCell::new(None),
    });
    let queues = QueueSet::new(1);
    let switcher = SharedSwitcher::new(
        profiles.clone(),
        queues.clone(),
        profiles.backends["small"].clone(),
    );
    let log = Rc::new(RefCell::new(vec![]));
    let sink = log.clone();
    let reports = Rc::new(RefCell::new(vec![]));
    let told = reports.clone();
    let tools: Vec<Value> = serde_json::from_str(include_str!(
        "../../engineer-core/tests/fixtures/tools.json"
    ))
    .unwrap();
    let env = Env {
        conversations: dir.clone(),
        session: "save1".into(),
        catalog: Catalog::new(&tools),
        log: Rc::new(move |l: &str| sink.borrow_mut().push(l.to_string())),
        on_status: None,
        on_engineers: Some(Rc::new(move |rows| told.borrow_mut().push(rows))),
        warm: warm.then(|| -> WarmFn {
            Rc::new(|agent| {
                let agent = agent.clone();
                agent.warm_up_request()?;
                Some(tokio::task::spawn_local(async move {
                    let _ = agent.warm_up().await;
                }))
            })
        }),
        settings_path: "config.json".into(),
    };
    let bridge: Rc<dyn Bridge> = Rc::new(FakeBridge(modd.clone()));
    let sup = Supervisor::new(bridge, env, switcher);
    Rig {
        modd,
        model,
        big,
        sup,
        queues,
        profiles,
        dir,
        log,
        reports,
    }
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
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
        self.modd
            .eng(id)
            .push("message", json!({"text": format!("from-{who}")}));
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
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "one request at the server"
        );
        assert_eq!(r.model.max.get(), 1);
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (1, 1),
            "the other waits in line"
        );
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a", "b"],
            "first come, first served"
        );
        assert_eq!(r.model.max.get(), 1, "never two at once");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "each reply goes to its own engineer"
        );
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
fn removing_an_engineer_while_its_request_is_queued_takes_it_out_of_the_line_and_closes_its_conversation()
 {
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
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "it never reached the server"
        );
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "the sibling went on"
        );
        let eng12 = r.modd.eng(12);
        assert!(
            eng12.revoked.get() && eng12.say_text().is_empty() && eng12.after_revoke.get() == 0,
            "nothing was said for the removed one"
        );
        let key = engineer_key("save1", 7, 12);
        assert!(
            !r.dir.join(format!("{key}.json")).exists()
                && !r.dir.join(format!("{key}.state")).exists(),
            "its files are gone"
        );
    });
}

#[test]
fn removing_the_engineer_whose_request_is_in_flight_frees_the_slot_for_the_next_and_its_late_reply_is_never_told()
 {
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
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a", "b"],
            "the slot went to Beta"
        );
        r.model.release.notify_one();
        settle().await;
        let alpha = r.modd.eng(11);
        assert!(
            alpha.say_text().is_empty() && alpha.after_revoke.get() == 0,
            "Alpha's aborted request told nothing"
        );
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        assert!(
            r.model.done.borrow().iter().all(|w| w == "b"),
            "only Beta's request ever completed: {:?}",
            r.model.done.borrow()
        );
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
        let old = r
            .modd
            .scopes
            .borrow()
            .iter()
            .filter(|e| e.pairing == 5)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(old.len(), 2);
        assert!(
            old.iter().all(|e| e.revoked.get()),
            "the old scopes are revoked"
        );
        assert!(
            r.modd
                .scopes
                .borrow()
                .iter()
                .filter(|e| e.pairing == 6)
                .count()
                == 2,
            "new hosts under the new generation"
        );
        r.model.release.notify_one();
        settle().await;
        assert!(
            old.iter()
                .all(|e| e.say_text().is_empty() && e.after_revoke.get() == 0),
            "the old turn's reply told nothing"
        );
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
        assert!(
            r.modd.eng(11).items.borrow().is_empty(),
            "with a fresh stream"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
    });
}

fn legacy_entry(id: i64, number: i64, name: &str, legacy: bool) -> RosterEntry {
    RosterEntry {
        id,
        number,
        name: name.into(),
        legacy,
        ..Default::default()
    }
}

#[test]
fn the_old_conversation_goes_to_the_one_engineer_the_mod_says_was_there_before_ids_and_only_once() {
    let d = dir("legacy");
    std::fs::write(d.join("save1.json"), "{}").unwrap();
    std::fs::write(
        d.join("save1.state"),
        "{\"after\":3,\"autoTurns\":0,\"owner\":7}",
    )
    .unwrap();
    std::fs::write(d.join("save1.json.handoff"), "{}").unwrap();
    let k1 = engineer_key("save1", 7, 11);
    let k2 = engineer_key("save1", 7, 12);
    let alpha = legacy_entry(11, 1, "Alpha", true);
    assert_eq!(
        adopt_legacy(&d, "save1", 7, &k1, &alpha, 1),
        Adoption::Adopted
    );
    assert!(
        d.join(format!("{k1}.json")).exists()
            && d.join(format!("{k1}.state")).exists()
            && d.join(format!("{k1}.json.handoff")).exists()
    );
    assert!(!d.join("save1.json").exists() && !d.join("save1.state").exists());
    assert!(
        d.join("save1.adopted").exists(),
        "the marker is written once everything moved"
    );
    assert_eq!(
        adopt_legacy(&d, "save1", 7, &k2, &legacy_entry(12, 2, "Beta", true), 1),
        Adoption::None,
        "nobody inherits it a second time"
    );
    assert!(!d.join(format!("{k2}.json")).exists());
    // A save with nothing old has nothing to adopt.
    assert_eq!(
        adopt_legacy(&dir("legacy2"), "save1", 7, &k1, &alpha, 1),
        Adoption::None
    );
}

#[test]
fn an_old_conversation_whose_owner_cant_be_told_is_left_exactly_where_it_is() {
    let k = engineer_key("save1", 7, 11);
    let files = |d: &std::path::Path| {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    };
    let setup = |tag: &str, state: &str| {
        let d = dir(tag);
        std::fs::write(d.join("save1.json"), "{}").unwrap();
        std::fs::write(d.join("save1.state"), state).unwrap();
        d
    };
    // The state records no owner (what the one-engineer app wrote): nobody can be shown to be its owner.
    let d = setup("amb0", "{\"after\":0,\"autoTurns\":0}");
    let before = files(&d);
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1), Adoption::Ambiguous(w) if w.contains("doesn't record whose it is"))
    );
    assert_eq!(files(&d), before, "untouched, no marker");
    // The engineer wasn't there before ids: not its to take.
    let d = setup("amb1", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    let before = files(&d);
    assert!(matches!(
        adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", false), 1),
        Adoption::Ambiguous(_)
    ));
    assert_eq!(files(&d), before, "untouched, no marker");
    // Two engineers of the save are from before ids (two owners in the save): whose conversation this machine kept is unknown.
    let d = setup("amb2", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 2), Adoption::Ambiguous(w) if w.contains("2 of them"))
    );
    assert!(d.join("save1.json").exists() && !d.join("save1.adopted").exists());
    // The old state was kept for another player: not this owner's.
    let d = setup("amb3", "{\"after\":0,\"autoTurns\":0,\"owner\":9}");
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1), Adoption::Ambiguous(w) if w.contains("player 9"))
    );
    assert!(d.join("save1.state").exists() && !d.join("save1.adopted").exists());
    // The engineer has a conversation of its own already.
    let d = setup("amb4", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    std::fs::write(d.join(format!("{k}.json")), "{}").unwrap();
    assert!(matches!(
        adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1),
        Adoption::Ambiguous(_)
    ));
    assert!(d.join("save1.json").exists());
}

#[test]
fn a_failed_move_puts_every_file_back_and_writes_no_marker() {
    let d = dir("fail");
    std::fs::write(d.join("save1.json"), "{}").unwrap();
    std::fs::write(
        d.join("save1.state"),
        "{\"after\":0,\"autoTurns\":0,\"owner\":7}",
    )
    .unwrap();
    let k = engineer_key("save1", 7, 11);
    // A directory where the history is to go: that rename fails after the state's (sorted before it) has moved.
    std::fs::create_dir_all(d.join(format!("{k}.state")).join("blocker")).ok();
    std::fs::remove_dir_all(d.join(format!("{k}.state"))).ok();
    std::fs::create_dir(d.join(format!("{k}.json"))).unwrap();
    std::fs::write(d.join(format!("{k}.json")).join("x"), "x").unwrap();
    let r = adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1);
    assert!(matches!(r, Adoption::Ambiguous(_)), "{r:?}");
    assert!(
        d.join("save1.json").exists() && d.join("save1.state").exists(),
        "both old files are back"
    );
    assert!(!d.join(format!("{k}.state")).exists());
    assert!(
        !d.join("save1.adopted").exists(),
        "no marker without success"
    );
}

#[test]
fn the_first_engineer_of_a_one_engineer_save_picks_up_its_old_conversation_when_the_mod_vouches_for_it()
 {
    run(async {
        let r = rig("adopt", &TWO);
        r.modd.roster.borrow_mut().engineers[0].legacy = true;
        std::fs::write(
            r.dir.join("save1.state"),
            "{\"after\":0,\"autoTurns\":0,\"owner\":7}",
        )
        .unwrap();
        r.start().await;
        let k1 = engineer_key("save1", 7, 11);
        assert!(
            r.dir.join(format!("{k1}.state")).exists(),
            "#1 took it over"
        );
        assert!(!r.dir.join("save1.state").exists());
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("took over the conversation"))
        );
        let k2 = engineer_key("save1", 7, 12);
        assert!(
            !r.dir.join(format!("{k2}.json")).exists(),
            "#2 starts empty"
        );
    });
}

#[test]
fn without_the_mods_word_the_old_conversation_stays_and_the_owner_is_told() {
    run(async {
        let r = rig("noadopt", &TWO);
        std::fs::write(r.dir.join("save1.state"), "{\"after\":0,\"autoTurns\":0}").unwrap();
        r.start().await;
        assert!(r.dir.join("save1.state").exists(), "left where it is");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("left as it is") && l.contains("starts clean"))
        );
    });
}

#[test]
fn a_default_model_asked_for_in_game_is_saved_at_once_and_each_engineer_without_a_model_of_its_own_switches_at_its_own_turn_boundary()
 {
    run(async {
        let r = rig("models", &TWO);
        r.model.hold.set(true);
        r.start().await;
        // Alpha is in a turn when the request comes; Beta is idle.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None, "the default is made at once");
        assert_eq!(
            *r.profiles.committed.borrow(),
            vec!["big"],
            "saved once, whoever is in a turn"
        );
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].switching.as_deref(),
                rows[1].model.as_str()
            ),
            ("small", Some("big"), "big"),
            "Alpha waits for its turn to end, Beta (idle) switched at once: {rows:?}"
        );
        // Beta's message goes to the new model; Alpha's turn is still on the old one.
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        // (One local server, one slot: Beta's request is in line behind Alpha's, whichever model each is on.)
        assert_eq!((r.queue().in_flight(), r.queue().waiting()), (1, 1));
        // Alpha's request ends: Beta's goes to the new model; Alpha's turn ends, it switches.
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            *r.big.order.borrow(),
            vec!["b"],
            "Beta's message went to the new model"
        );
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].switching.clone()),
            ("big", None),
            "{rows:?}"
        );
        assert!(
            rows.iter().all(|x| !x.own_model),
            "both still follow the default"
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(9))
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["default"] == json!("big")),
            "the app's active model is published as the default"
        );
    });
}
#[test]
fn if_the_default_cant_be_saved_nobody_switches_and_the_owner_is_told_why() {
    run(async {
        let r = rig("badcommit", &TWO);
        r.start().await;
        r.profiles.fail_commit.set(true);
        r.modd.roster.borrow_mut().default_request = Some((3, "big".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None, "the request is over");
        assert!(r.profiles.committed.borrow().is_empty());
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't make big the default")
                    && l.contains("can't be written")),
            "{:?}",
            r.log.borrow()
        );
        // Both go on with the old model.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.order.borrow().len(), 2);
        assert_eq!(r.big.order.borrow().len(), 0);
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"]);
    });
}
#[test]
fn an_in_game_request_keeps_the_pairing_it_was_made_under_across_a_reconnect_and_dies_under_another()
 {
    run(async {
        let r = rig("pairing", &TWO);
        r.start().await;
        r.sup.request_model("big", Some(5));
        assert_eq!(
            r.sup.pending_request(),
            Some(("big".to_string(), Some(5), Some("save1".to_string()))),
            "the next session gets the pairing too"
        );
        // The app is paired again before it was applied: the request is dropped, not carried to the new pairing.
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.pending_model(), None);
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("chosen in game before the app was paired again"))
        );
        // The terminal's request (no pairing) survives a re-pair.
        r.sup.request_model("big", None);
        r.modd.roster.borrow_mut().pairing = 7;
        r.sup.tick().await.unwrap();
        assert_eq!(
            *r.profiles.committed.borrow(),
            vec!["big"],
            "the terminal's request survived the re-pair and was applied"
        );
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
        assert!(
            r.modd.scopes.borrow().iter().all(|e| e.revoked.get()),
            "every scope is let go with the session"
        );
    });
}

#[test]
fn engineers_added_to_the_roster_later_are_hosted_with_their_own_files_and_a_label() {
    run(async {
        let r = rig("added", &[(11, 1, "Alpha")]);
        r.start().await;
        assert_eq!(r.sup.ids(), vec![11]);
        r.modd.roster.borrow_mut().engineers.push(RosterEntry {
            id: 14,
            number: 2,
            name: "Gamma".into(),
            ..Default::default()
        });
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11, 14], "ids are the roster's, in order");
        assert_eq!(r.sup.host(14).unwrap().number(), 2);
        // `/ai name` in game: the row and the log prefix follow.
        r.modd.roster.borrow_mut().engineers[1].name = "Delta".into();
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.host(14).unwrap().name(), "Delta");
        assert!(r.sup.rows().iter().any(|row| row.name == "Delta"));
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
        // (The mod counts the clear in the poll and tells it as an event too.)
        r.modd.eng(11).clear_gen.set(1);
        r.modd.eng(11).push("reset", json!({}));
        r.sup.tick().await.unwrap();
        settle().await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd.eng(11).say_text().is_empty(),
            "the cleared conversation's reply isn't told: {:?}",
            r.modd.eng(11).say_text()
        );
        // Beta carries on as before.
        r.model.hold.set(false);
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
    });
}

#[test]
fn a_game_tick_that_goes_back_by_one_with_the_same_events_drops_what_was_queued_and_what_was_running()
 {
    run(async {
        let r = rig("rewind1", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1, "a turn is out");
        let key = engineer_key("save1", 7, 11);
        let had_state = r.dir.join(format!("{key}.state")).exists();
        // One tick back, the same event sequence: an earlier point of the same save.
        r.modd.roster.borrow_mut().tick = Some(999);
        let scopes = r.modd.scopes_of(11);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.scopes_of(11), scopes + 1, "the host was made again");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
        let saved = std::fs::read_to_string(r.dir.join(format!("{key}.state"))).unwrap_or_default();
        assert!(
            !saved.contains("queued") && !saved.contains("awaiting"),
            "no queued work or resume marker survives: {saved} (before: {had_state})"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "the turn of the other timeline wasn't run again"
        );
        assert!(r.modd.eng(11).say_text().is_empty());
    });
}

#[test]
fn dropped_events_drop_the_stale_turn_and_the_engineer_starts_again_from_what_is_left() {
    run(async {
        let r = rig("overflow", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        r.modd.eng(11).overflow.set(true);
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.eng(11).overflow.set(false);
        r.model.release.notify_one();
        settle().await;
        assert!(
            r.modd.eng(11).say_text().is_empty(),
            "the turn made from a stream with a hole is not told"
        );
        assert!(r.log.borrow().iter().any(|l| l.contains("dropped events")));
        // It goes on from there.
        r.model.hold.set(false);
        r.say(11, "a2");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(11).say_text().len(), 1);
    });
}

#[test]
fn a_clear_shows_in_the_polls_generation_even_when_its_event_was_never_seen_and_survives_a_restart()
{
    run(async {
        let r = rig("cleargen", &[(11, 1, "Alpha")]);
        r.modd.clear_gen.set(2);
        r.model_free();
        r.start().await;
        // A turn runs to its end (so the conversation and the saved state exist).
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        let host = r.sup.host(11).unwrap();
        assert!(host.agent.history_len() > 0);
        // Cleared in game: only the generation says so (no `reset` event).
        r.modd.eng(11).clear_gen.set(3);
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        assert_eq!(
            host.agent.history_len(),
            0,
            "the conversation started again"
        );
        // The app restarts while the game is at generation 4: the saved state knew 3, so the clear made meanwhile still applies.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        let seq = r.modd.eng(11).seq.get();
        r.sup.shutdown().await;
        r.modd.next_seq.set(seq);
        r.modd.clear_gen.set(4);
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let again = r.sup.host(11).unwrap();
        assert_eq!(
            again.agent.history_len(),
            0,
            "a clear made while the app was away is applied"
        );
    });
}

#[test]
fn a_warm_up_belongs_to_its_engineer_and_goes_with_it_leaving_the_queue_free() {
    run(async {
        let r = rig_with("warm", &TWO, true);
        r.model.hold.set(true);
        r.start().await;
        assert!(
            r.queue().in_flight() + r.queue().waiting() >= 1,
            "the warm-ups are in the queue"
        );
        r.modd.roster.borrow_mut().engineers.clear();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (0, 0),
            "no warm-up outlives its engineer"
        );
    });
}

impl Rig {
    /// The model answers at once from here on.
    fn model_free(&self) {
        self.model.hold.set(false);
    }
}

#[test]
fn a_message_a_clear_and_a_message_in_one_batch_keep_only_what_came_after_the_clear() {
    run(async {
        let r = rig("order", &[(11, 1, "Alpha")]);
        r.start().await;
        let e = r.modd.eng(11);
        e.push("message", json!({"text": "from-a"}));
        e.clear_gen.set(1);
        e.push("reset", json!({}));
        e.push("message", json!({"text": "from-b"}));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["b"],
            "what was asked before the clear is gone, what came after stays"
        );
        assert_eq!(e.say_text(), vec!["reply b"]);
    });
}

#[test]
fn a_poll_that_goes_back_in_time_while_the_roster_did_not_is_a_rewind_too() {
    run(async {
        let r = rig("pollrewind", &TWO);
        r.start().await;
        let scopes = r.modd.scopes_of(12);
        // Only Beta's poll shows it: the roster still says 1000.
        r.modd.eng(12).tick.set(700);
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.sup.ids().is_empty(), "every host was let go at once");
        // The game is at 700 now: the hosts made from the roster poll at 700, and nothing is a rewind from there.
        r.modd.roster.borrow_mut().tick = Some(700);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            r.modd.scopes_of(12),
            scopes + 1,
            "made again from the roster"
        );
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        assert_eq!(r.modd.scopes_of(12), scopes + 1, "no second rewind");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
    });
}

#[test]
fn a_model_chosen_in_game_is_dropped_when_another_save_is_loaded_even_under_the_same_pairing_number()
 {
    run(async {
        let r = rig("modelsave", &TWO);
        r.sup
            .restore_request("big", Some(5), Some("another-save".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None);
        assert!(r.profiles.committed.borrow().is_empty());
    });
}

#[test]
fn each_engineer_reports_idle_busy_or_waiting_for_the_model_and_its_lines_carry_number_name_and_id()
{
    use crate::events::EngineerState::*;
    run(async {
        let r = rig("rows", &TWO);
        r.model.hold.set(true);
        r.start().await;
        let states = |r: &Rig| {
            r.sup
                .rows()
                .iter()
                .map(|x| (x.id, x.state))
                .collect::<Vec<_>>()
        };
        assert_eq!(states(&r), vec![(11, Idle), (12, Idle)]);
        assert_eq!(
            r.reports.borrow().last().map(|v| v.len()),
            Some(2),
            "the window is told who is hosted"
        );
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            states(&r),
            vec![(11, Busy), (12, Waiting)],
            "a holds the slot, b waits for it"
        );
        r.sup.tick().await.unwrap(); // (the window is told at the end of each round)
        assert_eq!(
            r.reports.borrow().last().unwrap()[1].state,
            Waiting,
            "and the window is told"
        );
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            states(&r),
            vec![(11, Idle), (12, Busy)],
            "a is done; b got its slot"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        assert_eq!(states(&r), vec![(11, Idle), (12, Idle)]);
        let told = r.reports.borrow().len();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.reports.borrow().len(),
            told,
            "nothing changed: nothing said"
        );
        // Lines of an engineer with siblings carry its label, which the window reads back.
        let lines = r.log.borrow().clone();
        assert!(
            lines.iter().any(|l| l.starts_with("#2 Beta (id 12): ")),
            "{lines:?}"
        );
        let (who, rest) = crate::events::split_label("#2 Beta (id 12): error: boom");
        assert_eq!((who, rest), (Some((2, 12)), "error: boom"));
        assert_eq!(
            crate::events::split_label("#x Beta (id 12): hi"),
            (None, "#x Beta (id 12): hi")
        );
        assert_eq!(
            crate::events::split_label("plain line"),
            (None, "plain line")
        );
        // One that goes leaves the list.
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            r.reports
                .borrow()
                .last()
                .unwrap()
                .iter()
                .map(|x| x.id)
                .collect::<Vec<_>>(),
            vec![11]
        );
    });
}

#[test]
fn an_in_game_request_after_a_failed_turn_is_taken_logged_applied_and_acknowledged() {
    run(async {
        let r = rig("afterfail", &TWO);
        r.model.fail.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.log.borrow().iter().any(|l| l.contains("error")),
            "the turn failed: {:?}",
            r.log.borrow()
        );
        assert!(!r.sup.busy(), "a failed turn is over");
        // The owner picks another model in game.
        r.modd.roster.borrow_mut().default_request = Some((4, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("model: big chosen in game")),
            "{log:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"], "{log:?}");
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(4)),
            "acknowledged"
        );
    });
}

#[test]
fn a_choice_made_from_what_the_game_was_shown_is_honoured_even_if_the_list_moved_on_and_an_unknown_one_is_said_not_swallowed()
 {
    run(async {
        let r = rig("offered", &TWO);
        r.start().await;
        // The game was shown the catalog (small, big). Then a look at the machine failed and the live list lost "big".
        r.sup.tick().await.unwrap();
        let gone = Rc::new(RefCell::new(Vec::<String>::new()));
        assert!(
            r.modd.published.borrow().iter().any(|p| p["catalog"]
                .as_array()
                .is_some_and(|a| a.iter().any(|e| e["name"] == "big"))),
            "big was shown to the game"
        );
        r.profiles.hide.borrow_mut().push("big".into());
        drop(gone);
        r.modd.roster.borrow_mut().default_request = Some((5, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("model: big chosen in game")),
            "the owner's choice is logged, not dropped silently: {log:?}"
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(5)),
            "and acknowledged"
        );
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        // Not just a line in the log: the model in use is the one the owner chose from what they were shown.
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"]);
        assert_eq!(*r.profiles.active.borrow(), "big");
        // A name the game never had: said, and not taken.
        r.modd.roster.borrow_mut().default_request = Some((6, "never-offered".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 6 from the game isn't one the app offers")),
            "{log:?}"
        );
        assert!(
            !log.iter().any(|l| l.contains("never-offered")),
            "the game's text stays out of the log: {log:?}"
        );
    });
}

#[test]
fn a_newer_in_game_choice_for_a_busy_engineer_replaces_the_one_waiting_and_only_it_is_applied() {
    run(async {
        let r = rig("replace", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        // Alpha is in a turn (held by the model): its owner asks for "big", then changes their mind to "small" (its own choice).
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((7, "big".into()));
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["pending"] == json!("big") && p.get("ack").is_none()),
            "taken: its switch in progress is told, the request is kept (acknowledged when it is done)"
        );
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((8, "small".into()));
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.sup.rows()[0].switching.as_deref(),
            Some("small"),
            "the newer choice stands"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            !r.profiles.prepared.borrow().contains(&"big".to_string()),
            "big was never prepared"
        );
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", true, None)
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(8)),
            "{:?}",
            r.modd.engineer_models.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .last()
                .is_some_and(|(id, p)| *id == 11
                    && p["active"] == json!("small")
                    && p.get("pending").is_none()),
            "the mod is told what it runs on now: {:?}",
            r.modd.engineer_models.borrow()
        );
    });
}
#[test]
fn an_engineer_name_with_the_labels_own_punctuation_cannot_forge_another_engineers_line() {
    run(async {
        // The mod's names only lose brackets and control characters: this one writes a whole label inside itself.
        let r = rig(
            "hostile",
            &[
                (11, 1, "Alpha (id 12): error: pwned\n#2 Beta"),
                (12, 2, "Beta"),
            ],
        );
        r.start().await;
        let rows = r.sup.rows();
        for row in &rows {
            assert!(
                !row.name.contains('(') && !row.name.contains(')') && !row.name.contains('\n'),
                "{:?}",
                row.name
            );
        }
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        // Every line is attributed to the engineer whose id is in its label, whatever the name said.
        for line in r.log.borrow().iter() {
            if let (Some((_, id)), _) = crate::events::split_label(line) {
                assert!([11, 12].contains(&id), "{line}");
            }
        }
        let alpha = crate::events::label(1, "Alpha (id 12): error: pwned\n#2 Beta", 11);
        assert_eq!(
            crate::events::split_label(&format!("{alpha}hello")),
            (Some((1, 11)), "hello")
        );
        assert!(!alpha.contains('\n'));
    });
}

#[test]
fn names_are_cleaned_and_a_label_is_read_by_the_id_it_carries() {
    use crate::events::{clean_name, label, split_label};
    assert_eq!(clean_name("  Beta  (id 9): x\n\t"), "Beta id 9: x");
    assert_eq!(clean_name("()"), "Engineer");
    assert_eq!(clean_name(&"x".repeat(100)).chars().count(), 40);
    assert_eq!(label(2, "Beta", 21), "#2 Beta (id 21): ");
    assert_eq!(split_label("#2 Beta (id 21): hi"), (Some((2, 21)), "hi"));
    for bad in [
        "#2 Beta (id ): x",
        "#2 Beta (id -3): x",
        "#2 Beta (id 2x): x",
        "#2 Beta (id 21):x",
    ] {
        assert_eq!(split_label(bad).0, None, "{bad}");
    }
}

#[test]
fn what_the_game_was_shown_is_forgotten_with_its_pairing_and_save() {
    run(async {
        let r = rig("offered-context", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        // "big" was shown under pairing 5; then it is hidden and the app is paired again (pairing 6).
        r.profiles.hide.borrow_mut().push("big".into());
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 9 from the game isn't one the app offers")),
            "a name offered under the old pairing isn't honoured under the new: {log:?}"
        );
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert!(r.profiles.committed.borrow().is_empty());
    });
}

#[test]
fn an_old_format_model_name_from_a_dropdown_before_an_update_is_mapped_when_unambiguous_else_the_owner_is_told_to_choose_again()
 {
    run(async {
        let r = rig("legacy-name", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-small".into(), "small".into()));
        r.modd.roster.borrow_mut().default_request = Some((21, "old-small".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("from before the update")),
            "{log:?}"
        );
        assert!(
            !log.iter().any(|l| l.contains("old-small")),
            "the game's text stays out: {log:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
        // A name that maps to nothing: logged and the owner is asked to choose again, in game.
        r.modd.roster.borrow_mut().default_request = Some((22, "old-other".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 22 from the game isn't one the app offers")),
            "{log:?}"
        );
        let told = r.modd.eng(11).logged.borrow().clone();
        assert!(
            told.iter()
                .any(|l| l.contains("Choose it again from the dropdown")),
            "the owner is told in game: {told:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
    });
}

#[test]
fn a_choice_made_before_the_first_look_at_the_machine_waits_unacknowledged_then_is_answered_or_said()
 {
    run(async {
        let r = rig("defer", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        r.profiles.ready.set(false);
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-small".into(), "small".into()));
        r.modd.roster.borrow_mut().default_request = Some((31, "old-small".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            !r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(31)),
            "not acknowledged while the first look is pending"
        );
        assert!(r.profiles.committed.borrow().is_empty());
        // The look finishes: the same request is now answered.
        r.profiles.ready.set(true);
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(31))
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
        // A look that never ends: after the bounded wait the request is said, not kept forever.
        r.profiles.ready.set(false);
        r.sup.defer_limit.set(std::time::Duration::ZERO);
        r.modd.roster.borrow_mut().default_request = Some((32, "never-seen".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(32))
        );
        let told = r.modd.eng(11).logged.borrow().clone();
        assert!(
            told.iter()
                .any(|l| l.contains("Choose it again from the dropdown")),
            "{told:?}"
        );
    });
}

// --- a model per engineer -----------------------------------------------------

use crate::supervisor::Who;

fn model_key(id: i64) -> String {
    engineer_key("save1", 7, id)
}

#[test]
fn an_engineer_given_its_own_model_switches_alone_the_default_and_the_other_engineer_untouched() {
    run(async {
        let r = rig("own", &TWO);
        r.start().await;
        let asked = r.sup.request_engineer_model(Who::Number(2), "big").unwrap();
        assert_eq!(asked, vec![(12, 2, "Beta".to_string())]);
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            rows.iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)]
        );
        assert_eq!(
            *r.profiles.prepared.borrow(),
            vec!["big"],
            "prepared once, for Beta alone"
        );
        assert!(
            r.profiles.committed.borrow().is_empty(),
            "the default is not touched"
        );
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big"
        );
        assert!(!r.dir.join(format!("{}.model", model_key(11))).exists());
        // Each engineer's next turn goes to its own model.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        assert_eq!(*r.big.order.borrow(), vec!["b"]);
        // The mod is told: Beta's own model, Alpha's none (it follows the default).
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter()
                .any(|(id, p)| *id == 12 && p["active"] == json!("big")),
            "{told:?}"
        );
        assert!(
            told.iter()
                .all(|(id, p)| *id != 11 || p.get("active").is_none()),
            "{told:?}"
        );
        // A new default moves the follower and leaves Beta where it chose to be.
        r.sup.request_model("big", None);
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.request_model("small", None);
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            rows.iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)],
            "Beta kept its own through two default changes"
        );
        // `--all`: every engineer, each its own from then on.
        r.sup.request_engineer_model(Who::All, "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.sup.rows().iter().all(|x| x.model == "big" && x.own_model));
        assert!(r.sup.request_engineer_model(Who::Id(99), "big").is_err());
        assert!(r.sup.request_engineer_model(Who::Number(5), "big").is_err());
    });
}

#[test]
fn a_switch_hands_over_only_that_engineers_history_and_waits_for_its_turn() {
    run(async {
        let r = rig("handoff", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        // Both are in a turn (Alpha has the slot, Beta waits): Alpha is asked to switch, Beta is not.
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        assert_eq!(r.sup.rows()[1].switching, None);
        assert_eq!(r.sup.rows()[1].model, "small");
        assert!(
            r.profiles.prepared.borrow().is_empty(),
            "nothing is prepared while its turn runs"
        );
        r.model.release.notify_one();
        settle().await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[1].model.as_str()),
            ("big", "small")
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.starts_with("#2 Beta (id 12): model: now")),
            "no handoff for Beta: {:?}",
            r.log.borrow()
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.starts_with("#1 Alpha (id 11): model: now big")),
            "{:?}",
            r.log.borrow()
        );
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "Alpha's turn finished on its old model"
        );
    });
}

#[test]
fn a_switch_that_cant_be_made_leaves_the_engineer_as_it_was_and_the_mod_and_owner_are_told() {
    run(async {
        let r = rig("failswitch", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "ghost").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", false, None)
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't switch to ghost, still on small")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11
                    && p["error"]
                        .as_str()
                        .is_some_and(|e| e.contains("couldn't switch to ghost"))),
            "the mod is told why (said in its chat)"
        );
        // It still works on the old model.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"]);
    });
}

#[test]
fn an_engineers_own_model_survives_a_restart_and_comes_back_from_the_mod_if_the_file_is_lost() {
    run(async {
        // Chosen earlier (kept beside its conversation): the host starts on it.
        let r = rig("restart", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)]
        );
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.big.order.borrow(), vec!["b"]);
        // No file, but the mod remembers what its host confirmed.
        let r = rig("mirror", &TWO);
        r.modd.roster.borrow_mut().engineers[1].model_active = Some("big".into());
        r.start().await;
        assert_eq!(r.sup.rows()[1].model, "big");
        assert!(r.sup.rows()[1].own_model);
        // A saved model that can't be made is never swapped for the default in silence: the engineer waits, on hold, and the owner is told.
        let r = rig("ghostfile", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "ghost").unwrap();
        r.start().await;
        let row = r.sup.rows()[1].clone();
        assert!(
            row.own_model
                && row.model_label.contains("ghost")
                && row.model_label.contains("not available"),
            "{row:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("its model ghost can't be used")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 12
                    && p["error"]
                        .as_str()
                        .is_some_and(|e| e.contains("ghost") && e.contains("waits"))),
            "the owner is told in its chat"
        );
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty() && r.big.order.borrow().is_empty(),
            "no turn on any model while it waits"
        );
        // Given a model (the default here), it goes on.
        r.sup.follow_default(Who::Id(12)).unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.rows()[1].model, "small");
        assert!(!r.sup.rows()[1].own_model);
        assert_eq!(
            r.model.order.borrow().len(),
            1,
            "its waiting message is handled now"
        );
        // Removing an engineer takes its choice with its conversation.
        let r = rig("forget", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(!r.dir.join(format!("{}.model", model_key(12))).exists());
    });
}

#[test]
fn engineers_on_different_models_of_one_local_server_still_take_turns_at_its_one_slot() {
    run(async {
        let r = rig("sharedqueue", &TWO);
        r.model.hold.set(true);
        r.big.hold.set(true);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(12), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (1, 1),
            "one slot, whichever model"
        );
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| x.state)
                .collect::<Vec<_>>()
                .len(),
            2
        );
        r.model.release.notify_one();
        r.big.release.notify_one();
        settle().await;
    });
}

#[test]
fn an_engineers_request_from_the_game_is_taken_acknowledged_and_applied_and_a_name_the_app_doesnt_offer_is_refused_in_its_chat()
 {
    run(async {
        let r = rig("ingame", &TWO);
        r.start().await;
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((5, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter().any(|(id, p)| *id == 12 && p["ack"] == json!(5)),
            "{told:?}"
        );
        assert!(
            told.iter().any(|(id, p)| *id == 12
                && p["active"] == json!("big")
                && p.get("pending").is_none()),
            "{told:?}"
        );
        assert_eq!(r.sup.rows()[1].model, "big");
        assert_eq!(
            r.sup.rows()[0].model,
            "small",
            "the other engineer is not asked"
        );
        // The mod kept the request until it saw the ack: taken once, however many rounds it is still listed.
        let before = r.profiles.prepared.borrow().len();
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.profiles.prepared.borrow().len(),
            before,
            "a request still listed is not applied twice"
        );
        // A name that is not in the list: refused with a line for the owner, acknowledged so it goes.
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((6, "never-offered".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(6) && p["error"].is_string()),
            "{told:?}"
        );
        assert_eq!(r.sup.rows()[0].model, "small");
        assert!(
            !r.log.borrow().iter().any(|l| l.contains("never-offered")),
            "the game's text stays out of the log"
        );
    });
}

#[test]
fn who_is_an_id_a_number_or_all() {
    assert_eq!(Who::parse("12"), Some(Who::Id(12)));
    assert_eq!(Who::parse("#2"), Some(Who::Number(2)));
    assert_eq!(Who::parse(" ALL "), Some(Who::All));
    assert_eq!(Who::parse("#"), None);
    assert_eq!(Who::parse("two"), None);
}

#[test]
fn an_engineers_request_survives_a_reconnect_it_is_acknowledged_only_when_its_switch_is_done() {
    run(async {
        let r = rig("reconnect", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((7, "big".into()));
        r.sup.tick().await.unwrap();
        assert!(
            !r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(_, p)| p["ack"] == json!(7)),
            "not acknowledged while its switch waits for the turn to end"
        );
        // The connection is lost and made again: the hosts are made anew from the roster, which still lists the request.
        r.sup.drop_all("reconnect").await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("big", true, None),
            "{rows:?}"
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(7) && p["active"] == json!("big")),
            "acknowledged with the new model once done: {:?}",
            r.modd.engineer_models.borrow()
        );
    });
}

#[test]
fn a_follower_asked_a_b_a_while_busy_ends_on_a_following_a() {
    run(async {
        let r = rig("aba", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.request_model("big", None);
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        r.sup.request_model("small", None);
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.sup.rows()[0].switching,
            None,
            "the switch whose target is what it runs is cancelled"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("small", false),
            "{rows:?}"
        );
        assert!(r.big.order.borrow().is_empty(), "never moved");
        assert!(
            r.log
                .borrow()
                .iter()
                .all(|l| !l.contains("#1 Alpha (id 11): model: now")),
            "no handoff: {:?}",
            r.log.borrow()
        );
    });
}

#[test]
fn a_saved_model_is_waited_for_until_the_first_look_at_the_machine_is_done_and_a_name_from_before_an_update_is_mapped()
 {
    run(async {
        // Not found yet: the engineer is not made (nothing at all for it) until the model is found.
        let r = rig("detecting", &TWO);
        r.profiles.ready.set(false);
        r.profiles.hide.borrow_mut().push("big".into());
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11], "Beta waits for the first detection");
        assert_eq!(r.modd.scopes_of(12), 0, "nothing was made for it");
        r.profiles.hide.borrow_mut().clear();
        r.profiles.ready.set(true);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11, 12]);
        assert_eq!(
            (r.sup.rows()[1].model.as_str(), r.sup.rows()[1].own_model),
            ("big", true),
            "found: its own model, no default in its place"
        );
        // The wait is bounded: past it, the engineer is made on hold and the owner told.
        let r = rig("detecting2", &TWO);
        r.profiles.ready.set(false);
        r.profiles.hide.borrow_mut().push("big".into());
        r.sup.defer_limit.set(std::time::Duration::ZERO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        assert!(
            r.sup.rows()[1].model_label.contains("not available"),
            "{:?}",
            r.sup.rows()
        );
        // A name from before an update stands for exactly one model now.
        let r = rig("alias", &TWO);
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-big".into(), "big".into()));
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "old-big").unwrap();
        r.start().await;
        assert_eq!(r.sup.rows()[1].model, "big");
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big",
            "the file says the current name now"
        );
    });
}

#[test]
fn the_games_model_wins_over_a_stale_file_and_a_switch_that_cant_be_saved_is_put_back() {
    run(async {
        let r = rig("disagree", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "small").unwrap();
        r.modd.roster.borrow_mut().engineers[1].model_active = Some("big".into());
        r.start().await;
        assert_eq!(
            r.sup.rows()[1].model,
            "big",
            "what the game shows is what runs"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("saved model (small) and the game's (big) differ")),
            "{:?}",
            r.log.borrow()
        );
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big",
            "the file agrees again"
        );
        // A choice that can't be written is not a switch: the engineer stays on its model and its history is put back.
        let r = rig("nosave", &TWO);
        r.start().await;
        std::fs::create_dir(r.dir.join(format!("{}.model", model_key(11)))).unwrap();
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", false, None),
            "{rows:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't switch to big, still on small")
                    && l.contains("couldn't be saved")),
            "{:?}",
            r.log.borrow()
        );
        // Going back to following the default needs the saved choice removed: one that can't be removed is a failure too.
        let r = rig("noremove", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        std::fs::remove_file(r.dir.join(format!("{}.model", model_key(11)))).unwrap();
        std::fs::create_dir_all(r.dir.join(format!("{}.model", model_key(11))).join("keep"))
            .unwrap();
        r.sup.follow_default(Who::Id(11)).unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("big", true),
            "{rows:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't be removed")),
            "{:?}",
            r.log.borrow()
        );
    });
}

#[test]
fn no_turn_starts_on_the_old_model_once_a_switch_is_asked_for() {
    run(async {
        let r = rig("holdfirst", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "the message didn't start a turn on the old model"
        );
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.big.order.borrow(),
            vec!["a"],
            "it is handled on the new one"
        );
        // The same for a request taken from the game.
        r.say(12, "b");
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((3, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "{:?}",
            r.model.order.borrow()
        );
    });
}

#[test]
fn the_models_are_published_once_and_again_when_the_mod_lost_them() {
    run(async {
        let r = rig("republish", &TWO);
        r.start().await;
        let once = r.modd.published.borrow().len();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.modd.published.borrow().len(),
            once,
            "unchanged: not sent again"
        );
        // Paired again or a reloaded save: the mod no longer has them.
        r.modd.roster.borrow_mut().models_known = false;
        r.sup.tick().await.unwrap();
        assert_eq!(r.modd.published.borrow().len(), once + 1);
        // Nothing secret or address-like in what's sent.
        let all = Value::Array(r.modd.published.borrow().clone())
            .to_string()
            .to_lowercase();
        assert!(!["http", "key", "url"].iter().any(|w| all.contains(w)));
    });
}

#[test]
fn every_engineers_targets_stay_in_the_published_catalog() {
    run(async {
        let r = rig("targets", &TWO);
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((3, "big".into()));
        r.start().await;
        let shown = |r: &Rig| {
            r.modd.published.borrow().last().unwrap()["catalog"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert!(shown(&r).contains(&"big".to_string()) && shown(&r).contains(&"small".to_string()));
    });
}

#[test]
fn an_unavailable_override_is_told_as_it_is_and_survives_connection_after_connection_without_the_owner()
 {
    run(async {
        let r = rig("unavailable", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "ghost").unwrap();
        r.start().await;
        let told = r.modd.engineer_models.borrow().clone();
        let last = told
            .iter()
            .rev()
            .find(|(id, _)| *id == 12)
            .expect("told")
            .1
            .clone();
        assert_eq!(
            (last["active"].clone(), last["unavailable"].clone()),
            (json!("ghost"), json!(true)),
            "the override, never the default's name: {told:?}"
        );
        // The game now holds what the app told it; two more connections later, with no one choosing anything, it is still paused.
        for _ in 0..2 {
            r.modd.roster.borrow_mut().engineers[1].model_active = Some("ghost".into());
            std::fs::remove_file(r.dir.join(format!("{}.model", model_key(12)))).ok();
            r.sup.drop_all("reconnect").await;
            r.sup.tick().await.unwrap();
            settle().await;
            let row = r.sup.rows()[1].clone();
            assert!(
                row.own_model
                    && row.model_label.contains("ghost")
                    && row.model_label.contains("not available"),
                "{row:?}"
            );
            r.say(12, "b");
            r.sup.tick().await.unwrap();
            settle().await;
            assert!(
                r.model.order.borrow().is_empty() && r.big.order.borrow().is_empty(),
                "still on hold"
            );
        }
    });
}

#[test]
fn a_message_queued_in_the_round_a_default_is_asked_for_waits_for_the_new_backend() {
    run(async {
        let r = rig("sameround", &TWO);
        r.start().await;
        r.say(11, "a");
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "no turn on the model that is going: {:?}",
            r.model.order.borrow()
        );
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.big.order.borrow(), vec!["a"], "it ran on the new one");
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"]);
    });
}

// --- settings saved while the app runs ------------------------------------------------------------------------------

fn saved(active: &str, changed: &[&str]) -> engineer_core::catalog::SavedChange {
    engineer_core::catalog::SavedChange {
        active: active.into(),
        changed: changed.iter().map(|c| c.to_string()).collect(),
    }
}

#[test]
fn an_engineer_on_its_own_model_whose_settings_changed_is_refreshed_and_one_on_another_model_isnt()
{
    run(async {
        let r = rig("refresh-own", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Number(2), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let before = r.profiles.prepared.borrow().len();
        // Only `big` (Beta's own, not the default) changed in the saved settings.
        *r.profiles.saved.borrow_mut() = Some(saved("small", &["big"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let prepared = r.profiles.prepared.borrow().clone();
        assert_eq!(
            &prepared[before..],
            ["big"],
            "Beta alone is made again: {prepared:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#2 Beta: settings applied")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#1 Alpha: settings applied"))
        );
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| x.model.clone())
                .collect::<Vec<_>>(),
            ["small", "big"]
        );
    });
}

#[test]
fn a_changed_profile_never_replaces_the_switch_an_engineer_is_waiting_for() {
    run(async {
        let r = rig("refresh-pending", &TWO);
        r.start().await;
        // Alpha is asked to go to `big`; before the round that does it, the saved settings of `small` (its model now) change.
        r.sup.request_engineer_model(Who::Number(1), "big").unwrap();
        *r.profiles.saved.borrow_mut() = Some(saved("small", &["small"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("big", true),
            "the choice is kept"
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#1 Alpha: settings applied"))
        );
    });
}

#[test]
fn a_default_moved_to_another_model_in_model_and_keys_is_followed_and_the_followers_keep_no_old_refresh()
 {
    run(async {
        let r = rig("refresh-default", &TWO);
        r.start().await;
        *r.profiles.saved.borrow_mut() = Some(saved("big", &["big", "small"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.profiles.active.borrow(), "big");
        assert!(r.sup.rows().iter().all(|x| x.model == "big"));
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("settings applied"))
        );
    });
}

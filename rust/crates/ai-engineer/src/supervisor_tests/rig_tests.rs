//! The fakes and the rig the supervisor's tests run in.
use super::*;
use engineer_core::agent::CliHandle;

pub(super) const ENDPOINT: &str = "http://127.0.0.1:18080";

// --- the fake model server: one request at a time is what the queue allows; this records what it was asked ------------

#[derive(Default)]
pub(super) struct Model {
    pub(super) active: Cell<usize>,
    pub(super) max: Cell<usize>,
    /// Who asked, in the order the requests reached the server.
    pub(super) order: RefCell<Vec<String>>,
    pub(super) hold: Cell<bool>,
    /// Every request fails (the model's quota is used up).
    pub(super) fail: Cell<bool>,
    pub(super) release: Notify,
    pub(super) done: RefCell<Vec<String>>,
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

pub(super) struct Eng {
    pub(super) id: i64,
    pub(super) pairing: i64,
    pub(super) items: RefCell<Vec<PollItem>>,
    pub(super) seq: Cell<i64>,
    pub(super) said: RefCell<Vec<String>>,
    pub(super) logged: RefCell<Vec<String>>,
    pub(super) polls: Cell<usize>,
    pub(super) revoked: Cell<bool>,
    pub(super) overflow: Cell<bool>,
    pub(super) clear_gen: Cell<i64>,
    /// Calls that still reached this scope after it was revoked (must stay 0: they fail locally in the real one).
    pub(super) after_revoke: Cell<usize>,
    pub(super) tick: Cell<i64>,
}

impl Eng {
    pub(super) fn push(&self, kind: &str, data: Value) {
        self.seq.set(self.seq.get() + 1);
        self.items.borrow_mut().push(PollItem {
            id: self.seq.get(),
            kind: kind.into(),
            data,
            tick: self.tick.get(),
        });
    }
    pub(super) fn say_text(&self) -> Vec<String> {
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
    async fn status(&self, _t: &str, _busy: &str) -> Result<(), String> {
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
pub(super) struct FakeMod {
    pub(super) roster: RefCell<Roster>,
    pub(super) scopes: RefCell<Vec<Rc<Eng>>>,
    pub(super) published: RefCell<Vec<Value>>,
    /// What the app told the mod of each engineer's model (engineer scope), in order.
    pub(super) engineer_models: RefCell<Vec<(i64, Value)>>,
    pub(super) roster_error: RefCell<Option<String>>,
    /// What a scope made from now on starts with (a restarted app finds the game where it was).
    pub(super) next_seq: Cell<i64>,
    pub(super) clear_gen: Cell<i64>,
}

impl FakeMod {
    pub(super) fn new(entries: &[(i64, i64, &str)]) -> Rc<FakeMod> {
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
    pub(super) fn eng(&self, id: i64) -> Rc<Eng> {
        self.scopes
            .borrow()
            .iter()
            .rev()
            .find(|e| e.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("no scope for {id}"))
    }
    pub(super) fn scopes_of(&self, id: i64) -> usize {
        self.scopes.borrow().iter().filter(|e| e.id == id).count()
    }
}

/// The app's end of the fake mod.
pub(super) struct FakeBridge(Rc<FakeMod>);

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

pub(super) struct Profiles {
    pub(super) backends: HashMap<String, Backend>,
    pub(super) prepared: RefCell<Vec<String>>,
    pub(super) committed: RefCell<Vec<String>>,
    pub(super) active: RefCell<String>,
    pub(super) fail_commit: Cell<bool>,
    /// Names the live catalog doesn't list (a look at the machine that failed).
    pub(super) hide: RefCell<Vec<String>>,
    /// Every name the catalog listed (what the real profiles keep of what the game was shown).
    pub(super) remembered: RefCell<Vec<String>>,
    /// Old names a dropdown from before an update may still send, and what they are now.
    pub(super) aliases: RefCell<Vec<(String, String)>>,
    /// Whether the first look at the machine is done.
    pub(super) ready: Cell<bool>,
    /// The next preparation waits for this (a coding CLI that takes its time).
    pub(super) slow: RefCell<Option<Rc<Notify>>>,
    /// What the next look at the saved settings finds.
    pub(super) saved: RefCell<Option<engineer_core::catalog::SavedChange>>,
}

#[async_trait(?Send)]
impl ProfileSwitcher for Profiles {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        self.prepared.borrow_mut().push(name.into());
        let slow = self.slow.borrow_mut().take();
        if let Some(ready) = slow {
            ready.notified().await;
        }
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

pub(super) fn backend(name: &str, model: Rc<Model>) -> Backend {
    let settings = AgentConfig {
        provider: Some("local".into()),
        model: name.into(),
        manner: engineer_core::config::Manner::new("medium", None),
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

pub(super) struct Rig {
    pub(super) modd: Rc<FakeMod>,
    pub(super) model: Rc<Model>,
    pub(super) big: Rc<Model>,
    pub(super) sup: Rc<Supervisor>,
    pub(super) queues: Rc<QueueSet>,
    pub(super) profiles: Rc<Profiles>,
    pub(super) dir: PathBuf,
    pub(super) log: Rc<RefCell<Vec<String>>>,
    /// What the window was told about the engineers, each time it changed.
    pub(super) reports: Rc<RefCell<Vec<Vec<crate::events::EngineerRow>>>>,
}

pub(super) fn dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("aie-sup-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

pub(super) fn rig(tag: &str, entries: &[(i64, i64, &str)]) -> Rig {
    rig_with(tag, entries, false)
}

pub(super) fn rig_with(tag: &str, entries: &[(i64, i64, &str)], warm: bool) -> Rig {
    rig_built(tag, entries, warm, None)
}

/// A rig whose first model is a CLI's: `cli` stands in for the program.
pub(super) fn rig_cli(tag: &str, entries: &[(i64, i64, &str)], cli: Rc<dyn CliHandle>) -> Rig {
    rig_built(tag, entries, false, Some(cli))
}

fn rig_built(
    tag: &str,
    entries: &[(i64, i64, &str)],
    warm: bool,
    cli: Option<Rc<dyn CliHandle>>,
) -> Rig {
    let model = Rc::new(Model::default());
    let big = Rc::new(Model::default());
    let modd = FakeMod::new(entries);
    let dir = dir(tag);
    let profiles = Rc::new(Profiles {
        backends: HashMap::from([
            (
                "small".to_string(),
                Backend {
                    cli,
                    ..backend("small", model.clone())
                },
            ),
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
        slow: RefCell::new(None),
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
        "../../../engineer-core/tests/fixtures/tools.json"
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

pub(super) fn run<F: std::future::Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&rt, f)
}

pub(super) async fn settle() {
    for _ in 0..30 {
        tokio::task::yield_now().await;
    }
}

impl Rig {
    /// The first round makes the hosts, the second their first polls (which only record where to start).
    pub(super) async fn start(&self) {
        self.sup.tick().await.unwrap();
        self.sup.tick().await.unwrap();
        settle().await;
    }
    pub(super) fn say(&self, id: i64, who: &str) {
        self.modd
            .eng(id)
            .push("message", json!({"text": format!("from-{who}")}));
    }
    pub(super) fn queue(&self) -> Rc<engineer_core::inference::InferenceQueue> {
        self.queues.queue(ENDPOINT)
    }
}

pub(super) const TWO: [(i64, i64, &str); 2] = [(11, 1, "Alpha"), (12, 2, "Beta")];

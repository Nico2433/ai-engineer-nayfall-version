//! Test doubles for the agent and runner: a scripted model, a recording game, hooks.
#![allow(dead_code)]
use async_trait::async_trait;
use engineer_core::agent::{Hooks, ToolOutcome, ToolResult};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

pub fn catalog() -> Catalog {
    Catalog::new(&catalog_tools())
}

/// The frozen parity catalog's tools.
pub fn catalog_tools() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/tools.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

pub fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

pub fn call(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": name, "input": input})
}

/// A scripted response: `{content, stop_reason}`.
pub fn reply(stop_reason: &str, content: Vec<Value>) -> Value {
    json!({"stop_reason": stop_reason, "content": content})
}

/// Scripted Messages API: each request returns the next response and is recorded.
pub struct FakeApi {
    pub responses: RefCell<VecDeque<Value>>,
    pub requests: RefCell<Vec<Value>>,
    /// While set, every request fails with it.
    pub fail: RefCell<Option<ApiError>>,
}

impl FakeApi {
    pub fn new(responses: Vec<Value>) -> Rc<FakeApi> {
        Rc::new(FakeApi {
            responses: RefCell::new(responses.into()),
            requests: RefCell::new(vec![]),
            fail: RefCell::new(None),
        })
    }
    pub fn request_count(&self) -> usize {
        self.requests.borrow().len()
    }
    pub fn request(&self, i: usize) -> Value {
        self.requests.borrow()[i].clone()
    }
}

#[async_trait(?Send)]
impl MessagesApi for FakeApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        self.requests.borrow_mut().push(request.clone());
        if let Some(e) = self.fail.borrow().clone() {
            return Err(e);
        }
        let response = self.responses.borrow_mut().pop_front();
        let n = self.requests.borrow().len();
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        if signal.aborted() {
            return Err(ApiError::Other("aborted".into()));
        }
        let Some(response) = response else {
            return Err(ApiError::Other("No scripted response left".into()));
        };
        let mut out = serde_json::Map::new();
        out.insert("id".into(), json!(format!("msg_{n}")));
        for (k, v) in response.as_object().unwrap() {
            out.insert(k.clone(), v.clone());
        }
        Ok(Value::Object(out))
    }
}

pub type ToolFn = Box<dyn FnMut(&str, &Value) -> ToolOutcome>;

/// Hooks that record what the agent says and calls, with a replaceable tool behavior and an inbox of mid-turn messages.
pub struct TestHooks {
    pub said: RefCell<Vec<(String, bool)>>,
    pub tools: RefCell<Vec<(String, Value)>>,
    pub inbox: RefCell<Vec<String>>,
    /// Messages a turn took and handed back.
    pub given_back: RefCell<Vec<String>>,
    pub handler: RefCell<ToolFn>,
    pub spent: Cell<f64>,
    /// The lines the agent wrote to the app's log.
    pub logs: RefCell<Vec<String>>,
    /// The seconds of turns that ended with no answer from the model.
    pub waits: RefCell<Vec<f64>>,
}

impl TestHooks {
    pub fn new() -> TestHooks {
        TestHooks {
            said: RefCell::new(vec![]),
            tools: RefCell::new(vec![]),
            inbox: RefCell::new(vec![]),
            given_back: RefCell::new(vec![]),
            // (As the mod: a job it starts is said with `started`.)
            handler: RefCell::new(Box::new(|name, input| {
                Ok(ToolResult::Ok(if catalog().is_job(name, input) {
                    json!({"started": name})
                } else {
                    json!({"ok": name})
                }))
            })),
            spent: Cell::new(0.0),
            logs: RefCell::new(vec![]),
            waits: RefCell::new(vec![]),
        }
    }
    pub fn with(handler: impl FnMut(&str, &Value) -> ToolOutcome + 'static) -> TestHooks {
        let h = TestHooks::new();
        *h.handler.borrow_mut() = Box::new(handler);
        h
    }
    pub fn tool_names(&self) -> Vec<String> {
        self.tools.borrow().iter().map(|(n, _)| n.clone()).collect()
    }
    pub fn said_texts(&self) -> Vec<String> {
        self.said.borrow().iter().map(|(t, _)| t.clone()).collect()
    }
}

#[async_trait(?Send)]
impl Hooks for TestHooks {
    fn give_back(&self, messages: Vec<String>) {
        self.given_back.borrow_mut().extend(messages);
    }
    async fn say(&self, text: &str, progress: bool) {
        self.said.borrow_mut().push((text.to_string(), progress));
    }
    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome {
        self.tools
            .borrow_mut()
            .push((name.to_string(), input.clone()));
        (self.handler.borrow_mut())(name, input)
    }
    fn take_messages(&self) -> Vec<String> {
        self.inbox.borrow_mut().drain(..).collect()
    }
    fn cost(&self, d: f64) {
        self.spent.set(self.spent.get() + d);
    }
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }
    fn waited(&self, seconds: f64) {
        self.waits.borrow_mut().push(seconds);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// FakeGame: the mod's /aie protocol in memory

use engineer_core::game::{Game, Poll, PollItem, PollOptions, WorldReply};
use engineer_core::tips::Tip;
use std::future::Future;
use std::pin::Pin;

pub type Handler = Rc<dyn Fn(Value) -> Pin<Box<dyn Future<Output = ToolResult>>>>;

#[derive(Default)]
pub struct GameState {
    pub said: Vec<(String, bool)>,
    pub statuses: Vec<String>,
    pub calls: Vec<(String, Value)>,
    pub queue: Vec<PollItem>,
    pub seq: i64,
    pub tick: i64,
    pub busy: bool,
    pub keep_busy: bool,
    pub name: Option<String>,
    pub autopilot: bool,
    pub keep_busy_state: Option<String>,
    /// Whether each poll said the AI was in a turn.
    pub thinking: Vec<bool>,
    pub unanswered: Vec<bool>,
    /// The next poll says events were dropped.
    pub overflow: bool,
    /// While set, nothing can be said in the game.
    pub mute: bool,
    /// The turn stamp each poll sent, and what the save held for the next one (answered once).
    pub turns_sent: Vec<Option<i64>>,
    pub turn_held: Option<i64>,
    /// A mod that keeps the stamp as the real one does (the answer is the one held before the write; 0 for none).
    pub mod_stamps: Option<i64>,
    pub handlers: std::collections::HashMap<String, Handler>,
    pub build_log: Vec<(i64, String)>,
    pub surface: Option<String>,
    pub brief: Option<String>,
    pub patches: Option<bool>,
    pub world_status: Option<String>,
    pub world_rev: Option<i64>,
    pub tip_list: Vec<Tip>,
    pub world_calls: usize,
    pub tip_calls: usize,
    pub world_fails: usize,
    pub cheats_allowed: bool,
    pub memory: Option<String>,
    pub pairing: i64,
    pub cheats_sent: Vec<bool>,
    pub logged: Vec<String>,
    /// How many `log` calls carried them.
    pub log_calls: usize,
    /// Make these operations fail (a dropped connection).
    pub fail_poll: Option<String>,
    pub fail_status: Option<String>,
}

pub struct FakeGame {
    pub s: RefCell<GameState>,
    /// A status ending with this waits until `open_status()`.
    pub status_hold: RefCell<Option<String>>,
    pub status_gate: RefCell<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl FakeGame {
    pub fn new() -> Rc<FakeGame> {
        Rc::new(FakeGame {
            s: RefCell::new(GameState {
                pairing: 1,
                ..Default::default()
            }),
            status_hold: RefCell::new(None),
            status_gate: RefCell::new(None),
        })
    }
    pub fn push(&self, kind: &str, data: Value) {
        let mut s = self.s.borrow_mut();
        s.seq += 1;
        let item = PollItem {
            id: s.seq,
            kind: kind.into(),
            data,
            tick: s.tick,
        };
        s.queue.push(item);
    }
    pub fn open_status(&self) {
        if let Some(tx) = self.status_gate.borrow_mut().take() {
            let _ = tx.send(());
        }
    }
    pub fn said(&self) -> Vec<(String, bool)> {
        self.s.borrow().said.clone()
    }
    pub fn said_texts(&self) -> Vec<String> {
        self.said().into_iter().map(|(t, _)| t).collect()
    }
    pub fn statuses(&self) -> Vec<String> {
        self.s.borrow().statuses.clone()
    }
    pub fn calls(&self) -> Vec<(String, Value)> {
        self.s.borrow().calls.clone()
    }
    pub fn called(&self, name: &str) -> usize {
        self.s
            .borrow()
            .calls
            .iter()
            .filter(|(n, _)| n == name)
            .count()
    }
    pub fn logged(&self) -> Vec<String> {
        self.s.borrow().logged.clone()
    }
    pub fn on_tool(
        &self,
        name: &str,
        handler: impl Fn(Value) -> Pin<Box<dyn Future<Output = ToolResult>>> + 'static,
    ) {
        self.s
            .borrow_mut()
            .handlers
            .insert(name.into(), Rc::new(handler));
    }
    /// A tool the turn waits on until `release()`.
    pub fn hold(&self, name: &str) -> Held {
        let held = Held {
            tx: Rc::new(RefCell::new(None)),
            tool: name.to_string(),
        };
        let slot = held.tx.clone();
        self.on_tool(name, move |_| {
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            *slot.borrow_mut() = Some(tx);
            let tool = String::new();
            Box::pin(async move {
                let _ = rx.await;
                let _ = tool;
                ToolResult::Ok(json!({"started": "held"}))
            })
        });
        held
    }
}

pub struct Held {
    tx: Rc<RefCell<Option<tokio::sync::oneshot::Sender<()>>>>,
    pub tool: String,
}

impl Held {
    /// Waits (up to 10 s) until the held tool has been called, i.e. the turn is waiting on it. A fixed sleep guessed this and
    /// made `release` a no-op under load, leaving the turn waiting forever.
    pub async fn started(&self) {
        for _ in 0..2000 {
            if self.tx.borrow().is_some() {
                return;
            }
            sleep(5).await;
        }
        panic!("the held tool {} was never called", self.tool);
    }

    pub fn release(&self) {
        if let Some(tx) = self.tx.borrow_mut().take() {
            let _ = tx.send(());
        }
    }
}

#[async_trait(?Send)]
impl Game for FakeGame {
    async fn poll(&self, after: i64, options: PollOptions) -> Result<Poll, String> {
        let mut s = self.s.borrow_mut();
        if let Some(e) = &s.fail_poll {
            return Err(e.clone());
        }
        s.thinking.push(options.thinking);
        s.unanswered.push(options.unanswered);
        s.turns_sent.push(options.turn);
        let mut turn = s.turn_held.take();
        if let Some(stored) = s.mod_stamps {
            turn = turn.or(Some(stored));
            if let Some(sent) = options.turn {
                s.mod_stamps = Some(sent);
            }
        }
        s.cheats_sent.push(options.cheats);
        let lines: Vec<(i64, String)> = s
            .build_log
            .iter()
            .filter(|(n, _)| *n > options.build_after)
            .cloned()
            .collect();
        Ok(Poll {
            build_log: lines,
            paired: true,
            seq: Some(s.seq),
            tick: Some(s.tick),
            items: s.queue.iter().filter(|i| i.id > after).cloned().collect(),
            busy: s.busy,
            keep_busy: s.keep_busy,
            name: s.name.clone(),
            surface: s.surface.clone(),
            world_rev: s.world_rev,
            autopilot: s.autopilot,
            keep_busy_state: s.keep_busy_state.clone(),
            cheats_allowed: s.cheats_allowed,
            memory: s.memory.clone(),
            pairing: Some(s.pairing),
            overflow: std::mem::take(&mut s.overflow),
            turn,
            ..Default::default()
        })
    }
    async fn say(&self, text: &str, progress: bool) -> Result<(), String> {
        if self.s.borrow().mute {
            return Err("RCON connection closed".into());
        }
        self.s.borrow_mut().said.push((text.to_string(), progress));
        Ok(())
    }
    async fn status(&self, text: &str, _busy: &str) -> Result<(), String> {
        let hold = self
            .status_hold
            .borrow()
            .as_ref()
            .is_some_and(|h| text.ends_with(h.as_str()));
        if hold {
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            *self.status_gate.borrow_mut() = Some(tx);
            let _ = rx.await;
        }
        let mut s = self.s.borrow_mut();
        if let Some(e) = &s.fail_status {
            return Err(e.clone());
        }
        s.statuses.push(text.to_string());
        Ok(())
    }
    async fn log(&self, text: &str) -> Result<(), String> {
        // (As the mod: one note a line.)
        self.s.borrow_mut().log_calls += 1;
        self.s
            .borrow_mut()
            .logged
            .extend(text.lines().map(String::from));
        Ok(())
    }
    async fn tool(&self, name: &str, args: &Value) -> Result<ToolResult, String> {
        let handler = {
            let mut s = self.s.borrow_mut();
            s.calls.push((name.to_string(), args.clone()));
            s.handlers.get(name).cloned()
        };
        Ok(match handler {
            Some(h) => h(args.clone()).await,
            // (As the mod: a job it starts is said with `started`.)
            None if catalog().is_job(name, args) => ToolResult::Ok(json!({"started": name})),
            None => ToolResult::Ok(json!({"done": name})),
        })
    }
    async fn world(&self) -> Result<WorldReply, String> {
        let mut s = self.s.borrow_mut();
        s.world_calls += 1;
        if s.world_fails > 0 {
            s.world_fails -= 1;
            return Err("The game didn't answer".into());
        }
        let mut world = serde_json::Map::new();
        world.insert(
            "planet".into(),
            s.surface.clone().map(Value::from).unwrap_or(Value::Null),
        );
        world.insert(
            "surface".into(),
            s.surface.clone().map(Value::from).unwrap_or(Value::Null),
        );
        if let Some(p) = s.patches {
            world.insert("static".into(), json!({"patches": p}));
        }
        Ok(WorldReply {
            world: Value::Object(world),
            brief: s.brief.clone(),
            status: s.world_status.clone(),
            world_rev: s.world_rev,
        })
    }
    async fn tips(&self) -> Result<Vec<Tip>, String> {
        let mut s = self.s.borrow_mut();
        s.tip_calls += 1;
        Ok(s.tip_list.clone())
    }
}

/// Runs a test body inside a `LocalSet` (turns are local tasks). A body that stalls fails after 60 s instead of hanging
/// the whole test run (a timing-dependent test was seen to stall under load).
pub async fn local<F: Future>(f: F) -> F::Output {
    match tokio::time::timeout(
        std::time::Duration::from_secs(60),
        tokio::task::LocalSet::new().run_until(f),
    )
    .await
    {
        Ok(v) => v,
        Err(_) => panic!("the test body stalled for 60 s (hung await)"),
    }
}

/// Waits until `cond` holds (a test that waits on a held call must not guess how long the turn takes to reach it: Windows
/// writes files slower than Linux, and a gate opened before it was closed leaves the turn waiting for ever).
pub async fn until(cond: impl Fn() -> bool) {
    while !cond() {
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

pub async fn sleep(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
}

// A state store in memory.
use engineer_core::runner::StateStore;

pub struct MemoryStore {
    pub state: RefCell<Option<Value>>,
    pub saves: Cell<usize>,
    pub seen: RefCell<Vec<Value>>,
    #[allow(clippy::type_complexity)]
    pub fail_when: RefCell<Option<Box<dyn Fn(&Value) -> bool>>>,
}

impl MemoryStore {
    pub fn new() -> Rc<MemoryStore> {
        Rc::new(MemoryStore {
            state: RefCell::new(None),
            saves: Cell::new(0),
            seen: RefCell::new(vec![]),
            fail_when: RefCell::new(None),
        })
    }
    pub fn with(initial: Value) -> Rc<MemoryStore> {
        let s = MemoryStore::new();
        *s.state.borrow_mut() = Some(initial);
        s
    }
    pub fn get(&self) -> Option<Value> {
        self.state.borrow().clone()
    }
}

/// A `StateStore` that shares a `MemoryStore` (so tests can inspect it while the runner owns a box).
pub struct SharedStore(pub Rc<MemoryStore>);

impl StateStore for SharedStore {
    fn load(&self) -> Option<Value> {
        self.0.state.borrow().clone()
    }
    fn save(&self, state: &Value) -> Result<(), String> {
        if self.0.fail_when.borrow().as_ref().is_some_and(|f| f(state)) {
            return Err("ENOSPC: no space left on device".into());
        }
        self.0.saves.set(self.0.saves.get() + 1);
        self.0.seen.borrow_mut().push(state.clone());
        *self.0.state.borrow_mut() = Some(state.clone());
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// A profile switcher that hands out fake backends

use engineer_core::agent::{AgentConfig, format_of};
use engineer_core::runner::{Backend, CatalogEntry, ProfileSwitcher, Runner};
use std::collections::HashMap;

pub struct FakeSwitcher {
    pub settings: RefCell<HashMap<String, AgentConfig>>,
    pub apis: RefCell<HashMap<String, Rc<FakeApi>>>,
    pub prepared: RefCell<Vec<String>>,
    pub committed: RefCell<Vec<String>>,
    pub warmed: RefCell<Vec<String>>,
    pub fail_prepare: Cell<bool>,
    pub fail_commit: Cell<bool>,
    pub catalog: RefCell<Option<Vec<CatalogEntry>>>,
    pub active: RefCell<Option<String>>,
}

impl FakeSwitcher {
    pub fn new(settings: Vec<(&str, AgentConfig)>) -> Rc<FakeSwitcher> {
        Rc::new(FakeSwitcher {
            settings: RefCell::new(
                settings
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            ),
            apis: RefCell::new(HashMap::new()),
            prepared: RefCell::new(vec![]),
            committed: RefCell::new(vec![]),
            warmed: RefCell::new(vec![]),
            fail_prepare: Cell::new(false),
            fail_commit: Cell::new(false),
            catalog: RefCell::new(None),
            active: RefCell::new(None),
        })
    }
    /// The scripted API a name hands out (made on first use).
    pub fn api(&self, name: &str) -> Rc<FakeApi> {
        self.apis
            .borrow_mut()
            .entry(name.to_string())
            .or_insert_with(|| FakeApi::new(vec![]))
            .clone()
    }
    pub fn prepared(&self) -> Vec<String> {
        self.prepared.borrow().clone()
    }
    pub fn committed(&self) -> Vec<String> {
        self.committed.borrow().clone()
    }
}

#[async_trait(?Send)]
impl ProfileSwitcher for FakeSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        self.prepared.borrow_mut().push(name.to_string());
        let settings = self.settings.borrow().get(name).cloned();
        if self.fail_prepare.get() || settings.is_none() {
            return Err(format!("no key for {name}"));
        }
        let settings = settings.unwrap();
        Ok(Backend {
            name: name.to_string(),
            label: format!("Model {name}"),
            family: format_of(settings.provider.as_deref()),
            api: self.api(name),
            settings,
            cli: None,
            notice: None,
            key: None,
        })
    }
    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        if self.fail_commit.get() {
            return Err("config.json couldn't be written".into());
        }
        self.committed.borrow_mut().push(backend.name.clone());
        if self.catalog.borrow().is_some() {
            *self.active.borrow_mut() = Some(backend.name.clone());
        }
        Ok(())
    }
    fn switched(&self, backend: &Backend, _agent: &Rc<engineer_core::agent::Agent>) {
        self.warmed.borrow_mut().push(backend.name.clone());
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        self.catalog.borrow().clone()
    }
    fn active(&self) -> Option<String> {
        self.active.borrow().clone()
    }
}

/// A model that never answers until the request is aborted (the connection drops while it thinks).
pub struct HangingApi {
    pub calls: Cell<usize>,
}

impl HangingApi {
    pub fn new() -> Rc<HangingApi> {
        Rc::new(HangingApi {
            calls: Cell::new(0),
        })
    }
}

#[async_trait(?Send)]
impl MessagesApi for HangingApi {
    async fn create(&self, _request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        self.calls.set(self.calls.get() + 1);
        signal.cancelled().await;
        Err(ApiError::Other("aborted".into()))
    }
}

/// A model switch the way the supervisor makes one, between turns: prepare, `begin_switch`, save the choice (put back if
/// it can't be), `finish_switch`.
pub async fn switch(runner: &Runner, switcher: &FakeSwitcher, name: &str) -> Result<(), String> {
    let backend = switcher.prepare(name).await?;
    let (before, outcome) = runner.begin_switch(&backend)?;
    if let Err(e) = switcher.commit(&backend).await {
        runner.rollback_switch(before)?;
        return Err(e);
    }
    runner.finish_switch(&backend, outcome);
    Ok(())
}

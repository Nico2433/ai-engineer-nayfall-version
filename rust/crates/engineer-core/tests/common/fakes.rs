//! Test doubles for the agent and runner: a scripted model, a recording game, hooks.
#![allow(dead_code)]
use async_trait::async_trait;
use engineer_core::agent::{Hooks, ToolOutcome, ToolResult};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::tools::Catalog;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

pub fn catalog() -> Catalog {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tools.json")).unwrap();
    Catalog::new(&serde_json::from_str::<Vec<Value>>(&text).unwrap())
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
}

impl FakeApi {
    pub fn new(responses: Vec<Value>) -> Rc<FakeApi> {
        Rc::new(FakeApi { responses: RefCell::new(responses.into()), requests: RefCell::new(vec![]) })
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
        let response = self.responses.borrow_mut().pop_front();
        let n = self.requests.borrow().len();
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        if signal.aborted() {
            return Err(ApiError::Other("aborted".into()));
        }
        let Some(response) = response else { return Err(ApiError::Other("No scripted response left".into())) };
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
    pub handler: RefCell<ToolFn>,
    pub spent: Cell<f64>,
}

impl TestHooks {
    pub fn new() -> TestHooks {
        TestHooks {
            said: RefCell::new(vec![]),
            tools: RefCell::new(vec![]),
            inbox: RefCell::new(vec![]),
            handler: RefCell::new(Box::new(|name, _| Ok(ToolResult::Ok(json!({"ok": name}))))),
            spent: Cell::new(0.0),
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
    async fn say(&self, text: &str, progress: bool) {
        self.said.borrow_mut().push((text.to_string(), progress));
    }
    async fn tool(&self, name: &str, input: &Value) -> ToolOutcome {
        self.tools.borrow_mut().push((name.to_string(), input.clone()));
        (self.handler.borrow_mut())(name, input)
    }
    fn take_messages(&self) -> Vec<String> {
        self.inbox.borrow_mut().drain(..).collect()
    }
    fn cost(&self, d: f64) {
        self.spent.set(self.spent.get() + d);
    }
}

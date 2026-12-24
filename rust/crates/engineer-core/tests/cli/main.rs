//! Port of app/test/cli.test.ts (the coding-CLI drivers): the MCP server, what each CLI is started with, reading each CLI's
//! output, and the driver and agent against a fake CLI (tests/support/fake_cli.rs). The two tests that kill the app or
//! every child (`killAll`, the watchdog) are in tests/cli_exit.rs: they must not share a process with these.
#![allow(clippy::type_complexity)]
#[path = "../common/mod.rs"]
mod common;
use async_trait::async_trait;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::cli::backends::*;
use engineer_core::cli::driver::*;
use engineer_core::cli::events::*;
use engineer_core::cli::mcp::{McpResult, McpServer, Tools};
#[cfg(unix)]
use engineer_core::cli::proc::*;
use engineer_core::cli::resolve::*;
use engineer_core::config::CliKind;
use engineer_core::fsx::pid_alive as alive;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

mod agent;
mod driver;
mod launch;
mod mcp;
mod parse;
mod private;
use agent::*;
use launch::*;

const FAKE: &str = env!("CARGO_BIN_EXE_aie-fake-cli");

fn tool_list() -> Vec<Value> {
    catalog().tools.clone()
}

fn names(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

/// The game as a CLI run sees it: a tool list, a call handler, and what was said.
struct Game {
    tools: Vec<Value>,
    call: RefCell<Box<dyn FnMut(&str, &Value) -> McpResult>>,
    said: RefCell<Vec<(String, bool)>>,
    started: RefCell<Vec<f64>>,
    waited: RefCell<Vec<f64>>,
    logs: RefCell<Vec<String>>,
    /// How long a game tool call takes.
    delay: Cell<Duration>,
}

impl Game {
    fn new() -> Game {
        Game::with(|_, _| McpResult::ok("{}"))
    }
    fn with(f: impl FnMut(&str, &Value) -> McpResult + 'static) -> Game {
        Game {
            tools: tool_list(),
            call: RefCell::new(Box::new(f)),
            said: RefCell::new(vec![]),
            started: RefCell::new(vec![]),
            waited: RefCell::new(vec![]),
            logs: RefCell::new(vec![]),
            delay: Cell::new(Duration::ZERO),
        }
    }
}

#[async_trait(?Send)]
impl Tools for Game {
    fn tools(&self) -> Vec<Value> {
        self.tools.clone()
    }
    async fn call(&self, name: &str, args: &Value) -> Result<McpResult, String> {
        let slow = self.delay.get();
        if !slow.is_zero() {
            tokio::time::sleep(slow).await;
        }
        Ok((self.call.borrow_mut())(name, args))
    }
}

#[async_trait(?Send)]
impl CliGame for Game {
    async fn say(&self, text: &str, progress: bool) {
        self.said.borrow_mut().push((text.to_string(), progress));
    }
    fn started(&self, seconds: f64) {
        self.started.borrow_mut().push(seconds);
    }
    fn waited(&self, seconds: f64) {
        self.waited.borrow_mut().push(seconds);
    }
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }
}

#[cfg(unix)]
async fn until(check: impl Fn() -> bool, ms: u64) -> bool {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while !check() && std::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    check()
}

/// A driver over the fake CLI, keeping its homes under `root`.
fn driver(root: &Path, env: &[(&str, &str)], customize: impl FnOnce(&mut CliOptions)) -> CliDriver {
    let mut options = CliOptions {
        command: Some(FAKE.into()),
        root: Some(root.into()),
        extra_env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ..Default::default()
    };
    customize(&mut options);
    CliDriver::new(CliKind::ClaudeCode, options)
}

fn run_of<'a>(game: &'a Game, signal: &'a Signal) -> CliRun<'a> {
    CliRun {
        system: "SYS".into(),
        prompt: "[Your owner says] hello".into(),
        fresh_prompt: None,
        conversation: "chat-1".into(),
        session: None,
        effort: None,
        signal,
        game,
    }
}

fn report(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

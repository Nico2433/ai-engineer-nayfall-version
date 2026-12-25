//! Port of app/test/runner.test.ts.
#[path = "../common/mod.rs"]
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::config::LocalModel;
use engineer_core::prompt::WorldFacts;
use engineer_core::runner::*;
use engineer_core::tips::Tip;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

mod busy;
mod turns;
mod world;

struct T {
    api: Rc<FakeApi>,
    game: Rc<FakeGame>,
    agent: Rc<Agent>,
    runner: Rc<Runner>,
    dir: TempDir,
}

fn claude() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    }
}

fn local_model(model: &str, context: i64, think: bool, cheats: bool) -> LocalModel {
    LocalModel {
        url: Some("http://localhost:11434".into()),
        model: Some(model.into()),
        context: Some(context),
        think: Some(think),
        cheats: cheats.then_some(true),
        ..Default::default()
    }
}

fn local_cfg(model: &str, context: i64, think: bool, cheats: bool) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        local: Some(local_model(model, context, think, cheats)),
        ..claude()
    }
}

fn build(responses: Vec<Value>, config: AgentConfig, dir: TempDir, log: Option<Log>) -> T {
    build_with(responses, config, dir, log, catalog())
}

fn build_with(
    responses: Vec<Value>,
    config: AgentConfig,
    dir: TempDir,
    log: Option<Log>,
    catalog: engineer_core::tools::Catalog,
) -> T {
    let api = FakeApi::new(responses);
    let game = FakeGame::new();
    let agent =
        Rc::new(Agent::new(api.clone(), config, dir.path(), "s", catalog, None, None).unwrap());
    let runner = Runner::new(
        game.clone(),
        agent.clone(),
        RunnerOptions {
            log,
            ..Default::default()
        },
    );
    T {
        api,
        game,
        agent,
        runner,
        dir,
    }
}

fn setup(responses: Vec<Value>) -> T {
    build(responses, claude(), TempDir::new("runner"), None)
}

fn setup_with(responses: Vec<Value>, config: AgentConfig) -> T {
    build(responses, config, TempDir::new("runner"), None)
}

fn end(t: &str) -> Value {
    reply("end_turn", vec![text(t)])
}

impl T {
    async fn tick(&self) {
        self.runner.tick().await.unwrap();
    }
    /// A tick, then wait for the turn it started.
    async fn turn(&self) {
        self.tick().await;
        self.runner.idle().await;
    }
    fn msg(&self, t: &str) {
        self.game.push("message", json!({"text": t}));
    }
    async fn say(&self, t: &str) {
        self.msg(t);
        self.turn().await;
    }
    fn req(&self, i: usize) -> Value {
        self.api.request(i)
    }
    /// The last message's first text block of request `i`.
    fn input(&self, i: usize) -> String {
        let r = self.req(i);
        r["messages"].as_array().unwrap().last().unwrap()["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }
    fn first_text(&self, i: usize) -> String {
        self.req(i)["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn system(&self, i: usize) -> String {
        let r = self.req(i);
        r["system"][0]["text"]
            .as_str()
            .map(String::from)
            .or_else(|| r["system"].as_str().map(String::from))
            .unwrap()
    }
}

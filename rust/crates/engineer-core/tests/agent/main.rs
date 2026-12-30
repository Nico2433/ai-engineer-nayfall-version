//! Port of app/test/agent.test.ts.
#[path = "../common/mod.rs"]
mod common;
use common::fakes::*;
use common::{TempDir, latest};
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::config::{LocalModel, cost_of};
use engineer_core::prompt::personality;
use serde_json::{Value, json};
use std::rc::Rc;

mod context;
mod failed_jobs;
mod guards;
mod mends;
mod nested;
mod nudges;
mod turns;

struct T {
    dir: TempDir,
    api: Rc<FakeApi>,
    agent: Agent,
    hooks: TestHooks,
}

fn claude_config(model: &str) -> AgentConfig {
    AgentConfig {
        model: model.into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    }
}

fn local_model(model: &str, context: i64, think: bool) -> LocalModel {
    LocalModel {
        url: Some("http://localhost:11434".into()),
        model: Some(model.into()),
        context: Some(context),
        think: Some(think),
        ..Default::default()
    }
}

fn local_config(model: &str, context: i64, think: bool) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        model: "sonnet".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        local: Some(local_model(model, context, think)),
        ..Default::default()
    }
}

fn setup(responses: Vec<Value>, config: AgentConfig) -> T {
    let dir = TempDir::new("agent");
    let api = FakeApi::new(responses);
    let agent = Agent::new(
        api.clone(),
        config,
        dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    T {
        dir,
        api,
        agent,
        hooks: TestHooks::new(),
    }
}

fn claude(responses: Vec<Value>) -> T {
    setup(responses, claude_config("opus"))
}

fn local(responses: Vec<Value>, model: &str) -> T {
    setup(responses, local_config(model, 16384, false))
}

impl T {
    fn saved(&self) -> Vec<Value> {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(self.dir.join("save-1.json")).unwrap())
                .unwrap();
        v["messages"].as_array().unwrap().clone()
    }
    async fn run(&self, input: &str) {
        self.agent
            .run(input, &self.hooks, &Signal::new(), TurnRecord::default())
            .await
            .unwrap();
    }
}

/// Every call works; a job it starts is said with `started`, as the mod does.
fn ok_tool(name: &str, input: &Value) -> ToolOutcome {
    Ok(ToolResult::Ok(if catalog().is_job(name, input) {
        json!({"started": name})
    } else {
        json!({})
    }))
}

fn user(t: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": t}]})
}

fn assistant(t: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": t}]})
}

fn content_text(m: &Value) -> String {
    m["content"][0]["text"].as_str().unwrap_or("").to_string()
}

fn count_apps(history: &[Value]) -> usize {
    history
        .iter()
        .filter(|m| {
            m["role"] == "user" && engineer_core::wire::stringify(&m["content"]).contains("[App]")
        })
        .count()
}

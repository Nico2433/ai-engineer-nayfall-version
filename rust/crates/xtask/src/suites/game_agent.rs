//! The end-to-end flow on the app's real code: an owner message runs a (scripted) Claude turn
//! through the real agent and runner, the job runs in the game over real RCON, and its job_done event wakes the AI again. Only the
//! model is fake (a scripted `MessagesApi`); the agent, the runner, the protocol client (`RconGame`/`ScopedGame`) and the tool
//! catalog (read from the running mod, not a copy) are `engineer-core`'s. A part of the old `game` suite: the rest of that suite
//! (the mod's tools one by one) is not ported yet. What a chat does after its first turn is in `turns`.
mod turns;

use super::util::space_age;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use async_trait::async_trait;
use engineer_core::agent::{Agent, AgentConfig};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::game::RconGame;
use engineer_core::runner::{Runner, RunnerOptions};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub async fn run() -> R<()> {
    with_server(
        "game-agent",
        StartOptions {
            space_age: space_age(),
            ..Default::default()
        },
        async |server: &Server| tokio::task::LocalSet::new().run_until(body(server)).await,
    )
    .await
}

/// A scripted Messages API: each request returns the next response and is recorded.
struct ScriptedApi {
    responses: RefCell<VecDeque<Value>>,
    requests: RefCell<Vec<Value>>,
    /// A held request (`{"hold": true}`) was dropped by the app.
    aborted: Cell<bool>,
}

impl ScriptedApi {
    fn new(responses: Vec<Value>) -> ScriptedApi {
        ScriptedApi {
            responses: RefCell::new(responses.into()),
            requests: RefCell::new(vec![]),
            aborted: Cell::new(false),
        }
    }
}

/// Sets the flag if the request it stands in was told to stop, however its future ended (the app may just drop it).
struct Dropped<'a>(&'a Signal, &'a Cell<bool>);
impl Drop for Dropped<'_> {
    fn drop(&mut self) {
        self.1.set(self.0.aborted());
    }
}

#[async_trait(?Send)]
impl MessagesApi for ScriptedApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        self.requests.borrow_mut().push(request.clone());
        let n = self.requests.borrow().len();
        let response = self.responses.borrow_mut().pop_front();
        tokio::time::sleep(Duration::from_millis(1)).await;
        if response.as_ref().is_some_and(|r| r["hold"] == true) {
            // (As a slow model: until the app drops the request, half a minute at most.)
            let _dropped = Dropped(signal, &self.aborted);
            let until = Instant::now() + Duration::from_secs(30);
            while !signal.aborted() && Instant::now() < until {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            return Err(ApiError::Other("aborted".into()));
        }
        if signal.aborted() {
            return Err(ApiError::Other("aborted".into()));
        }
        let Some(Value::Object(mut out)) = response else {
            return Err(ApiError::Other("No scripted response left".into()));
        };
        out.insert("id".into(), json!(format!("msg_{n}")));
        Ok(Value::Object(out))
    }
}

fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

fn call(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": name, "input": input})
}

/// The first system block's text: the production agent sends a text block (TS reads `system[0].text` and throws on anything else).
fn system_text(request: &Value) -> R<String> {
    request["system"][0]["text"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| {
            format!(
                "[game-agent/world] the system prompt is not a text block: {}",
                request["system"]
            )
        })
}

fn last_text(request: &Value) -> R<String> {
    request["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"][0]["text"].as_str())
        .map(String::from)
        .ok_or_else(|| "[game-agent/wake] the last message has no text block".to_string())
}

async fn body(server: &Server) -> R<()> {
    // Console commands need confirming once per save.
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // A flat test area: grass, an iron patch, trees, a chest with coal (as test-game.ts makes it).
    server
        .lua(concat!(
            "local s=game.surfaces[1]; for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end; ",
            "local t={} for x=-60,60 do for y=-60,60 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t); ",
            "for x=20,24 do for y=0,4 do s.create_entity{name=\"iron-ore\",position={x,y},amount=500} end end; ",
            "for i=0,4 do s.create_entity{name=\"tree-01\",position={-20,i*3}} end; ",
            "local c=s.create_entity{name=\"wooden-chest\",position={0,10},force=\"player\"}; c.insert{name=\"coal\",count=25}; ",
            "local w={} for x=40,50 do for y=-50,-40 do w[#w+1]={name=\"water\",position={x,y}} end end s.set_tiles(w); ",
            "for x=-44,-36 do for y=-44,-36 do s.create_entity{name=\"stone\",position={x,y},amount=500} end end; ",
            "for i=0,3 do s.create_entity{name=\"big-rock\",position={-12-i*4,-14}} end; ",
            "game.forces.player.chart(s,{{-64,-64},{64,64}}); rcon.print(\"ready\")",
        ))
        .await?;
    let setup = server.game("e2e-app");
    setup.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // Already wearing armor, so it doesn't craft some from plates (test-order covers that).
    server.lua("game.surfaces[1].find_entities_filtered{type=\"character\"}[1].get_inventory(defines.inventory.character_armor).insert{name=\"light-armor\"}").await?;

    // The production client over its own RCON connection, as the app has it: the app's scope, then its engineer's.
    let app = Rc::new(RconGame::new(server.connect_rcon().await?, "e2e-app"));
    let hello = app.hello().await?;
    check_eq!(
        "game-agent/pairing",
        hello["paired"],
        json!(true),
        "the test engineer's app is paired"
    );
    let roster = app.roster().await?;
    check!(
        "game-agent/pairing",
        !roster.engineers.is_empty(),
        "the app has an engineer"
    );
    let game = Rc::new(app.engineer(roster.engineers[0].id, roster.pairing));
    let tools = app.tools().await?;
    let catalog = Catalog::new(&tools);

    // End to end: an owner message runs a (scripted) Claude turn through the real runner, the job runs in the game, and its
    // job_done event wakes the AI again.
    let api = Rc::new(ScriptedApi::new(vec![
        // Starting the job ends the turn; the next request is the job_done wake-up.
        json!({"stop_reason": "tool_use", "content": [text("Mining 5 iron ore."), call("t1", "mine", json!({"name": "iron-ore", "count": 5}))]}),
        json!({"stop_reason": "end_turn", "content": [text("Done, I have the iron.")]}),
    ]));
    let dir = std::env::temp_dir().join(format!(
        "aie-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _remove = RemoveDir(dir.clone());
    let config = AgentConfig {
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    };
    let agent = Rc::new(Agent::new(
        api.clone(),
        config,
        &dir,
        "e2e",
        catalog.clone(),
        None,
        None,
    )?);
    let lines: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = lines.clone();
    let runner = Runner::new(
        game.clone(),
        agent,
        RunnerOptions {
            log: Some(Rc::new(move |line: &str| {
                println!("  runner: {line}");
                sink.borrow_mut().push(line.to_string());
            })),
            ..Default::default()
        },
    );
    runner.tick().await?;
    setup.test_message("mine 5 iron ore please").await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    while api.requests.borrow().len() < 2 && Instant::now() < deadline {
        runner.tick().await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    runner.idle().await;
    check_eq!(
        "game-agent/wake",
        api.requests.borrow().len(),
        2,
        "the job_done event woke the AI"
    );
    let (first, second) = (
        api.requests.borrow()[0].clone(),
        api.requests.borrow()[1].clone(),
    );
    check_match!(
        "game-agent/wake",
        last_text(&second)?,
        "job_done: mining iron-ore",
        "the wake-up names the job"
    );
    // The world (protocol 4): the brief in the system prompt (no tips on Nauvis), the status as a [World] line on the first turn.
    let system = system_text(&first)?;
    check_match!(
        "game-agent/world",
        system,
        "This world:\\n- Standard start: mine iron-ore, copper-ore, coal and stone from patches\\.",
        "the brief is in the system prompt"
    );
    check!(
        "game-agent/world",
        !system.contains("Tips for this planet"),
        "Nauvis has no tips"
    );
    check_match!(
        "game-agent/world",
        first["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap_or(""),
        "(^|\\n)\\[World\\] \\S",
        "the world's status on the first turn"
    );
    check_eq!(
        "game-agent/world",
        system_text(&second)?,
        system,
        "the system prompt stays the same"
    );
    let inventory = setup.tool("inventory", json!({})).await?;
    check!(
        "game-agent/inventory",
        inventory.ok,
        "inventory: {}",
        inventory.error
    );
    println!("after e2e: {}", inventory.result["inventory"]);
    let mined = (inventory.result["inventory"]
        .as_array()
        .into_iter()
        .flatten())
    .find(|i| i["name"] == json!("iron-ore"))
    .and_then(|i| i["count"].as_i64());
    check!(
        "game-agent/inventory",
        mined.is_some_and(|n| n >= 5),
        "the 5 iron ore it was asked for are in its inventory: {}",
        inventory.result["inventory"]
    );
    let chat = turns::Chat {
        server,
        setup: &setup,
        api,
        runner,
        lines,
    };
    turns::run(&chat).await?;
    chat.runner.shutdown().await?;
    turns::local(server, &setup, game, catalog, &dir).await?;
    println!("GAME AGENT TEST PASSED");
    Ok(())
}

struct RemoveDir(std::path::PathBuf);
impl Drop for RemoveDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

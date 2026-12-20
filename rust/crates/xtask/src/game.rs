//! The mod's `/aie` protocol as the harness speaks it: one value per helper app, over the
//! server's one RCON connection. It scopes every call the way protocol 8 wants (protocol, session, pairing generation, the app
//! owner's first engineer) and, against a mod that isn't protocol 8 (the 0.2.40 build of the migration suite), sends calls bare.
//! The app-facing production client (`engineer_core::game::RconGame`) is used where a suite tests the real app flow instead.
// (Helpers the suites to come use.)
#![allow(dead_code)]

use crate::R;
use engineer_core::rcon::Rcon;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;

pub const HARNESS_PROTOCOL: i64 = 8;
const ENGINEER_OPS: [&str; 8] = [
    "poll", "tool", "world", "tips", "say", "status", "log", "model",
];
const APP_OPS: [&str; 3] = ["roster", "models", "unpair"];

/// What `tool` answers: a failure is a result for the AI, not an error.
#[derive(Debug, Clone)]
pub struct ToolResult {
    pub ok: bool,
    pub result: Value,
    pub error: String,
}

#[derive(Clone, Debug)]
struct Scope {
    legacy: bool,
    pairing: Option<i64>,
    engineer: Option<i64>,
    session: Option<Value>,
}

/// An object from `json!({...})` (anything else is no payload).
fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

pub struct Game {
    rcon: Arc<Mutex<Rcon>>,
    pub app: String,
    scope: Mutex<Option<Scope>>,
}

impl Game {
    pub(crate) fn new(rcon: Arc<Mutex<Rcon>>, app: &str) -> Game {
        Game {
            rcon,
            app: app.into(),
            scope: Mutex::new(None),
        }
    }

    /// Forgets what was learned of the pairing and roster (the test ops that change them do this).
    pub async fn forget(&self) {
        *self.scope.lock().await = None;
    }

    /// A request exactly as sent (no scoping added): the mod's answer, whatever it is (tests of refusals).
    pub async fn raw_call(&self, op: &str, payload: Value) -> R<Value> {
        self.raw(op, &object(payload)).await
    }

    async fn raw(&self, op: &str, payload: &Map<String, Value>) -> R<Value> {
        let mut body = Map::new();
        body.insert("op".into(), json!(op));
        body.insert("app".into(), json!(self.app));
        for (k, v) in payload {
            body.insert(k.clone(), v.clone());
        }
        let text = self
            .rcon
            .lock()
            .await
            .command(&format!(
                "/aie {}",
                engineer_core::wire::stringify(&Value::Object(body))
            ))
            .await
            .map_err(|e| e.0)?;
        engineer_core::wire::parse(&text).map_err(|_| engineer_core::game::bad_reply(&text))
    }

    async fn scoped(&self, op: &str, payload: &Map<String, Value>) -> R<Map<String, Value>> {
        let mut slot = self.scope.lock().await;
        if slot.is_none() {
            let hello = self.raw("hello", &Map::new()).await?;
            let legacy = hello["protocol"] != json!(HARNESS_PROTOCOL);
            let mut scope = Scope {
                legacy,
                pairing: hello["pairing"].as_i64(),
                engineer: None,
                session: hello.get("session").cloned(),
            };
            if !legacy && hello["paired"] == json!(true) {
                let mut ask = Map::new();
                ask.insert("protocol".into(), json!(HARNESS_PROTOCOL));
                ask.insert("pairing".into(), json!(scope.pairing));
                ask.insert(
                    "session".into(),
                    scope.session.clone().unwrap_or(Value::Null),
                );
                let roster = self.raw("roster", &ask).await?;
                scope.engineer = roster["engineers"].get(0).and_then(|e| e["id"].as_i64());
            }
            *slot = Some(scope);
        }
        let scope = slot.clone().expect("just set");
        if scope.legacy || !(ENGINEER_OPS.contains(&op) || APP_OPS.contains(&op) || op == "tools") {
            return Ok(payload.clone());
        }
        let mut out = Map::new();
        out.insert("protocol".into(), json!(HARNESS_PROTOCOL));
        if let Some(s) = &scope.session {
            out.insert("session".into(), s.clone());
        }
        for (k, v) in payload {
            out.insert(k.clone(), v.clone());
        }
        if op == "tools" {
            return Ok(out);
        }
        if let Some(p) = scope.pairing {
            out.insert("pairing".into(), json!(p));
        }
        if ENGINEER_OPS.contains(&op) && !out.contains_key("engineer") {
            if let Some(e) = scope.engineer {
                out.insert("engineer".into(), json!(e));
            }
        }
        Ok(out)
    }

    async fn request(&self, op: &str, payload: Map<String, Value>) -> R<Value> {
        let test = op.starts_with("test_");
        if test {
            self.forget().await;
        }
        let send = if op == "hello" || op == "pair" || test {
            payload.clone()
        } else {
            self.scoped(op, &payload).await?
        };
        let response = self.raw(op, &send).await?;
        if test || op == "pair" {
            self.forget().await;
        }
        // (A stale pairing or an engineer that changed: asked again once, with what the mod says now.)
        let error = response["error"].as_str().unwrap_or("");
        if response["ok"] != json!(true)
            && (error.starts_with("Stale pairing") || error.starts_with("Not your engineer"))
            && !test
        {
            self.forget().await;
            let send = self.scoped(op, &payload).await?;
            return self.raw(op, &send).await;
        }
        Ok(response)
    }

    /// A scoped call whose refusal is an error (the message the mod gave).
    pub async fn call(&self, op: &str, payload: Value) -> R<Value> {
        let response = self.request(op, object(payload)).await?;
        if response["ok"] != json!(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(response)
    }

    /// The error of a call the mod refuses, or None when it was accepted.
    pub async fn refused(&self, op: &str, payload: Value) -> Option<String> {
        self.call(op, payload).await.err()
    }

    pub async fn hello(&self) -> R<Value> {
        self.call("hello", json!({})).await
    }
    /// Protocol 7+: the owner's engineers, the pairing generation and the app's model request.
    pub async fn roster(&self) -> R<Value> {
        self.call("roster", json!({})).await
    }
    pub async fn pair(&self, code: &str) -> R<Value> {
        self.call("pair", json!({"code": code})).await
    }
    pub async fn poll(&self, after: i64) -> R<Value> {
        self.poll_with(after, false, false).await
    }
    pub async fn poll_with(&self, after: i64, cheats: bool, thinking: bool) -> R<Value> {
        self.poll_full(after, cheats, thinking, 0).await
    }
    /// A poll that also asks for the build order's log after entry `build_after`.
    pub async fn poll_full(
        &self,
        after: i64,
        cheats: bool,
        thinking: bool,
        build_after: i64,
    ) -> R<Value> {
        self.call(
            "poll",
            json!({"after": after, "cheats": cheats, "thinking": thinking, "build_after": build_after}),
        )
        .await
    }
    /// A poll that sends the app's turn stamp (the answer's `turn` is what the save held before it).
    pub async fn poll_turn(&self, after: i64, turn: i64) -> R<Value> {
        self.call(
            "poll",
            json!({"after": after, "cheats": false, "thinking": false, "build_after": 0, "turn": turn}),
        )
        .await
    }
    pub async fn models(&self, payload: Value) -> R<Value> {
        self.call("models", payload).await
    }
    /// An engineer's own model (protocol 8).
    pub async fn engineer_model(&self, payload: Value) -> R<Value> {
        self.call("model", payload).await
    }
    pub async fn say(&self, text: &str) -> R<Value> {
        self.call("say", json!({"text": text, "progress": false}))
            .await
    }
    pub async fn status(&self, text: &str) -> R<Value> {
        self.call("status", json!({"text": text})).await
    }
    pub async fn log(&self, text: &str) -> R<Value> {
        self.call("log", json!({"text": text})).await
    }
    /// The mod's tool catalog.
    pub async fn tools(&self) -> R<Value> {
        Ok(self.call("tools", json!({})).await?["tools"].clone())
    }
    pub async fn world(&self, payload: Value) -> R<Value> {
        self.call("world", payload).await
    }

    /// The game's tips for the planet of `surface` (default the engineer's), as the game wrote them (rich text and all; not JSON:
    /// see `engineer_core::tips::parse_tips`).
    pub async fn tips(&self, surface: Option<&str>) -> R<Vec<engineer_core::tips::Tip>> {
        let mut p = Map::new();
        if let Some(s) = surface {
            p.insert("surface".into(), json!(s));
        }
        let body = self.scoped("tips", &p).await?;
        let mut m = Map::new();
        m.insert("op".into(), json!("tips"));
        m.insert("app".into(), json!(self.app));
        for (k, v) in body {
            m.insert(k, v);
        }
        let text = self
            .rcon
            .lock()
            .await
            .command(&format!(
                "/aie {}",
                engineer_core::wire::stringify(&Value::Object(m))
            ))
            .await
            .map_err(|e| e.0)?;
        engineer_core::tips::parse_tips(&text)
    }

    /// The mod's tool by name. Tool failures are results for the AI, not errors.
    pub async fn tool(&self, name: &str, args: Value) -> R<ToolResult> {
        let response = self
            .request("tool", object(json!({"name": name, "args": args})))
            .await?;
        Ok(if response["ok"] == json!(true) {
            ToolResult {
                ok: true,
                result: response["result"].clone(),
                error: String::new(),
            }
        } else {
            ToolResult {
                ok: false,
                result: Value::Null,
                error: response["error"]
                    .as_str()
                    .filter(|e| !e.is_empty())
                    .unwrap_or("Tool failed")
                    .to_string(),
            }
        })
    }

    /// A tool that must work: its result, or an error naming it.
    pub async fn tool_ok(&self, name: &str, args: Value) -> R<Value> {
        let r = self.tool(name, args.clone()).await?;
        if r.ok {
            Ok(r.result)
        } else {
            Err(format!("{name} {args} failed: {}", r.error))
        }
    }

    /// Test-only: a player-less engineer. Fails when `surface` doesn't exist; returns where it really is. `engineer_id` (the first
    /// spawn only): the engineer's id, 0 by default, which the suites' own Lua addresses it by (TEST_ENGINEER_ID sets another).
    pub async fn test_spawn(
        &self,
        position: Option<(f64, f64)>,
        surface: Option<&str>,
        engineer_id: Option<i64>,
    ) -> R<Value> {
        let from_env = std::env::var("TEST_ENGINEER_ID")
            .ok()
            .and_then(|v| v.parse::<i64>().ok());
        let mut p = Map::new();
        if let Some((x, y)) = position {
            p.insert("position".into(), json!({"x": x, "y": y}));
        }
        if let Some(s) = surface {
            p.insert("surface".into(), json!(s));
        }
        if let Some(id) = engineer_id.or(from_env) {
            p.insert("engineer_id".into(), json!(id));
        }
        self.call("test_spawn", Value::Object(p)).await
    }

    /// Test-only: an engineer of player index `owner` with engineer id `id` (an app is paired to the owner with `test_pair`).
    pub async fn test_engineer(
        &self,
        owner: i64,
        id: i64,
        name: Option<&str>,
        position: Option<(f64, f64)>,
    ) -> R<Value> {
        let mut p = Map::new();
        p.insert("owner".into(), json!(owner));
        p.insert("id".into(), json!(id));
        if let Some(n) = name {
            p.insert("name".into(), json!(n));
        }
        if let Some((x, y)) = position {
            p.insert("position".into(), json!({"x": x, "y": y}));
        }
        self.call("test_engineer", Value::Object(p)).await
    }

    /// Test-only: the goal planner on a made-up recipe graph: the answer's `plan`.
    pub async fn test_plan(&self, fixture: Value, item: &str, extra: Value) -> R<Value> {
        let mut p = json!({"fixture": fixture, "item": item});
        for (k, v) in extra.as_object().into_iter().flatten() {
            p[k] = v.clone();
        }
        Ok(self.call("test_plan", p).await?["plan"].clone())
    }

    pub async fn test_message(&self, text: &str) -> R<Value> {
        self.call("test_message", json!({"text": text})).await
    }

    /// Test-only stand-in for the owner's keep-busy checkbox.
    pub async fn test_keep_busy(&self, on: bool) -> R<Value> {
        self.call("test_keep_busy", json!({"on": on})).await
    }
}

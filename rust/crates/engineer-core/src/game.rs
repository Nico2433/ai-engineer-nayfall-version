//! The mod's `/aie` protocol (port of app/src/game.ts): poll items, the `Game` trait the runner talks through, and the
//! RCON-backed implementation.
use crate::agent::ToolResult;
use crate::js;
use crate::rcon::Rcon;
use crate::tips::{Tip, parse_tips};
use async_trait::async_trait;
use serde_json::{Map, Value, json};

/// The `/aie` protocol version this app speaks. Bump it with PROTOCOL in mod/scripts/bridge.lua.
pub const PROTOCOL: i64 = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct PollItem {
    pub id: i64,
    pub kind: String,
    pub data: Value,
    pub tick: i64,
}

impl PollItem {
    pub fn from_value(v: &Value) -> PollItem {
        PollItem {
            id: v["id"].as_i64().unwrap_or(0),
            kind: v["kind"].as_str().unwrap_or("").into(),
            data: v.get("data").cloned().unwrap_or(Value::Null),
            tick: v["tick"].as_i64().unwrap_or(0),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poll {
    pub paired: bool,
    pub seq: Option<i64>,
    pub tick: Option<i64>,
    pub items: Vec<PollItem>,
    pub alive: Option<bool>,
    pub busy: bool,
    pub crafting: bool,
    pub keep_busy: bool,
    /// The engineer's name (the owner sets it with /ai name).
    pub name: Option<String>,
    /// The surface the engineer is on.
    pub surface: Option<String>,
    /// Revision of the world facts for the engineer's force and surface.
    pub world_rev: Option<i64>,
    pub autopilot: bool,
    pub keep_busy_state: Option<String>,
    /// Ids of tools with nothing to do for this engineer now (poll's `unavailable_tools`).
    pub unavailable_tools: Vec<String>,
    pub cheats_allowed: bool,
    /// The build order's log lines after `buildAfter` (numbered).
    pub build_log: Vec<(i64, String)>,
    pub pairing: Option<i64>,
    pub models_known: bool,
    pub model_request: Option<(i64, String)>,
}

impl Poll {
    pub fn from_value(v: &Value) -> Poll {
        let b = |k: &str| v[k] == Value::Bool(true);
        Poll {
            paired: b("paired"),
            seq: v["seq"].as_i64(),
            tick: v["tick"].as_i64(),
            items: v["items"]
                .as_array()
                .map(|a| a.iter().map(PollItem::from_value).collect())
                .unwrap_or_default(),
            alive: v["alive"].as_bool(),
            busy: b("busy"),
            crafting: b("crafting"),
            keep_busy: b("keep_busy"),
            name: v["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(String::from),
            surface: v["surface"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(String::from),
            world_rev: v["world_rev"].as_i64(),
            autopilot: b("autopilot"),
            keep_busy_state: v["keep_busy_state"].as_str().map(String::from),
            unavailable_tools: v["unavailable_tools"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            cheats_allowed: b("cheats_allowed"),
            build_log: v["build_log"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|l| Some((l["n"].as_i64()?, l["text"].as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
            pairing: v["pairing"].as_i64(),
            models_known: b("models_known"),
            model_request: v["model_request"]
                .as_object()
                .and_then(|r| Some((r.get("id")?.as_i64()?, r.get("name")?.as_str()?.to_string()))),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PollOptions {
    pub cheats: bool,
    pub thinking: bool,
    pub build_after: i64,
}

/// What the world op answered.
#[derive(Clone, Debug, Default)]
pub struct WorldReply {
    pub world: Value,
    pub brief: Option<String>,
    pub status: Option<String>,
    pub world_rev: Option<i64>,
}

/// The mod's operations the runner uses. Tool failures are results for the AI (`ToolResult::Err`), not errors.
#[async_trait(?Send)]
pub trait Game {
    async fn poll(&self, after: i64, options: PollOptions) -> Result<Poll, String>;
    async fn say(&self, text: &str, progress: bool) -> Result<(), String>;
    async fn status(&self, text: &str) -> Result<(), String>;
    /// A terminal line, shown small and grey in the owner's chat window.
    async fn log(&self, text: &str) -> Result<(), String>;
    async fn tool(&self, name: &str, args: &Value) -> Result<ToolResult, String>;
    async fn world(&self) -> Result<WorldReply, String>;
    async fn tips(&self) -> Result<Vec<Tip>, String>;
    /// Publishes the app's models and acknowledges a model request (public names and labels only).
    async fn models(&self, payload: &Value) -> Result<(), String>;
}

/// Why this app can't talk to the mod that answered `hello`, naming the side to update; None when they match.
pub fn protocol_mismatch(hello: &Value) -> Option<String> {
    let theirs = hello.get("protocol").and_then(Value::as_i64);
    if theirs == Some(PROTOCOL) {
        return None;
    }
    match theirs {
        None => Some(format!(
            "The AI Engineer mod in this game is older than this app (protocol missing, app needs {PROTOCOL}). Update the mod, then restart the app."
        )),
        Some(t) if t < PROTOCOL => Some(format!(
            "The AI Engineer mod in this game is older than this app (protocol {t}, app needs {PROTOCOL}). Update the mod, then restart the app."
        )),
        Some(t) => Some(format!(
            "This AI Engineer app is older than the mod in this game (protocol {PROTOCOL}, mod has {t}). Update the app."
        )),
    }
}

/// The mod's `/aie` protocol over RCON, for one helper app identified by `app`.
pub struct RconGame {
    rcon: tokio::sync::Mutex<Rcon>,
    pub app: String,
}

impl RconGame {
    pub fn new(rcon: Rcon, app: &str) -> RconGame {
        RconGame {
            rcon: tokio::sync::Mutex::new(rcon),
            app: app.into(),
        }
    }

    async fn raw(&self, op: &str, payload: &[(&str, Value)]) -> Result<String, String> {
        let mut body = Map::new();
        body.insert("op".into(), json!(op));
        body.insert("app".into(), json!(self.app));
        for (k, v) in payload {
            body.insert((*k).into(), v.clone());
        }
        let text = format!("/aie {}", js::stringify(&Value::Object(body)));
        self.rcon.lock().await.command(&text).await.map_err(|e| e.0)
    }

    async fn request(&self, op: &str, payload: &[(&str, Value)]) -> Result<Value, String> {
        let text = self.raw(op, payload).await?;
        js::parse(&text).map_err(|_| {
            if text.contains("Unknown command") {
                "The AI Engineer mod isn't enabled in this game".to_string()
            } else {
                format!(
                    "Unexpected reply from Factorio: {}",
                    js::slice(&text, 0, Some(200))
                )
            }
        })
    }

    pub async fn call(&self, op: &str, payload: &[(&str, Value)]) -> Result<Value, String> {
        let response = self.request(op, payload).await?;
        if response["ok"] != Value::Bool(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(response)
    }

    /// Closes the RCON connection (the session ended).
    pub async fn close(&self) {
        self.rcon.lock().await.close();
    }

    pub async fn hello(&self) -> Result<Value, String> {
        self.call("hello", &[]).await
    }

    pub async fn pair(&self, code: &str) -> Result<Value, String> {
        self.call("pair", &[("code", json!(code))]).await
    }

    /// The mod's tool catalog: schemas plus job/cheat flags.
    pub async fn tools(&self) -> Result<Vec<Value>, String> {
        Ok(self.call("tools", &[]).await?["tools"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }
}

#[async_trait(?Send)]
impl Game for RconGame {
    async fn poll(&self, after: i64, o: PollOptions) -> Result<Poll, String> {
        let r = self
            .call(
                "poll",
                &[
                    ("after", json!(after)),
                    ("cheats", json!(o.cheats)),
                    ("thinking", json!(o.thinking)),
                    ("build_after", json!(o.build_after)),
                ],
            )
            .await?;
        Ok(Poll::from_value(&r))
    }
    async fn say(&self, text: &str, progress: bool) -> Result<(), String> {
        self.call(
            "say",
            &[("text", json!(text)), ("progress", json!(progress))],
        )
        .await
        .map(|_| ())
    }
    async fn status(&self, text: &str) -> Result<(), String> {
        self.call("status", &[("text", json!(text))])
            .await
            .map(|_| ())
    }
    async fn log(&self, text: &str) -> Result<(), String> {
        self.call("log", &[("text", json!(text))]).await.map(|_| ())
    }
    async fn tool(&self, name: &str, args: &Value) -> Result<ToolResult, String> {
        let response = self
            .request("tool", &[("name", json!(name)), ("args", args.clone())])
            .await?;
        Ok(if response["ok"] == Value::Bool(true) {
            ToolResult::Ok(response.get("result").cloned().unwrap_or(Value::Null))
        } else {
            ToolResult::Err(
                response["error"]
                    .as_str()
                    .filter(|e| !e.is_empty())
                    .unwrap_or("Tool failed")
                    .to_string(),
            )
        })
    }
    async fn world(&self) -> Result<WorldReply, String> {
        let r = self.call("world", &[]).await?;
        Ok(WorldReply {
            world: r.get("world").cloned().unwrap_or(Value::Null),
            brief: r["brief"].as_str().map(String::from),
            status: r["status"].as_str().map(String::from),
            world_rev: r["world_rev"].as_i64(),
        })
    }
    async fn tips(&self) -> Result<Vec<Tip>, String> {
        parse_tips(&self.raw("tips", &[]).await?)
    }
    async fn models(&self, payload: &Value) -> Result<(), String> {
        let mut pairs: Vec<(&str, Value)> = vec![];
        if let Some(o) = payload.as_object() {
            for (k, v) in o {
                pairs.push((k.as_str(), v.clone()));
            }
        }
        self.call("models", &pairs).await.map(|_| ())
    }
}

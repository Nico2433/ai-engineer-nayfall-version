//! The mod's `/aie` protocol (docs/protocol-8.md): poll items, the `Game` trait the runner talks through, and the
//! RCON-backed implementation. The protocol (8; scopes unchanged since 7) has two scopes: the app's (`RconGame`: hello, pair, roster, models, tools) and an
//! engineer's (`ScopedGame`: poll, tool, world, tips, say, status, log, each naming the engineer and the pairing generation
//! the app holds, so the mod refuses a stale or foreign call before it does anything).
use crate::agent::ToolResult;
use crate::rcon::Rcon;
use crate::tips::{Tip, parse_tips};
use crate::wire;
use async_trait::async_trait;
use serde_json::{Map, Value, json};

/// What the app says when the game answers but has no `/aie` command.
pub const NO_MOD: &str = "the AI Engineer mod isn't loaded in this game. Install it (Settings > Factorio mod), enable \"AI Engineer (Nayfall version)\" in Factorio's Mods list, restart Factorio and load the save again";

/// Why a reply isn't the mod's JSON. Factorio answers an unknown command in the game's language ("Comando \"aie\" desconocido..."), always
/// naming the command and never as JSON, which the mod's replies always are.
pub fn bad_reply(text: &str) -> String {
    let named = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "aie");
    if named && !text.trim_start().starts_with('{') {
        NO_MOD.to_string()
    } else {
        format!(
            "Unexpected reply from Factorio: {}",
            wire::slice(text, 0, Some(200))
        )
    }
}

/// The `/aie` protocol version this app speaks. Bump it with PROTOCOL in mod/scripts/net/bridge.lua.
pub const PROTOCOL: i64 = 8;

/// What the mod says when a call names a pairing generation that isn't the app's current one (the app was paired again).
pub const STALE_PAIRING: &str = "Stale pairing";
/// What it says when a call names an engineer the app's owner doesn't have (removed, or someone else's).
pub const FOREIGN_ENGINEER: &str = "Not your engineer";

/// What a call says when its engineer was let go before the call reached the game: nothing was sent.
pub const NOT_SENT: &str = "Stale pairing: the engineer was let go before this call was sent";
/// What it says when the engineer was let go while the call was out: Factorio may have acted on it; its reply is dropped.
pub const SENT_UNHEARD: &str = "Stale pairing: the engineer was let go while this call was out; the game may have acted on it and its reply is dropped";

/// Whether a failed call reached the game (it may have acted) rather than failing before anything was sent.
pub fn reached_game(error: &str) -> bool {
    error.starts_with(SENT_UNHEARD)
}

/// Whether a failed call says the pairing it was made under is gone.
pub fn is_stale_pairing(error: &str) -> bool {
    error.starts_with(STALE_PAIRING)
}

/// Whether a failed call says the engineer isn't (any longer) one of this app's.
pub fn is_foreign_engineer(error: &str) -> bool {
    error.starts_with(FOREIGN_ENGINEER)
}

/// The game's answer to an app it let go (`unpair` in game, or by the app itself): "Not paired".
pub fn is_not_paired(error: &str) -> bool {
    error.starts_with("Not paired")
}

/// A new six-digit pairing code from the operating system's randomness (the one place codes are made: a guessable code lets
/// another player in the game take the app).
pub fn new_pairing_code() -> String {
    (100_000 + uuid::Uuid::new_v4().as_u128() % 900_000).to_string()
}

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
    /// Events after the cursor were dropped (the engineer's stream is bounded): what the runner holds may be incomplete.
    pub overflow: bool,
    /// How many times this engineer's chat was cleared (durable: unlike the `reset` event it can't be lost).
    pub clear_generation: Option<i64>,
    /// What the engineer remembers (the mod's `memory`: chests, places, orders, notes), as the text the model reads.
    pub memory: Option<String>,
    /// The turn stamp the save held before this poll wrote its own (None: the mod holds none, or answers none).
    pub turn: Option<i64>,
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
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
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
            overflow: b("overflow"),
            clear_generation: v["clear_generation"].as_i64(),
            turn: v["turn"].as_i64(),
            memory: v["memory"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(String::from),
        }
    }
}

/// One engineer of the app's owner, as the roster lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RosterEntry {
    pub id: i64,
    /// Its place in its owner's roster (#1 is the first).
    pub number: i64,
    pub name: String,
    /// It was there before engineers had ids (a save migrated from the one-engineer mod): the engineer that may adopt the old
    /// conversation of the save, if the app kept one.
    pub legacy: bool,
    /// How many times its chat was cleared.
    pub clear_generation: i64,
    /// The model its host last confirmed for it (the mod's mirror; nothing: it follows the app's default).
    pub model_active: Option<String>,
    /// Its own switch in progress, as its host last said.
    pub model_pending: Option<String>,
    /// The owner's choice of a model for this engineer, until its host acknowledges the id (`model` op).
    pub model_request: Option<(i64, String)>,
}

/// The app's owned engineers and the app-scope state that goes with them (`roster` op).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roster {
    /// The pairing generation this answer is under.
    pub pairing: i64,
    /// Moves whenever the roster (or a name in it) changes.
    pub revision: i64,
    /// The owner's player index (0: the test owner).
    pub owner: i64,
    pub engineers: Vec<RosterEntry>,
    pub session: Option<String>,
    pub tick: Option<i64>,
    pub models_known: bool,
    /// The model new engineers start with (the app's, as it last published it).
    pub default_model: Option<String>,
    /// The owner's choice of a new default, until the app acknowledges the id (`models` op).
    pub default_request: Option<(i64, String)>,
    pub cheats_allowed: bool,
}

fn request_of(v: &Value) -> Option<(i64, String)> {
    let r = v.as_object()?;
    Some((r.get("id")?.as_i64()?, r.get("name")?.as_str()?.to_string()))
}

impl Roster {
    pub fn from_value(v: &Value) -> Roster {
        Roster {
            pairing: v["pairing"].as_i64().unwrap_or(0),
            revision: v["revision"].as_i64().unwrap_or(0),
            owner: v["owner_index"].as_i64().unwrap_or(0),
            engineers: v["engineers"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|e| {
                            Some(RosterEntry {
                                id: e["id"].as_i64()?,
                                number: e["number"].as_i64().unwrap_or(0),
                                name: e["name"].as_str().unwrap_or("Engineer").to_string(),
                                legacy: e["legacy"] == Value::Bool(true),
                                clear_generation: e["clear_generation"].as_i64().unwrap_or(0),
                                model_active: e["model_active"].as_str().map(String::from),
                                model_pending: e["model_pending"].as_str().map(String::from),
                                model_request: request_of(&e["model_request"]),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            session: v["session"].as_str().map(String::from),
            tick: v["tick"].as_i64(),
            models_known: v["models_known"] == Value::Bool(true),
            default_model: v["default_model"].as_str().map(String::from),
            default_request: request_of(&v["default_request"]),
            cheats_allowed: v["cheats_allowed"] == Value::Bool(true),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PollOptions {
    pub cheats: bool,
    pub thinking: bool,
    pub build_after: i64,
    /// The stamp of the conversation's line of turns (rewound.rs): the mod keeps it in the save and answers the one it held.
    pub turn: Option<i64>,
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

/// The mod's `/aie` protocol over RCON, for one helper app identified by `app`: the app-scope ops. Every call after `hello`
/// carries the protocol and, once known, the pairing generation; an engineer's calls go through a `ScopedGame`.
pub struct RconGame {
    rcon: tokio::sync::Mutex<Rcon>,
    pub app: String,
    /// The pairing generation `hello` or `roster` last reported (0: not known yet).
    pairing: std::cell::Cell<i64>,
    /// The save `hello` named: every later call is bound to it (another save loaded in the game refuses it).
    session: std::cell::RefCell<Option<String>>,
}

impl RconGame {
    pub fn new(rcon: Rcon, app: &str) -> RconGame {
        RconGame {
            rcon: tokio::sync::Mutex::new(rcon),
            app: app.into(),
            pairing: std::cell::Cell::new(0),
            session: std::cell::RefCell::new(None),
        }
    }

    /// The pairing generation this app holds.
    pub fn pairing(&self) -> i64 {
        self.pairing.get()
    }

    /// Sends one request. `scope`: the engineer's token, looked at again after the connection is won (a call queued behind
    /// another while its engineer is let go is never sent) and once the reply is in (a reply for a let-go engineer is dropped,
    /// and the error says the game may have acted).
    async fn raw(
        &self,
        op: &str,
        payload: &[(&str, Value)],
        scope: Option<&std::cell::Cell<bool>>,
    ) -> Result<String, String> {
        let mut body = Map::new();
        body.insert("op".into(), json!(op));
        body.insert("app".into(), json!(self.app));
        body.insert("protocol".into(), json!(PROTOCOL));
        if op != "hello"
            && op != "pair"
            && let Some(s) = self.session.borrow().clone()
        {
            body.insert("session".into(), json!(s));
        }
        for (k, v) in payload {
            body.insert((*k).into(), v.clone());
        }
        let text = format!("/aie {}", wire::stringify(&Value::Object(body)));
        let mut rcon = self.rcon.lock().await;
        if scope.is_some_and(|s| s.get()) {
            return Err(NOT_SENT.into());
        }
        // (Losing the roster or a poll drops the session and every engineer's paid turn: those two are waited for longer.)
        let reply = if matches!(op, "roster" | "poll") {
            rcon.command_patiently(&text).await
        } else {
            rcon.command(&text).await
        }
        .map_err(|e| e.0);
        if scope.is_some_and(|s| s.get()) {
            return Err(SENT_UNHEARD.into());
        }
        reply
    }

    async fn request(
        &self,
        op: &str,
        payload: &[(&str, Value)],
        scope: Option<&std::cell::Cell<bool>>,
    ) -> Result<Value, String> {
        let text = self.raw(op, payload, scope).await?;
        wire::parse(&text).map_err(|_| bad_reply(&text))
    }

    /// An app-scope call (with the pairing generation when one is held).
    pub async fn call(&self, op: &str, payload: &[(&str, Value)]) -> Result<Value, String> {
        let mut all: Vec<(&str, Value)> = payload.to_vec();
        if self.pairing.get() != 0
            && !all.iter().any(|(k, _)| *k == "pairing")
            && op != "hello"
            && op != "pair"
        {
            all.push(("pairing", json!(self.pairing.get())));
        }
        let response = self.request(op, &all, None).await?;
        if response["ok"] != Value::Bool(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(response)
    }

    async fn raw_scoped(
        &self,
        op: &str,
        engineer: i64,
        pairing: i64,
        payload: &[(&str, Value)],
        scope: &std::cell::Cell<bool>,
    ) -> Result<String, String> {
        let mut all: Vec<(&str, Value)> =
            vec![("engineer", json!(engineer)), ("pairing", json!(pairing))];
        all.extend(payload.iter().cloned());
        self.raw(op, &all, Some(scope)).await
    }

    /// An engineer-scope call: names the engineer and the pairing generation. The result is the whole response (`ok` told
    /// apart by the caller: tools report failures as results).
    async fn scoped(
        &self,
        op: &str,
        engineer: i64,
        pairing: i64,
        payload: &[(&str, Value)],
        scope: &std::cell::Cell<bool>,
    ) -> Result<Value, String> {
        let mut all: Vec<(&str, Value)> =
            vec![("engineer", json!(engineer)), ("pairing", json!(pairing))];
        all.extend(payload.iter().cloned());
        self.request(op, &all, Some(scope)).await
    }

    /// Closes the RCON connection (the session ended).
    pub async fn close(&self) {
        self.rcon.lock().await.close();
    }

    pub async fn hello(&self) -> Result<Value, String> {
        let hello = self.call("hello", &[]).await?;
        if let Some(p) = hello["pairing"].as_i64() {
            self.pairing.set(p);
        }
        if let Some(s) = hello["session"].as_str() {
            *self.session.borrow_mut() = Some(s.to_string());
        }
        Ok(hello)
    }

    pub async fn pair(&self, code: &str) -> Result<Value, String> {
        self.call("pair", &[("code", json!(code))]).await
    }

    /// Lets go of this app's pairing (only this app; its owner's engineers stay in the world). A mod older than 0.2.79 has no
    /// such op: its "Unknown request" becomes a clear message.
    pub async fn unpair(&self) -> Result<(), String> {
        match self.call("unpair", &[]).await {
            Ok(_) => Ok(()),
            Err(e) if e == "Unknown request" => Err(
                "The AI Engineer mod in this game is older than 0.2.79 and can't let go of an app: update the mod, or type /ai-unpair in the game.".into(),
            ),
            Err(e) => Err(e),
        }
    }

    /// The app's owned engineers, the pairing generation they are under and the app's model request.
    pub async fn roster(&self) -> Result<Roster, String> {
        let r = self.call("roster", &[]).await?;
        let roster = Roster::from_value(&r);
        if roster.pairing != 0 {
            self.pairing.set(roster.pairing);
        }
        Ok(roster)
    }

    /// Publishes the app's models and acknowledges a model request (public names and labels only): app scope.
    pub async fn models(&self, payload: &Value) -> Result<(), String> {
        let mut pairs: Vec<(&str, Value)> = vec![];
        if let Some(o) = payload.as_object() {
            for (k, v) in o {
                pairs.push((k.as_str(), v.clone()));
            }
        }
        self.call("models", &pairs).await.map(|_| ())
    }

    /// An engineer's own model (engineer scope): what its host runs it on, its switch in progress, the request it answers and why
    /// a switch didn't happen.
    pub async fn engineer_model(&self, id: i64, payload: &Value) -> Result<(), String> {
        let mut pairs: Vec<(&str, Value)> = vec![];
        if let Some(o) = payload.as_object() {
            for (k, v) in o {
                pairs.push((k.as_str(), v.clone()));
            }
        }
        let scope = std::cell::Cell::new(false);
        let response = self
            .scoped("model", id, self.pairing.get(), &pairs, &scope)
            .await?;
        if response["ok"] != Value::Bool(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(())
    }

    /// The mod's tool catalog: schemas plus job/cheat flags.
    pub async fn tools(&self) -> Result<Vec<Value>, String> {
        Ok(self.call("tools", &[]).await?["tools"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// The engineer-scope view of one engineer under pairing generation `pairing`: what its runner talks through.
    pub fn engineer(self: &std::rc::Rc<Self>, engineer: i64, pairing: i64) -> ScopedGame {
        ScopedGame {
            app: self.clone(),
            engineer,
            pairing,
            revoked: std::rc::Rc::new(std::cell::Cell::new(false)),
        }
    }
}

/// One engineer's calls to the mod, each naming the engineer and the pairing generation. `revoke` (the engineer was removed,
/// the app paired again) makes every later call fail locally without reaching the game: a reply that arrives late can't speak
/// for an engineer that is gone.
#[derive(Clone)]
pub struct ScopedGame {
    app: std::rc::Rc<RconGame>,
    pub engineer: i64,
    pub pairing: i64,
    revoked: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ScopedGame {
    pub fn revoke(&self) {
        self.revoked.set(true);
    }
    pub fn revoked(&self) -> bool {
        self.revoked.get()
    }

    fn check(&self) -> Result<(), String> {
        if self.revoked.get() {
            Err(NOT_SENT.to_string())
        } else {
            Ok(())
        }
    }

    async fn call(&self, op: &str, payload: &[(&str, Value)]) -> Result<Value, String> {
        self.check()?;
        let response = self
            .app
            .scoped(op, self.engineer, self.pairing, payload, &self.revoked)
            .await?;
        if response["ok"] != Value::Bool(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(response)
    }
}

#[async_trait(?Send)]
impl Game for ScopedGame {
    async fn poll(&self, after: i64, o: PollOptions) -> Result<Poll, String> {
        let mut fields = vec![
            ("after", json!(after)),
            ("cheats", json!(o.cheats)),
            ("thinking", json!(o.thinking)),
            ("build_after", json!(o.build_after)),
        ];
        // (Only when there is one: a mod that doesn't know it never sees it.)
        if let Some(turn) = o.turn {
            fields.push(("turn", json!(turn)));
        }
        let r = self.call("poll", &fields).await?;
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
        self.check()?;
        let response = self
            .app
            .scoped(
                "tool",
                self.engineer,
                self.pairing,
                &[("name", json!(name)), ("args", args.clone())],
                &self.revoked,
            )
            .await?;
        Ok(if response["ok"] == Value::Bool(true) {
            ToolResult::Ok(response.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let error = response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Tool failed")
                .to_string();
            // A refused call (stale pairing, foreign engineer) is an error of the app's, not a failed tool for the AI.
            if is_stale_pairing(&error) || is_foreign_engineer(&error) {
                return Err(error);
            }
            ToolResult::Err(error)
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
        self.check()?;
        let text = self
            .app
            .raw_scoped("tips", self.engineer, self.pairing, &[], &self.revoked)
            .await?;
        parse_tips(&text)
    }
    async fn models(&self, payload: &Value) -> Result<(), String> {
        self.check()?;
        self.app.models(payload).await
    }
}

/// An engineer's side of the game as the host holds it: the calls its runner makes, and the means to let it go.
pub trait EngineerGame: Game {
    fn engineer(&self) -> i64;
    /// From now on every call fails locally (the engineer was removed, the app paired again): nothing a late reply says
    /// reaches the game.
    fn revoke(&self);
}

impl EngineerGame for ScopedGame {
    fn engineer(&self) -> i64 {
        self.engineer
    }
    fn revoke(&self) {
        ScopedGame::revoke(self)
    }
}

/// The app's connection to the mod as the host supervisor uses it: the roster and the app-wide models (app scope) and a
/// scoped game per engineer. `RconGame` is the real one; tests substitute a fake mod.
#[async_trait(?Send)]
pub trait Bridge {
    async fn roster(&self) -> Result<Roster, String>;
    async fn models(&self, payload: &Value) -> Result<(), String>;
    /// Engineer `id`'s own model (engineer scope, under the current pairing).
    async fn engineer_model(&self, id: i64, payload: &Value) -> Result<(), String>;
    /// The calls of engineer `id` under pairing generation `pairing`.
    fn engineer(&self, id: i64, pairing: i64) -> std::rc::Rc<dyn EngineerGame>;
}

#[async_trait(?Send)]
impl Bridge for std::rc::Rc<RconGame> {
    async fn roster(&self) -> Result<Roster, String> {
        RconGame::roster(self).await
    }
    async fn models(&self, payload: &Value) -> Result<(), String> {
        RconGame::models(self, payload).await
    }
    async fn engineer_model(&self, id: i64, payload: &Value) -> Result<(), String> {
        RconGame::engineer_model(self, id, payload).await
    }
    fn engineer(&self, id: i64, pairing: i64) -> std::rc::Rc<dyn EngineerGame> {
        std::rc::Rc::new(RconGame::engineer(self, id, pairing))
    }
}

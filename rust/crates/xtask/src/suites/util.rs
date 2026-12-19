//! Shared by the suites: the mod-context prelude the TS suites repeat, the event feed of a helper app, and JSON odds and ends.
use crate::R;
use crate::game::Game;
use crate::server::{Server, root};
use serde_json::{Value, json};

/// `mod(name)`: the loaded module of the mod whose path under `scripts` ends with `name` (see `server::MOD_PRELUDE`).
pub const PRELUDE: &str = crate::server::MOD_PRELUDE;

/// `/sc __ai-engineer-nayfall__ <prelude> <code>`: the printed text.
pub async fn modl(server: &Server, code: &str) -> R<String> {
    server.mod_lua(&format!("{PRELUDE} {code}")).await
}

/// The same, whose output is JSON.
pub async fn modj(server: &Server, code: &str) -> R<Value> {
    let text = modl(server, code).await?;
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "not JSON ({e}): {}",
            text.chars().take(300).collect::<String>()
        )
    })
}

/// Lua writes an empty table as `{}`: a value expected to be a list reads as one.
pub fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

/// An integer field, or -1 when it isn't one (so a comparison with it fails rather than the suite).
pub fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or(-1)
}

/// A float field, NaN when it isn't a number.
pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// Every event a helper app was sent, in order, with the cursor it polls from.
pub struct Feed {
    pub game: Game,
    pub after: i64,
    pub events: Vec<Value>,
}

impl Feed {
    pub fn new(game: Game) -> Feed {
        Feed {
            game,
            after: 0,
            events: vec![],
        }
    }

    pub async fn poll(&mut self) -> R<Value> {
        let p = self.game.poll(self.after).await?;
        for item in p["items"].as_array().into_iter().flatten() {
            self.after = self.after.max(int(&item["id"]));
            self.events.push(item.clone());
        }
        Ok(p)
    }

    pub fn of(&self, kind: &str) -> Vec<&Value> {
        self.events.iter().filter(|e| e["kind"] == kind).collect()
    }

    pub fn count(&self, kind: &str) -> usize {
        self.of(kind).len()
    }

    /// `data.<field>` of every event of a kind.
    pub fn field(&self, kind: &str, field: &str) -> Vec<Value> {
        self.of(kind)
            .iter()
            .map(|e| e["data"][field].clone())
            .collect()
    }

    pub fn kinds(&self) -> String {
        self.events
            .iter()
            .map(|e| e["kind"].as_str().unwrap_or("?"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Polls until `pred` holds of what has arrived (the server's own wait: watching time doesn't count).
    pub async fn until(
        &mut self,
        server: &Server,
        what: &str,
        seconds: f64,
        pred: impl Fn(&Feed) -> bool,
    ) -> R<()> {
        server
            .until(what, seconds, async || {
                self.poll().await?;
                Ok(pred(self).then_some(()))
            })
            .await
    }
}

/// The flat empty ground the tests that walk use: grass everywhere in the box, no enemies.
pub fn flat(half: i32, always_day: bool) -> String {
    format!(
        "local s=game.surfaces[1] {} for _,e in pairs(s.find_entities_filtered{{area={{{{-{h},-{h}}},{{{h},{h}}}}}}}) do if e.type~=\"character\" then e.destroy() end end \
         local t={{}} for x=-{h},{h1} do for y=-{h},{h1} do t[#t+1]={{name=\"grass-1\",position={{x,y}}}} end end s.set_tiles(t) \
         for _,e in pairs(s.find_entities_filtered{{force=\"enemy\"}}) do e.destroy() end rcon.print(\"ok\")",
        if always_day {
            "s.always_day=true"
        } else {
            "s.peaceful_mode=true"
        },
        h = half,
        h1 = half - 1
    )
}

/// `json!` with the fields of `base` and then `extra`.
pub fn with(base: Value, extra: Value) -> Value {
    let mut m = base.as_object().cloned().unwrap_or_default();
    if let Some(e) = extra.as_object() {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    json!(m)
}

/// Fills `@name@` markers of a Lua template (so its braces need no escaping): `tpl("x = @n@", &[("n", &3)])`.
pub fn tpl(code: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = code.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("@{k}@"), &v.to_string());
    }
    out
}

/// Lua writes an empty list as `{}`; a value read as a list becomes one again when it is an empty object.
pub fn listy(v: Value) -> Value {
    match &v {
        Value::Object(m) if m.is_empty() => json!([]),
        _ => v,
    }
}

/// What JavaScript calls `undefined`: a field the answer doesn't have at all, which is not the same as one that is `null` (the
/// suites compare with `und(&v, "field")` against `undefined()`, so a `null` where nothing was expected is a failure, as in TS).
pub const UNDEFINED: &str = "<undefined>";

pub fn und(v: &Value, key: &str) -> Value {
    v.get(key).cloned().unwrap_or_else(|| json!(UNDEFINED))
}

pub fn undefined() -> Value {
    json!(UNDEFINED)
}

/// Whether `TEST_SPACE_AGE` asks for the Space Age DLC in the world (any non-empty value, as the TS suites read it).
pub fn space_age() -> bool {
    std::env::var("TEST_SPACE_AGE").is_ok_and(|v| !v.is_empty())
}

/// The tool catalog the mod must answer: the frozen parity catalog (`tests/fixtures/tools.json`) with the revisions made
/// since.
pub fn parity_catalog() -> R<Value> {
    let fixture_path = root()
        .join("rust")
        .join("crates")
        .join("engineer-core")
        .join("tests")
        .join("fixtures")
        .join("tools.json");
    let mut fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(&fixture_path)
            .map_err(|e| format!("{}: {e}", fixture_path.display()))?,
    )
    .map_err(|e| e.to_string())?;
    for tool in fixture.as_array_mut().ok_or("expected a tool array")? {
        match tool["name"].as_str() {
            Some("take") => {
                tool["short_description"] = json!(
                    "Take an item from the building at a position. For N items, pass item and count:N once; it waits for production. A chest needs count; from a machine, item without count collects only what's ready now. all:true (no item or count) empties its output or chest: only when the player explicitly asked for everything. Unsure what's there? observe first."
                );
                tool["description"] = json!(
                    "Collect an item from the building at a position (stored items or available output). A chest needs item and count; from a machine, item without count collects what's ready now. With item and count, it waits while a machine is still making the rest: call it right after starting the machine, not a timer. all:true, without item or count, takes everything from its output/chest: use it only when the player explicitly asked for everything. Unsure what's there? Check with observe first (contents, ready_to_take). Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."
                );
                tool["input_schema"]["properties"]["all"] = json!({"type": "boolean"});
            }
            // A farm on the tower the owner points at (Qwen3.5-9B left x, y out).
            Some("goal") => {
                let short = tool["short_description"].as_str().unwrap_or("").replacen(
                    "when one can be used here. status,",
                    "when one can be used here; x, y: the standing tower your owner points at. status,",
                    1,
                );
                tool["short_description"] = json!(short);
            }
            Some("steps") => {
                let items = &mut tool["input_schema"]["properties"]["steps"]["items"];
                items["properties"]["all"] = json!({"type": "boolean"});
                items["properties"]["place"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
            }
            // Places (the engineer's memory): walk_to takes one instead of x, y.
            Some("walk_to") => {
                tool["short_description"] =
                    json!("Walk to x, y, or place: a remembered place's name.");
                tool["description"] = json!(
                    "Walk to a position (pathfinding around obstacles): x, y, or place, the name of a place in your memory. Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."
                );
                tool["input_schema"]["properties"]["place"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
                tool["input_schema"]
                    .as_object_mut()
                    .ok_or("walk_to schema")?
                    .remove("required");
            }
            // Places its own pings and tags too (marks.lua).
            Some("marks") => {
                tool["short_description"] = json!(
                    r#"Recent map pings and map tags near you. To show a place (what you found: ore, nest, chest) or when asked to mark one: action ping (x, y or place, short text; players and engineers of your force see it), tag (lasting map tag), untag (yours only). List when a player says "here" or pinged a spot."#
                );
                tool["description"] = json!(
                    r#"Map pings and map tags: recent pings from players you listen to and from other engineers (who, where, how long ago) and your force's map tags near you (text, icon, position), nearest first. Use it when a player says "here" or "there", pinged a spot, or names a map tag. To show a place on the map, only when asked to mark or show it or to point out something you found (an ore patch, a nest, a chest) instead of just giving coordinates: action ping (a ping like a player's, with x, y or place, and a short text; a few a minute), tag (a lasting map tag), untag (removes a tag you put)."#
                );
                let coordinate = json!({"type": "number", "minimum": -1000000, "maximum": 1000000});
                tool["input_schema"]["properties"] = json!({
                    "action": {"type": "string", "enum": ["list", "ping", "tag", "untag"]},
                    "x": coordinate, "y": coordinate,
                    "place": {"type": "string", "minLength": 1, "maxLength": 100},
                    "text": {"type": "string", "maxLength": 60}
                });
            }
            // All of its own corpses, or the one at x, y.
            Some("recover_corpse") => {
                tool["short_description"] = json!(
                    "Go back for the engineer's own corpses, the most valuable first, and take everything they hold. It does this itself after respawning when safe; otherwise the call says why and your owner decides. x, y: only the corpse there. force: only when your owner said to try despite danger (get armed first). forget: stop going back by itself."
                );
                tool["description"] = json!(
                    "Go back for the engineer's own corpses after it died and take back everything they carried: all of them one after another, the most valuable first (observe lists them), or only the one at x, y. It does this by itself after respawning when the way is safe; when it isn't, the call says why and your owner decides. force: go even though it's dangerous, only when your owner said to try (get armed first: turrets, ammo, armor). forget: stop going back by itself (a call without forget still finds them). Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."
                );
                let coordinate = json!({"type": "number", "minimum": -1000000, "maximum": 1000000});
                tool["input_schema"]["properties"]["x"] = coordinate.clone();
                tool["input_schema"]["properties"]["y"] = coordinate;
            }
            // Whoever asked, or an engineer by id or name (the person resolver: `player` or `engineer`).
            Some("come_to_me") => {
                tool["short_description"] = json!(
                    r#"Walk to whoever asked (a guest, else your owner) and stop next to them. player: another player by name; engineer: another engineer, id or name."#
                );
                tool["description"] = json!(
                    r#"Walk over to whoever asked you ("come here", "come to me"): the player whose message you are answering, else your owner, and stop next to them. player: go to another player by name instead (only players allowed to talk to you). engineer: go to another engineer of your force by id or name instead ("Bob's engineer" is an engineer, not the player Bob). Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."#
                );
                tool["input_schema"]["properties"]["engineer"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
            }
            // Whoever asked, or an engineer by id or name (the person resolver: `player` or `engineer`).
            Some("follow_me") => {
                tool["input_schema"]["properties"]["player"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
                tool["short_description"] = json!(
                    r#"Keep following whoever asked (a guest, else your owner), or player / engineer (id or name), until given another job or stopped: use only when asked to follow. To just come over, use come_to_me."#
                );
                tool["description"] = json!(
                    r#"Keep following whoever asked you (the player whose message you are answering, else your owner) until given another job or stopped. player: follow that player by name instead. engineer: follow another engineer of your force by id or name ("Bob's engineer" is an engineer, not the player Bob). It waits if they die, leave or change surface, and tells you once. Never finishes on its own: use only when asked to follow. To just come over, use come_to_me. Right after defense arm it waits for the arming to end, then follows."#
                );
                tool["input_schema"]["properties"]["engineer"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
            }
            // Whoever asked, or an engineer by id or name (the person resolver: `player` or `engineer`).
            Some("give") => {
                tool["short_description"] = json!(
                    r#"Deliver to whoever asked (a guest, else your owner), or player / engineer (id or name). One give fulfils "give me 20 X" even with none held: don't mine or craft first. It takes from nearby chests and machines first, then gets the rest; on "Not started yet", tell your owner what you're building."#
                );
                tool["description"] = json!(
                    r#"Deliver to whoever asked you (the player whose message you are answering, else your owner), or to `player`; report the actual count. One give fulfils "give me 20 X" even with none on hand: don't mine or craft first. Walks up to them (following if they move) and puts the items in their inventory; all of that item if count is omitted. Short of it, it takes from nearby chests and machines first, then uses supported ways of getting the rest; if it has to build something first the call returns "Not started yet": just tell your owner what you're building. player: give to another player by name instead (only players allowed to talk to you). engineer: give to another engineer of your force by id or name instead (only one of your owner's or of a player allowed to talk to you). Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."#
                );
                tool["input_schema"]["properties"]["engineer"] =
                    json!({"type": "string", "minLength": 1, "maxLength": 100});
            }
            _ => {}
        }
    }
    // The tools added after it (`defense`, `fortify`, `clear`, `drive`, `memory`), added after the frozen fixture: placed before the cheats, as in the mod.
    let added: Vec<Value> =
        serde_json::from_str(include_str!("defense_tools.json")).map_err(|e| e.to_string())?;
    let list = fixture.as_array_mut().ok_or("expected a tool array")?;
    let at = list
        .iter()
        .position(|t| t["name"] == "cheat_items")
        .unwrap_or(list.len());
    for (i, tool) in added.into_iter().enumerate() {
        list.insert(at + i, tool);
    }
    Ok(fixture)
}

/// The number in the environment variable `name` (JavaScript's `Number`), `default` when it isn't set or isn't a number.
pub fn env_num(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// A tool call whose result is wanted: the result, or an error naming the tool when it failed.
pub async fn tool(game: &Game, name: &str, args: Value) -> R<Value> {
    let r = game.tool(name, args).await?;
    if !r.ok {
        return Err(format!("{name} failed: {}", r.error));
    }
    Ok(r.result)
}

/// What a Lua snippet prints, as a number (`case::number`).
pub async fn lua_num(server: &Server, code: &str) -> R<f64> {
    Ok(crate::case::number(&server.lua(code).await?))
}

/// The first `n` characters of `s`.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A string field's text, empty when it isn't one.
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

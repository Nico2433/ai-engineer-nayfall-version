//! Shared by the suites: the mod-context prelude the TS suites repeat, the event feed of a helper app, and JSON odds and ends.
use crate::R;
use crate::game::Game;
use crate::server::Server;
use serde_json::{Value, json};

/// `mod(name)`: the loaded module of the mod whose path ends with `scripts/<name>` (the suites reach the mod's own Lua with it).
pub const PRELUDE: &str = "local function mod(n) for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts/' .. n, 1, true) or k:find('scripts.' .. n, 1, true)) then return v end end end";

/// `/sc __ai-engineer__ <prelude> <code>`: the printed text.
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

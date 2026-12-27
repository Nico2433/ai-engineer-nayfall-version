//! Shared by the suites: the mod-context prelude the TS suites repeat, the event feed of a helper app, and JSON odds and ends.
use crate::game::Game;
use crate::server::{Server, private_dir, root};
use crate::{R, check};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A save kept from one server to the next, `.local/<name>-<process id>.zip`: each run's own, since two variants of a suite may run
/// from one tree at the same time. Removed when dropped, after a failure too (`keep` leaves it).
pub struct OwnSave {
    path: PathBuf,
    keep: bool,
}

impl OwnSave {
    pub fn new(name: &str) -> R<OwnSave> {
        let file = format!("{name}-{}.zip", std::process::id());
        let path = private_dir(&[".local"])?.join(file);
        Ok(OwnSave { path, keep: false })
    }

    pub fn keep(mut self, keep: bool) -> OwnSave {
        self.keep = keep;
        self
    }
}

impl std::ops::Deref for OwnSave {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Drop for OwnSave {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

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

/// The planner's pins on the game's own graph, for about `take` of the items a recipe makes on `surface` (a Lua expression), spread
/// over them: the same plan without pins, with fresh ones, and built again from them.
pub async fn pins_agree(server: &Server, surface: &str, take: usize) -> R<()> {
    let ask = |from: usize, stride: usize, count: usize| {
        format!(
            "rcon.print(helpers.table_to_json(mod('goals').pins_compare({surface}, {from}, {stride}, {count})))"
        )
    };
    let total = int(&modj(server, &ask(1, 1, 0)).await?["total"]).max(0) as usize;
    let stride = (total / take.max(1)).max(1);
    let (mut from, mut compared) = (1, 0);
    let mut differs = Vec::new();
    while from <= total {
        let r = modj(server, &ask(from, stride, 10)).await?;
        compared += int(&r["compared"]).max(0);
        differs.extend(list(&r["differs"]));
        from += 10 * stride;
    }
    println!(
        "  pinned plans compared on {surface}: {compared} of {total} items, {} differ",
        differs.len()
    );
    if !differs.is_empty() || compared == 0 {
        return Err(format!("pinned plans differ on {surface}: {differs:?}"));
    }
    Ok(())
}

/// Lua writes an empty table as `{}`: a value expected to be a list reads as one.
pub fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

/// Whether there is something in `items` and `ok` holds for each: `all` alone passes an empty list, so a check that found nothing
/// would be green.
pub fn each<I: IntoIterator>(items: I, ok: impl FnMut(I::Item) -> bool) -> bool {
    let mut items = items.into_iter().peekable();
    items.peek().is_some() && items.all(ok)
}

/// An integer field, or -1 when it isn't one (so a comparison with it fails rather than the suite).
pub fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or(-1)
}

/// A float field, NaN when it isn't a number.
pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// Whether `v` is a number above 0. A missing one isn't, so `!positive(..)` fails a case that read nothing (`num(..) <= 0.0`
/// would let it pass).
pub fn positive(v: &Value) -> bool {
    num(v) > 0.0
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

/// The game's tick.
pub async fn tick(server: &Server) -> R<i64> {
    let t = server.lua("rcon.print(game.tick)").await?;
    t.trim().parse().map_err(|_| format!("no tick: {t}"))
}

/// Waits until the game has run `n` more ticks. A wait a test means in game time is this, never a sleep: a busy PC runs the game
/// slower than its speed asks. The wall clock only guards against a hung game (a quarter of normal speed, and a minute).
pub async fn wait_ticks(server: &Server, n: i64) -> R<()> {
    wait_ticks_every(server, n, Duration::from_millis(300)).await
}

/// `wait_ticks` that asks the server every `every`: for a suite of many short waits.
pub async fn wait_ticks_every(server: &Server, n: i64, every: Duration) -> R<()> {
    let until = tick(server).await? + n;
    let wall = 60.0 + n as f64 / 15.0;
    server
        .until_every(&format!("{n} game ticks"), wall, every, async || {
            Ok((tick(server).await? >= until).then_some(()))
        })
        .await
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

/// Where the snapshot of the mod's tool catalog lives.
fn catalog_snapshot() -> std::path::PathBuf {
    root().join("rust/crates/xtask/src/suites/mod_catalog.json")
}

/// The tool catalog the mod must answer: a snapshot of `mod/scripts/core/catalog.lua` as the game sends it, so a change of the texts
/// every model reads shows up in review.
pub fn expected_catalog() -> R<Value> {
    let path = catalog_snapshot();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// `UPDATE_FIXTURES=1 cargo xtask test game` writes the catalog the mod answers today over the snapshot: after changing catalog.lua,
/// or merging branches that did.
pub fn update_catalog(now: &Value) -> R<bool> {
    if crate::case::selector("UPDATE_FIXTURES").as_deref() != Some("1") {
        return Ok(false);
    }
    let path = catalog_snapshot();
    let text = serde_json::to_string_pretty(now).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{} written", path.display());
    Ok(true)
}

/// The number in the environment variable `name` (JavaScript's `Number`), `default` when it isn't set or isn't a number.
pub fn env_num(name: &str, default: f64) -> f64 {
    crate::case::selector(name)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// From now on every job of keep-busy's and its goals' that fails is written down where it ends, for `failures_since`: the message in
/// `observe` stands only until the next one, and a failure on a trip that held up an order never gets there. (Not over a load.)
pub async fn watch_failures(server: &Server) -> R<()> {
    modl(
        server,
        concat!(
            "local A, J = mod('autopilot'), mod('jobs') local finished = A.finished storage.failures_seen = {} ",
            "A.finished = function(rec, job, ok, result) local why = tostring(type(result) == 'table' and result.message or result) ",
            // (Neither of the two is a failure to the mod: taken to another surface in the middle of it, plants that still grow.)
            "if not ok and not job.moved and not why:find('still growing', 1, true) then local seen = storage.failures_seen ",
            "seen[#seen + 1] = {minute = game.tick / 3600, kind = job.kind or 'not started', text = job.describe .. ' failed: ' .. why} end ",
            "return finished(rec, job, ok, result) end J.on_auto_finished = A.finished rcon.print(1)",
        ),
    )
    .await?;
    Ok(())
}

/// The failures since the last call: {minute, kind (the job's), text ("<job> failed: <why>")} each.
pub async fn failures_since(server: &Server) -> R<Vec<Value>> {
    let seen = modj(server, "local seen = storage.failures_seen storage.failures_seen = {} rcon.print(helpers.table_to_json(seen))").await?;
    Ok(list(&seen))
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
/// Lua: `left(...)`, the places in the mod's `storage` that still name one of the values given (an engineer's or a player's number, a
/// surface's or a team's name): as a key, as a value, or as a part of a text key ("12|34|coal", "12 34"; no sentence: what was said of it stays said). For after it is gone: whatever its owner
/// forgot shows, on the list of core/kept.lua or not. Numbers have to be large ones that nothing else can be.
pub const LUA_LEFT: &str = r#"local function left(...) local want, seen, out = {...}, {}, {}
 local function names(v) for _, x in ipairs(want) do if v == x then return true end
   if type(v) == "string" and not v:find(" .* ") and ("|" .. v:gsub("[:/# ]", "|") .. "|"):find("|" .. x .. "|", 1, true) then return true end end return false end
 local function walk(t, path) if seen[t] then return end seen[t] = true for k, v in pairs(t) do
   local at = path .. "." .. (type(k) == "userdata" and "?" or tostring(k))
   if names(k) or type(v) ~= "table" and names(v) then out[#out + 1] = at elseif type(v) == "table" then walk(v, at) end end end
 walk(storage, "") table.sort(out) return out end "#;

pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A string field's text, empty when it isn't one.
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// A flat grass world around spawn with the early research done (reload's and join's saves are built on it).
pub const FLAT: &str = concat!(
    r#"local s=game.surfaces[1] s.peaceful_mode=true s.request_to_generate_chunks({0,0},4) s.force_generate_chunk_requests() "#,
    r#"for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do if e.type~="character" then e.destroy() end end "#,
    r#"for _,e in pairs(s.find_entities_filtered{force="enemy"}) do e.destroy() end "#,
    r#"local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) "#,
    r#"local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end "#,
    r#"f.chart(s,{{-96,-96},{96,96}}) rcon.print("ok")"#,
);

/// `own_goals(book)`: a book's goals without those raised for the plates another one is short of, nor one of them it dropped: they come
/// and go by themselves, so they say nothing about what a load or a respawn keeps.
pub const LUA_OWN_GOALS: &str = "local function own_goals(book) local kept = {} for _, g in ipairs((book or {}).list or {}) do if not tostring(g.add_tag):find('^supply') and (g.status ~= 'CANCELLED' or g.owner_cancelled) then kept[#kept + 1] = g end end return kept end ";

/// Lua `obj(x)`: a LuaObject as its class, name, position, unit number and index, the same text in two runs of one save.
pub const LUA_OBJ: &str = concat!(
    "local function obj(x) local function g(k) local ok, v = pcall(function() return x[k] end) if ok then return v end end ",
    "local n = tostring(g('object_name')) if g('valid') == false then return n .. ':invalid' end ",
    "local nm = g('name') if type(nm) == 'string' then n = n .. ':' .. nm end ",
    "local p = g('position') if p then n = n .. '@' .. p.x .. ',' .. p.y end ",
    "local un = g('unit_number') if un then n = n .. '#' .. un end ",
    "local i = g('index') if type(i) == 'number' then n = n .. ' i' .. i end ",
    "local sf = g('surface') if sf then n = n .. ' on ' .. sf.name end return n end ",
);

pub use crate::server::errors_in;

/// Goals as an older version saved them, with no kit of their own: loading gives each the parts it was built with.
/// The kits are taken off, the save is migrated, each line's places are read, and the goals are looked at for ten game seconds.
pub async fn without_kits(server: &Server, case: &str) -> R<()> {
    let read = modl(
        server,
        "local n = 0 for id, book in pairs(storage.goals) do local rec = storage.engineers[id] for _, g in ipairs(book.list or {}) do \
         local b = g.block g.kit = nil if g.outpost then g.outpost.kit = nil end if b then b.kit = nil \
         if b.fluid then for _, sb in ipairs(mod('fluid_line').slot_blocks(b)) do sb.kit = nil end end end n = n + 1 end end \
         mod('goals').migrate('0.2.79') \
         for id, book in pairs(storage.goals) do local rec = storage.engineers[id] for _, g in ipairs(book.list or {}) do local b = g.block if b then \
         if b.direct then mod('lines').places(b) end \
         if b.belt then mod('belt_line').places(g) mod('belt_line').fuel_chest(rec, g) end end end end rcon.print(n)",
    )
    .await?;
    check!(
        case,
        read.trim().parse::<u32>().is_ok_and(|n| n > 0),
        "goals without a kit are read: {read}"
    );
    server.lua("game.tick_paused=false rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    let errors = crate::server::errors_in(&server.log());
    check!(
        case,
        errors.is_empty(),
        "no script error without kits: {errors:?}"
    );
    Ok(())
}

/// Lua that defines `own_tables()`: 'ok', or what in `storage` is a table that lives as long as the process (`held`: a module's own,
/// or one a private cache hands out) and what two engineers' data hold in common (`shared`, which catches a cache not named here).
/// Either is a desync for a joining player, who holds two tables where the server holds one. Needs `PRELUDE`.
pub(super) const OWN_TABLES: &str = concat!(
    "local function own_tables() ",
    "local memo = {} local function note(t, what) if type(t) ~= 'table' or memo[t] then return end memo[t] = what for _, v in pairs(t) do note(v, what) end end ",
    "for name, m in pairs(all_modules()) do note(m, 'module ' .. name) end ",
    "local P, S, A, sm = mod('core.proto'), mod('knowledge.sources'), mod('knowledge.arms'), mod('core.smelter') ",
    "for name in pairs(prototypes.item) do note(P.recipes_making(name), 'recipes_making') note(P.recipes_making_raw(name), 'recipes_making_raw') ",
    "note(P.recipes_using(name), 'recipes_using') note(S.of(name), 'sources.of') note(S.hand(name), 'sources.hand') note(S.spoils_into(name), 'sources.spoils_into') ",
    "note(S.smelted_by(name), 'sources.smelted_by') note(sm.by_input(name), 'smelter.by_input') end ",
    "for name in pairs(prototypes.recipe) do note(P.unlockers(name), 'unlockers') end ",
    "note(mod('core.labs').ladder(), 'labs.ladder') note(mod('knowledge.reach').fuels(), 'reach.fuels') note(mod('knowledge.imports').protos(), 'imports.protos') ",
    "note(A.ammo_list(), 'arms.ammo_list') note(A.hand_guns(), 'arms.hand_guns') note(A.vehicle_items(), 'arms.vehicle_items') ",
    "note(A.electric_turret_items(), 'arms.electric_turret_items') note(sm.burner_items(), 'smelter.burner_items') note(mod('core.frame').all(), 'frame.all') ",
    "local ids = {} for id in pairs(storage.engineers) do ids[#ids + 1] = id end table.sort(ids) ",
    "local e for _, id in ipairs(ids) do local r = storage.engineers[id] if not e and r.entity and r.entity.valid then e = r.entity end end ",
    "if e then local g = mod('goals').game_graph(e.force, e.surface, e.position) ",
    "for name in pairs(prototypes.item) do note(g.producers(name, 'item'), 'the graph, producers') end ",
    "for name in pairs(prototypes.fluid) do note(g.producers(name, 'fluid'), 'the graph, producers') end ",
    "for name in pairs(prototypes.recipe) do local f = g.recipe(name) note(f.ingredients, 'the graph, recipe facts') note(f.products, 'the graph, recipe facts') end end ",
    "local held, seen = {}, {} local function walk(t, path) if type(t) ~= 'table' or seen[t] then return end seen[t] = true ",
    "if memo[t] then held[#held + 1] = path .. ' (' .. memo[t] .. ')' return end for k, v in pairs(t) do walk(v, path .. '.' .. tostring(k)) end end ",
    "walk(storage, 'storage') ",
    "local keys = {'engineers', 'goals', 'milestones', 'keep_busy', 'tasks', 'grants', 'status', 'pings', 'readings', 'own_tags', 'hands_off', ",
    "'request_points', 'request_since', 'ai_turn', 'chat_log', 'event_lost', 'msg_tick', 'mark_ticks'} ",
    "local owner, first, shared, told = {}, {}, {}, {} for _, id in ipairs(ids) do local function mine(t, path) if type(t) ~= 'table' then return end ",
    "if owner[t] then if owner[t] ~= id and not told[t] then told[t] = true shared[#shared + 1] = path .. ' (also ' .. first[t] .. ')' end return end ",
    "owner[t], first[t] = id, path for k, v in pairs(t) do mine(v, path .. '.' .. tostring(k)) end end ",
    "for _, key in ipairs(keys) do if storage[key] then mine(storage[key][id], 'storage.' .. key .. '.' .. id) end end end ",
    "if not held[1] and not shared[1] then return 'ok' end ",
    "return 'held: ' .. table.concat(held, ', ', 1, math.min(#held, 8)) .. '; shared: ' .. table.concat(shared, ', ', 1, math.min(#shared, 8)) end ",
);

#[cfg(test)]
mod tests {
    use super::positive;
    use serde_json::json;

    #[test]
    fn a_reading_that_is_missing_is_not_above_zero() {
        assert!(positive(&json!(2)));
        for none in [json!(null), json!(0), json!(-1), json!("2")] {
            assert!(!positive(&none), "{none}");
        }
    }

    /// Where a suite names a file every run from the tree would share, or takes `.local` whole to put one in (OwnSave does that).
    fn shared_names(source: &str) -> usize {
        let code: String = source.split_whitespace().collect();
        let fixed = crate::js_regex!(
            r#"join\("\.local"\)\.join\("[^"/]*\.|"\.local/[^"/]*\.|private_dir\(&\["\.local"\]\)"#
        );
        fixed.find_iter(&code).count()
    }

    #[test]
    fn no_suite_names_a_fixed_file_straight_under_local() {
        assert_eq!(
            shared_names("root().join(\".local\")\n    .join(\"a-save.zip\")"),
            1
        );
        assert_eq!(shared_names("private_dir(&[\".local\", \"old-mod\"])?"), 0);
        assert_eq!(
            shared_names("private_dir(&[\".local\"])?.join(\"a.zip\")"),
            1
        );
        assert_eq!(shared_names("root().join(\".local/a.json\")"), 1);
        assert_eq!(
            shared_names("root().join(\".local\").join(\"failed-saves\")"),
            0
        );
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/suites")];
        let mut bad = vec![];
        while let Some(path) = folders.pop() {
            if path.is_dir() {
                let entries = std::fs::read_dir(&path).unwrap();
                folders.extend(entries.map(|e| e.unwrap().path()));
            } else if !path.ends_with("util.rs")
                && shared_names(&std::fs::read_to_string(&path).unwrap()) > 0
            {
                bad.push(path.display().to_string());
            }
        }
        assert!(
            bad.is_empty(),
            "two runs would share a file, use util::OwnSave: {bad:?}"
        );
    }
}

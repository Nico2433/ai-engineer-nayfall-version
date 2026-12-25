//! One basic local goal per start, keep-busy off, the engineer with only what a fresh start gives,
//! run at `SPEED` (20) for up to `MINUTES` (20) game minutes, stopping once the case's expectation is met, the goal is complete, or
//! it has sat blocked doing nothing for `IDLE` (3) game minutes; `WALL` (900) real seconds at most. Prints per run what the TS suite
//! prints, then its summary table, and fails when a case's expectation isn't met. `PLANET=a,b`, `ITEM=a,b` and `RATE=a,b` pick runs.
mod after;
mod belt;
mod cases;
mod dedupe;
mod empty_farm;
mod taken;

use crate::case::{ensure, falsy, filter, number};
use crate::harness::{Session, with_session};
use crate::planets::{self, World};
use crate::server::Server;
use crate::suites::ports;
use crate::suites::util::{cut, env_num};
use crate::{R, planets::start_planet};
use cases::{Got, Run};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const SUITE: &str = "planet-goals";
const PORT: u16 = ports::PLANET_GOALS;
/// How a run whose expectation isn't met ends its server (so the harness keeps the world).
const VERDICT: &str = "expectation not met: ";

/// The TS `MOD(mods)` prefix: Lua inside the mod, with `M` filled from its loaded modules.
fn modlua(mods: &str) -> String {
    format!("__ai-engineer-nayfall__ local M = {{}} {mods} ")
}

/// JavaScript's `${value}` of a JSON value (a missing field is `undefined`).
fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Null => "undefined".into(),
        other => wire::stringify(other),
    }
}

/// `value ?? default`, as text.
fn or(v: &Value, default: &str) -> String {
    if v.is_null() { default.into() } else { s(v) }
}

fn truthy(v: &Value) -> bool {
    !falsy(v)
}

fn is_match(re: &str, text: &str) -> bool {
    Regex::new(re).is_ok_and(|r| r.is_match(text))
}

async fn sleep_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

async fn lua_json(world: &World<'_>, code: &str) -> R<Value> {
    let text = world.lua(code).await?;
    serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {}", cut(&text, 300)))
}

struct Limits {
    speed: f64,
    minutes: f64,
    /// Real seconds a run may take at most, whatever the game speed reached.
    wall: f64,
    /// Game minutes a goal may sit BLOCKED with nothing new in the build log before the run stops.
    idle: f64,
}

/// What the runs' watchers keep over a run (`farm_seen` over all of them, as in TS).
struct State {
    wood_peat: f64,
    wood_last_peat: f64,
    first_pack: Option<f64>,
    belt_hand: f64,
    farm_seen: String,
}

struct Row {
    case: String,
    goal: String,
    created: String,
    last: String,
    produced: String,
    stuck: String,
    result: &'static str,
}

/// Counts by key, in the order first seen (a JavaScript `Map`).
#[derive(Default)]
struct Counts(Vec<(String, u32)>);

impl Counts {
    fn bump(&mut self, key: String) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some((_, n)) => *n += 1,
            None => self.0.push((key, 1)),
        }
    }

    fn top(&self, n: usize) -> Vec<(String, u32)> {
        let mut all = self.0.clone();
        all.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
        all.truncate(n);
        all
    }

    fn listed(&self, n: usize) -> String {
        self.top(n)
            .iter()
            .map(|(k, v)| format!("{v}x {k}"))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

/// `of` without repeats, in the order first seen.
/// What `ITEM` and `RATE` take: every run's item and its rate a minute.
pub(super) fn selectable() -> (Vec<&'static str>, Vec<String>) {
    let runs = cases::runs();
    let rates = runs.iter().map(|r| r.per_minute.to_string()).collect();
    (runs.iter().map(|r| r.item).collect(), rates)
}

fn distinct<'a>(of: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = vec![];
    for x in of {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

pub async fn run() -> R<()> {
    let limits = Limits {
        speed: env_num("SPEED", 20.0),
        minutes: env_num("MINUTES", 20.0),
        wall: env_num("WALL", 900.0),
        idle: env_num("IDLE", 3.0),
    };
    let names: Vec<String> = crate::case::selector("PLANET")
        .unwrap_or_else(|| planets::NAMES.join(","))
        .split(',')
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    for n in &names {
        if planets::case(n).is_none() {
            return Err(format!(
                "No planet case {n}; there are {}",
                planets::NAMES.join(", ")
            ));
        }
    }
    let every = cases::runs();
    let rates: Vec<String> = every.iter().map(|r| r.per_minute.to_string()).collect();
    let items = filter("ITEM", &distinct(every.iter().map(|r| r.item)))?;
    let rate = filter("RATE", &distinct(rates.iter().map(String::as_str)))?;
    let runs: Vec<Run> = every
        .into_iter()
        .filter(|r| {
            names.iter().any(|n| n == r.planet)
                && items.picks(r.item)
                && rate.picks(&r.per_minute.to_string())
        })
        .collect();
    with_session(SUITE, async |session: &Session| {
        all(session, &runs, &limits).await
    })
    .await
}

async fn all(session: &Session, runs: &[Run], limits: &Limits) -> R<()> {
    let mut rows: Vec<Row> = vec![];
    let mut broken = 0;
    let mut errors: Vec<String> = vec![];
    let mut state = State {
        wood_peat: 0.0,
        wood_last_peat: -1.0,
        first_pack: None,
        belt_hand: 0.0,
        farm_seen: String::new(),
    };
    for run in runs {
        println!("\n=== {}: {} ===", run.planet, run.item);
        let started = Instant::now();
        // (Each run counts its own.)
        state.wood_peat = 0.0;
        state.wood_last_peat = -1.0;
        state.first_pack = None;
        state.belt_hand = 0.0;
        let before = rows.len();
        let result = match planets::options(run.planet, PORT) {
            Ok(options) => {
                session
                    .server(options, async |server: &Server| {
                        run_case(server, run, limits, started, &mut state, &mut rows).await
                    })
                    .await
            }
            Err(e) => Err(e),
        };
        if let Err(error) = result {
            errors.push(error.clone());
            if rows.len() == before {
                broken += 1;
                eprintln!("{}: harness broke: {error}", run.planet);
                rows.push(Row {
                    case: run.planet.into(),
                    goal: run.item.into(),
                    created: "-".into(),
                    last: "HARNESS".into(),
                    produced: "-".into(),
                    stuck: cut(&format!("Error: {error}"), 120),
                    result: "FAIL",
                });
            } else if !error.starts_with(VERDICT) {
                broken += 1;
                eprintln!("{}: harness broke: {error}", run.planet);
            }
        }
    }

    println!(
        "\n| case | goal | created | final | produced (chests+held+machines) | stuck | result |"
    );
    println!("|---|---|---|---|---|---|---|");
    for r in &rows {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} |",
            r.case,
            r.goal,
            r.created,
            r.last,
            r.produced,
            r.stuck.replace('|', "/"),
            r.result
        );
    }
    let failed = rows.iter().filter(|r| r.result != "ok").count();
    let summary = if failed > 0 {
        format!("{failed} of {} planet goal runs failed.", rows.len())
    } else {
        format!("All {} planet goal runs passed.", rows.len())
    };
    println!("{summary}");
    if failed > 0 || broken > 0 {
        return Err(summary + crate::timing::all_limits(&errors));
    }
    Ok(())
}

const ASK: [&str; 10] = [
    "iron-plate",
    "stone-brick",
    "stone",
    "iron-ore",
    "stone-furnace",
    "burner-mining-drill",
    "burner-inserter",
    "wooden-chest",
    "coal",
    "wood",
];
const ROCKS: [&str; 3] = ["iron-rock-tree", "copper-rock-tree", "wood-rock-tree"];
const CODES: &str = "NO_FUEL|NEEDS_IMPORT|UNKNOWN_CAPABILITY|NO_SOURCE|CYCLE|NO_VALID_SURFACE|RECIPE_LOCKED|NEEDS_SPACE_TRAVEL|EXECUTOR_ERROR";
const FLUID: &str = r"(?i)\b(fluids?|pump|pipes?|water|steam|oil|sludge|muck|lava|acid)\b";

fn unique(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for x in all {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

fn codes(text: &str) -> R<Vec<String>> {
    let re = Regex::new(CODES).map_err(|e| e.to_string())?;
    Ok(unique(re.find_iter(text).map(|m| m.as_str().to_string())))
}

/// The rock plants' `tick_grown` by position, and the tick they were read at.
async fn read_rocks(world: &World<'_>, code: &str) -> R<(f64, Vec<(String, f64)>)> {
    let out = world.lua(code).await?;
    if !is_match(r"^\d+( |$)", &out) {
        return Err(format!("Reading the rock plants failed: {out}"));
    }
    let mut parts = out.split(' ').filter(|p| !p.is_empty());
    let tick = number(parts.next().unwrap_or(""));
    let plants = parts
        .map(|x| {
            let (at, grown) = x.split_once('=').unwrap_or((x, ""));
            (at.to_string(), number(grown))
        })
        .collect();
    Ok((tick, plants))
}

async fn run_case(
    server: &Server,
    run: &Run,
    limits: &Limits,
    started: Instant,
    state: &mut State,
    rows: &mut Vec<Row>,
) -> R<()> {
    let world = start_planet(server, run.planet, None).await?;
    let game = &world.game;
    let surface = json!(world.surface).to_string();

    // The profile first: what the world op says is here and makeable.
    let prof = game.world(json!({})).await?;
    println!("  brief: {}", s(&prof["brief"]));
    println!("  status: {}", s(&prof["status"]));
    let fuels = prof["world"]["dynamic"]["fuels"]
        .as_array()
        .map(|l| l.iter().map(|f| s(&f["name"])).collect::<Vec<_>>())
        .unwrap_or_default()
        .join(", ");
    let mats = &prof["world"]["dynamic"]["makeable"]["materials"];
    println!(
        "  fuels: {}; materials: {}",
        if fuels.is_empty() { "none" } else { &fuels },
        if mats.is_null() {
            "[]".into()
        } else {
            wire::stringify(mats)
        }
    );
    let mk = lua_json(
        &world,
        &(modlua(r#"M.R = mod('reach')"#)
            + &format!(
                "local f, s = game.forces.player, game.surfaces[{surface}] local c = f.get_spawn_position(s) local ctx = M.R.context(f, s, c, {{fluids = true}}) \
                 local o = {{}} for _, i in ipairs(helpers.json_to_table('{}')) do o[i] = M.R.makeable(ctx, i) end \
                 o.furnace_fuel = M.R.fuel_for(prototypes.entity[\"stone-furnace\"], s, f) or \"none\" rcon.print(helpers.table_to_json(o))",
                json!(ASK)
            )),
    )
    .await?;
    println!(
        "  makeable: {}",
        mk.as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| format!("{k}={}", s(v)))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let item = match run.item {
        "auto" if mk["iron-plate"] == json!(true) => "iron-plate",
        "auto" => "stone-brick",
        other => other,
    };
    // (A keep-busy run has no goal: its item only labels the run.)
    let inv = modlua("")
        + r#"local e = storage.engineers[0].entity local o = {} for _, it in pairs(e.get_main_inventory().get_contents()) do o[#o + 1] = it.name .. "=" .. it.count end rcon.print(table.concat(o, " "))"#;
    println!("  start inventory: {}", world.lua(&inv).await?);

    if let Some(setup) = &run.setup {
        let out = world.lua(&(setup.code)(&surface)).await?;
        (setup.check)(&out)?;
        println!("  setup: {out}");
    }
    // The goal, at creation and in full (a keep-busy run has none: keep-busy turned on instead).
    let g = if run.keep_busy {
        game.test_keep_busy(true).await?;
        json!({"status": "ACTIVE", "reason": "keep-busy"})
    } else {
        // (A rate of 0 leaves it out: the goal's default.)
        let mut args = json!({"item": item});
        if run.per_minute > 0 {
            args["per_minute"] = json!(run.per_minute);
        }
        if let Some(recipe) = run.recipe {
            args["recipe"] = json!(recipe);
        }
        let added = game.tool("goal", args).await?;
        if added.ok {
            added.result
        } else {
            json!({"status": "ERROR", "reason": added.error})
        }
    };
    println!(
        "  goal {item} {}/min: {}",
        run.per_minute,
        wire::stringify(&g)
    );
    let id = g["id"].clone();
    let has_id = truthy(&id);
    let mut full = Value::Null;
    if has_id {
        full = game
            .tool("goal", json!({"action": "status", "id": id}))
            .await?
            .result;
        println!(
            "  fed: {} | why_by_hand: {}",
            or(&full["fed"], "-"),
            or(&full["why_by_hand"], "-")
        );
        for t in full["tasks"].as_array().into_iter().flatten() {
            println!("    task: {}", s(t));
        }
        if truthy(&full["plan"]) {
            println!("    plan: {}", cut(&wire::stringify(&full["plan"]), 1500));
        }
    }
    let created_codes = codes(&wire::stringify(&g))?;
    let created = if created_codes.is_empty() {
        s(&g["status"])
    } else {
        format!("{} ({})", s(&g["status"]), created_codes.join(","))
    };

    // Run it.
    let tick0 = number(&world.lua("rcon.print(game.tick)").await?);
    world.lua(&format!("game.speed={}", limits.speed)).await?;
    // In chests: only the goal block's output chests (a column's outputs, a line's units), not any chest.
    let goal_id = if id.is_null() {
        "\"\"".to_string()
    } else {
        wire::stringify(&id)
    };
    let produced = modlua("")
        + &format!(
            "local s = game.surfaces[{surface}] local n, m, f = 0, 0, 0 local goal \
             for _, x in pairs((storage.goals and storage.goals[0] or {{list = {{}}}}).list) do if x.id == {goal_id} then goal = x end end \
             local b = goal and goal.block local at = {{}} for _, o in ipairs(b and b.outputs or {{}}) do if o.chest then at[#at + 1] = o.chest end end \
             for _, u in ipairs(b and b.direct and b.direct.units or {{}}) do at[#at + 1] = u.chest end \
             if goal and goal.farm and goal.farm.site then at[#at + 1] = goal.farm.site.chest end \
             for _, p in ipairs(at) do local c = s.find_entities_filtered{{type = \"container\", force = \"player\", position = p, radius = 0.5}}[1] if c then n = n + c.get_item_count(\"{item}\") end end \
             for _, c in pairs(s.find_entities_filtered{{type = {{\"furnace\", \"assembling-machine\"}}, force = \"player\"}}) do local o = c.get_inventory(defines.inventory.crafter_output) if o then f = f + o.get_item_count(\"{item}\") end end \
             local e = storage.engineers[0].entity m = e and e.valid and e.get_item_count(\"{item}\") or 0 rcon.print(n .. \" \" .. m .. \" \" .. f)"
        );
    let sample = modlua("")
        + r#"local rec = storage.engineers[0] local a = rec.auto or {} rcon.print(helpers.table_to_json({job = rec.job and rec.job.describe or "-", status = a.status or "-"}))"#;
    let (mut after_id, mut build_after) = (0i64, 0i64);
    let (mut last_new, mut tick);
    last_new = tick0;
    let (mut last, mut last_fail) = (String::new(), "-".to_string());
    // The build log, with and without the game minute.
    let (mut log, mut texts): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let (mut jobs, mut fails, mut statuses, mut events) = (
        Counts::default(),
        Counts::default(),
        Counts::default(),
        Counts::default(),
    );
    let mut status = s(&g["status"]);
    let mut reason = or(&g["reason"], "");
    let mut made = "0 0 0".to_string();
    // Rock plants (Obsidiax): each one's tick_grown, by position, for the whole run. One gone while the game tick is still before
    // its own tick_grown was destroyed growing (mined for nothing). (Only names this game has: elsewhere nothing is searched.)
    let rocks_lua = format!(
        "local s = game.surfaces[{surface}] local o, names = {{}}, {{}} for _, n in ipairs(helpers.json_to_table('{}')) do if prototypes.entity[n] then names[#names + 1] = n end end \
         for _, p in pairs(#names > 0 and s.find_entities_filtered{{name = names}} or {{}}) do \
         if p.type == \"plant\" then o[#o + 1] = p.position.x .. \",\" .. p.position.y .. \"=\" .. p.tick_grown end end rcon.print(game.tick .. \" \" .. table.concat(o, \" \"))",
        json!(ROCKS)
    );
    let mut rocks = read_rocks(&world, &rocks_lua).await?;
    if !rocks.1.is_empty() {
        let first = rocks.1.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        println!(
            "  rock plants: {}, the first grown at tick {first} (now {})",
            rocks.1.len(),
            rocks.0
        );
    }
    let mut plants_lost = 0;
    let mut probe = Value::Null;
    macro_rules! got {
        () => {
            Got {
                status: &status,
                reason: &reason,
                chests: number(made.split(' ').next().unwrap_or("")),
                created: &g,
                plants_lost,
                probe: &probe,
                wood_peat: state.wood_peat,
                first_pack: state.first_pack,
            }
        };
    }
    let counted = Regex::new(r"^\d+ \d+ \d+$").map_err(|e| e.to_string())?;
    loop {
        let p = game.poll_full(after_id, false, false, build_after).await?;
        for it in p["items"].as_array().into_iter().flatten() {
            after_id = after_id.max(it["id"].as_i64().unwrap_or(0));
            events.bump(s(&it["kind"]));
            if it["kind"] == "job_failed" {
                let why = &it["data"]["reason"];
                let why = if why.is_null() {
                    wire::stringify(&it["data"])
                } else {
                    s(why)
                };
                fails.bump(cut(&why, 200));
            }
        }
        tick = number(&world.lua("rcon.print(game.tick)").await?);
        for l in p["build_log"].as_array().into_iter().flatten() {
            build_after = build_after.max(l["n"].as_i64().unwrap_or(0));
            let text = s(&l["text"]);
            // (A request told again, even back to back, is kept: a check counts them.)
            if text == last && !text.starts_with("I need something") {
                continue;
            }
            last = text.clone();
            last_new = tick;
            let at = format!("{:.1}", (tick - tick0) / 3600.0);
            log.push(format!("[{at}m] {text}"));
            println!("  build [{at}m]: {text}");
            texts.push(text);
        }
        let sm = lua_json(&world, &sample).await?;
        let (job, auto) = (s(&sm["job"]), s(&sm["status"]));
        jobs.bump(job.clone());
        // (rec.auto.status is the last failed auto job: counted each time it changes.)
        if auto.contains("failed") && auto != last_fail {
            fails.bump(cut(&auto, 200));
        }
        if auto != "-" && auto != last_fail {
            statuses.bump(cut(&auto, 160));
        }
        last_fail = auto;
        if has_id {
            let mut st = game
                .tool("goal", json!({"action": "status", "id": id}))
                .await?
                .result;
            if st.is_null() {
                st = json!({});
            }
            let (now, why) = (s(&st["status"]), or(&st["reason"], ""));
            if now != status || why != reason {
                println!(
                    "  goal [{:.1}m]: {now} {why} | next {}",
                    (tick - tick0) / 3600.0,
                    or(&st["next"], "-")
                );
                last_new = tick;
            }
            status = now;
            reason = why;
            full = st;
        }
        if !run.keep_busy {
            made = world.lua(&produced).await?;
        }
        if !counted.is_match(&made) {
            return Err(format!("Counting {item} failed: {made}"));
        }
        if !rocks.1.is_empty() {
            let now = read_rocks(&world, &rocks_lua).await?;
            let there: std::collections::HashSet<&str> =
                now.1.iter().map(|p| p.0.as_str()).collect();
            plants_lost += rocks
                .1
                .iter()
                .filter(|(at, grown)| !there.contains(at.as_str()) && now.0 < *grown)
                .count();
            rocks = now;
        }
        let game_min = (tick - tick0) / 3600.0;
        if let Some(code) = &run.probe {
            probe = lua_json(&world, &(modlua("") + code)).await?;
        }
        if let (true, Some(watch)) = (truthy(&probe), run.watch) {
            watch(state, &mut probe, game_min);
        }
        let verdict = (run.expect)(&got!());
        if verdict.is_none() && (status != "ACTIVE" || game_min >= 1.0) {
            break;
        }
        if status == "COMPLETE" && !run.keep_going {
            break;
        }
        if !has_id && !run.keep_busy {
            break;
        }
        if game_min >= run.minutes.unwrap_or(limits.minutes) {
            break;
        }
        if (tick - last_new) / 3600.0 >= limits.idle && job == "-" && status != "ACTIVE" {
            break;
        }
        if started.elapsed().as_secs_f64() > limits.wall {
            println!("  (wall-clock limit)");
            break;
        }
        sleep_ms(1500).await;
    }
    // (Still at SPEED: the checks may wait on the goal's maintenance.)
    let mut after_failed = None;
    if let Some(check) = &run.after
        && (run.expect)(&got!()).is_none()
    {
        match after::check(check, &world, &g, &full, &texts, state).await {
            Ok(seen) => println!("  after: {seen}"),
            Err(e) => after_failed = Some(e),
        }
    }
    world.lua("game.speed=1").await?;
    let game_min = format!("{:.1}", (tick - tick0) / 3600.0);
    let mut parts = made.split(' ');
    let in_chests = parts.next().unwrap_or("");
    let held = parts.next().unwrap_or("");
    let in_machines = parts.next().unwrap_or("");
    println!("  after {game_min} game min: goal {status} {reason}");
    if !run.keep_busy {
        println!("  {item}: {in_chests} in chests, {held} held, {in_machines} in machine outputs");
    }
    println!("  inventory: {}", world.lua(&inv).await?);
    let built = world
        .lua(&format!(
            "local o = {{}} for _, e in pairs(game.surfaces[{surface}].find_entities_filtered{{force = \"player\"}}) do if e.type ~= \"character\" then o[e.name] = (o[e.name] or 0) + 1 end end \
             local l = {{}} for k, v in pairs(o) do l[#l + 1] = k .. \"=\" .. v end table.sort(l) rcon.print(table.concat(l, \" \"))"
        ))
        .await?;
    println!(
        "  built: {}",
        if built.is_empty() { "nothing" } else { &built }
    );
    let machines = world
        .lua(&format!(
            "local st = {{}} for k, v in pairs(defines.entity_status) do st[v] = k end local o = {{}} \
             for _, m in pairs(game.surfaces[{surface}].find_entities_filtered{{type = {{\"mining-drill\", \"furnace\", \"assembling-machine\", \"inserter\", \"boiler\"}}, force = \"player\"}}) do \
             local c = {{}} for i = 1, 8 do local inv = m.get_inventory(i) if inv then for _, it in pairs(inv.get_contents()) do c[#c + 1] = it.name .. \"=\" .. it.count end end end \
             o[#o + 1] = m.name .. \"@\" .. m.position.x .. \",\" .. m.position.y .. \" \" .. tostring(m.status and st[m.status]) .. \" [\" .. table.concat(c, \" \") .. \"]\" end rcon.print(table.concat(o, \" | \"))"
        ))
        .await?;
    if !machines.is_empty() {
        println!("  machines: {}", cut(&machines, 2500));
    }
    println!("  jobs seen (samples): {}", jobs.listed(12));
    if !fails.0.is_empty() {
        println!("  failures: {}", fails.listed(8));
    }
    if !statuses.0.is_empty() {
        println!("  autopilot statuses: {}", statuses.listed(12));
    }
    if !events.0.is_empty() {
        let all: Vec<String> = events.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        println!("  events: {}", all.join(" "));
    }
    let failures = || fails.0.iter().map(|(k, _)| k.clone());
    let all: Vec<String> = std::iter::once(reason.clone())
        .chain(log.iter().cloned())
        .chain(failures())
        .collect();
    let seen_codes = codes(&all.join(" \n "))?;
    let fluid_re = Regex::new(FLUID).map_err(|e| e.to_string())?;
    let fluid = unique(
        std::iter::once(reason.clone())
            .chain(failures())
            .chain(log.iter().cloned())
            .filter(|t| fluid_re.is_match(t)),
    );
    let stuck = if status == "COMPLETE" {
        "-".to_string()
    } else {
        let mut why = vec![seen_codes.join(",")];
        if let Some(f) = fluid.first() {
            why.push(format!("fluid: {}", cut(f, 80)));
        }
        if let Some((k, n)) = fails.top(1).first().filter(|(_, n)| *n > 1) {
            why.push(format!("{n}x {}", cut(k, 80)));
        }
        why.push(if reason.is_empty() {
            format!(
                "last: {}",
                cut(log.last().map_or("nothing logged", String::as_str), 100)
            )
        } else {
            cut(&reason, 100)
        });
        why.retain(|w| !w.is_empty());
        why.join("; ")
    };
    let mut verdict = (run.expect)(&got!()).or(after_failed);
    if verdict.is_none() {
        // (The XTASK_BREAK hook of the run's own expectation.)
        verdict = ensure("planet-goals/verdict", true, &run.why).err();
    }
    if truthy(&probe) {
        println!("  probe: {}", wire::stringify(&probe));
    }
    match &verdict {
        Some(v) => println!("  FAILED ({}): {v}", run.why),
        None => println!("  passed: {}", run.why),
    }
    rows.push(Row {
        case: run.planet.into(),
        goal: format!("{item} {}/min", run.per_minute),
        created,
        last: format!("{status} @{game_min}m"),
        produced: format!("{in_chests}+{held}h+{in_machines}m"),
        stuck,
        result: if verdict.is_some() { "FAIL" } else { "ok" },
    });
    match verdict {
        Some(v) => Err(format!("{VERDICT}{v}")),
        None => Ok(()),
    }
}

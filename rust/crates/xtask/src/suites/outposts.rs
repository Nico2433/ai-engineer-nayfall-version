//! Mining outposts (former scripts/test-outposts.ts, docs/plans/outposts.md commits 2-4): the `mine_patch` tool on scripted patches, each
//! case on its own fresh server (`PLANET=nauvis,fulgora`, `CASE=a,b` picks). Per case: the fixture (iron within 230 of home
//! removed, a patch made by script), the tool call, the engineer running at `SPEED` until the goal completes or blocks, then checks
//! on what was built and what the chest received over a game minute. Also times the planner call by call (stepped, the longest
//! under 6 ms). Items for the parts are given to the engineer (crafting them is test:planet-goals' business).
use super::util::{list, num, tpl};
use crate::case::{ensure, number};
use crate::game::ToolResult;
use crate::harness::{Session, with_session};
use crate::planets::{self, World, start_planet};
use crate::server::{Server, StartOptions, exclusive_dir};
use crate::timing;
use crate::{R, check, check_eq, check_match};
use engineer_core::js::stringify;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// The cases in the TS order, with their planet.
const CASES: [(&str, &str); 17] = [
    ("diagonal", "nauvis"),
    ("half", "nauvis"),
    ("electric", "nauvis"),
    ("blockers", "nauvis"),
    ("claims", "nauvis"),
    ("replaced", "nauvis"),
    ("output", "nauvis"),
    ("leak", "nauvis"),
    ("far", "nauvis"),
    ("fallback", "nauvis"),
    ("budget", "nauvis"),
    ("turnqueue", "nauvis"),
    ("foreignchest", "nauvis"),
    ("conflict", "nauvis"),
    ("reserve", "nauvis"),
    ("owner", "nauvis"),
    ("scrap", "fulgora"),
];

const PORT: u16 = 34600;
/// The second server of `turnqueue`, which loads the first one's save.
const RELOAD_PORT: u16 = 34620;

/// `Number(Bun.env.X ?? default)`.
fn env_num(name: &str, default: f64) -> f64 {
    std::env::var(name).map_or(default, |v| number(&v))
}

fn speed() -> f64 {
    env_num("SPEED", 20.0)
}

pub async fn run() -> R<()> {
    let planets_env = std::env::var("PLANET")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "nauvis,fulgora".into());
    let planets_picked: Vec<String> = planets_env.split(',').map(|s| s.trim().into()).collect();
    let only: Option<Vec<String>> = std::env::var("CASE")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.split(',').map(|s| s.trim().into()).collect());
    with_session("outposts", async |session: &Session| {
        let mut rows: Vec<String> = vec![];
        let mut failed = 0;
        for (name, planet) in CASES {
            if !planets_picked.iter().any(|p| p == planet)
                || only.as_ref().is_some_and(|o| !o.iter().any(|c| c == name))
            {
                continue;
            }
            println!("\n=== {planet}: {name} ===");
            let started = Instant::now();
            let result = if name == "turnqueue" {
                Box::pin(turnqueue(session)).await
            } else {
                timing::retrying(async || Box::pin(one(session, name, planet)).await).await
            };
            match result {
                Ok(said) => {
                    println!("  passed: {said}");
                    rows.push(format!(
                        "| {name} | {planet} | ok | {} |",
                        said.replace('|', "/")
                    ));
                }
                Err(e) => {
                    failed += 1;
                    eprintln!("  FAILED: {e}");
                    rows.push(format!(
                        "| {name} | {planet} | FAIL | {} |",
                        cut(&e.replace('|', "/"), 200)
                    ));
                }
            }
            println!("  ({:.0} s)", started.elapsed().as_secs_f64());
        }
        println!("\n| case | planet | result | what |\n|---|---|---|---|");
        for r in &rows {
            println!("{r}");
        }
        if failed > 0 {
            return Err(format!("{failed} outpost case(s) failed"));
        }
        Ok(())
    })
    .await
}

/// One case on its own fresh world: what it says it saw.
async fn one(session: &Session, name: &str, planet: &str) -> R<String> {
    let mut said = String::new();
    session
        .server(planets::options(planet, PORT)?, async |server: &Server| {
            let world = start_planet(server, planet, None).await?;
            let w = &world;
            said = match name {
                "diagonal" => Box::pin(diagonal(w)).await,
                "half" => Box::pin(half(w)).await,
                "electric" => Box::pin(electric(w)).await,
                "blockers" => Box::pin(blockers(w)).await,
                "claims" => Box::pin(claims(w)).await,
                "replaced" => Box::pin(replaced(w)).await,
                "output" => Box::pin(output(w)).await,
                "leak" => Box::pin(leak(w)).await,
                "far" => Box::pin(far(w)).await,
                "fallback" => Box::pin(fallback(w)).await,
                "budget" => Box::pin(budget(w)).await,
                "foreignchest" => Box::pin(foreignchest(w)).await,
                "conflict" => Box::pin(conflict(w)).await,
                "reserve" => Box::pin(reserve(w)).await,
                "owner" => Box::pin(owner(w)).await,
                "scrap" => Box::pin(scrap(w)).await,
                other => Err(format!("no outposts case {other}")),
            }?;
            Ok(())
        })
        .await?;
    Ok(said)
}

// Helpers.

fn lua_mod(mods: &str) -> String {
    format!(
        "__ai-engineer-nayfall__ local M = {{}} for k, v in pairs(package.loaded) do {mods} end "
    )
}

/// `MOD("") + code`.
async fn in_mod(w: &World<'_>, code: &str) -> R<String> {
    w.lua(&format!("{}{code}", lua_mod(""))).await
}

/// Lua: the goal `id` (storage.goals[0]) as `goal`, its outpost as `O`, the surface as `s`; then `code`, with `@name@` filled.
async fn in_goal(
    w: &World<'_>,
    id: &str,
    code: &str,
    vars: &[(&str, &dyn std::fmt::Display)],
) -> R<String> {
    let head = tpl(
        r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end local O = goal.outpost "#,
        &[("id", &id)],
    );
    w.lua(&format!("{}{head}{}", lua_mod(""), tpl(code, vars)))
        .await
}

fn json_of(text: &str) -> R<Value> {
    serde_json::from_str(text).map_err(|e| format!("not JSON ({e}): {}", cut(text, 300)))
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A value the way a JavaScript template literal shows it.
fn show(v: &Value) -> String {
    match v {
        Value::Null => "undefined".into(),
        Value::String(s) => s.clone(),
        other => stringify(other),
    }
}

/// `v ?? default`.
fn or(v: &Value, default: &str) -> String {
    if v.is_null() { default.into() } else { show(v) }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

fn matches(text: &str, re: &str) -> bool {
    Regex::new(re).is_ok_and(|r| r.is_match(text))
}

fn nums(text: &str) -> Vec<f64> {
    text.split(' ').map(number).collect()
}

/// Iron within 230 of home removed, then `body` (Lua with `put(x, y)` making an iron tile of 20,000 on free land, `s`, `o` = home).
async fn fixture(w: &World<'_>, what: &str, body: &str) -> R<String> {
    let out = in_mod(
        w,
        &tpl(
            concat!(
                r#"local s = game.surfaces[storage.engineers[0].entity.surface.name] local o = storage.engineers[0].entity.position "#,
                r#"for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = o, radius = 230}) do r.destroy() end local n = 0 "#,
                r#"local function put(x, y, a) x, y = math.floor(x), math.floor(y) if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 "#,
                r#"and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = a or 20000} n = n + 1 end end "#,
                r#"@body@ storage.sources_seen = nil rcon.print("@what@: " .. n .. " tiles made")"#,
            ),
            &[("body", &body), ("what", &what)],
        ),
    )
    .await?;
    let made = Regex::new(r": (\d+) tiles made")
        .map_err(|e| e.to_string())?
        .captures(&out)
        .map_or(0.0, |c| number(&c[1]));
    if made <= 0.0 {
        return Err(format!("The {what} fixture couldn't be set up: {out}"));
    }
    Ok(out)
}

/// Gives the engineer parts (so the run isn't about crafting them).
async fn give(w: &World<'_>, items: Value) -> R<()> {
    in_mod(
        w,
        &tpl(
            r#"local e = storage.engineers[0].entity for k, v in pairs(helpers.json_to_table('@items@')) do e.insert{name = k, count = v} end rcon.print(1)"#,
            &[("items", &stringify(&items))],
        ),
    )
    .await?;
    Ok(())
}

/// A powered network by script: an energy interface with a pole at distance `d` east of home.
async fn powered(w: &World<'_>, dx: f64, dy: f64) -> R<String> {
    in_mod(
        w,
        &tpl(
            concat!(
                r#"local e = storage.engineers[0].entity local s = e.surface local at = {e.position.x + @dx@, e.position.y + @dy@} "#,
                r#"local q = s.find_non_colliding_position("electric-energy-interface", at, 30, 1, true) "#,
                r#"local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 "#,
                r#"local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} "#,
                r#"rcon.print("energy interface at " .. serpent.line(q) .. ", pole at " .. serpent.line(pq))"#,
            ),
            &[("dx", &dx), ("dy", &dy)],
        ),
    )
    .await
}

async fn tool(w: &World<'_>, args: Value) -> R<ToolResult> {
    w.game.tool("mine_patch", args).await
}

/// `tool` that must be accepted: the goal's id.
async fn mine(case: &str, w: &World<'_>, args: Value) -> R<(String, Value)> {
    let r = tool(w, args).await?;
    check!(case, r.ok, "mine_patch: {}", r.error);
    Ok((show(&r.result["id"]), r.result))
}

async fn goal_action(w: &World<'_>, action: &str, id: &str) -> R<ToolResult> {
    w.game
        .tool("goal", json!({"action": action, "id": id}))
        .await
}

/// The planner's calls timed one by one on a copy of the goal (no search state shared with the real one).
async fn time_planner(case: &str, w: &World<'_>, id: &str) -> R<()> {
    // (A copy of the goal in storage, stepped in batches of calls: an rcon answer holds about 4 KB.)
    in_mod(
        w,
        &tpl(
            concat!(
                r#"local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end local O = goal.outpost local c = {} "#,
                r#"for _, k in ipairs({"resource", "product", "at", "rate_s", "drills_asked", "whole", "home", "seed_from", "seed"}) do c[k] = O[k] end storage.test_copy = {outpost = c, tasks = {{}}, trace = {}} storage.test_calls = 0 rcon.print(1)"#,
            ),
            &[("id", &id)],
        ),
    )
    .await?;
    let call =
        Regex::new(r"call (\d+) (\S+): .*?Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let end = Regex::new(r"END .*").map_err(|e| e.to_string())?;
    let mut times: Vec<f64> = vec![];
    let mut slow: Vec<String> = vec![];
    let mut result = String::new();
    let mut batch = 0;
    while batch < 20 && result.is_empty() {
        let out = w
            .lua(&format!(
                "{}{}",
                lua_mod(r#"if k:find("scripts.outpost") then M.O = v elseif k:find("scripts.cells") then M.C = v end"#),
                concat!(
                    r#"local rec = storage.engineers[0] local copy = storage.test_copy local done, code, why, n = false, nil, nil, 0 "#,
                    r#"while not done and not code and n < 40 and storage.test_calls < 600 do n = n + 1 storage.test_calls = storage.test_calls + 1 local Oc = copy.outpost local st = Oc.search and (Oc.search.stage .. tostring(Oc.search.phase or "")) or (Oc.mode and "mode" or (Oc.pre and (Oc.pre.mode and (Oc.kit_belt and "kit-final" or Oc.kit_tmp and "kit-belt" or Oc.kit_ins and "kit-tmp" or Oc.kit_names and "kit-ins" or Oc.kit_b and "kit-ins0" or "kit-cell") or "drill") or (Oc.seed and "pick" or "seed"))) "#,
                    r#"local p = helpers.create_profiler() done, code, why = M.O.step(rec, copy, {}, M.C) p.stop() rcon.print({"", "call ", storage.test_calls, " ", st, ": ", p}) end "#,
                    r#"if done or code or storage.test_calls >= 600 then rcon.print("END done " .. tostring(done) .. " code " .. tostring(code) .. " calls " .. storage.test_calls .. " " .. tostring(why)) end"#,
                )
            ))
            .await?;
        for m in call.captures_iter(&out) {
            let ms = number(&m[3]);
            times.push(ms);
            if ms > 2.5 {
                slow.push(format!("{}#{} {}", &m[2], &m[1], &m[3]));
            }
        }
        result = end
            .find(&out)
            .map(|m| m.as_str().to_string())
            .unwrap_or_default();
        batch += 1;
    }
    if !slow.is_empty() {
        println!("  slow calls: {}", slow.join(", "));
    }
    check_match!(
        case,
        result,
        "^END done true",
        "the planner copy reached a layout: {result}"
    );
    check!(case, !times.is_empty(), "the planner's calls were timed");
    let key = format!("{case} planner {id}");
    let mut sorted = timing::best(&key, &times);
    sorted.sort_by(f64::total_cmp);
    let most = sorted[sorted.len() - 1];
    println!(
        "  planner: {} calls, the longest {most:.1} ms, p95 {:.1} ms, all {:.1} ms; {result}",
        times.len(),
        sorted[(sorted.len() as f64 * 0.95) as usize],
        times.iter().sum::<f64>()
    );
    // (Each call is one slice of the tick's shared budget, as fluid_line's: the second longest under 3 ms and the longest under 6, a
    // single sample over 3 ms in some hundreds being the host's jitter.)
    let second = if sorted.len() > 1 {
        sorted[sorted.len() - 2]
    } else {
        most
    };
    timing::check(
        case,
        &key,
        second <= 3.0 && most <= 6.0,
        format!(
            "no call of the planner takes long: the longest {most:.1} ms, the second {second:.1} (limits 6 and 3)"
        ),
    )?;
    Ok(())
}

async fn status(w: &World<'_>, id: &str) -> R<Value> {
    let r = goal_action(w, "status", id).await?.result;
    Ok(if r.is_null() { json!({}) } else { r })
}

async fn tick(w: &World<'_>) -> R<f64> {
    Ok(number(&w.lua("rcon.print(game.tick)").await?))
}

/// Runs the engineer until `stop` (or the time is up); returns the goal's last description.
async fn until_stop(w: &World<'_>, id: &str, stop: impl Fn(&Value) -> bool) -> R<Value> {
    let t0 = tick(w).await?;
    w.lua(&format!("game.speed={}", speed())).await?;
    let run = Box::pin(until_loop(w, id, t0, stop)).await;
    let reset = w.lua("game.speed=1").await;
    let last = run?;
    reset?;
    Ok(last)
}

async fn until_loop(w: &World<'_>, id: &str, t0: f64, stop: impl Fn(&Value) -> bool) -> R<Value> {
    let (minutes, wall) = (env_num("MINUTES", 30.0), env_num("WALL", 900.0));
    let per_minute = Regex::new(r"/min\b|per minute").map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut seen = String::new();
    let (mut build_after, mut after) = (0i64, 0i64);
    loop {
        let p = w.game.poll_full(after, false, false, build_after).await?;
        for it in list(&p["items"]) {
            after = after.max(it["id"].as_i64().unwrap_or(0));
            // (What the owner and the model are told says rates per second: no event, news or chat line per minute.)
            let said = stringify(&it);
            ensure(
                "outposts/per-second",
                !per_minute.is_match(&said),
                format!("an event says a rate per minute: {}", cut(&said, 300)),
            )?;
        }
        for l in list(&p["build_log"]) {
            build_after = build_after.max(l["n"].as_i64().unwrap_or(0));
            println!("  build: {}", show(&l["text"]));
        }
        let last = status(w, id).await?;
        let line = format!(
            "{} {} | next {}",
            show(&last["status"]),
            or(&last["reason"], ""),
            or(&last["next"], "-")
        );
        if line != seen {
            seen = line.clone();
            println!(
                "  goal [{:.1}m]: {}",
                (tick(w).await? - t0) / 3600.0,
                cut(&line, 400)
            );
        }
        if stop(&last) {
            return Ok(last);
        }
        if (tick(w).await? - t0) / 3600.0 > minutes {
            return Err(format!(
                "the goal didn't finish in {minutes} game minutes: {line}"
            ));
        }
        if started.elapsed().as_secs_f64() > wall {
            return Err(format!("wall-clock limit: {line}"));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
}

/// `until_stop` for the usual end: the goal leaves ACTIVE.
async fn until(w: &World<'_>, id: &str) -> R<Value> {
    until_stop(w, id, |g| g["status"] != "ACTIVE").await
}

/// What the outpost is: parts counted, the drills' state, the chest's and the fuel chests' contents.
async fn state(w: &World<'_>, id: &str) -> R<Value> {
    json_of(
        &in_goal(
            w,
            id,
            concat!(
                r#"local o = {mode = O.mode, n = O.n, rows = O.rows, fuel = O.fuel, outlet = O.outlet_n, field_poles = O.field_poles or 0, line_poles = O.line_poles or 0, "#,
                r#"expect = O.expect_s, measured = O.measured or 0, patch = O.patch_tiles or 0, drills = 0, onto = 0, powered = 0, fed = 0, working = 0, tick = game.tick} "#,
                r#"for _, p in ipairs(O.drills or {}) do local d = s.find_entities_filtered{name = O.drill.entity, position = p, radius = 0.5}[1] "#,
                r#"if d then o.drills = o.drills + 1 if s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then o.onto = o.onto + 1 end "#,
                r#"if d.is_connected_to_electric_network() then o.powered = o.powered + 1 end if d.status == defines.entity_status.working then o.working = o.working + 1 end "#,
                r#"local f = d.get_fuel_inventory() if f and not f.is_empty() then o.fed = o.fed + 1 end end end "#,
                r#"local function contents(p) local c = s.find_entities_filtered{type = "container", position = p, radius = 0.5}[1] local t = {} if c then for _, it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[it.name] = it.count end end return t end "#,
                r#"o.chest = O.chest and contents(O.chest) or {} o.fuel_chests = {} for _, p in ipairs(O.fuel_chests or {}) do o.fuel_chests[#o.fuel_chests + 1] = contents(p) end "#,
                r#"o.poles = s.count_entities_filtered{name = "small-electric-pole", force = "player"} o.status = goal.status o.reason = goal.reason o.ore = {} "#,
                r#"rcon.print(helpers.table_to_json(o))"#,
            ),
            &[],
        )
        .await?,
    )
}

/// Runs the game (at speed) until `check` answers; polls the mod too, as a running game does.
async fn wait_for<T>(
    w: &World<'_>,
    what: &str,
    seconds: f64,
    mut check: impl AsyncFnMut() -> R<Option<T>>,
) -> R<T> {
    w.lua(&format!("game.speed={}", speed())).await?;
    let run = w
        .server
        .until_every(what, seconds, Duration::from_millis(400), async || {
            let _ = w.game.poll(0).await;
            check().await
        })
        .await;
    let reset = w.lua("game.speed=1").await;
    let got = run?;
    reset?;
    Ok(got)
}

/// Every part (item, position) of goal `id`, and its outpost's boxes and unit numbers.
async fn places_of(w: &World<'_>, id: &str) -> R<Value> {
    json_of(
        &in_goal(
            w,
            id,
            concat!(
                r#"local o = {} for i, pl in ipairs(O.places or {}) do o[#o + 1] = {entity = prototypes.item[pl[1]].place_result.name, x = pl[2].position.x, y = pl[2].position.y, d = pl[2].direction or 0} end "#,
                r#"rcon.print(helpers.table_to_json({parts = o, boxes = O.boxes or {}, units = O.units or {}}))"#,
            ),
            &[],
        )
        .await?,
    )
}

async fn planned(w: &World<'_>, what: &str, id: &str) -> R<()> {
    w.server
        .until_every(what, 120.0, Duration::from_millis(100), async || {
            Ok((!list(&places_of(w, id).await?["parts"]).is_empty()).then_some(()))
        })
        .await
}

/// A part's spot as a key.
fn spot_key(p: &Value) -> String {
    format!("{},{}", show(&p["x"]), show(&p["y"]))
}

fn overlap(a: &Value, b: &Value) -> bool {
    let at = |v: &Value, corner: &str, axis: &str| num(&v[corner][axis]);
    at(a, "left_top", "x") < at(b, "right_bottom", "x")
        && at(b, "left_top", "x") < at(a, "right_bottom", "x")
        && at(a, "left_top", "y") < at(b, "right_bottom", "y")
        && at(b, "left_top", "y") < at(a, "right_bottom", "y")
}

fn boxes_apart(case: &str, a: &Value, b: &Value, what: &str) -> R<()> {
    for ba in list(&a["boxes"]) {
        for bb in list(&b["boxes"]) {
            ensure(case, !overlap(&ba, &bb), what)?;
        }
    }
    Ok(())
}

async fn home_at(w: &World<'_>, dx: f64, dy: f64) -> R<(f64, f64)> {
    let out = in_mod(
        w,
        &tpl(
            r#"local o = storage.engineers[0].entity.position rcon.print((o.x + @dx@) .. " " .. (o.y + @dy@))"#,
            &[("dx", &dx), ("dy", &dy)],
        ),
    )
    .await?;
    match nums(&out)[..] {
        [x, y] => Ok((x, y)),
        _ => Err(format!("not a position: {out}")),
    }
}

const BLOCK: &str = "for x = 0, 29 do for y = 0, 23 do put(o.x + 30 + x, o.y - 40 + y) end end";

fn kits2() -> Value {
    json!({"burner-mining-drill": 20, "transport-belt": 120, "burner-inserter": 40, "wooden-chest": 12, "coal": 400})
}

fn burner_kit() -> Value {
    json!({"burner-mining-drill": 10, "transport-belt": 80, "burner-inserter": 20, "wooden-chest": 6, "coal": 200})
}

/// The 30x24 block, the burner kits and the spot most cases point at.
async fn block_with_kits(w: &World<'_>) -> R<(f64, f64)> {
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    give(w, kits2()).await?;
    home_at(w, 44.0, -28.0).await
}

fn measured_enough(st: &Value) -> bool {
    num(&st["measured"]) >= 0.8 * num(&st["expect"])
}

// The cases.

/// A diagonal, one tile wide: no row of burner drills on one side of a belt has two drills on it, so two shifted rows (one each side
/// of the belt) share one outlet chest. A second patch of iron (unselected) stands 3 tiles off the diagonal's side; its ore must
/// stay as it was.
async fn diagonal(w: &World<'_>) -> R<String> {
    let c = "outposts/diagonal";
    let shape = "for t = 0, 17 do put(o.x + 40 + t, o.y + -30 + t) end for x = 0, 3 do for y = 0, 3 do put(o.x + 49 + x, o.y + -30 - 1 + y - 6) end end";
    println!(
        "  {}",
        fixture(w, "a diagonal with an unselected block beside it", shape).await?
    );
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 40.0, -30.0).await?;
    let sum_block = async || {
        in_mod(
            w,
            &tpl(
                concat!(
                    r#"local s = storage.engineers[0].entity.surface local t, n = 0, 0 "#,
                    r#"for _, r in pairs(s.find_entities_filtered{name = "iron-ore", area = {{@x0@, @y0@}, {@x1@, @y1@}}}) do t = t + r.amount n = n + 1 end rcon.print(n .. " " .. t)"#,
                ),
                &[
                    ("x0", &(x + 9.0)),
                    ("y0", &(y - 7.0)),
                    ("x1", &(x + 13.0)),
                    ("y1", &(y - 3.0)),
                ],
            ),
        )
        .await
    };
    let before = sum_block().await?;
    let (id, result) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    println!("  goal {id}: {}", cut(&stringify(&result), 300));
    check!(
        c,
        result["per_second"].as_f64() == Some(0.5),
        "shows items/s: {}",
        show(&result["per_second"])
    );
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let st = state(w, &id).await?;
    println!("  state: {}", stringify(&st));
    check_eq!(c, st["mode"], json!("burner"), "mode");
    check_eq!(c, num(&st["rows"]), 2.0, "two shifted rows");
    check_eq!(
        c,
        num(&st["drills"]),
        2.0,
        "two drills (0.5/s at 0.25/s each)"
    );
    check_eq!(c, num(&st["onto"]), 2.0, "every drill drops onto the belt");
    check_eq!(c, num(&st["fed"]), 2.0, "every burner drill has fuel");
    check_eq!(
        c,
        keys(&st["chest"]),
        vec!["iron-ore".to_string()],
        "only ore in the chest: {}",
        stringify(&st["chest"])
    );
    let fuel = list(&st["fuel_chests"]);
    check!(
        c,
        fuel.len() == 2 && fuel.iter().all(|f| keys(f).iter().all(|k| k == "coal")),
        "fuel chests hold only coal: {}",
        stringify(&st["fuel_chests"])
    );
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured over a game minute, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    check_match!(
        c,
        text(&g["reason"]),
        r"measured [\d.]+ iron-ore/s",
        "completion names the measure: {}",
        show(&g["reason"])
    );
    let after = sum_block().await?;
    check_eq!(
        c,
        after,
        before,
        "the unselected block untouched ({before} -> {after})"
    );
    let lane = in_goal(
        w,
        &id,
        concat!(
            r#"local n = 0 for _, i in pairs(s.find_entities_filtered{type = "inserter", force = "player"}) do local t = i.drop_target "#,
            r#"if t and t.type == "mining-drill" then n = n + 1 end end rcon.print(n)"#,
        ),
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&lane),
        2.0,
        "an inserter from the fuel lane into each drill"
    );
    Ok(format!(
        "two shifted rows into one chest: {:.2}/s measured (asked 0.5), the block beside it unchanged ({after})",
        num(&st["measured"])
    ))
}

async fn half(w: &World<'_>) -> R<String> {
    let c = "outposts/half";
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 44.0, -28.0).await?;
    let (full, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    time_planner(c, w, &full).await?;
    let gf = until(w, &full).await?;
    check!(
        c,
        gf["status"] == "COMPLETE",
        "full: {} {}",
        show(&gf["status"]),
        show(&gf["reason"])
    );
    let a = state(w, &full).await?;
    let (half, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let gh = until(w, &half).await?;
    check!(
        c,
        gh["status"] == "COMPLETE",
        "half: {} {}",
        show(&gh["status"]),
        show(&gh["reason"])
    );
    let b = state(w, &half).await?;
    println!(
        "  1/s: {} drills, {} rows, outlet {}, {:.2}/s; 0.5/s: {} drills, {} rows, {:.2}/s",
        show(&a["drills"]),
        show(&a["rows"]),
        show(&a["outlet"]),
        num(&a["measured"]),
        show(&b["drills"]),
        show(&b["rows"]),
        num(&b["measured"])
    );
    check_eq!(c, num(&a["drills"]), 4.0, "1/s is four burner drills");
    check_eq!(
        c,
        num(&b["drills"]),
        2.0,
        "half the rate is half the drills"
    );
    check!(
        c,
        measured_enough(&a) && measured_enough(&b),
        "both deliver what they mine"
    );
    // The whole patch asked: as many drills as one belt takes (the outlet's limit), planned only (checked, then cancelled).
    let (whole, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "whole": true, "x": x, "y": y}),
    )
    .await?;
    let g = until_stop(w, &whole, |g| {
        g["status"] != "ACTIVE" || text(&g["fed"]).starts_with("mined by its own")
    })
    .await?;
    let n = state(w, &whole).await?;
    println!(
        "  whole: {} drills planned ({})",
        show(&n["n"]),
        show(&g["status"])
    );
    check!(
        c,
        num(&n["n"]) >= 4.0,
        "whole asks for the most one belt and outlet take ({})",
        show(&n["n"])
    );
    // The patch is left free: drills only where asked (4 + 2 + the whole's), never more than planned in all.
    Ok(format!(
        "1/s: {} drills, 0.5/s: {} drills ({:.2}/s measured), whole plans {}",
        show(&a["drills"]),
        show(&b["drills"]),
        num(&b["measured"]),
        show(&n["n"])
    ))
}

async fn enable_fast_inserter(w: &World<'_>) -> R<()> {
    w.lua(r#"game.forces.player.recipes["fast-inserter"].enabled = true rcon.print(1)"#)
        .await?;
    Ok(())
}

async fn electric(w: &World<'_>) -> R<String> {
    let c = "outposts/electric";
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    // (Copper just outside the block's west and north edges: within an edge drill's 5x5 mining area, outside its 3x3 body.)
    in_mod(
        w,
        concat!(
            r#"local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local n = 0 for i = 0, 29 do "#,
            r#"s.create_entity{name = "copper-ore", position = {o.x + 29.5, o.y - 40 + i + 0.5}, amount = 20000} s.create_entity{name = "copper-ore", position = {o.x + 30 + i + 0.5, o.y - 40.5}, amount = 20000} end rcon.print(1)"#,
        ),
    )
    .await?;
    println!("  {}", powered(w, 22.0, -22.0).await?);
    enable_fast_inserter(w).await?;
    give(w, json!({"electric-mining-drill": 10, "transport-belt": 80, "fast-inserter": 6, "inserter": 6, "wooden-chest": 4, "small-electric-pole": 40})).await?;
    let (x, y) = home_at(w, 44.0, -28.0).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 6, "x": x, "y": y}),
    )
    .await?;
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let st = state(w, &id).await?;
    println!("  state: {}", stringify(&st));
    check_eq!(c, st["mode"], json!("electric"), "mode");
    check_eq!(c, num(&st["drills"]), 6.0, "drills");
    check_eq!(
        c,
        num(&st["powered"]),
        6.0,
        "every electric drill on the network"
    );
    check!(
        c,
        num(&st["field_poles"]) < num(&st["drills"]),
        "fewer poles than drills where they share ({} field poles, {} more to the network, for {} drills)",
        show(&st["field_poles"]),
        show(&st["line_poles"]),
        show(&st["drills"])
    );
    check_eq!(
        c,
        keys(&st["chest"]),
        vec!["iron-ore".to_string()],
        "only ore in the chest: {}",
        stringify(&st["chest"])
    );
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    let mixed = in_goal(
        w,
        &id,
        concat!(
            r#"local bad = 0 local r = prototypes.entity[O.drill.entity].mining_drill_radius for _, p in ipairs(O.drills) do "#,
            r#"bad = bad + s.count_entities_filtered{name = "copper-ore", area = {{p.x - r, p.y - r}, {p.x + r, p.y + r}}} end rcon.print(bad)"#,
        ),
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&mixed),
        0.0,
        "no drill's mining area reaches the copper just outside the block's edge"
    );
    Ok(format!(
        "6 electric drills powered by {} poles (+{} to the network), {:.2}/s into one chest",
        show(&st["field_poles"]),
        show(&st["line_poles"]),
        num(&st["measured"])
    ))
}

/// The tool answered with a goal blocked at once with `code`.
fn blocked_at_once(r: &ToolResult, code: &str) -> bool {
    r.ok && r.result["status"] == "BLOCKED" && text(&r.result["reason"]).starts_with(code)
}

fn answer(r: &ToolResult) -> String {
    if r.result.is_null() {
        stringify(&json!(r.error))
    } else {
        stringify(&r.result)
    }
}

fn blocked(g: &Value, re: &str) -> bool {
    g["status"] == "BLOCKED" && matches(text(&g["reason"]), re)
}

async fn blockers(w: &World<'_>) -> R<String> {
    let c = "outposts/blockers";
    // NO_PATCH: nothing within 16 tiles of a spot with no ore (the call answers at once).
    let np = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": 3000, "y": 3000}),
    )
    .await?;
    check!(
        c,
        blocked_at_once(&np, "NO_PATCH"),
        "NO_PATCH: {}",
        answer(&np)
    );
    // UNSUPPORTED: a fluid resource and one needing a fluid to mine (an ore-only chest takes neither).
    for res in ["crude-oil", "uranium-ore"] {
        let un = tool(w, json!({"resource": res, "per_second": 1})).await?;
        check!(
            c,
            blocked_at_once(&un, "UNSUPPORTED"),
            "UNSUPPORTED {res}: {}",
            answer(&un)
        );
    }
    // NO_ROOM: a patch of a single tile, 4 drills asked.
    fixture(w, "a single tile", "put(o.x + 40, o.y - 30)").await?;
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 40.0, -30.0).await?;
    let (room, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 4, "x": x, "y": y}),
    )
    .await?;
    let gr = until(w, &room).await?;
    check!(
        c,
        blocked(&gr, r"^NO_ROOM: only \d of the 4 "),
        "NO_ROOM, got {} {}",
        show(&gr["status"]),
        show(&gr["reason"])
    );
    // RATE_LIMIT: more than the outlet takes.
    let (lim, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 5, "x": x, "y": y}),
    )
    .await?;
    let gl = until(w, &lim).await?;
    check!(
        c,
        blocked(&gl, r"^RATE_LIMIT: .*ask for at most [\d.]+/s"),
        "RATE_LIMIT, got {} {}",
        show(&gl["status"]),
        show(&gl["reason"])
    );
    // NO_POWER_OR_FUEL: no powered network and no burner drill to be had.
    in_mod(
        w,
        concat!(
            r#"local e = storage.engineers[0].entity e.remove_item{name = "burner-mining-drill", count = 100} "#,
            r#"game.forces.player.recipes["burner-mining-drill"].enabled = false rcon.print(1)"#,
        ),
    )
    .await?;
    let (pf, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 1, "x": x, "y": y}),
    )
    .await?;
    let gp = until(w, &pf).await?;
    check!(
        c,
        blocked(&gp, "^NO_POWER_OR_FUEL"),
        "NO_POWER_OR_FUEL, got {} {}",
        show(&gp["status"]),
        show(&gp["reason"])
    );
    let built = w
        .lua(r#"rcon.print(game.surfaces.nauvis.count_entities_filtered{force = "player", name = {"burner-mining-drill", "transport-belt"}})"#)
        .await?;
    check_eq!(c, number(&built), 0.0, "nothing built before a blocker");
    Ok(format!(
        "NO_PATCH at once; NO_ROOM \"{}\"; RATE_LIMIT \"{}\"; NO_POWER_OR_FUEL; nothing built",
        cut(text(&gr["reason"]), 90),
        cut(text(&gl["reason"]), 90)
    ))
}

/// Two goals at once on one patch (claims): each searches while the other's layout isn't published yet, so the first to publish must
/// keep the second off (every owner's reservations, poles included, read again at publishing).
async fn claims(w: &World<'_>) -> R<String> {
    let c = "outposts/claims";
    let (x, y) = block_with_kits(w).await?;
    let a = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    let b = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 0.75, "x": x, "y": y}),
    )
    .await?;
    check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
    let (a, b) = (show(&a.result["id"]), show(&b.result["id"]));
    let ga = until(w, &a).await?;
    let gb = until(w, &b).await?;
    check!(
        c,
        ga["status"] == "COMPLETE",
        "first: {} {}",
        show(&ga["status"]),
        show(&ga["reason"])
    );
    check!(
        c,
        gb["status"] == "COMPLETE",
        "second: {} {}",
        show(&gb["status"]),
        show(&gb["reason"])
    );
    let pa = places_of(w, &a).await?;
    let pb = places_of(w, &b).await?;
    let (parts_a, parts_b) = (list(&pa["parts"]), list(&pb["parts"]));
    let seen: HashSet<String> = parts_a.iter().map(spot_key).collect();
    let same: Vec<Value> = parts_b
        .iter()
        .filter(|p| seen.contains(&spot_key(p)))
        .cloned()
        .collect();
    check!(
        c,
        same.is_empty(),
        "no spot is in both outposts: {}",
        stringify(&json!(same))
    );
    boxes_apart(c, &pa, &pb, "the outposts' reserved boxes don't overlap")?;
    let sa = state(w, &a).await?;
    let sb = state(w, &b).await?;
    check_eq!(
        c,
        format!("{},{}", show(&sa["drills"]), show(&sb["drills"])),
        "4,3",
        "4 and 3 burner drills"
    );
    Ok(format!(
        "two goals at once on one patch: {} + {} parts, none shared, boxes apart, {:.2}/s and {:.2}/s",
        parts_a.len(),
        parts_b.len(),
        num(&sa["measured"]),
        num(&sb["measured"])
    ))
}

/// A part of the outpost's replaced by someone else's entity of the same name mid-build: never taken for ours.
async fn replaced(w: &World<'_>) -> R<String> {
    let c = "outposts/replaced";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "the layout planned", &id).await?;
    goal_action(w, "pause", &id).await?;
    // (The last inserter that isn't there yet: a same-name entity of the player force the engineer didn't build.)
    let spot = json_of(
        &in_goal(
            w,
            &id,
            concat!(
                r#"local at for i = #O.places, 1, -1 do local pl = O.places[i] local name = prototypes.item[pl[1]].place_result.name "#,
                r#"if name == "burner-inserter" and not s.find_entities_filtered{name = name, position = pl[2].position, radius = 0.6}[1] then at = {i = i, x = pl[2].position.x, y = pl[2].position.y, d = pl[2].direction or 0} break end end "#,
                r#"if at then s.create_entity{name = "burner-inserter", position = at, direction = at.d * 4, force = "player"} end rcon.print(helpers.table_to_json(at or {}))"#,
            ),
            &[],
        )
        .await?,
    )?;
    check!(
        c,
        spot.get("x").is_some(),
        "an inserter still to build was found to replace"
    );
    goal_action(w, "resume", &id).await?;
    let g = until(w, &id).await?;
    println!("  goal: {} {}", show(&g["status"]), show(&g["reason"]));
    check!(
        c,
        blocked(
            &g,
            "^PART_REPLACED: a burner-inserter the engineer didn't build stands at"
        ),
        "PART_REPLACED, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let p = places_of(w, &id).await?;
    // (Lua's integer keys come out as an array or as an object, and JavaScript indexes both with the same expression.)
    let bound = match &p["units"] {
        Value::Array(a) => spot["i"].as_u64().and_then(|i| a.get(i as usize)),
        units => units.get(show(&spot["i"])),
    };
    check!(
        c,
        bound.is_none(),
        "the same-name replacement isn't bound to the outpost's part"
    );
    Ok(format!(
        "a same-name burner inserter put at an unbuilt spot is not adopted: {}",
        cut(text(&g["reason"]), 110)
    ))
}

/// The chest's room: filled before verification, drained, filled again after COMPLETE; a part lost meanwhile is repaired.
async fn output(w: &World<'_>) -> R<String> {
    let c = "outposts/output";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let full = async |fill: bool| {
        let act = if fill {
            r#"while inv.can_insert{name = O.product, count = 1} do inv.insert{name = O.product, count = 50} end rcon.print("filled")"#
        } else {
            r#"c.clear_items_inside() rcon.print("drained")"#
        };
        in_goal(
            w,
            &id,
            concat!(
                r#"local c = s.find_entities_filtered{name = O.kit.chest, position = O.chest, radius = 0.6}[1] if not c then rcon.print("none") return end "#,
                r#"local inv = c.get_inventory(defines.inventory.chest) @act@"#,
            ),
            &[("act", &act)],
        )
        .await
    };
    let events = async |code: &str| -> R<f64> {
        Ok(number(
            &in_goal(
                w,
                &id,
                r#"local n = 0 for _, ev in ipairs(storage.events) do if ev.kind == "goal_blocked" and ev.data.goal == "@id@" and ev.data.result:find("^@code@") then n = n + 1 end end rcon.print(n)"#,
                &[("id", &id), ("code", &code)],
            )
            .await?,
        ))
    };
    wait_for(w, "the chest built", 240.0, async || {
        let there = in_goal(
            w,
            &id,
            r#"rcon.print(s.find_entities_filtered{name = O.kit.chest, position = O.chest or {0, 0}, radius = 0.6}[1] and 1 or 0)"#,
            &[],
        )
        .await?;
        Ok((there == "1").then_some(()))
    })
    .await?;
    check_eq!(c, full(true).await?, "filled", "the chest filled");
    let output_full = Regex::new(r"^OUTPUT_FULL: the wooden-chest at \(-?\d+,-?\d+\)")
        .map_err(|e| e.to_string())?;
    let g1 = wait_for(w, "OUTPUT_FULL reported", 240.0, async || {
        let g = status(w, &id).await?;
        Ok(output_full.is_match(text(&g["problem"])).then_some(g))
    })
    .await?;
    println!("  problem: {}", show(&g1["problem"]));
    // Full: said once, no fuel trips, a part lost is put back (and the goal isn't complete: nothing was delivered).
    in_goal(
        w,
        &id,
        r#"local d = s.find_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3}[1] if d then d.destroy() end rcon.print(1)"#,
        &[],
    )
    .await?;
    let mut trips = 0;
    w.lua("game.speed=20").await?;
    for _ in 0..25 {
        let job = in_mod(
            w,
            r#"local rec = storage.engineers[0] rcon.print(rec.job and rec.job.describe or "-")"#,
        )
        .await?;
        if job.contains("filling the iron-ore outpost's fuel chests") {
            trips += 1;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    w.lua("game.speed=1").await?;
    check_eq!(c, trips, 0, "no fuel trips while the chest is full");
    check_eq!(
        c,
        events("OUTPUT_FULL").await?,
        1.0,
        "OUTPUT_FULL said once"
    );
    let back = in_goal(
        w,
        &id,
        r#"rcon.print(s.count_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3})"#,
        &[],
    )
    .await?;
    check!(
        c,
        number(&back) >= 1.0,
        "the part lost was put back ({back} inserters by the chest)"
    );
    check!(
        c,
        status(w, &id).await?["status"] != "COMPLETE",
        "not complete while it delivers nothing"
    );
    check_eq!(c, full(false).await?, "drained", "the chest drained");
    let g2 = wait_for(w, "COMPLETE after the drain", 400.0, async || {
        let g = status(w, &id).await?;
        Ok((g["status"] == "COMPLETE").then_some(g))
    })
    .await?;
    // After COMPLETE: full again -> operating status says so, the goal stays COMPLETE (history), said again once.
    check_eq!(c, full(true).await?, "filled", "the chest filled again");
    let g3 = wait_for(
        w,
        "operating OUTPUT_FULL after COMPLETE",
        240.0,
        async || {
            let g = status(w, &id).await?;
            Ok((g["operating"] == "OUTPUT_FULL").then_some(g))
        },
    )
    .await?;
    check!(
        c,
        g3["status"] == "COMPLETE",
        "the goal stays COMPLETE: that is history"
    );
    check_match!(
        c,
        text(&g3["problem"]),
        "^OUTPUT_FULL: ",
        "the problem after COMPLETE"
    );
    check_eq!(
        c,
        events("OUTPUT_FULL").await?,
        2.0,
        "said again once for the second time it filled"
    );
    check_eq!(c, full(false).await?, "drained", "the chest drained again");
    let g4 = wait_for(w, "running again", 240.0, async || {
        let g = status(w, &id).await?;
        Ok((g.get("operating").is_none() || g["operating"] == "RUNNING").then_some(g))
    })
    .await?;
    Ok(format!(
        "full before verification: \"{}\" said once, no fuel trips, lost part put back, COMPLETE after the drain ({}); full after COMPLETE: operating OUTPUT_FULL with status {}, said twice in all, running again ({})",
        cut(text(&g1["problem"]), 60),
        show(&g2["status"]),
        show(&g3["status"]),
        or(&g4["operating"], "RUNNING")
    ))
}

const LEAKS: &str = concat!(
    r#"local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then M.O = v end end local parts = {} "#,
    r#"for _, pl in ipairs(O.places) do local e = prototypes.item[pl[1]].place_result.name parts[#parts + 1] = {e, pl[2].position, pl[2].direction or 0} end rcon.print(tostring(M.O.leaks(s, parts, O.area)))"#,
);

/// Buildings beside a layout that would feed it or drain it: a live belt pointing into its first belt tile.
async fn leak(w: &World<'_>) -> R<String> {
    let c = "outposts/leak";
    let (x, y) = block_with_kits(w).await?;
    let (first, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "planned", &first).await?;
    goal_action(w, "pause", &first).await?;
    goal_action(w, "cancel", &first).await?;
    let old = places_of(w, &first).await?;
    // The engineer's builds taken down, then a live belt put behind the first belt tile, pointing into it.
    let made = in_goal(
        w,
        &first,
        concat!(
            r#"local cleared = 0 for _, ent in pairs(s.find_entities_filtered{force = "player"}) do if ent.type ~= "character" and ent.type ~= "resource" then ent.destroy() cleared = cleared + 1 end end "#,
            r#"local pl for _, p in ipairs(O.places) do if prototypes.item[p[1]].place_result.type == "transport-belt" then pl = p break end end "#,
            r#"local V = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}} local d = pl[2].direction or 0 local v = V[d] local at = {x = pl[2].position.x - v[1], y = pl[2].position.y - v[2]} "#,
            r#"local f = s.create_entity{name = "transport-belt", position = at, direction = d * 4, force = "player"} rcon.print(cleared .. " cleared; foreign belt " .. tostring(f ~= nil) .. " at " .. serpent.line(at))"#,
        ),
        &[],
    )
    .await?;
    println!("  {made}");
    check_match!(c, made, "foreign belt true", "the foreign belt");
    let fed = in_goal(w, &first, LEAKS, &[]).await?;
    check_match!(
        c,
        fed,
        "^a transport-belt at .* feeds into it",
        "the old layout is seen to be fed by the live belt: {fed}"
    );
    let (second, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    planned(w, "replanned", &second).await?;
    goal_action(w, "pause", &second).await?;
    let fresh = in_goal(w, &second, LEAKS, &[]).await?;
    check_eq!(
        c,
        fresh,
        "nil",
        "the new layout isn't fed or drained by the live belt: {fresh}"
    );
    let new = places_of(w, &second).await?;
    let belts = |p: &Value| -> HashSet<String> {
        list(&p["parts"])
            .iter()
            .filter(|q| q["entity"] == "transport-belt")
            .map(spot_key)
            .collect()
    };
    let (ko, kn) = (belts(&old), belts(&new));
    check!(
        c,
        kn.iter().any(|k| !ko.contains(k)),
        "the new layout's belt isn't the old one"
    );
    Ok(format!(
        "the layout fed by a live belt is seen ({}); the replan avoids it (leaks: {fresh})",
        cut(&fed, 70)
    ))
}

/// Patch keys on both sides of |y| = 32768: planned only (the engineer isn't sent there).
async fn far(w: &World<'_>) -> R<String> {
    let c = "outposts/far";
    give(w, kits2()).await?;
    let mut out: Vec<String> = vec![];
    for (cy, label) in [(32768i64, "south"), (-32768, "north")] {
        let made = in_mod(
            w,
            &tpl(
                concat!(
                    r#"local s = storage.engineers[0].entity.surface s.request_to_generate_chunks({0, @cy@}, 3) s.force_generate_chunk_requests() local n = 0 for _, r in pairs(s.find_entities_filtered{type = "resource", area = {{-60, @lo60@}, {60, @hi60@}}}) do r.destroy() end "#,
                    r#"for x = -8, 8 do for y = @lo@, @hi@ do if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then "#,
                    r#"s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end end rcon.print(n)"#,
                ),
                &[
                    ("cy", &cy),
                    ("lo60", &(cy - 60)),
                    ("hi60", &(cy + 60)),
                    ("lo", &(cy - 12)),
                    ("hi", &(cy + 12)),
                ],
            ),
        )
        .await?;
        check!(
            c,
            number(&made) > 100.0,
            "a patch made across y={cy} ({made} tiles)"
        );
        let (id, _) = mine(
            c,
            w,
            json!({"resource": "iron-ore", "drills": 4, "x": 0, "y": cy}),
        )
        .await?;
        let g = until_stop(w, &id, |st| {
            st["status"] != "ACTIVE" || text(&st["fed"]).starts_with("mined by its own")
        })
        .await?;
        check!(
            c,
            g["status"] == "ACTIVE",
            "planned: {} {}",
            show(&g["status"]),
            show(&g["reason"])
        );
        let on = in_goal(
            w,
            &id,
            concat!(
                r#"local n, ok = 0, 0 for _, p in ipairs(O.drills) do n = n + 1 if s.count_entities_filtered{name = "iron-ore", area = {{p.x - 1, p.y - 1}, {p.x + 1, p.y + 1}}} == 4 and math.abs(p.y - @cy@) < 14 then ok = ok + 1 end end "#,
                r#"rcon.print(n .. " " .. ok .. " " .. O.drills[1].y)"#,
            ),
            &[("cy", &cy)],
        )
        .await?;
        let got = nums(&on);
        check!(
            c,
            got.first() == Some(&4.0) && got.get(1) == Some(&4.0),
            "{label}: 4 drills, each fully on ore near y={cy}: {on}"
        );
        goal_action(w, "cancel", &id).await?;
        out.push(format!(
            "{label} (y {})",
            on.split(' ').nth(2).unwrap_or("undefined")
        ));
    }
    Ok(format!(
        "planned on both sides of |y|=32768: {}",
        out.join(", ")
    ))
}

/// Electric can't be routed (a wall ring round the patch with a gap on the far side): burner drills instead.
async fn fallback(w: &World<'_>) -> R<String> {
    let c = "outposts/fallback";
    println!(
        "  {}",
        fixture(
            w,
            "a 12x12 block",
            "for x = 0, 11 do for y = 0, 11 do put(o.x + 40 + x, o.y - 30 + y) end end"
        )
        .await?
    );
    // (A ring of wall 10 thick round the block, 6 clear of it, with a gap on the west side for the engineer: a pole's wire spans 7.5,
    // so a thinner wall would be hopped.)
    in_mod(
        w,
        concat!(
            r#"local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local x0, y0, x1, y1 = o.x + 40 - 16, o.y - 30 - 16, o.x + 52 + 16, o.y - 30 + 12 + 16 "#,
            r#"for x = math.floor(x0), math.floor(x1) do for y = math.floor(y0), math.floor(y1) do local edge = x < x0 + 10 or x >= x1 - 10 or y < y0 + 10 or y >= y1 - 10 local gap = x < x0 + 10 and y > (y0 + y1) / 2 - 3 and y < (y0 + y1) / 2 + 3 "#,
            r#"if edge and not gap then s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = "neutral"} end end end rcon.print(1)"#,
        ),
    )
    .await?;
    println!("  {}", powered(w, 80.0, -24.0).await?);
    enable_fast_inserter(w).await?;
    give(
        w,
        super::util::with(
            kits2(),
            json!({"electric-mining-drill": 6, "fast-inserter": 4, "inserter": 4, "small-electric-pole": 40}),
        ),
    )
    .await?;
    let (x, y) = home_at(w, 46.0, -24.0).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    // (Obstructed poles: every electric layout's line is tried and fails, then the burner search runs: each call timed.)
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let st = state(w, &id).await?;
    let full = status(w, &id).await?;
    check!(
        c,
        st["mode"] == "burner",
        "burner drills after the routing failed"
    );
    let tried = Regex::new("electric drills can't be powered .*trying burner drills")
        .map_err(|e| e.to_string())?;
    check!(
        c,
        list(&full["plan"]).iter().any(|t| tried.is_match(text(t))),
        "the plan says electric was tried: {}",
        stringify(&full["plan"])
    );
    Ok(format!(
        "electric routing failed (a wall ring), burner drills built: {:.2}/s into the chest",
        num(&st["measured"])
    ))
}

/// Two goals at once on a dense large patch, planning through the real decision path (cells.decide with the engineer's survey), tick
/// by tick with the game paused: the worst tick and the 95th percentile of the planning calls.
async fn budget(w: &World<'_>) -> R<String> {
    let c = "outposts/budget";
    println!(
        "  {}",
        fixture(
            w,
            "an 80x80 block with walls on a lattice",
            concat!(
                "for x = 0, 79 do for y = 0, 79 do put(o.x + 30 + x, o.y - 100 + y) end end ",
                r#"for x = 3, 79, 7 do for y = 3, 79, 7 do s.create_entity{name = "stone-wall", position = {o.x + 30 + x + 0.5, o.y - 100 + y + 0.5}, force = "neutral"} end end"#,
            )
        )
        .await?
    );
    give(w, kits2()).await?;
    let (x, y) = home_at(w, 70.0, -60.0).await?;
    let a = tool(
        w,
        json!({"resource": "iron-ore", "drills": 5, "x": x, "y": y}),
    )
    .await?;
    let b = tool(
        w,
        json!({"resource": "iron-ore", "drills": 4, "x": x + 6.0, "y": y + 6.0}),
    )
    .await?;
    check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
    let (a, b) = (show(&a.result["id"]), show(&b.result["id"]));
    // (The planner's own calls on the dense patch, apart from the decision pass's survey.)
    time_planner(c, w, &a).await?;
    w.lua("game.tick_paused = true rcon.print(1)").await?;
    let run = Box::pin(decision_passes(w)).await;
    let reset = in_mod(
        w,
        r#"M.dummy = 1 for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then v.clock = nil end end game.tick_paused = false rcon.print(1)"#,
    )
    .await;
    let (times, stages, done) = run?;
    reset?;
    let mut why: Vec<String> = vec![];
    for id in [&a, &b] {
        let g = status(w, id).await?;
        why.push(format!(
            "{} {} {}",
            show(&g["status"]),
            or(&g["reason"], ""),
            or(&g["fed"], "")
        ));
    }
    check!(
        c,
        times.len() > 20 && done == 2.0,
        "both goals planned ({done}) in {} passes: {}",
        times.len(),
        why.join(" | ")
    );
    let key = format!("{c} decision passes");
    let times = timing::best(&key, &times);
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let worst = sorted[sorted.len() - 1];
    let p95 = sorted[(sorted.len() as f64 * 0.95) as usize];
    let slow: Vec<String> = times
        .iter()
        .zip(&stages)
        .filter(|(t, _)| **t > 6.0)
        .map(|(t, st)| format!("{t:.1} ms in {st}"))
        .collect();
    println!(
        "  slow passes (over 6 ms): {}",
        if slow.is_empty() {
            "none".to_string()
        } else {
            slow.join("; ")
        }
    );
    println!(
        "  decision passes (two goals, dense patch): {}; worst {worst:.1} ms, p95 {p95:.1} ms, median {:.1} ms",
        times.len(),
        sorted[sorted.len() / 2]
    );
    timing::check(
        c,
        &key,
        worst < 15.0 && p95 < 6.0,
        format!(
            "two goals planning: the worst tick {worst:.1} ms (limit 15), the 95th percentile {p95:.1} ms (limit 6)"
        ),
    )?;
    let pa = places_of(w, &a).await?;
    let pb = places_of(w, &b).await?;
    boxes_apart(c, &pa, &pb, "the two layouts' boxes don't overlap")?;
    goal_action(w, "cancel", &a).await?;
    goal_action(w, "cancel", &b).await?;
    Ok(format!(
        "two goals on a dense 80x80 patch: {} passes, worst {worst:.1} ms, p95 {p95:.1} ms, boxes apart",
        times.len()
    ))
}

/// The paused game's planning passes: each one's time, the stages before it, and how many goals ended up planned.
async fn decision_passes(w: &World<'_>) -> R<(Vec<f64>, Vec<String>, f64)> {
    let pass_line =
        Regex::new(r"(?s)pass (\d+): .*?Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let (mut times, mut stages, mut done) = (vec![], vec![], 0.0);
    let mut pass = 1;
    while pass <= 500 && done < 2.0 {
        let out = w
            .lua(&format!(
                "{}{}",
                lua_mod(r#"if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.outpost") then M.O = v elseif k:find("scripts.goals") then M.G = v end"#),
                tpl(
                    concat!(
                        r#"M.O.clock = @clock@ local rec = storage.engineers[0] local w = M.A.survey(rec) local st = {} for _, g in ipairs(storage.goals[0].list) do local O = g.outpost if O then st[#st + 1] = (O.search and O.search.stage .. (O.search.phase or "") or (O.places and "done" or (O.mode and "mode" or (O.pre and "pre" or "seed")))) end end local p = helpers.create_profiler() "#,
                        r#"for _, goal in ipairs(M.G.runnable(rec, false)) do if goal.outpost and not goal.outpost.places then M.C.decide(rec, w, goal, M.A.H) end end p.stop() local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end "#,
                        r#"rcon.print({"", "pass ", n, ": ", p, " ", table.concat(st, "/")})"#,
                    ),
                    &[("clock", &(pass * 30))],
                )
            ))
            .await?;
        let m = pass_line
            .captures(&out)
            .ok_or_else(|| format!("a pass printed nothing: {}", cut(&out, 300)))?;
        done = number(&m[1]);
        times.push(number(&m[2]));
        stages.push(out.split(' ').next_back().unwrap_or("").to_string());
        pass += 1;
    }
    Ok((times, stages, done))
}

/// The planner's turn queue is in storage: two searches queued survive a save and a load, and go on from there. Two servers one
/// after the other (the first stopped before the second loads its save), so this case drives the session itself.
async fn turnqueue(session: &Session) -> R<String> {
    let c = "outposts/turnqueue";
    let dir = exclusive_dir(&std::env::temp_dir(), "aie-outposts")?;
    let _remove = RemoveDir(dir.clone());
    let saved = dir.join("save.zip");
    let mut queued = String::new();
    session
        .server(planets::options("nauvis", PORT)?, async |server: &Server| {
            let world = start_planet(server, "nauvis", None).await?;
            let w = &world;
            let (x, y) = block_with_kits(w).await?;
            let a = tool(
                w,
                json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
            )
            .await?;
            let b = tool(
                w,
                json!({"resource": "iron-ore", "drills": 3, "x": x, "y": y}),
            )
            .await?;
            check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
            // (The engineer's own decisions held off, so the queue only changes by what this test does.)
            in_mod(
                w,
                r#"storage.engineers[0].auto = storage.engineers[0].auto or {fails = {}, skip = {}, skipped = {}} storage.engineers[0].auto.pause_until = game.tick + 10000000 rcon.print(1)"#,
            )
            .await?;
            // (One tick: A is served, B asks and waits, A asks again and waits behind it.)
            queued = w
                .lua(&format!(
                    "{}{}",
                    lua_mod(r#"if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.goals") then M.G = v end"#),
                    concat!(
                        r#"storage.outpost_turn = nil local rec = storage.engineers[0] local w = M.A.survey(rec) local list = M.G.runnable(rec, false) "#,
                        r#"M.C.decide(rec, w, list[1], M.A.H) M.C.decide(rec, w, list[2], M.A.H) M.C.decide(rec, w, list[1], M.A.H) "#,
                        r#"local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))"#,
                    )
                ))
                .await?;
            println!("  queue before the save: {queued}");
            check_match!(
                c,
                queued,
                "^2 0:g2,0:g1$",
                "two searches queued, the one that waited longer first"
            );
            server.keep_save(&saved).await
        })
        .await?;
    let mut options = StartOptions::port(RELOAD_PORT);
    options.save = Some(saved.clone());
    session
        .server(options, async |server: &Server| {
            let lua = async |code: &str| -> R<String> {
                Ok(server.lua(code).await?.trim().to_string())
            };
            lua("rcon.print(1)").await?;
            let after = lua(r#"__ai-engineer-nayfall__ local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))"#).await?;
            println!("  queue after the load: {after}");
            check_eq!(c, after, "2 0:g2,0:g1", "the queue survived the save and load");
            lua("__ai-engineer-nayfall__ storage.engineers[0].auto.pause_until = nil game.speed = 20 rcon.print(1)").await?;
            server
                .until_every(
                    "both searches planned after the load",
                    240.0,
                    Duration::from_millis(500),
                    async || {
                        let n = lua(r#"__ai-engineer-nayfall__ local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end rcon.print(n)"#).await?;
                        Ok((n == "2").then_some(()))
                    },
                )
                .await
        })
        .await?;
    Ok(format!(
        "two searches queued ({queued}), the same queue after save and load, both planned afterwards"
    ))
}

struct RemoveDir(std::path::PathBuf);
impl Drop for RemoveDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A COMPLETE burner outpost whose fuel chest someone replaced: nothing is put into the stranger's chest, at scheduling or at
/// execution.
async fn foreignchest(w: &World<'_>) -> R<String> {
    let c = "outposts/foreignchest";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    // The fuel chest swapped for a same-name one of the player force that the engineer didn't build; the old one's unit is kept for a
    // step scheduled before the swap.
    let swapped = json_of(
        &in_goal(
            w,
            &id,
            concat!(
                r#"local at = O.fuel_chests[1] local old = s.find_entities_filtered{name = O.kit.chest, position = at, radius = 0.6}[1] local unit = old.unit_number "#,
                r#"old.destroy() local c = s.create_entity{name = O.kit.chest, position = at, force = "player"} rcon.print(helpers.table_to_json({unit = unit, x = at.x, y = at.y, ok = c ~= nil}))"#,
            ),
            &[],
        )
        .await?,
    )?;
    check!(c, swapped["ok"] == true, "the stranger's chest was put in");
    let started = in_goal(
        w,
        &id,
        concat!(
            r#"local J for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v end end "#,
            r#"local e = rec.entity e.insert{name = "coal", count = 20} J.start(rec, "steps", {steps = {{action = "insert", item = "coal", count = 10, x = @x@, y = @y@, expect_unit = @unit@}}}) rcon.print("started")"#,
        ),
        &[
            ("x", &show(&swapped["x"])),
            ("y", &show(&swapped["y"])),
            ("unit", &show(&swapped["unit"])),
        ],
    )
    .await?;
    check_eq!(c, started, "started", "the step was started");
    w.lua("game.speed=20").await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    w.lua("game.speed=1").await?;
    let chest = in_goal(
        w,
        &id,
        r#"local c = s.find_entities_filtered{name = O.kit.chest, position = O.fuel_chests[1], radius = 0.6}[1] rcon.print(c.get_item_count("coal"))"#,
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&chest),
        0.0,
        "nothing was put into the stranger's chest, by the goal or by the step bound to the old unit"
    );
    let after = status(w, &id).await?;
    println!("  problem: {}", show(&after["problem"]));
    check_match!(
        c,
        text(&after["problem"]),
        "PART_REPLACED",
        "the replacement is reported"
    );
    check!(
        c,
        after["status"] == "COMPLETE",
        "a COMPLETE goal only reports it"
    );
    Ok(format!(
        "a replaced fuel chest got no coal ({})",
        cut(text(&after["problem"]), 80)
    ))
}

/// A drill built beside the site while the engineer gathers: it would drop into the output chest, which no site selection saw.
async fn conflict(w: &World<'_>) -> R<String> {
    let c = "outposts/conflict";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "planned", &id).await?;
    goal_action(w, "pause", &id).await?;
    let made = in_goal(
        w,
        &id,
        concat!(
            r#"local c = O.chest local ok for dx = -4, 4 do for dy = -4, 4 do for _, d in ipairs({0, 4, 8, 12}) do if not ok then "#,
            r#"local pos = {x = math.floor(c.x + dx), y = math.floor(c.y + dy)} if s.can_place_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} then "#,
            r#"local drill = s.create_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} local dp = drill.drop_position "#,
            r#"if math.floor(dp.x) == math.floor(c.x) and math.floor(dp.y) == math.floor(c.y) then ok = pos else drill.destroy() end end end end end end rcon.print(ok and serpent.line(ok) or "none")"#,
        ),
        &[],
    )
    .await?;
    println!("  foreign drill: {made}");
    check!(
        c,
        made != "none",
        "a foreign drill dropping into the output chest was put up"
    );
    goal_action(w, "resume", &id).await?;
    let g = until(w, &id).await?;
    println!("  goal: {} {}", show(&g["status"]), show(&g["reason"]));
    check!(
        c,
        blocked(&g, "^LAYOUT_CONFLICT: .*would drop into its chest"),
        "LAYOUT_CONFLICT, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    Ok(format!(
        "a foreign drill into the output chest stopped the build: {}",
        cut(text(&g["reason"]), 120)
    ))
}

/// Reservations in both directions: another owner's power plant room, planned areas and outpost boxes are kept out of by this
/// engineer's layouts (cells.keep_out, goals.areas_on, which the ore-line planners read too).
async fn reserve(w: &World<'_>) -> R<String> {
    let c = "outposts/reserve";
    let out = w
        .lua(&format!(
            "{}{}",
            lua_mod(r#"if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.goals") then M.G = v end"#),
            concat!(
                r#"local rec = storage.engineers[0] storage.goals = storage.goals or {} local function box(x) return {left_top = {x = x, y = 500}, right_bottom = {x = x + 3, y = 503}} end "#,
                r#"storage.engineers[7] = {id = 7, entity = rec.entity, owner = 7, auto = {ore_plan = {box = box(900), places = {}, done = true}, plant = {room = {left_top = {x = 910, y = 500}, right_bottom = {x = 913, y = 503}}}}} "#,
                r#"storage.goals[7] = {next = 2, list = {{id = "g1", status = "ACTIVE", surface = rec.entity.surface.name, outpost = {boxes = {box(920)}}}, "#,
                r#"{id = "g2", status = "ACTIVE", surface = "elsewhere", outpost = {boxes = {box(930)}}}}} "#,
                r#"local keep = M.C.keep_out(rec, M.A.H.state(rec), M.A.H) local have = {} for _, b in ipairs(keep) do have[math.floor(b.left_top.x)] = true end "#,
                r#"local on = M.G.areas_on(rec.entity.surface.name) local on_x = {} for _, b in ipairs(on) do on_x[math.floor(b.left_top.x)] = true end "#,
                r#"local mine = M.G.areas(0, nil, rec.entity.surface.name) storage.engineers[7] = nil storage.goals[7] = nil "#,
                r#"rcon.print(helpers.table_to_json({ore = have[900] or false, plant = have[910] or false, outpost = have[920] or false, other_surface = have[930] or false, on = on_x[920] or false, on_other = on_x[930] or false}))"#,
            )
        ))
        .await?;
    println!("  {out}");
    check!(c, out.starts_with('{'), "the check ran: {out}");
    check_eq!(
        c,
        json_of(&out)?,
        json!({"ore": true, "plant": true, "outpost": true, "other_surface": false, "on": true, "on_other": false}),
        "another owner's reservations on this surface are kept out of, other surfaces' aren't"
    );
    Ok("another owner's planned ore plan, plant room and outpost boxes are kept out of; another surface's aren't; goals.areas_on is what the ore-line planners read".into())
}

const DRILL_COUNT: &str =
    r#"rcon.print(s.count_entities_filtered{name = O.drill.entity, force = "player"})"#;

/// The owner takes a part of a running outpost away: PAUSED_BY_OWNER naming it, nothing rebuilt, until a goal resume.
async fn owner(w: &World<'_>) -> R<String> {
    let c = "outposts/owner";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    // A drill mined "by a player" (control.lua's mined handler calls outpost.part_mined; the game can't raise that event from a
    // script), then taken out of the world as the mining does.
    let mined = in_goal(
        w,
        &id,
        concat!(
            r#"local d = s.find_entities_filtered{name = O.drill.entity, position = O.drills[1], radius = 0.6}[1] local at = serpent.line({d.position.x, d.position.y}) "#,
            r#"local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then M.O = v end end M.O.part_mined(d) d.destroy() rcon.print(at)"#,
        ),
        &[],
    )
    .await?;
    println!("  mined drill at {mined}");
    let paused = status(w, &id).await?;
    check!(
        c,
        paused["status"] == "PAUSED_BY_OWNER",
        "{} {}",
        show(&paused["status"]),
        show(&paused["reason"])
    );
    check_match!(
        c,
        text(&paused["reason"]),
        r"the burner-mining-drill at \(.*\) was mined by a player",
        "the part is named"
    );
    w.lua("game.speed=20").await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    w.lua("game.speed=1").await?;
    let n = number(&in_goal(w, &id, DRILL_COUNT, &[]).await?);
    check!(
        c,
        n == 1.0,
        "nothing rebuilt while paused by the owner ({n} drills)"
    );
    check!(
        c,
        status(w, &id).await?["status"] == "PAUSED_BY_OWNER",
        "still paused"
    );
    goal_action(w, "resume", &id).await?;
    wait_for(
        w,
        "the drill put back after the explicit resume",
        240.0,
        async || Ok((number(&in_goal(w, &id, DRILL_COUNT, &[]).await?) == 2.0).then_some(())),
    )
    .await?;
    let back = status(w, &id).await?;
    Ok(format!(
        "an owner-mined drill paused the goal ({}), nothing rebuilt, rebuilt after the explicit resume ({})",
        cut(text(&paused["reason"]), 80),
        show(&back["status"])
    ))
}

async fn scrap(w: &World<'_>) -> R<String> {
    let c = "outposts/scrap";
    let has = in_mod(
        w,
        r#"local e = storage.engineers[0].entity local s = e.surface rcon.print(s.count_entities_filtered{name = "scrap", position = e.position, radius = 200, limit = 1})"#,
    )
    .await?;
    if number(&has) == 0.0 {
        return Ok("skipped: no scrap patch within 200 tiles of the spawn".into());
    }
    // (The network a few tiles from the patch: cells.pole_line is the existing line-laying, and Fulgora's terrain breaks a 100-tile
    // straight run of poles; the patch is made near enough here.)
    let near = nums(
        &in_mod(
            w,
            concat!(
                r#"local e = storage.engineers[0].entity local s = e.surface local best, bd for _, r in pairs(s.find_entities_filtered{name = "scrap", position = e.position, radius = 200}) do "#,
                r#"local d = (r.position.x - e.position.x) ^ 2 + (r.position.y - e.position.y) ^ 2 if not bd or d < bd then best, bd = r.position, d end end "#,
                r#"local k = best.x < e.position.x and 1 or -1 rcon.print((best.x - e.position.x + k * 16) .. " " .. (best.y - e.position.y))"#,
            ),
        )
        .await?,
    );
    let [dx, dy] = near[..] else {
        return Err(format!("not an offset: {near:?}"));
    };
    println!("  {}", powered(w, dx, dy).await?);
    // (Lightning strikes only at night by default, and one destroying a pole before the state sample fails the case.)
    in_mod(
        w,
        "storage.engineers[0].entity.surface.always_day = true rcon.print(1)",
    )
    .await?;
    w.lua(r#"for _, r in pairs({"electric-mining-drill", "inserter", "transport-belt", "small-electric-pole", "wooden-chest", "iron-chest"}) do local x = game.forces.player.recipes[r] if x then x.enabled = true end end rcon.print(1)"#)
        .await?;
    give(w, json!({"electric-mining-drill": 6, "transport-belt": 80, "inserter": 6, "wooden-chest": 4, "small-electric-pole": 40})).await?;
    let (id, _) = mine(c, w, json!({"resource": "scrap", "per_second": 1})).await?;
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let st = state(w, &id).await?;
    println!("  state: {}", stringify(&st));
    check_eq!(c, st["mode"], json!("electric"), "mode");
    check_eq!(c, st["powered"], st["drills"], "every drill powered");
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    Ok(format!(
        "Fulgora scrap: {} electric drills, {:.2}/s into the chest (chest {})",
        show(&st["drills"]),
        num(&st["measured"]),
        cut(&stringify(&st["chest"]), 80)
    ))
}

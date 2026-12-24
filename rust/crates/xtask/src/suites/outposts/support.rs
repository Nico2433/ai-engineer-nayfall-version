use super::*;

pub(super) fn lua_mod(mods: &str) -> String {
    format!("__ai-engineer-nayfall__ local M = {{}} {mods} ")
}

/// `MOD("") + code`.
pub(super) async fn in_mod(w: &World<'_>, code: &str) -> R<String> {
    w.lua(&format!("{}{code}", lua_mod(""))).await
}

/// Lua: the goal `id` (storage.goals[0]) as `goal`, its outpost as `O`, the surface as `s`; then `code`, with `@name@` filled.
pub(super) async fn in_goal(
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

pub(super) fn json_of(text: &str) -> R<Value> {
    serde_json::from_str(text).map_err(|e| format!("not JSON ({e}): {}", cut(text, 300)))
}

/// A value the way a JavaScript template literal shows it.
pub(super) fn show(v: &Value) -> String {
    match v {
        Value::Null => "undefined".into(),
        Value::String(s) => s.clone(),
        other => stringify(other),
    }
}

/// `v ?? default`.
pub(super) fn or(v: &Value, default: &str) -> String {
    if v.is_null() { default.into() } else { show(v) }
}

pub(super) fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

pub(super) fn matches(text: &str, re: &str) -> bool {
    Regex::new(re).is_ok_and(|r| r.is_match(text))
}

pub(super) fn nums(text: &str) -> Vec<f64> {
    text.split(' ').map(number).collect()
}

/// Iron within 230 of home removed, then `body` (Lua with `put(x, y)` making an iron tile of 20,000 on free land, `s`, `o` = home).
pub(super) async fn fixture(w: &World<'_>, what: &str, body: &str) -> R<String> {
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
pub(super) async fn give(w: &World<'_>, items: Value) -> R<()> {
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
pub(super) async fn powered(w: &World<'_>, dx: f64, dy: f64) -> R<String> {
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

pub(super) async fn tool(w: &World<'_>, args: Value) -> R<ToolResult> {
    w.game.tool("mine_patch", args).await
}

/// `tool` that must be accepted: the goal's id.
pub(super) async fn mine(case: &str, w: &World<'_>, args: Value) -> R<(String, Value)> {
    let r = tool(w, args).await?;
    check!(case, r.ok, "mine_patch: {}", r.error);
    Ok((show(&r.result["id"]), r.result))
}

pub(super) async fn goal_action(w: &World<'_>, action: &str, id: &str) -> R<ToolResult> {
    w.game
        .tool("goal", json!({"action": action, "id": id}))
        .await
}

pub(super) async fn status(w: &World<'_>, id: &str) -> R<Value> {
    let r = goal_action(w, "status", id).await?.result;
    Ok(if r.is_null() { json!({}) } else { r })
}

pub(super) async fn tick(w: &World<'_>) -> R<f64> {
    Ok(number(&w.lua("rcon.print(game.tick)").await?))
}

/// Runs the engineer until `stop` (or the time is up); returns the goal's last description.
pub(super) async fn until_stop(w: &World<'_>, id: &str, stop: impl Fn(&Value) -> bool) -> R<Value> {
    let t0 = tick(w).await?;
    w.lua(&format!("game.speed={}", speed())).await?;
    let run = Box::pin(until_loop(w, id, t0, stop)).await;
    let reset = w.lua("game.speed=1").await;
    let last = run?;
    reset?;
    Ok(last)
}

pub(super) async fn until_loop(
    w: &World<'_>,
    id: &str,
    t0: f64,
    stop: impl Fn(&Value) -> bool,
) -> R<Value> {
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
pub(super) async fn until(w: &World<'_>, id: &str) -> R<Value> {
    until_stop(w, id, |g| g["status"] != "ACTIVE").await
}

/// What the outpost is: parts counted, the drills' state, the chest's and the fuel chests' contents.
pub(super) async fn state(w: &World<'_>, id: &str) -> R<Value> {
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
pub(super) async fn wait_for<T>(
    w: &World<'_>,
    what: &str,
    seconds: f64,
    mut check: impl AsyncFnMut() -> R<Option<T>>,
) -> R<T> {
    w.lua(&format!("game.speed={}", speed())).await?;
    let mut after = 0;
    let run = w
        .server
        .until_every(what, seconds, Duration::from_millis(400), async || {
            // (From the last event seen, as the app does: asked from 0 the old events come again, each time taken for a turn of the AI, and
            // the build order waits 180 ticks for it: below about 450 ticks a second the engineer never got to work.)
            if let Ok(poll) = w.game.poll(after).await {
                after = poll["seq"].as_i64().unwrap_or(after);
            }
            check().await
        })
        .await;
    let reset = w.lua("game.speed=1").await;
    let got = run?;
    reset?;
    Ok(got)
}

/// Every part (item, position) of goal `id`, and its outpost's boxes and unit numbers.
pub(super) async fn places_of(w: &World<'_>, id: &str) -> R<Value> {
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

pub(super) async fn planned(w: &World<'_>, what: &str, id: &str) -> R<()> {
    // (The planner works a little each tick: at speed 1 a plan on this patch is a minute and a half of waiting.)
    w.lua(&format!("game.speed={}", speed())).await?;
    let planned = w
        .server
        .until_every(what, 120.0, Duration::from_millis(100), async || {
            Ok((!list(&places_of(w, id).await?["parts"]).is_empty()).then_some(()))
        })
        .await;
    w.lua("game.speed=1").await?;
    planned
}

/// A part's spot as a key.
pub(super) fn spot_key(p: &Value) -> String {
    format!("{},{}", show(&p["x"]), show(&p["y"]))
}

pub(super) fn overlap(a: &Value, b: &Value) -> bool {
    let at = |v: &Value, corner: &str, axis: &str| num(&v[corner][axis]);
    at(a, "left_top", "x") < at(b, "right_bottom", "x")
        && at(b, "left_top", "x") < at(a, "right_bottom", "x")
        && at(a, "left_top", "y") < at(b, "right_bottom", "y")
        && at(b, "left_top", "y") < at(a, "right_bottom", "y")
}

pub(super) fn boxes_apart(case: &str, a: &Value, b: &Value, what: &str) -> R<()> {
    for ba in list(&a["boxes"]) {
        for bb in list(&b["boxes"]) {
            ensure(case, !overlap(&ba, &bb), what)?;
        }
    }
    Ok(())
}

pub(super) async fn home_at(w: &World<'_>, dx: f64, dy: f64) -> R<(f64, f64)> {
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

pub(super) const BLOCK: &str =
    "for x = 0, 29 do for y = 0, 23 do put(o.x + 30 + x, o.y - 40 + y) end end";

pub(super) fn kits2() -> Value {
    json!({"burner-mining-drill": 20, "transport-belt": 120, "burner-inserter": 40, "wooden-chest": 12, "coal": 400})
}

pub(super) fn burner_kit() -> Value {
    json!({"burner-mining-drill": 10, "transport-belt": 80, "burner-inserter": 20, "wooden-chest": 6, "coal": 200})
}

/// The 30x24 block, the burner kits and the spot most cases point at.
pub(super) async fn block_with_kits(w: &World<'_>) -> R<(f64, f64)> {
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    give(w, kits2()).await?;
    home_at(w, 44.0, -28.0).await
}

pub(super) fn measured_enough(st: &Value) -> bool {
    num(&st["measured"]) >= 0.8 * num(&st["expect"])
}

/// The tool answered with a goal blocked at once with `code`.
pub(super) fn blocked_at_once(r: &ToolResult, code: &str) -> bool {
    r.ok && r.result["status"] == "BLOCKED" && text(&r.result["reason"]).starts_with(code)
}

pub(super) fn answer(r: &ToolResult) -> String {
    if r.result.is_null() {
        stringify(&json!(r.error))
    } else {
        stringify(&r.result)
    }
}

pub(super) fn blocked(g: &Value, re: &str) -> bool {
    g["status"] == "BLOCKED" && matches(text(&g["reason"]), re)
}

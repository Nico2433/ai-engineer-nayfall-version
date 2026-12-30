//! Real-game test of the ore lines' belt routing: a belt from one side of a wall of belts (like the coal
//! belt to the boilers, crossing the way) to the other. Without underground belts there's no way through; with them the route
//! goes under the wall, and ore put on its start comes out at its end.
use crate::R;
use crate::case::{ensure, ensure_eq, falsy, number};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use serde_json::Value;
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("route", StartOptions::port(ports::ROUTE), body).await
}

/// belt_route(e, from, from_dir, to, to_dir, keep_out, reserved, ug): directions 0-3 are N, E, S, W.
async fn route(server: &Server, ug: bool) -> R<Value> {
    let out = server
        .mod_lua(&format!(
            "{}{ug}{}",
            r#"local m = mod('autopilot') local r, why = m.belt_route({surface=game.surfaces[1]}, {x=-10,y=0}, 1, {x=12,y=0}, 1, {}, {}, "#,
            ") rcon.print(helpers.table_to_json({route=r, why = why and mod('words.init').say(why)}))"
        ))
        .await?;
    if !out.starts_with('{') {
        return Err(out);
    }
    serde_json::from_str(&out).map_err(|e| format!("{e}: {out}"))
}

/// After `local long = <bool>`: flat ground all reserved but the start's row, a square north of the entrance, the exit and
/// the end, and with `long` a way round far north.
const LOOP: &str = r#" local s = game.surfaces[1]
    for _, e in pairs(s.find_entities_filtered{area = {{-80, -80}, {80, 80}}}) do e.destroy() end
    local open = {}
    for _, p in ipairs({{3, 0}, {2, 0}, {1, 0}, {0, 0}, {0, -1}, {-1, -1}, {-1, -2}, {0, -2}, {0, 3}, {0, 4}, {0, 5}}) do open[p[1] .. "," .. p[2]] = true end
    if long then
      for y = -12, -1 do open["3," .. y], open["0," .. y] = true, true end
      for x = 0, 3 do open[x .. ",-12"] = true end
    end
    local reserved = {}
    for x = -40, 45 do for y = -45, 40 do if not open[x .. "," .. y] then reserved[x .. "," .. y] = true end end end
    local r, why = mod('autopilot').belt_route({surface = s}, {x = 3, y = 0}, 3, {x = 0, y = 5}, 2, {}, reserved, true)
    local seen, twice = {}, 0
    for _, b in ipairs(r or {}) do
      local k = b.position.x .. "," .. b.position.y
      if seen[k] then twice = twice + 1 end
      seen[k] = true
    end
    rcon.print(helpers.table_to_json({route = r ~= nil, why = why and mod('words.init').say(why), twice = twice}))"#;

/// `@SEARCH@`: the ends, and as runs {x, first y, last y} the tiles that were shut and those of the engineer's parts that
/// could be taken up.
const SEED_1177: &str = r#"local d = helpers.json_to_table('@SEARCH@') local s = game.surfaces[1]
    local w = d.window
    s.request_to_generate_chunks({-35, -40}, 4) s.force_generate_chunk_requests()
    for _, e in pairs(s.find_entities_filtered{area = {{w[1] - 2, w[2] - 2}, {w[3] + 2, w[4] + 2}}}) do e.destroy() end
    local tiles = {} for x = w[1] - 2, w[3] + 2 do for y = w[2] - 2, w[4] + 2 do tiles[#tiles + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(tiles)
    local reserved, removable = {}, {}
    for _, r in ipairs(d.blocked) do for y = r[2], r[3] do reserved[r[1] .. "," .. y] = true end end
    for _, r in ipairs(d.clear) do for y = r[2], r[3] do
      removable[s.create_entity{name = "stone-wall", position = {r[1] + 0.5, y + 0.5}, force = "player"}.unit_number] = true
    end end
    local route, why = mod('autopilot').belt_route({surface = s}, d.from, d.from_dir, d.to, d.to_dir, {}, reserved, true, removable)
    local seen, twice = {}, 0
    for _, b in ipairs(route or {}) do
      local k = b.position.x .. "," .. b.position.y
      if seen[k] then twice = twice + 1 end
      seen[k] = true
    end
    rcon.print(helpers.table_to_json({route = route ~= nil, why = why and mod('words.init').say(why), twice = twice, pieces = route and #route}))"#;

async fn body(server: &Server) -> R<()> {
    server.lua(r#"rcon.print("ok")"#).await?;
    server.lua(r#"rcon.print("ok")"#).await?;
    // Flat grass; a wall of belts running north along x=0 the whole height of the search area, and a row of chests beside it
    // (something solid, three tiles thick with the belt).
    server
        .lua(concat!(
            r#"local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end "#,
            r#"local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) "#,
            r#"for y=-45,45 do s.create_entity{name="transport-belt",position={0.5,y+0.5},direction=defines.direction.north,force="player"} "#,
            r#"for _,x in pairs({1.5,2.5}) do s.create_entity{name="wooden-chest",position={x,y+0.5},force="player"} end end rcon.print("ok")"#,
        ))
        .await?;

    let without = route(server, false).await?;
    println!(
        "without underground belts: {}",
        without["why"].as_str().unwrap_or("")
    );
    ensure(
        "route/no-underground",
        falsy(&without["route"]),
        "no way over the wall without underground belts",
    )?;

    let with_ug = route(server, true).await?;
    let pieces = with_ug
        .get("route")
        .filter(|r| !falsy(r))
        .and_then(Value::as_array);
    ensure(
        "route/underground",
        pieces.is_some(),
        with_ug["why"].as_str().unwrap_or("undefined"),
    )?;
    let pieces = pieces.expect("checked");
    let unders: Vec<&Value> = pieces
        .iter()
        .filter(|b| b["item"] == "underground-belt")
        .collect();
    println!(
        "route: {} pieces, {}",
        pieces.len(),
        serde_json::to_string(&unders).unwrap_or_default()
    );
    ensure_eq(
        "route/underground",
        unders.len(),
        2,
        "one pair of underground belts",
    )?;
    let kinds: Vec<&Value> = unders.iter().map(|b| &b["belt_type"]).collect();
    ensure_eq(
        "route/underground",
        kinds,
        vec![&Value::from("input"), &Value::from("output")],
        "input then output",
    )?;
    let (x0, x1) = (
        unders[0]["position"]["x"].as_f64().unwrap_or(f64::NAN),
        unders[1]["position"]["x"].as_f64().unwrap_or(f64::NAN),
    );
    ensure(
        "route/underground",
        x0 < 0.5 && x1 > 2.5,
        "the pair goes under the wall",
    )?;

    // Built as planned, it carries ore from start to end.
    server
        .lua(&format!(
            "{}{}{}",
            "local s=game.surfaces[1] for _,b in pairs(helpers.json_to_table('",
            serde_json::to_string(&with_ug["route"]).map_err(|e| e.to_string())?,
            concat!(
                "')) do ",
                r#"s.create_entity{name=b.item or "transport-belt",position=b.position,direction=b.direction*4,type=b.belt_type,force="player"} end "#,
                r#"s.find_entities_filtered{position={-9.5,0.5},type="transport-belt"}[1].get_transport_line(1).insert_at_back({name="iron-ore",count=1}) "#,
                r#"game.speed=10 rcon.print("ok")"#,
            )
        ))
        .await?;
    let mut arrived = 0.0;
    for _ in 0..20 {
        if arrived != 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        arrived = number(
            &server
                .lua(concat!(
                    r#"local b=game.surfaces[1].find_entities_filtered{position={12.5,0.5},type="transport-belt"}[1] "#,
                    "rcon.print(b.get_transport_line(1).get_item_count()+b.get_transport_line(2).get_item_count())",
                ))
                .await?,
        );
    }
    ensure(
        "route/carries-ore",
        arrived > 0.0,
        "the ore reached the end of the belt",
    )?;
    // A belt coming west that has to enter an underground pair heading south: the only way to come at the entrance from
    // behind with just a small square open is a loop over the belt's own tiles, which is no route. With a long way round
    // open too, that one is taken. No tile ever holds two parts.
    for (long, name) in [(false, "route/no-loop"), (true, "route/long-way")] {
        let out = server
            .mod_lua(&format!("{}{long}{}", r#"local long = "#, LOOP))
            .await?;
        let got: Value = serde_json::from_str(&out).map_err(|e| format!("{e}: {out}"))?;
        println!("{name}: {got}");
        ensure_eq(
            name,
            &got["twice"],
            &Value::from(0),
            "no tile is used twice",
        )?;
        ensure(
            name,
            falsy(&got["route"]) != long,
            "a route only where there is one without a loop",
        )?;
    }
    // The search a long run made (seed 1177, pollution off) whose route put an underground entrance on its own belt.
    let out = server
        .mod_lua(&SEED_1177.replace("@SEARCH@", include_str!("route_loop_1177.json").trim()))
        .await?;
    let got: Value = serde_json::from_str(&out).map_err(|e| format!("{e}: {out}"))?;
    println!("route/seed-1177: {got}");
    ensure("route/seed-1177", !falsy(&got["route"]), "there is a route")?;
    ensure_eq(
        "route/seed-1177",
        &got["twice"],
        &Value::from(0),
        "no tile is used twice",
    )?;
    println!("ROUTE TEST PASSED");
    Ok(())
}

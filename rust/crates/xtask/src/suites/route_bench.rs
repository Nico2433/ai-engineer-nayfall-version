//! The same trips, one line each: ticks to arrive (standing), damage to own things and to the vehicle. `ROUTE_WHO=aai`
//! (with the real AAI mods in FACTORIO_MODS) sends AAI's chaingunner by its own order and by ours.

use super::util::{Feed, tick, tool, wait_ticks};
use crate::R;
use crate::check;
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("route-bench", async |s| {
        let mut o = StartOptions::port(ports::TRAVEL);
        if crate::case::selector("ROUTE_WHO").is_some() {
            o.mods = vec![
                "aai-programmable-vehicles".into(),
                "aai-signals".into(),
                "informatron".into(),
                "aai-vehicles-chaingunner".into(),
            ];
        }
        s.server(o, async |server: &Server| trips(server).await)
            .await
    })
    .await
}

/// (name, what stands there, start, target)
type Trip = (&'static str, &'static str, (i32, i32), (i32, i32));

const TRIPS: [Trip; 8] = [
    ("open A", "", (0, 0), (140, 50)),
    ("open B", "", (0, 20), (130, -45)),
    ("base A", BASE, (0, 0), (132, 4)),
    ("base B", BASE, (0, 22), (132, -20)),
    ("lake A", LAKE, (0, 0), (120, 0)),
    ("lake B", LAKE, (0, -30), (110, 20)),
    (
        "goal on a building",
        "s.create_entity{name = 'assembling-machine-1', position = {90.5, 0.5}, force = 'player'} ",
        (0, 0),
        (90, 0),
    ),
    ("goal on water", LAKE, (0, 0), (52, 10)),
];
const BASE: &str = "local col = 0 for gx = 20, 110, 10 do col = col + 1 for gy = -45, 45, 9 do \
    s.create_entity{name = 'assembling-machine-1', position = {gx + 0.5, gy + (col % 2) * 4 + 0.5}, force = 'player'} end end ";
const LAKE: &str = "local w = {} for x = 45, 58 do for y = -70, 35 do w[#w+1] = {name = 'water', position = {x, y}} end end s.set_tiles(w) ";

async fn trips(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("route-bench"));
    server.lua("rcon.print(1)").await?;
    server.lua("local s = game.surfaces.nauvis s.peaceful_mode = true game.forces.player.research_all_technologies() \
        s.request_to_generate_chunks({60,0}, 6) s.force_generate_chunk_requests() game.speed = 20 rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let variants = "now";
    let aai = crate::case::selector("ROUTE_WHO").is_some();
    let kinds: &[&str] = if aai {
        &["aai", "ours"]
    } else {
        &["car", "tank"]
    };
    let mut bad = vec![];
    for variant in variants.split(',') {
        for kind in kinds {
            for (name, things, from, to) in TRIPS {
                let prototype = if aai {
                    "vehicle-chaingunner-vehicle-chaingunner-gun"
                } else {
                    kind
                };
                server.mod_lua(&format!(
                    "local s = game.surfaces.nauvis local rec = storage.engineers[0] local e = rec.entity rec.job = nil \
                     if e.vehicle then e.vehicle.set_driver(nil) end \
                     for _, x in pairs(s.find_entities_filtered{{area = {{{{-60, -100}}, {{180, 100}}}}}}) do if x ~= e then x.destroy() end end \
                     local t = {{}} for x = -50, 170 do for y = -90, 90 do t[#t+1] = {{name = 'grass-1', position = {{x, y}}}} end end s.set_tiles(t) \
                     {things} e.teleport({{{fx} - 5, {fy}}}) rec.memory = nil \
                     local v = s.create_entity{{name = '{prototype}', position = {{{fx}, {fy}}}, force = e.force, raise_built = true}} v.orientation = 0.25 \
                     v.insert{{name = 'coal', count = 100}} storage.v = v \
                     storage.health = {{}} for _, x in pairs(s.find_entities_filtered{{force = e.force, type = 'assembling-machine'}}) do storage.health[#storage.health+1] = x end \
                     rcon.print(1)",
                    fx = from.0, fy = from.1
                )).await?;
                let theirs = *kind == "aai";
                if aai {
                    wait_ticks(server, 90).await?;
                }
                let start = tick(server).await?;
                let (done, ticks) = if theirs {
                    // AAI's own order; arrived when it stands near the goal.
                    server.mod_lua(&format!(
                        "local v = game.surfaces.nauvis.find_entities_filtered{{type = 'car'}}[1] local u = remote.call('aai-programmable-vehicles', 'get_unit_by_entity', v) \
                         remote.call('aai-programmable-vehicles', 'set_unit_command', {{unit_id = u.unit_id, target_position = {{x = {}, y = {}}}}}) rcon.print(1)", to.0, to.1
                    )).await?;
                    let mut last = (0.0, 0.0, 0);
                    loop {
                        wait_ticks(server, 30).await?;
                        let at = server.mod_lua_json("local v = game.surfaces.nauvis.find_entities_filtered{type = 'car'}[1] rcon.print(helpers.table_to_json(v and {x = v.position.x, y = v.position.y} or {}))").await?;
                        let (x, y) = (
                            at["x"].as_f64().unwrap_or(1e9),
                            at["y"].as_f64().unwrap_or(1e9),
                        );
                        let t = tick(server).await? - start;
                        let off =
                            ((x - f64::from(to.0)).powi(2) + (y - f64::from(to.1)).powi(2)).sqrt();
                        let still = (x - last.0).abs() + (y - last.1).abs() < 0.3;
                        last = (x, y, if still { last.2 + 1 } else { 0 });
                        if last.2 >= 1 && off <= 8.0 {
                            break (format!("ok ({off:.0} off)"), t);
                        }
                        if t > 6000 || last.2 >= 16 {
                            break (format!("NOT there ({off:.0} off)"), t);
                        }
                    }
                } else {
                    super::util::modl(server, "mod('vehicle_route').seat(storage.engineers[0], game.surfaces.nauvis.find_entities_filtered{type = 'car'}[1]) rcon.print(1)").await?;
                    let before = feed.count("job_done") + feed.count("job_failed");
                    match tool(
                        &feed.game,
                        "drive",
                        json!({"x": to.0, "y": to.1, "leave": false, "remote": false}),
                    )
                    .await
                    {
                        Err(m) => (format!("refused: {m}"), 0),
                        Ok(_) => {
                            feed.until(server, name, 200.0, |f| {
                                f.count("job_done") + f.count("job_failed") > before
                            })
                            .await?;
                            let ev = feed
                                .events
                                .iter()
                                .rev()
                                .find(|e| {
                                    matches!(e["kind"].as_str(), Some("job_done" | "job_failed"))
                                })
                                .cloned()
                                .unwrap_or(Value::Null);
                            let t = ev["tick"].as_i64().unwrap_or(0) - start;
                            let off = server.mod_lua(&format!("local p = game.surfaces.nauvis.find_entities_filtered{{type = 'car'}}[1].position rcon.print(math.floor(math.sqrt((p.x - {})^2 + (p.y - {})^2)))", to.0, to.1)).await?;
                            (
                                if ev["kind"] == "job_done" {
                                    format!("ok ({} off)", off.trim())
                                } else {
                                    format!("FAILED ({} off)", off.trim())
                                },
                                t,
                            )
                        }
                    }
                };
                let hurt = server.mod_lua("local d, gone = 0, 0 for _, x in ipairs(storage.health) do if x.valid then d = d + x.max_health - x.health else gone = gone + 1 end end \
                    local v = game.surfaces.nauvis.find_entities_filtered{type = 'car'}[1] \
                    rcon.print(string.format('base damage %d, destroyed %d, vehicle lost %d, speed now %.2f', d, gone, v and v.max_health - v.health or -1, v and v.speed or 0))").await?;
                println!(
                    "TRIP {variant} | {kind} | {name} | {done} | {ticks} ticks | {}",
                    hurt.trim()
                );
                // (AAI's runs are a comparison: what goes wrong there is the finding.)
                if !aai
                    && !(done.starts_with("ok ")
                        && hurt
                            .trim()
                            .starts_with("base damage 0, destroyed 0, vehicle lost 0,"))
                {
                    bad.push(format!("{kind} {name}: {done}, {}", hurt.trim()));
                }
                server
                    .mod_lua("local rec = storage.engineers[0] rec.job = nil rcon.print(1)")
                    .await?;
            }
        }
    }
    check!(
        "route-bench",
        bad.is_empty(),
        "every trip arrives and damages nothing: {}",
        bad.join("; ")
    );
    Ok(())
}

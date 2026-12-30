//! Who sits in a vehicle: another mod's autopilot (a hidden character with no player) doesn't take it, anyone else does and
//! is named, and a car a mod swaps for another entity (the `on_entity_replaced` remote call) stays the remembered one.

use super::util::{Feed, modl, tool};
use crate::case::{Selection, select};
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::sync::OnceLock;

/// What `SEAT` takes.
pub(super) const NAMES: [&str; 11] = [
    "1",
    "2",
    "3",
    "4",
    "4b",
    "4c",
    "4d",
    "5",
    "6",
    "7",
    "seatbeside",
];

pub async fn run() -> R<()> {
    let _ = ASKED.set(select("SEAT", &NAMES)?);
    with_session("vehicle-seat", async |s| {
        let mut o = StartOptions::port(ports::TRAVEL);
        o.fixture_mods.push(autopilot_mod());
        s.server(o, async |server: &Server| cases(server).await)
            .await
    })
    .await
}

/// What AAI Programmable Vehicles puts in the world: a hidden character for a driver and a hidden twin of the car.
fn autopilot_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "t106", "version": "0.0.1", "title": "t106", "author": "test", "factorio_version": "2.1"});
    let data = "local p = table.deepcopy(data.raw.character.character) p.name = 't106-pilot' p.hidden = true p.selectable_in_game = false \
                local c = table.deepcopy(data.raw.car.car) c.name = 't106-car-solid' c.hidden = true c.factoriopedia_alternative = 'car' \
                data:extend{p, c}";
    (
        "t106".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// Flat ground, nothing on it, the engineer at the middle, a fuelled and loaded car 30 tiles off with a pilot in it.
const STAGE: &str = "local s = game.surfaces.nauvis local e = storage.engineers[0].entity \
    if e.vehicle then e.vehicle.set_driver(nil) end \
    for _, x in pairs(s.find_entities_filtered{area = {{-100, -60}, {100, 60}}}) do if x ~= e then x.destroy() end end \
    e.teleport({0, 0}) storage.engineers[0].memory = nil \
    local v = s.create_entity{name = 'car', position = {30, 0}, force = e.force} \
    v.insert{name = 'coal', count = 40} v.insert{name = 'firearm-magazine', count = 50} storage.v = v \
    storage.pilot = s.create_entity{name = 't106-pilot', position = {33, 0}, force = e.force} v.set_driver(storage.pilot) \
    rcon.print(1)";

const STATE: &str = "local e = storage.engineers[0].entity local v, p = storage.v, storage.pilot \
    rcon.print(helpers.table_to_json({x = v.valid and v.position.x, y = v.valid and v.position.y, in_it = e.vehicle == v, \
    pilot = p.valid, pilot_in = p.valid and p.vehicle == v, pilot_drives = v.valid and v.get_driver() == p, hp = p.valid and p.health}))";

fn jobs_so_far(feed: &Feed) -> usize {
    feed.count("job_done") + feed.count("job_failed")
}

async fn ended(server: &Server, feed: &mut Feed, what: &str, secs: f64, before: usize) -> R<Value> {
    feed.until(server, what, secs, |f| jobs_so_far(f) > before)
        .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
        .cloned()
        .unwrap_or_default())
}

async fn wait_for(server: &Server, what: &str, code: &str) -> R<()> {
    server
        .until(what, 40.0, async || {
            Ok((server.mod_lua(code).await?.trim() == "true").then_some(()))
        })
        .await
}

/// `SEAT=1,3` runs only those cases (each sets its own stage).
fn pick(case: &str) -> bool {
    ASKED.get().is_none_or(|a| a.take(case))
}

static ASKED: OnceLock<Selection> = OnceLock::new();

async fn cases(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("vehicle-seat"));
    server.mod_lua("rcon.print(1)").await?;
    server.mod_lua("local s = game.surfaces.nauvis s.peaceful_mode = true game.forces.player.research_all_technologies() s.request_to_generate_chunks({0,0}, 5) s.force_generate_chunk_requests() \
        local t = {} for x = -100, 100 do for y = -60, 60 do t[#t+1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) game.speed = 5 rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;

    if pick("1") {
        // 1. drive: the autopilot's car is taken; the pilot rides along and gets its seat back.
        server.mod_lua(STAGE).await?;
        let before = jobs_so_far(&feed);
        let started = tool(
            &feed.game,
            "drive",
            json!({"x": -40, "y": 20, "vehicle": "car"}),
        )
        .await;
        println!("drive: {started:?}");
        check!(
            "vehicle-seat",
            started.is_ok(),
            "a car with an autopilot in it can be driven: {started:?}"
        );
        let ev = ended(server, &mut feed, "the drive", 300.0, before).await?;
        let q = server.mod_lua_json(STATE).await?;
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done"),
            "the drive finished: {ev}"
        );
        check!(
            "vehicle-seat",
            (q["x"].as_f64().unwrap_or(99.0) + 40.0).abs() < 8.0,
            "the car got there: {q}"
        );
        check!(
            "vehicle-seat",
            q["pilot_drives"] == json!(true) && q["in_it"] == json!(false),
            "the pilot drives it again: {q}"
        );
    }

    if pick("2") {
        // 2. clear with the vehicle takes it, and the pilot is inside it all along.
        server.mod_lua(STAGE).await?;
        server.mod_lua("local s = game.surfaces.nauvis for i = 1, 3 do s.create_entity{name = 'small-worm-turret', position = {60 + i, i * 3}, force = 'enemy'} end rcon.print(1)").await?;
        let before = jobs_so_far(&feed);
        let started = tool(
            &feed.game,
            "clear",
            json!({"x": 62, "y": 6, "radius": 15, "vehicle": "car"}),
        )
        .await;
        println!("clear: {started:?}");
        let ev = ended(server, &mut feed, "the clear", 400.0, before).await?;
        println!("clear ended: {}", ev["data"]);
        let q = server.mod_lua_json(STATE).await?;
        println!("after clear: {}", server.mod_lua("local v = storage.v rcon.print(serpent.line({gunner = v.driver_is_gunner, ammo = v.get_inventory(defines.inventory.car_ammo).get_contents(), hp = v.health, at = v.position, gun = v.selected_gun_index}))").await?);
        check!("vehicle-seat", server.mod_lua("rcon.print(game.surfaces.nauvis.count_entities_filtered{type = 'turret', force = 'enemy', position = {60, 6}, radius = 20})").await?.trim() == "0", "the worms are dead: {ev}");
        check!(
            "vehicle-seat",
            ev["data"].to_string().contains("\"vehicle\""),
            "with the vehicle: {ev}"
        );
        check!(
            "vehicle-seat",
            q["pilot"] == json!(true) && q["pilot_drives"] == json!(true),
            "the pilot drives it again: {q}"
        );
    }

    if pick("3") {
        // 3. An ordinary character (what an offline player's is) and another engineer: taken, and named.
        for (who, seat) in [
            (
                "character",
                "local c = game.surfaces.nauvis.create_entity{name = 'character', position = {33, 0}, force = 'player'} storage.pilot.destroy() storage.v.set_driver(c) rcon.print(1)",
            ),
            (
                "Bolt",
                "storage.pilot.destroy() storage.v.set_driver(storage.engineers[storage.bolt].entity) rcon.print(1)",
            ),
        ] {
            server.mod_lua(STAGE).await?;
            if who == "Bolt" {
                println!("bolt: {}", modl(server, "storage.bolt = mod('engineer').create(0, game.surfaces.nauvis, game.forces.player, {x = 0, y = 10}, {1, 1, 1}, 'Bolt').id rcon.print(storage.bolt)").await?);
            }
            println!("seated: {}", server.mod_lua(seat).await?);
            server.mod_lua("game.surfaces.nauvis.create_entity{name = 'small-worm-turret', position = {60, 0}, force = 'enemy'} rcon.print(1)").await?;
            for (name, args) in [
                ("drive", json!({"x": -40, "y": 20, "vehicle": "car"})),
                (
                    "clear",
                    json!({"x": 60, "y": 0, "radius": 10, "vehicle": "car"}),
                ),
            ] {
                let before = jobs_so_far(&feed);
                let said = match tool(&feed.game, name, args).await {
                    Err(m) => m,
                    Ok(v) if v.get("started").is_some() => {
                        ended(server, &mut feed, name, 120.0, before)
                            .await?
                            .to_string()
                    }
                    Ok(v) => v.to_string(),
                };
                println!("{name} with {who} in it: {said}");
                check!(
                    "vehicle-seat",
                    said.contains("is taken") && said.contains(who),
                    "{name}: taken by {who}: {said}"
                );
            }
            server.mod_lua("local c = storage.v.get_driver() storage.v.set_driver(nil) if c and c.valid and not (storage.bolt and c == storage.engineers[storage.bolt].entity) then c.destroy() end rcon.print(1)").await?;
        }
    }

    if pick("4") {
        // 4. A mod swaps the car for another entity: the remembered name stays, and the plain kind is shown.
        server.mod_lua(STAGE).await?;
        tool(
            &feed.game,
            "memory",
            json!({"action": "vehicle", "name": "Bess", "x": 30, "y": 0}),
        )
        .await?;
        server.mod_lua("local old = storage.v local new = old.surface.create_entity{name = 't106-car-solid', position = old.position, force = old.force} \
        new.insert{name = 'coal', count = 40} \
        for name, fns in pairs(remote.interfaces) do if fns.on_entity_replaced then remote.call(name, 'on_entity_replaced', {old_entity = old, new_entity = new, old_entity_unit_number = old.unit_number, new_entity_unit_number = new.unit_number}) end end \
        storage.pilot.destroy() old.destroy() storage.v = new rcon.print(1)").await?;
        let got = tool(
            &feed.game,
            "memory",
            json!({"action": "get", "name": "Bess"}),
        )
        .await;
        println!("after the swap: {got:?}");
        let got: Value = got.unwrap_or(Value::Null);
        let text = got.to_string();
        check!(
            "vehicle-seat",
            text.contains("\"vehicle\":\"car\"") && !text.contains("t106-car-solid"),
            "Bess is still remembered, as a car: {text}"
        );
        let before = jobs_so_far(&feed);
        let started = tool(
            &feed.game,
            "drive",
            json!({"x": -20, "y": 0, "vehicle": "Bess"}),
        )
        .await;
        println!("drive Bess: {started:?}");
        check!(
            "vehicle-seat",
            started.is_ok(),
            "and driven by that name: {started:?}"
        );
        let ev = ended(server, &mut feed, "Bess", 300.0, before).await?;
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done") && ev["data"]["result"]["vehicle"] == json!("car"),
            "arrived, shown as a car: {ev}"
        );
    }

    if pick("4b") {
        // 4b. A swap under a running drive (the riders carried over, as the mod does it): the job goes on with the new car.
        server.mod_lua(STAGE).await?;
        let before = jobs_so_far(&feed);
        tool(
            &feed.game,
            "drive",
            json!({"x": -60, "y": 30, "vehicle": "car", "remote": false}),
        )
        .await?;
        wait_for(server, "under way", "rcon.print(tostring(storage.v.position.x < 15 and storage.v.get_passenger() == storage.pilot))").await?;
        server.mod_lua("local old = storage.v local new = old.surface.create_entity{name = 't106-car-solid', position = {old.position.x, old.position.y}, force = old.force} \
        new.orientation = old.orientation new.insert{name = 'coal', count = 40} local d, p = old.get_driver(), old.get_passenger() \
        for name, fns in pairs(remote.interfaces) do if fns.on_entity_replaced then remote.call(name, 'on_entity_replaced', {old_entity = old, new_entity = new, old_entity_unit_number = old.unit_number, new_entity_unit_number = new.unit_number}) end end \
        old.set_driver(nil) old.set_passenger(nil) old.destroy() new.set_driver(d) new.set_passenger(p) storage.v = new rcon.print(1)").await?;
        let ev = ended(server, &mut feed, "the drive across a swap", 300.0, before).await?;
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done"),
            "the drive went on in the new car: {ev}"
        );
        wait_for(server, "the pilot back", "rcon.print(tostring(storage.v.get_driver() == storage.pilot and (storage.v.position.x + 60) ^ 2 < 64))").await?;
        println!("swap under a drive: arrived, pilot back");
    }

    if pick("4c") {
        // 4c. Sent by remote with the autopilot in it: it is empty as far as that goes.
        server.mod_lua(STAGE).await?;
        server.mod_lua("storage.pilot.destroy() storage.v.destroy() local s = game.surfaces.nauvis local t = s.create_entity{name = 'tank', position = {30, 0}, force = 'player'} t.insert{name = 'coal', count = 20} storage.v = t \
        storage.pilot = s.create_entity{name = 't106-pilot', position = {34, 0}, force = 'player'} t.set_driver(storage.pilot) rcon.print(1)").await?;
        let before = jobs_so_far(&feed);
        let started = tool(
            &feed.game,
            "drive",
            json!({"x": -20, "y": 0, "vehicle": "tank", "remote": true}),
        )
        .await?;
        let ev = ended(server, &mut feed, "the remote trip", 300.0, before).await?;
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done")
                && ev["data"]["result"]["by"]
                    .as_str()
                    .is_some_and(|b| b.starts_with("remote")),
            "sent by remote: {started} {ev}"
        );
        println!("remote with a pilot: {}", ev["data"]["result"]);
    }

    if pick("4d") {
        // 4d. No mod at all: someone else drives a remembered car 200 tiles and gets out; still remembered, where it now stands.
        server.mod_lua(STAGE).await?;
        server
            .mod_lua("storage.pilot.destroy() storage.v.teleport({30, 30}) rcon.print(1)")
            .await?;
        tool(
            &feed.game,
            "memory",
            json!({"action": "vehicle", "name": "Old", "x": 30, "y": 30}),
        )
        .await?;
        server.mod_lua("local c = game.surfaces.nauvis.create_entity{name = 'character', position = {33, 30}, force = 'player'} storage.other = c storage.v.set_driver(c) storage.v.orientation = 0.75 \
        storage.v.riding_state = {acceleration = defines.riding.acceleration.accelerating, direction = defines.riding.direction.straight} rcon.print(1)").await?;
        wait_for(server, "200 tiles", "if storage.v.position.x < -90 then storage.v.speed = 0 storage.v.set_driver(nil) storage.other.destroy() storage.v.teleport({-170, 30}) rcon.print('true') end").await?;
        let got = tool(
            &feed.game,
            "memory",
            json!({"action": "get", "name": "Old"}),
        )
        .await?;
        check!(
            "vehicle-seat",
            got["position"]["x"]
                .as_f64()
                .is_some_and(|x| (x + 170.0).abs() < 1.0),
            "still remembered, at its new place: {got}"
        );
        println!("driven away by another: {got}");
    }

    if pick("6") {
        // 6. arm: a car with an autopilot in it (here its hidden stand-in) is served like an empty one, by its plain name; with
        // someone in it, who.
        server.mod_lua(STAGE).await?;
        server.mod_lua("local e = storage.engineers[0].entity storage.v.destroy() \
            local v = e.surface.create_entity{name = 't106-car-solid', position = {5, 0}, force = e.force} v.insert{name = 'coal', count = 5} storage.v = v \
            storage.pilot.teleport({8, 0}) v.set_driver(storage.pilot) e.clear_items_inside() e.insert{name = 'firearm-magazine', count = 100} rcon.print(1)").await?;
        let armed = tool(&feed.game, "defense", json!({"action": "arm"})).await?;
        println!("arm with a pilot: {armed}");
        let q = server.mod_lua_json(STATE).await?;
        let said = armed["vehicles"].to_string();
        check!(
            "vehicle-seat",
            said.contains("car at") && !said.contains("t106") && q["pilot_drives"] == json!(true),
            "its guns are loaded, the pilot stays: {armed} {q}"
        );
        server.mod_lua("local c = game.surfaces.nauvis.create_entity{name = 'character', position = {8, 3}, force = 'player'} storage.pilot.destroy() storage.v.set_driver(c) storage.other = c rcon.print(1)").await?;
        let armed = tool(&feed.game, "defense", json!({"action": "arm"})).await?;
        println!("arm with someone in it: {armed}");
        let text = armed.to_string();
        check!(
            "vehicle-seat",
            text.contains("is taken") && text.contains("a character"),
            "taken, and by whom: {armed}"
        );
        server
            .mod_lua("storage.v.set_driver(nil) storage.other.destroy() rcon.print(1)")
            .await?;
    }

    if pick("7") {
        // 7. A goal that can't be stood on (water): it goes to the nearest free spot and says so.
        server.mod_lua(STAGE).await?;
        server.mod_lua("storage.pilot.destroy() local t = {} for x = -46, -34 do for y = 14, 26 do t[#t+1] = {name = 'water', position = {x, y}} end end game.surfaces.nauvis.set_tiles(t) rcon.print(1)").await?;
        let before = jobs_so_far(&feed);
        tool(
            &feed.game,
            "drive",
            json!({"x": -40, "y": 20, "vehicle": "car", "remote": false}),
        )
        .await?;
        let ev = ended(server, &mut feed, "a goal on water", 300.0, before).await?;
        println!("goal on water: {}", ev["data"]);
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done") && ev["data"]["result"]["goal_moved"].is_string(),
            "arrived beside it, saying so: {ev}"
        );
    }

    if pick("seatbeside") {
        // It only rides along beside a driver (only another mod can seat it so): told to walk, it leaves its own seat alone.
        server.mod_lua(STAGE).await?;
        server.mod_lua("local e = storage.engineers[0].entity e.teleport({29, 0}) storage.v.set_passenger(e) rcon.print(1)").await?;
        let q = server.mod_lua_json(STATE).await?;
        check!(
            "vehicle-seat",
            q["in_it"] == json!(true) && q["pilot_drives"] == json!(true),
            "it rides beside the driver: {q}"
        );
        let before = jobs_so_far(&feed);
        tool(&feed.game, "walk_to", json!({"x": -10, "y": 0})).await?;
        let ev = ended(
            server,
            &mut feed,
            "the walk from the passenger's seat",
            120.0,
            before,
        )
        .await?;
        let q = server.mod_lua_json(STATE).await?;
        let at = server
            .mod_lua("rcon.print(storage.engineers[0].entity.position.x)")
            .await?;
        println!("beside a driver, told to walk: {q}, at x {}", at.trim());
        check!(
            "vehicle-seat",
            q["pilot_drives"] == json!(true) && q["in_it"] == json!(false),
            "the driver stays, it is out: {q}"
        );
        check!(
            "vehicle-seat",
            ev["kind"] == json!("job_done") && at.trim().parse::<f64>().is_ok_and(|x| x < 0.0),
            "and it walked there: {ev}, at x {at}"
        );
    }

    if pick("5") {
        // 5. (Last: it ends with the engineer killed.) Already at the wheel: thrown out, killed, and the car destroyed. The pilot goes back to its seat or goes with the car.
        for (what, code) in [
            ("thrown out", "storage.v.set_driver(nil)"),
            ("car destroyed", "storage.v.die()"),
            ("killed", "storage.engineers[0].entity.die()"),
        ] {
            server.mod_lua(STAGE).await?;
            tool(&feed.game, "drive", json!({"vehicle": "car"})).await?;
            wait_for(server, "in the seat", "local e = storage.engineers[0].entity rcon.print(tostring(e.vehicle == storage.v and storage.pilot.vehicle == storage.v and storage.v.get_passenger() == storage.pilot))").await?;
            server.mod_lua(&format!("{code} rcon.print(1)")).await?;
            let want = if what == "car destroyed" {
                "rcon.print(tostring(not (storage.pilot.valid and not storage.pilot.vehicle)))"
            } else {
                "rcon.print(tostring(storage.pilot.valid and storage.v.valid and storage.v.get_driver() == storage.pilot and not storage.v.get_passenger() and storage.v.driver_is_gunner == false))"
            };
            wait_for(server, what, want).await?;
            println!("pilot after the engineer is {what}: in place");
        }
    }
    Ok(())
}

//! The last save point of the made world: a joiner arrives while several long jobs are under way, each on its own ground so they
//! don't disturb each other: an engineer arming from a chest a walk away, one driving a car, one clearing a nest with its turrets
//! down, one fetching the parts of a destroyed car's replacement, and, with Space Age, one aboard a ship between two planets. Besides
//! matching the warm server, each has to go on after the load. Its engineers are its own (31 arms, 32 drives, 33 clears, 34
//! replaces, 35 flies): one of an earlier point may have died in the fight.

use super::{Run, tick_of, tool};
use crate::game::Game;
use crate::server::Server;
use crate::suites::travel_flight::{SCHEDULE, SHIP, silo_ready};
use crate::suites::util::{modj, space_age};
use crate::{R, check};
use serde_json::{Value, json};

/// The fight of the point before is over and nobody has anything left to do; flat grass where each state goes.
const QUIET: &str = concat!(
    "local s = game.surfaces[1] s.peaceful_mode = false s.request_to_generate_chunks({0, 0}, 16) s.force_generate_chunk_requests() ",
    "for _, x in pairs(game.surfaces) do for _, e in pairs(x.find_entities_filtered{force = 'enemy'}) do e.destroy() end end ",
    "for _, e in pairs(s.find_entities_filtered{name = {'artillery-turret', 'gun-turret', 'artillery-projectile', 'artillery-flare'}}) do e.destroy() end ",
    "local function flat(x1, y1, x2, y2) for _, e in pairs(s.find_entities_filtered{area = {{x1, y1}, {x2, y2}}}) do if e.type ~= 'character' then e.destroy() end end ",
    "local t = {} for x = x1, x2 do for y = y1, y2 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) end ",
    // (The car it has to replace takes research the earlier points never did.)
    "for _, n in ipairs({'steel-processing', 'engine', 'automobilism'}) do game.forces.player.technologies[n].researched = true end ",
    // Arming, driving, clearing, replacing.
    "flat(-230, 20, -80, 60) flat(-40, 180, 460, 220) flat(-40, -270, 40, -160) flat(-240, 130, -80, 170) rcon.print('ok')",
);

/// What each job is at, to tell that it went on.
const SAMPLE: &str = concat!(
    "local function sample() local s = game.surfaces[1] ",
    "local function job(id) local r = storage.engineers[id] return r and r.job and r.job.kind or '-' end ",
    "local function x(id) local e = storage.engineers[id].entity return e and e.valid and e.position.x or 0 end ",
    "local o = {failed = 0} for _, e in ipairs(storage.events) do if e.kind == 'job_failed' and e.engineer > 30 then o.failed = o.failed + 1 end end ",
    "o.arm = {job = job(31), x = x(31)} ",
    "local car = s.find_entities_filtered{name = 'car', area = {{-40, 180}, {460, 220}}}[1] o.drive = {job = job(32), x = car and car.position.x or 0} ",
    "local function there(filter) filter.area = {{-40, -270}, {40, -160}} return s.count_entities_filtered(filter) end ",
    "o.clear = {job = job(33), nests = there{type = 'unit-spawner'}, turrets = there{name = 'gun-turret'}} ",
    "o.replace = {pending = mod('memory').replacing(storage.engineers[34]) ~= nil, job = job(34), x = x(34), begun = (storage.engineers[34].job or {}).begun or 0} ",
    "for _, p in pairs(game.forces.player.platforms) do o.trip = {job = job(35), flying = p.space_connection ~= nil, way = p.distance or 0} end ",
    "return o end ",
);

/// All of them under way at once (an expression for the save point, on top of `SAMPLE`).
fn under_way() -> String {
    let trip = if space_age() {
        " and o.trip.flying and o.trip.job == 'travel'"
    } else {
        ""
    };
    format!(
        "(function() {SAMPLE} local o = sample() local d = storage.engineers[32].entity \
         return o.arm.job ~= '-' and storage.engineers[31].entity.walking_state.walking and o.drive.job ~= '-' \
         and d.vehicle ~= nil and d.vehicle.speed ~= 0 and o.clear.job == 'clear' \
         and o.clear.turrets > 0 \
         and o.replace.pending and o.replace.job ~= '-'{trip} end)()"
    )
}

/// What didn't go on between the save and the joiner's last tick.
fn stopped(before: &Value, after: &Value) -> Vec<String> {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let mut out = vec![];
    let mut must = |ok: bool, what: &str| {
        if !ok {
            out.push(what.to_string());
        }
    };
    must(after["failed"] == before["failed"], "a job failed");
    must(
        n(&after["arm"]["x"]) < n(&before["arm"]["x"]) - 10.0,
        "arming: no nearer its chest",
    );
    must(
        n(&after["drive"]["x"]) > n(&before["drive"]["x"]) + 20.0,
        "driving: the car is no farther",
    );
    must(
        after["clear"]["job"] == "clear"
            || (n(&after["clear"]["nests"]) == 0.0 && n(&after["clear"]["turrets"]) == 0.0),
        "clearing: the job is gone with a nest standing or its turrets left out",
    );
    must(
        after["replace"]["pending"] == false
            || (after["replace"]["begun"] == before["replace"]["begun"]
                && n(&after["replace"]["x"]) < n(&before["replace"]["x"]) - 10.0),
        "replacing: no car, and the job fetching its parts didn't go on",
    );
    if space_age() {
        must(
            after["trip"]["job"] == "travel" && after["trip"]["way"] != before["trip"]["way"],
            "the trip: its job is gone or the ship is where it was",
        );
    }
    out
}

/// Engineer `id` of its own at `at`, and the app that drives it.
async fn hand(a: &Server, id: i64, at: (f64, f64)) -> R<Game> {
    let app = a.game(&format!("join-way{id}"));
    app.test_engineer(id, id, Some("Crew"), Some(at)).await?;
    app.call("test_pair", json!({"owner": id})).await?;
    Ok(app)
}

/// A ship over Nauvis, a silo by it, and an engineer that rides up and is sent to Vulcanus.
async fn set_off(a: &Server) -> R<()> {
    let built = a
        .lua(
            &[
                "local s = game.surfaces[1] local f = game.forces.player f.research_all_technologies() game.speed = 10 ",
                "for _, e in pairs(s.find_entities_filtered{area = {{40, -110}, {90, -60}}}) do if e.type ~= 'character' then e.destroy() end end ",
                "local t = {} for x = 40, 90 do for y = -110, -60 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) ",
                "local eei = s.create_entity{name = 'electric-energy-interface', position = {60, -68}, force = f} eei.power_production = 100000000 / 60 eei.electric_buffer_size = 1000000000 ",
                "s.create_entity{name = 'substation', position = {60, -74}, force = f} s.create_entity{name = 'rocket-silo', position = {70, -82}, force = f} ",
                SHIP,
                SCHEDULE,
                "rcon.print(th.valid and p.hub.valid and 'ok' or 'no ship')",
            ]
            .concat(),
        )
        .await?;
    check!("join/setup", built.trim() == "ok", "the ship: {built}");
    let app = hand(a, 35, (56.0, -82.0)).await?;
    // (A new one's starting things would have to be stowed before it boards: none.)
    modj(
        a,
        "storage.engineers[35].entity.clear_items_inside() rcon.print('{}')",
    )
    .await?;
    silo_ready(a).await?;
    tool(&app, "travel", json!({"to": "Flyer"})).await?;
    a.until("the engineer aboard", 300.0, async || {
        let v = a
            .mod_lua(
                "local r = storage.engineers[35] rcon.print(tostring(r.travel and r.travel.stage))",
            )
            .await?;
        Ok((v.trim() == "aboard").then_some(()))
    })
    .await?;
    // (Fuel for the whole of the save point; nothing may feed it by script, which a loading server wouldn't have.)
    a.lua("storage.th.insert_fluid{name = 'thruster-fuel', amount = 2000} storage.th.insert_fluid{name = 'thruster-oxidizer', amount = 2000} rcon.print(1)")
        .await?;
    tool(&app, "memory", json!({"action": "ship", "name": "Flyer"})).await?;
    tool(&app, "travel", json!({"to": "vulcanus", "fly": true})).await
}

pub(super) async fn point(run: &Run<'_>, a: &Server) -> R<()> {
    if !run.only.take("on-the-way") {
        return Ok(());
    }
    // (As chat's "stop", whoever of them is still alive: their goals too, or their crafting and walking go on into these.)
    modj(a, "for _, id in ipairs(mod('util').engineer_order()) do mod('goals').pause_all(storage.engineers[id]) end rcon.print('{}')").await?;
    for app in ["join-app", "join-app2", "join-app3", "join-app4"] {
        a.game(app).tool("stop", json!({"crafting": true})).await?;
    }
    a.game("join-app").test_keep_busy(false).await?;
    if space_age() {
        a.mod_lua("mod('bridge_chat').set_busy(12, false) rcon.print('ok')")
            .await?;
    }
    let said = a.lua(QUIET).await?;
    check!("join/setup", said.trim() == "ok", "flat ground: {said}");
    if space_age() {
        set_off(a).await?;
    }
    a.lua("game.speed = 1 rcon.print(1)").await?;

    // Replacing: its car is destroyed, and what a new one takes (engine units are no hand's work) is in its chest a walk away.
    let app = hand(a, 34, (-100.0, 150.0)).await?;
    modj(a, "local r = storage.engineers[34] local e = r.entity e.clear_items_inside() local c = game.surfaces[1].create_entity{name = 'steel-chest', position = {-230.5, 150.5}, force = e.force} for _, i in ipairs({{'engine-unit', 8}, {'iron-plate', 40}, {'steel-plate', 10}}) do c.insert{name = i[1], count = i[2]} end mod('memory').designate(r, c, 'storage') r.own_view = nil game.surfaces[1].create_entity{name = 'car', position = {-94, 150}, force = e.force} rcon.print('{}')").await?;
    tool(
        &app,
        "memory",
        json!({"action": "vehicle", "x": -94, "y": 150, "name": "my car"}),
    )
    .await?;
    tool(
        &app,
        "memory",
        json!({"action": "order", "text": "if your car breaks, make a new one", "name": "my car", "replace": "same"}),
    )
    .await?;
    modj(a, "storage.ai_turn = {} mod('memory').vehicle(storage.engineers[34], 'my car').entity.die() rcon.print('{}')").await?;

    // Clearing: turrets and ammo in its pack, a nest a short way off.
    let app = hand(a, 33, (0.0, -180.0)).await?;
    modj(a, "local e = storage.engineers[33].entity e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} for _, i in ipairs({{'submachine-gun', 1}, {'piercing-rounds-magazine', 200}, {'gun-turret', 12}, {'firearm-magazine', 200}}) do e.insert{name = i[1], count = i[2]} end for _, x in ipairs({-6, 6}) do game.surfaces[1].create_entity{name = 'biter-spawner', position = {x, -235}, force = 'enemy'} end rcon.print('{}')").await?;
    tool(&app, "clear", json!({"x": 0, "y": -235})).await?;

    // Arming: nothing in its pack, everything in its chest a walk away.
    let app = hand(a, 31, (-90.0, 40.0)).await?;
    modj(a, "local r = storage.engineers[31] local e = r.entity e.clear_items_inside() local c = game.surfaces[1].create_entity{name = 'steel-chest', position = {-220.5, 40.5}, force = e.force} for _, i in ipairs({{'submachine-gun', 1}, {'piercing-rounds-magazine', 100}, {'heavy-armor', 1}}) do c.insert{name = i[1], count = i[2]} end mod('memory').designate(r, c, 'storage') r.own_view = nil rcon.print('{}')").await?;
    tool(&app, "defense", json!({"action": "arm"})).await?;

    // Driving: a fuelled car beside it and a long way to go.
    let app = hand(a, 32, (-20.0, 200.0)).await?;
    modj(a, "local e = storage.engineers[32].entity local car = game.surfaces[1].create_entity{name = 'car', position = {-16, 200}, force = e.force, direction = defines.direction.east} car.insert{name = 'coal', count = 40} rcon.print('{}')").await?;
    tool(&app, "drive", json!({"x": 440, "y": 200})).await?;

    let t = tick_of(a).await?;
    run.ticks.set(600);
    let when = format!("game.tick >= {} and {}", t + 2, under_way());
    let Some((before, after)) = run.sampled(a, "on-the-way", &when, SAMPLE).await? else {
        return Ok(());
    };
    println!("  on-the-way at the save: {before}\n  the joiner 600 ticks on: {after}");
    let stopped = stopped(&before, &after);
    check!(
        "join/on-the-way",
        stopped.is_empty(),
        "each job goes on after the load: {stopped:?}"
    );
    Ok(())
}

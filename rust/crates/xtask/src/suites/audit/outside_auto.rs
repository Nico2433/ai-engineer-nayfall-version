//! The outside audit of `auto/` and `crew/`: a vehicle's replacement, two speakers' requests, and (with a mod's burner drill and
//! turret) what the survey and the clearing of a plan's ground do with them.
use super::walks::{CLEAR, at_once};
use super::{HEAD, wanted};
use crate::R;
use crate::server::Server;
use crate::suites::util::modl;
use std::time::Duration;

/// An order for a new tank, its tank destroyed.
macro_rules! lost_tank {
    ($rest:literal) => {
        concat!(
            "rec.memory = nil local m = mod('memory') local t = put('tank', 8, 8) m.set_vehicle(rec, t, 'my tank') ",
            "m.add(rec, 'order', 'get me a new one', 'my tank', 'same') t.die() assert(m.replacing(rec), 'no order') ",
            $rest
        )
    };
}

pub(super) async fn run(server: &Server) -> R<()> {
    // The replacement's job is the order's: the owner's switch for keep-busy leaves it, and its failure is told by the order.
    at_once(
        server,
        "replace_job",
        lost_tank!(
            "e.insert{name = 'tank', count = 1} mod('replace').tick() assert(rec.job and rec.job.kind == 'place', 'no job') \
             local auto = rec.job.auto mod('autopilot').switch(0, true) mod('autopilot').switch(0, false) assert(rec.job, 'dropped with keep-busy off') \
             for _ = 1, 6 do mod('autopilot').finished(rec, {auto = auto, describe = 'placing a tank'}, false, 'no room there') end \
             local fails, missing = serpent.line(rec.auto.fails), m.replacing(rec).pending.missing \
             mod('jobs').stop(rec) rec.memory = nil e.clear_items_inside() \
             assert(fails == serpent.line({}), 'counted as a build order step: ' .. fails) assert(missing, 'the order does not say why')"
        ),
    )
    .await?;
    // Six vehicles remembered, one of them only driven: the new tank takes that one's place.
    at_once(
        server,
        "six_vehicles",
        lost_tank!(
            "for i = 1, 5 do m.set_vehicle(rec, put('car', -30 + 8 * i, -12), 'car ' .. i) end m.drove(rec, put('car', -30, 12)) \
             local new = put('tank', 0, 12) local ok, err = pcall(mod('replace').placed, rec, new) \
             local v, owed = m.vehicle(rec, 'my tank'), m.replacing(rec) rec.memory = nil \
             assert(ok, serpent.line(err)) assert(v and v.entity == new and not owed, 'not taken up')"
        ),
    )
    .await?;
    // What a guest says between two messages of the owner's makes none of the owner's pings old and drops none of their places.
    at_once(
        server,
        "speakers_apart",
        "local marks = mod('marks') local me, other = rec.owner, rec.owner + 5 \
         storage.msg_tick, storage.request_since, storage.request_points = {[0] = game.tick - 100}, nil, {} \
         storage.pings = {[0] = {{by = 'Owner', index = me, force = f.name, x = 3, y = 3, surface = s.name, tick = game.tick - 50}}} \
         local function has(x) for _, p in ipairs(marks.current(0)) do if p.x == x then return true end end return false end \
         marks.annotate(0, other, 'hello') local said = marks.annotate(0, me, 'go there') local pinged = has(3) \
         marks.annotate(0, me, 'the chest at (20, 20)') marks.annotate(0, other, 'hi') local kept = has(20) \
         storage.msg_tick, storage.request_since, storage.request_points, storage.pings = nil, nil, nil, nil \
         assert(said:find('NEW ping', 1, true) and pinged, 'the ping is taken for an old one: ' .. said) assert(kept, 'the place named is dropped')",
    )
    .await
}

pub(super) async fn modded(server: &Server) -> R<()> {
    // A burner drill that drops into a furnace is refuelled, whatever it is called.
    at_once(
        server,
        "burner_fed",
        "for x = -7, -4 do for y = -2, 1 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 100} end end \
         local kiln = put('stone-furnace', -3, 0) \
         local d = s.create_entity{name = 'aie-test-burner', position = {-5, 0}, direction = defines.direction.east, force = f} \
         for _, x in ipairs({d, kiln}) do rec.built[x.unit_number] = x mod('core.built').add(rec, x) end \
         assert(mod('core.proto').drill_target(d) == kiln, 'it drops into something else') \
         local w = mod('autopilot_survey').survey(rec) local found = false for _, x in ipairs(w.burners) do found = found or x == d end \
         assert(found, 'not among the burners')",
    )
    .await?;
    // A turret in a plan's way goes up again as the item that places it.
    at_once(
        server,
        "turret_item",
        "local t = put('aie-test-turret', 8, 8) rec.built[t.unit_number] = t mod('core.built').add(rec, t) \
         local steps = mod('autopilot_footprint').clear_way(rec, {{action = 'place', item = 'assembling-machine-1', x = 8.5, y = 8.5}}, \
           {{'assembling-machine-1', {position = {x = 8.5, y = 8.5}}}}) \
         local items = {} for _, st in ipairs(steps) do items[#items + 1] = tostring(st.item) end local said = table.concat(items, ' ') \
         assert(said:find('aie-test-turret-item', 1, true), 'places: ' .. said)",
    )
    .await
}

/// The force's production on, the far ground flat and empty, and a chest of 100 `item` at (300, 0).
macro_rules! far_chest {
    ($rest:literal) => {
        concat!(
            "settings.global['ai-engineer-use-force-production'] = {value = true} rec.memory, rec.put_away = nil, nil ",
            "s.request_to_generate_chunks({300, 0}, 2) s.force_generate_chunk_requests() ",
            "for _, x in pairs(s.find_entities_filtered{area = {{280, -20}, {320, 20}}}) do x.destroy() end ",
            "for x = 290, 310 do for y = -6, 6 do s.set_tiles{{name = 'grass-1', position = {x, y}}} end end ",
            $rest
        )
    };
}

/// A chest its owner gave to build from.
const FAR_GIVEN: &str = far_chest!(
    "local c = put('wooden-chest', 300.5, 0.5) assert(c.insert{name = 'inserter', count = 100} == 100) mod('memory').designate(rec, c, 'build') \
     mod('base_supply').available(rec, 'iron-plate')"
);

/// A chest an arm fills off a belt: the force's production.
const FAR_FORCE: &str = far_chest!(
    "put('transport-belt', 298.5, 0.5) put('burner-inserter', 299.5, 0.5).direction = defines.direction.west \
     local c = put('wooden-chest', 300.5, 0.5) assert(c.insert{name = 'iron-stick', count = 100} == 100) mod('base_supply').available(rec, 'iron-plate')"
);

/// A chest an arm fills and another takes from to a machine that wants the item, with fewer in it than are held back.
const SHORT: &str = r#"settings.global['ai-engineer-use-force-production'] = {value = true} rec.memory, rec.put_away = nil, nil
    put('transport-belt', 8.5, 0.5) put('burner-inserter', 9.5, 0.5).direction = defines.direction.west
    local c = put('wooden-chest', 10.5, 0.5) assert(c.insert{name = 'iron-gear-wheel', count = 60} == 60)
    put('burner-inserter', 11.5, 0.5).direction = defines.direction.west put('assembling-machine-1', 13.5, 0.5).set_recipe('transport-belt')
    mod('base_supply').available(rec, 'iron-plate')"#;

/// What a bill counts of `ITEM` (`to_hand`, and `supply.have`), what the take brings for 50 and what `get_items` then does.
const MEASURE: &str = r#"local ok, _, took = pcall(mod('supply').take_steps, rec, ITEM, 50, nil, {row = 'build'})
    local bill, have = mod('autopilot').to_hand(rec)(ITEM, false, 50), mod('supply').have(rec, 'build')(ITEM, 50)
    local action, why = mod('jobs').get_items(rec, {{ITEM, 50}}, 'it')
    local does = action and (action.describe .. ' ' .. serpent.line(action.args, {comment = false})) or mod('words.init').say(why)
    mod('jobs').stop(rec)
    rcon.print(helpers.table_to_json({bill = bill, have = have, take = ok and took or 'unread', does = does, unread = not ok or why ~= nil and why.because ~= nil and why.because.code == 'base_unread'}))"#;

/// The numbers for `item`, once the ground of `setup` has been looked through.
async fn measured(server: &Server, name: &str, setup: &str, item: &str) -> R<serde_json::Value> {
    let out = modl(server, &format!("{HEAD}{CLEAR}{setup} rcon.print('ok')")).await?;
    crate::check!("audit", out.trim() == "ok", "{name}: {out}");
    // (The index the far places are read from is up to a minute old.)
    tokio::time::sleep(Duration::from_secs(70)).await;
    let measure = MEASURE.replace("ITEM", item);
    server
        .until_every(name, 60.0, Duration::from_millis(300), async || {
            let out = modl(server, &format!("{HEAD}{measure}")).await?;
            let seen: serde_json::Value =
                serde_json::from_str(out.trim()).map_err(|x| format!("{x}: {out}"))?;
            Ok((seen["unread"] != true).then_some(seen))
        })
        .await
}

/// A bill counts with `to_hand`; what the take then brings has to be that.
pub(super) async fn at_hand(server: &Server) -> R<()> {
    if wanted("bill_left") {
        let seen = measured(server, "bill_left", FAR_GIVEN, "'inserter'").await?;
        println!("BILL_LEFT {seen}");
        let does = seen["does"].as_str().unwrap_or_default();
        crate::check!(
            "audit",
            seen["bill"] == 0 && seen["take"] == 0,
            "bill_left: the bill counts what the take leaves: {seen}"
        );
        crate::check!(
            "audit",
            does.contains("100 inserter") && does.contains("farther"),
            "bill_left: why they are left isn't said: {seen}"
        );
        println!("ok bill_left");
    }
    if wanted("bill_missing") {
        let seen = measured(server, "bill_missing", FAR_FORCE, "'iron-stick'").await?;
        println!("BILL_MISSING {seen}");
        let does = seen["does"].as_str().unwrap_or_default();
        crate::check!(
            "audit",
            seen["bill"] == 50 && seen["take"] == 50,
            "bill_missing: the take brings what the bill says is missing: {seen}"
        );
        crate::check!(
            "audit",
            does.starts_with("it: ") && does.contains("300.5"),
            "bill_missing: get_items doesn't go for them: {seen}"
        );
        println!("ok bill_missing");
    }
    if wanted("bill_off") {
        // With the force's production off it asks, and doesn't walk there.
        let off = FAR_FORCE.replace("{value = true}", "{value = false}");
        let seen = measured(server, "bill_off", &off, "'iron-stick'").await?;
        println!("BILL_OFF {seen}");
        let does = seen["does"].as_str().unwrap_or_default();
        crate::check!(
            "audit",
            seen["bill"] == 0
                && seen["take"] == 0
                && !does.contains("collect")
                && does.contains("not mine to take"),
            "bill_off: {seen}"
        );
        println!("ok bill_off");
    }
    if wanted("bill_short") {
        // A chest holding less than is held back of it gives nothing, and takes nothing off what another gives.
        let out = modl(server, &format!("{HEAD}{CLEAR}{SHORT} rcon.print('ok')")).await?;
        crate::check!("audit", out.trim() == "ok", "bill_short: {out}");
        tokio::time::sleep(Duration::from_secs(70)).await;
        let seen = server
            .until_every("bill_short", 60.0, Duration::from_millis(300), async || {
                let out = modl(server, &format!("{HEAD} storage.base_supply = nil local u = mod('supply').by_index(rec, 'iron-gear-wheel') rcon.print(u)")).await?;
                Ok(out.trim().parse::<i64>().ok())
            })
            .await?;
        println!("BILL_SHORT {seen}");
        crate::check!(
            "audit",
            seen == 0,
            "bill_short: a chest below what it keeps counts {seen}"
        );
        println!("ok bill_short");
    }
    Ok(())
}

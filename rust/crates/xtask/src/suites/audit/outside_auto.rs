//! The outside audit of `auto/` and `crew/`: a vehicle's replacement, two speakers' requests, and (with a mod's burner drill and
//! turret) what the survey and the clearing of a plan's ground do with them.
use super::walks::at_once;
use crate::R;
use crate::server::Server;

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

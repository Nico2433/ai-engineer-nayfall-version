//! The audit's cases of waits: something counts as "being made" only while it is, and a wait that comes no nearer is
//! looked at again.
use super::{HEAD, case};
use crate::R;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// A clean patch with copper ore under the engineer's feet and no belt of the base: `held(f)` a furnace holding one plate
/// (its drill's ore gone), and an iron furnace at work beside it.
const DRY: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({-10, 0})
    local was, built = rec.auto, rec.built
    rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
    local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
    for x = 6, 9 do for y = 6, 9 do s.create_entity{name = "copper-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end
    own("burner-mining-drill", -2, -2) -- (nothing left under it)
    local dry = own("stone-furnace", -2, 0) dry.get_output_inventory().insert{name = "copper-plate", count = 1}
    local iron = own("stone-furnace", 3, 0) iron.insert{name = "coal", count = 5} iron.insert{name = "iron-ore", count = 20}
    storage.t_was, storage.t_built = was, built
    "#;

/// What the next call asks with, the furnaces at work by now.
const ASK: &str = r#"local was, built = storage.t_was, storage.t_built
    local AP = mod('autopilot')
    local function ask() return AP.get_items(rec, AP.survey(rec), {{"copper-plate", 74}}, "x") end
    local dry = s.find_entities_filtered{name = "stone-furnace", position = {-2, 0}, radius = 0.5}[1]
    "#;

async fn dry_case(server: &Server, name: &str, set: &str, ask: &str) -> R<()> {
    if !super::wanted(name) {
        return Ok(());
    }
    modl(
        server,
        &format!("{HEAD} {} rcon.print('')", [DRY, set].concat()),
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(server, name, &[ASK, ask].concat()).await
}

/// A plate held by a furnace that has nothing to smelt is stock to take, not copper being made: the plate is taken, and
/// with it gone the copper is seen to (keep-busy waited for 73 more for good, other furnaces at work).
pub(super) async fn held_plate(server: &Server) -> R<()> {
    dry_case(
        server,
        "held_plate",
        "",
        r#"local a, why = ask()
        assert(a, "waits on a held plate: " .. tostring(why))
        assert(serpent.line(a):find("copper-plate", 1, true), "the plate held is taken: " .. serpent.line(a))
        dry.get_output_inventory().clear()
        a, why = ask()
        assert(a, "nothing makes copper and nothing is done: " .. tostring(why))
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
    )
    .await
}

/// A furnace with ore and no fuel counts as about to smelt, so the plates are waited for; when the wait comes no nearer in
/// a few minutes it is looked at again and the plates are got some other way.
pub(super) async fn long_wait(server: &Server) -> R<()> {
    dry_case(
        server,
        "long_wait",
        r#"dry.get_output_inventory().clear() dry.insert{name = "copper-ore", count = 5}"#,
        r#"local a, why = ask()
        assert(not a and why:find("waiting for 74 more", 1, true), "it waits for the furnace: " .. serpent.line({a, why}))
        for _, x in pairs(rec.auto.waits or {}) do x.since = x.since - 4 * 3600 end
        a, why = ask()
        assert(a, "still waiting with nothing nearer: " .. tostring(why))
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
    )
    .await
}

/// A drill and chest that can't be planned yet (the hands are crafting) isn't one that can't be: it is asked again.
pub(super) async fn not_yet(server: &Server) -> R<()> {
    case(
        server,
        "not_yet",
        &[
            DRY,
            r#"for x = -9, -6 do for y = 6, 9 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end
        e.insert{name = "iron-plate", count = 40} e.insert{name = "stone", count = 20} e.insert{name = "wood", count = 10} e.insert{name = "coal", count = 60}
        rec.auto.hand_mined = {stone = 3}
        local jobs = mod('jobs') local from_patch = jobs.from_patch
        jobs.from_patch = function() return true end -- (the flat test map places no ore of its own)
        local AP = mod('autopilot')
        e.begin_crafting{recipe = "iron-gear-wheel", count = 5}
        local a = AP.recurring_outlet(rec, AP.survey(rec), "stone")
        assert(not a, "built while the hands craft: " .. serpent.line(a))
        assert(not (rec.auto.outlet_fails or {}).stone, "a wait was taken for a failure")
        while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 100} end
        e.insert{name = "burner-mining-drill", count = 1} e.insert{name = "wooden-chest", count = 1}
        a = AP.recurring_outlet(rec, AP.survey(rec), "stone")
        jobs.from_patch = from_patch
        assert(a, "the outlet isn't tried again")
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
        ]
        .concat(),
    )
    .await
}

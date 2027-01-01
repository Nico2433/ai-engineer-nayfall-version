//! Questions that had a second answer (lists-last, B1-B3): each scene is what a player sees where the two differ.
use super::{HEAD, case};
use crate::R;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// A belt line whose fuel chest the player upgraded is still filled, and nothing says it's gone.
pub(super) async fn upgraded_fuel_chest(server: &Server) -> R<()> {
    case(
        server,
        "upgraded_fuel_chest",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) e.clear_items_inside() e.teleport({0, 0}) e.insert{name = "coal", count = 50}
        local kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}
        local chest = put("steel-chest", 3.5, 3.5)
        local goal = {id = "g1", kind = "automate", item = "iron-plate", recipe = "iron-plate", rate = 15, surface = s.name, origin = "PLAYER",
          status = "COMPLETE", made = 0, units = {}, samples = {}, tasks = {}, trace = {}, kit = kit,
          line = {mode = "belt", fuel = "coal", furnace = "stone-furnace", recipe = "iron-plate"},
          block = {placed = true, kit = kit, belt = {fuel_chest = {x = 3.5, y = 3.5}, drills = {}, furnaces = {}, belts = {}, chests = {}, outs = {}, feeds = {}}}}
        local a, why = mod('cells').decide(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H)
        local said = serpent.line({a and a.describe, why and mod('words.init').say(why), goal.belt_problem})
        assert(not (goal.belt_problem or ""):find("NO_FUEL_CHEST", 1, true), "an upgraded chest is called gone: " .. said)
        assert(a and a.describe == "filling the iron-plate line's fuel chest", "it isn't filled: " .. said)
        chest.destroy() e.clear_items_inside()"#,
    )
    .await
}

/// What lies in the landing pad is had: the research that asked for it is tried, not asked for again.
pub(super) async fn pad_import(server: &Server) -> R<()> {
    case(
        server,
        "pad_import",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) e.clear_items_inside() e.teleport({0, 0})
        local was = settings.global["ai-engineer-use-force-production"].value
        settings.global["ai-engineer-use-force-production"] = {value = true}
        local pad = put("cargo-landing-pad", 12, 12) pad.insert{name = "iron-plate", count = 100}
        -- (Built by script, so no event: told as one would, or a list an earlier case left says there is no pad.)
        mod('base_supply').pads_changed(pad)
        storage.base_index = nil
        local tech = f.technologies["automation-science-pack"] tech.researched = false
        local auto = rec.auto rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        local a, why, stuck, code = mod('autopilot').carry_out(rec, mod('autopilot_survey').survey(rec),
          {kind = "import", tech = tech.name, needs = {"iron-plate"}, key = "t", text = "t"})
        local said = serpent.line({a and a.describe, why and mod('words.init').say(why), code})
        rec.auto, tech.researched = auto, true
        settings.global["ai-engineer-use-force-production"] = {value = was}
        pad.destroy() mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil
        assert(code ~= "NEEDS_IMPORT", "it asks for what has come: " .. said)"#,
    )
    .await
}

/// What the player ordered put into a chest stays there, though a goal's machine is short of it.
pub(super) async fn ordered_chest(server: &Server) -> R<()> {
    const NAME: &str = "ordered_chest";
    if !super::wanted(NAME) {
        return Ok(());
    }
    modl(
        server,
        &format!(
            "{HEAD} {}",
            r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false} e.clear_items_inside() e.teleport({-8, 0})
        storage.t_was, storage.t_built = rec.auto, rec.built
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
        put("small-electric-pole", 2.5, 8.5) put("electric-energy-interface", 5, 8)
        own("stone-furnace", 1, 1) own("stone-furnace", 1, 5)
        f.recipes["stone-wall"].enabled = true
        own("assembling-machine-1", 0.5, 8.5).set_recipe("stone-wall")
        s.create_entity{name = "inserter", position = {0.5, 6.5}, direction = defines.direction.north, force = f}
        local chest = own("wooden-chest", -3.5, 8.5) chest.insert{name = "stone-brick", count = 100}
        mod('put_away').mark(rec, chest, "stone-brick")
        local kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}
        storage.t_goal = {id = "g1", kind = "automate", item = "stone-wall", recipe = "stone-wall", rate = 5, surface = s.name,
          origin = "PLAYER", status = "ACTIVE", made = 0, units = {}, samples = {}, tasks = {}, kit = kit,
          block = {placed = true, kit = kit, m = {1, 0, 0, 1}, cells = {{x = 0.5, y = 0.5}, {x = 0.5, y = 4.5}, {x = 0.5, y = 8.5}},
            machines = {"stone-furnace", "stone-furnace", "assembling-machine-1"}, recipes = {"stone-brick", "stone-brick", "stone-wall"}, outputs = {}}}
        rcon.print('')"#
        ),
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(
        server,
        NAME,
        r#"local goal = storage.t_goal
        local wall = s.find_entities_filtered{name = "assembling-machine-1", position = {0.5, 8.5}, radius = 0.5}[1]
        local function ask()
          -- (It has stood short long enough that the inserter isn't waited for.)
          goal.starved = {[wall.unit_number] = {tick = game.tick - 3600, finished = wall.products_finished}}
          local a, why = mod('cells').feed(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H)
          local taken = 0
          for _, st in ipairs(a and a.args.steps or {}) do
            if st.item == "stone-brick" and st.action == "take" and st.x == -3.5 then taken = taken + st.count end
          end
          return taken, serpent.line({a, why and mod('words.init').say(why)})
        end
        local taken, said = ask()
        assert(taken == 0, "taken out of the chest it was ordered into: " .. taken .. " " .. said)
        rec.put_away = nil
        taken, said = ask()
        assert(taken > 0, "a chest nobody ordered into feeds it: " .. said)
        rec.auto, rec.built, storage.goals, storage.t_goal = storage.t_was, storage.t_built, {}, nil
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()"#,
    )
    .await
}

/// The unasked takes out of its own chests keep to supply's row `build`: what an order put there stays, so does a fed machine's
/// half, and the step says how many it takes.
pub(super) async fn role_chests(server: &Server) -> R<()> {
    case(
        server,
        "role_chests",
        r#"local function clear() for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end end
        clear() mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false}
        e.teleport({0, 0})
        local was, built, marks = rec.auto, rec.built, rec.put_away
        local AP, bad = mod('autopilot'), {}
        local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
        -- One chest of `n` `item`: marked as an order's, or (`recipe`) with an arm that feeds a machine making that.
        local function chest(item, n, marked, recipe)
          clear() e.clear_items_inside() rec.put_away, storage.goals, storage.base_supply = nil, {}, nil
          rec.auto, rec.built = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}
          local c = own("steel-chest", 4.5, 4.5) c.insert{name = item, count = n}
          if marked then mod('put_away').mark(rec, c, item) end
          if recipe then
            own("assembling-machine-1", 7.5, 4.5).set_recipe(recipe)
            s.create_entity{name = "inserter", position = {5.5, 4.5}, direction = defines.direction.west, force = f}
          end
          return c
        end
        local function check(what, want, c, a)
          local got = 0
          for _, st in ipairs(a and a.args.steps or {}) do
            if st.action == "take" and st.x == c.position.x and st.y == c.position.y then got = got + (st.count or 1e9) end
          end
          if got ~= want then bad[#bad + 1] = what .. ": takes " .. (got >= 1e9 and "all" or got) .. ", not " .. want end
        end
        -- (`least`: supply's own trips are dropped, so that what is taken is what the raw stone's branch takes.)
        local function stone(what, want, c, least)
          local w = AP.survey(rec) w.chests = {c}
          -- (The stone itself then: a part asked for isn't fetched again for what it is made of.)
          check(what, want, c, AP.get_items(rec, w, {{least and "stone" or "stone-furnace", least and 5 or 1}}, "x", {least = least}))
        end
        local function plates(what, want, c)
          local w = AP.survey(rec) w.chests, w.plate_chests = {}, {c}
          check(what, want, c, AP.get_items(rec, w, {{"iron-gear-wheel", 5}}, "x", {least = 1000}))
        end
        local function round(what, want, c)
          local w = AP.survey(rec) w.plate_chests, w.furnaces, w.burners = {c}, {}, {}
          check(what, want, c, mod('autopilot_upkeep').maintenance(rec, w))
        end
        local ok, err = pcall(function()
          stone("stone an order put there", 0, chest("stone", 100, true))
          stone("stone a stack or less, kept for the arm's machine", 0, chest("stone", 40, false, "stone-furnace"))
          stone("half the stone of a chest an arm takes from", 60, chest("stone", 120, false, "stone-furnace"), 1000)
          plates("plates an order put there", 0, chest("iron-plate", 90, true))
          plates("plates kept for the arm's machine", 0, chest("iron-plate", 80, false, "iron-gear-wheel"))
          -- (As they fall into an ore line's chest they are waited for, then taken in one go: 2 at a time, a trip every second.)
          local near = AP.ore_patch_near
          AP.ore_patch_near = function() return {x = 20, y = 20} end
          local c = chest("iron-plate", 2)
          local w = AP.survey(rec) w.chests, w.plate_chests, w.count["pair:iron-ore"] = {}, {c}, 1
          local a, why = AP.get_items(rec, w, {{"iron-gear-wheel", 50}}, "x")
          check("plates still falling into the line's chest", 0, c, a)
          c.insert{name = "iron-plate", count = 198}
          a = AP.get_items(rec, w, {{"iron-gear-wheel", 50}}, "x")
          if not a then bad[#bad + 1] = "enough in the line's chest and none taken" end
          AP.ore_patch_near = near
          round("the round, plates an order put there", 0, chest("iron-plate", 200, true))
          round("the round, plates over the arm's machine's share", 50, chest("iron-plate", 150, false, "iron-gear-wheel"))
        end)
        clear() rec.auto, rec.built, rec.put_away, storage.goals = was, built, marks, {} e.clear_items_inside()
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil
        assert(ok, err)
        assert(#bad == 0, table.concat(bad, "; "))"#,
    )
    .await
}

/// What takes minutes to craft is waited for before setting out, with the rest of the work going on; a short craft is done on the way.
pub(super) async fn long_craft(server: &Server) -> R<()> {
    case(
        server,
        "long_craft",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false}
        e.teleport({0, 0}) e.clear_items_inside()
        local was, built = rec.auto, rec.built
        rec.auto, rec.built = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}
        local AP, said = mod('autopilot'), {}
        local function ask(n)
          mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
          e.insert{name = "iron-plate", count = 600}
          local a, why, busy = AP.get_items(rec, AP.survey(rec), {{"transport-belt", n}}, "x")
          assert(not a, "the scene: something to fetch")
          said[#said + 1] = tostring(why and mod('words.init').say(why))
          return busy, mod('crafts').busy(rec)
        end
        local ok, err = pcall(function()
          local busy, crafting = ask(10)
          assert(crafting and not busy, "ten belts aren't crafted on the way: " .. said[1])
          busy, crafting = ask(300)
          assert(crafting and busy, "it sets out with minutes of belts to craft, and waits for them at the spot: " .. said[2])
        end)
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil
        rec.auto, rec.built = was, built e.clear_items_inside()
        assert(ok, err)"#,
    )
    .await
}

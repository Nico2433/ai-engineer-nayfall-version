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

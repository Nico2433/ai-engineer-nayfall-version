//! Questions that had a second answer (lists-last, B1-B3): each scene is what a player sees where the two differ.
use super::case;
use crate::R;
use crate::server::Server;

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

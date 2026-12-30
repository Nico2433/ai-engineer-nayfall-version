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

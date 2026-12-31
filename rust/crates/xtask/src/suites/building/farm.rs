//! A farm's own ground (Space Age): nobody's order takes its tower's spot, and a thing that stands there is named at once.
use super::{lua, order_over};
use crate::R;
use crate::server::Server;
use serde_json::json as js;

/// A wood farm made by script, its tower not up yet, all its parts in the pack: `goal`, its tower's spot `t`.
const FARM: &str = "clean_scene() storage.goals, rec.auto, storage.parts = {}, nil, nil local t = {x = 10.5, y = 0.5} \
  local F = {tower = 'agricultural-tower', entity = 'agricultural-tower', chest = 'wooden-chest', inserter = 'inserter', seed = 'tree-seed', plant = 'tree-plant', \
    product = 'wood', electric = true, force = f.name, harvested = 0, home = {x = 0, y = 0}, area = {left_top = {x = -1, y = -11}, right_bottom = {x = 22, y = 12}}, \
    site = {tower = t, chest = {x = 7.5, y = 0.5}, inserter = {x = 8.5, y = 0.5}, dir = 3, cells = 8, total = 8}} \
  local goal = {id = 'g90', kind = 'farm', item = 'wood', status = 'ACTIVE', surface = s.name, force = f.name, origin = 'PLAYER', farm = F, trace = {}, \
    made = 0, units = {}, samples = {}, tasks = {{id = 'g90/build', kind = 'BUILD', target = 'wood'}, {id = 'g90/verify', kind = 'VERIFY', target = 'wood'}}} \
  storage.goals = {[rec.id] = {next = 91, replan_at = 1e12, list = {goal}}} \
  for _, n in ipairs({'agricultural-tower', 'wooden-chest', 'inserter', 'tree-seed'}) do e.insert{name = n, count = 5} end ";

/// `place` of a chest on the tower's spot.
pub(super) async fn farm_spot(server: &Server) -> R<String> {
    lua(
        server,
        &format!("{FARM} J.stop(rec) storage.events = {{}} e.teleport({{4.5, 4.5}}) rcon.print(1)"),
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("place", js!({"item": "wooden-chest", "x": 10.5, "y": 0.5}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let there = lua(server, "rcon.print(s.count_entities_filtered{name = 'wooden-chest', position = {10.5, 0.5}, radius = 0.4}) storage.goals = {}").await?;
    println!("  farmspot: chests there: {there}; {ended}");
    Ok(if there != "0" {
        "placed".to_string()
    } else if ended.contains("goal g90") {
        "refused, goal named".to_string()
    } else {
        format!("refused: {ended}")
    })
}

/// A wall on the tower's spot before the tower goes up: the farm stops and names it, and goes on by itself once it is gone.
pub(super) async fn farm_taken(server: &Server) -> R<String> {
    lua(
        server,
        &format!(
            "{FARM} if not mod('goal_kinds').answer({{products = {{}}, fluid = {{}}}}, 'places') then rcon.print('a mall hides its fluid line') return end \
             local wall = put('stone-wall', t.x - 0.5, t.y - 0.5) decide(goal) \
             if goal.status ~= 'BLOCKED' then rcon.print(goal.status) storage.goals = {{}} return end \
             local why = goal.reason wall.destroy() local again = G.take_again(rec, goal) if again then decide(goal) end \
             local up = s.count_entities_filtered{{name = 'agricultural-tower'}} storage.goals = {{}} \
             rcon.print((why:find('stone-wall', 1, true) and 'names it' or why) .. ', ' .. (up == 1 and 'goes on' or ('stuck: ' .. tostring(again))))"
        ),
    )
    .await
}

/// The FARM's tower, chest and arm standing, the tower the engineer's own.
const STANDING: &str = "local tower = put('agricultural-tower', t.x, t.y) put('wooden-chest', 7.5, 0.5) \
  mod('core.built').add(rec, tower) rec.built = rec.built or {} rec.built[tower.unit_number] = tower ";

/// The tower short of seeds inside a big worm's reach: left, said once, and seeded once the worm is gone.
pub(super) async fn farm_worm(server: &Server) -> R<String> {
    lua(
        server,
        &format!(
            "{FARM} {STANDING} put('inserter', 8.5, 0.5) e.teleport({{-40, 0}}) local calm_was = s.peaceful_mode s.peaceful_mode = false \
             local worms = {{}} for i = -3, 3 do worms[#worms + 1] = s.create_entity{{name = 'behemoth-worm-turret', position = {{42, i * 6}}, force = 'enemy'}} end storage.kept_about = nil \
             local function inserts() local a = decide(goal) local n = 0 for _, st in ipairs(a and a.args and a.args.steps or {{}}) do \
               if st.action == 'insert' and st.x == t.x then n = n + 1 end end return n end \
             local first = inserts() inserts() local said = 0 for _, l in ipairs(storage.chat_log[rec.id] or {{}}) do \
               if l.text:find('leave the machines near', 1, true) then said = said + 1 end end \
             for _, w in ipairs(worms) do w.destroy() end s.peaceful_mode = calm_was storage.kept_about = nil local after = inserts() storage.goals = {{}} \
             rcon.print('inserts ' .. first .. ', said ' .. said .. ', after ' .. after)"
        ),
    )
    .await
}

/// The farm's burner arm, out of fuel: the farm's coal from the pack, else from the starter chest, else the wood held; nothing into a
/// slot that holds another fuel.
pub(super) async fn farm_arm(server: &Server) -> R<String> {
    lua(
        server,
        &format!(
            "{FARM} {STANDING} local arm = put('burner-inserter', 8.5, 0.5) F.inserter, F.inserter_fuel = 'burner-inserter', 'coal' \
             tower.get_inventory(defines.inventory.agricultural_tower_input).insert{{name = 'tree-seed', count = 10}} \
             local function round(pack, chest) arm.get_fuel_inventory().clear() e.clear_items_inside() \
               for n, c in pairs(pack) do e.insert{{name = n, count = c}} end \
               if chest then local c = s.create_entity{{name = 'steel-chest', position = {{-4.5, 4.5}}, force = 'neutral'}} c.insert{{name = chest, count = 20}} end \
             end \
             local function said() local a = decide(goal) local out = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do \
               if st.action == 'take' then out[#out + 1] = 'take ' .. st.item elseif st.action == 'insert' and st.x == 8.5 then out[#out + 1] = st.item .. ' ' .. st.count end end \
               for _, c in pairs(s.find_entities_filtered{{name = 'steel-chest', force = 'neutral'}}) do c.destroy() end \
               return #out > 0 and table.concat(out, '+') or 'none' end \
             local o = {{}} round({{coal = 10, wood = 10}}) o[1] = said() round({{wood = 10}}, 'coal') o[2] = said() round({{wood = 10}}) o[3] = said() \
             round({{wood = 10}}) arm.get_fuel_inventory().insert{{name = 'wood', count = 1}} o[4] = said() storage.goals = {{}} \
             rcon.print(table.concat(o, ', '))"
        ),
    )
    .await
}

/// The harvest chest full of what the harvest spoils into, the arm waiting for room: the round carries it off. Not where the
/// farm's goal asked for that itself, or another goal is at work on it.
pub(super) async fn farm_full(server: &Server) -> R<String> {
    lua(
        server,
        &format!(
            "{FARM} {STANDING} put('inserter', 8.5, 0.5) F.product, goal.item = 'yumako', 'yumako' \
             tower.get_inventory(defines.inventory.agricultural_tower_input).insert{{name = 'tree-seed', count = 10}} \
             local chest = s.find_entity('wooden-chest', {{7.5, 0.5}}) F.chest_unit = chest.unit_number \
             rec.memory = nil local store = put('iron-chest', -4.5, 4.5) mod('crew.memory').designate(rec, store, 'storage') \
             local inv = chest.get_inventory(defines.inventory.chest) for i = 1, #inv do inv[i].set_stack{{name = 'spoilage', count = prototypes.item.spoilage.stack_size}} end \
             local function said() local a = decide(goal) local out = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do \
               if st.item == 'spoilage' then out[#out + 1] = (st.action == 'take' and 'take ' or 'put ') .. st.item end end \
               return #out > 0 and table.concat(out, '+') or 'none' end \
             local first = said() goal.item = 'spoilage' local kept = said() goal.item = 'yumako' \
             local list = storage.goals[rec.id].list list[2] = {{id = 'g91', kind = 'automate', item = 'spoilage', status = 'ACTIVE', surface = s.name, force = f.name, origin = 'PLAYER', trace = {{}}, made = 0, units = {{}}, samples = {{}}, tasks = {{}}}} \
             local waited = said() storage.goals = {{}} \
             rcon.print(first .. ', ' .. kept .. ', ' .. waited)"
        ),
    )
    .await
}

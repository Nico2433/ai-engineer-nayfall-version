//! Two scenes of feeding that need a fluid line, played on the concrete case's (`.local/clean-030/feed-build-0-1.md`, step 0).
//! They print what came out, tab-separated after `read`; the arm's is checked.
use super::*;

/// The goal's next action, asked in one tick: its steps in words.
const PLAN: &str = "local function plan() mod('jobs').cancel(rec) storage.sources_seen = nil goal.block.fluid.supply = nil \
    local a, why = mod('cells').decide(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H) \
    local steps = {} for _, st in ipairs(a and a.args.steps or {}) do steps[#steps + 1] = st.action .. ' ' .. tostring(st.item) .. ' x' .. tostring(st.count) .. ' at ' .. st.x .. ',' .. st.y end \
    return a, {steps = steps, what = a and a.describe or tostring(why and mod('words.init').say(why))} end ";

/// The burner input inserter with an empty slot; rocket fuel carried, coal neither carried nor in any chest.
const ARM: &str = "local i1 = F.inputs[1] local bi = s.find_entities_filtered{name = 'burner-inserter', position = i1.inserter.position, radius = 0.4}[1] \
    local had = {pack = rec.entity.get_item_count('coal'), chests = {}} rec.entity.remove_item{name = 'coal', count = 100000} \
    for _, c in ipairs(s.find_entities_filtered{type = 'container', force = f}) do local n = c.get_item_count('coal') \
      if n > 0 then c.remove_item{name = 'coal', count = n} had.chests[#had.chests + 1] = {c, n} end end \
    bi.get_fuel_inventory().clear() rec.entity.insert{name = 'rocket-fuel', count = 10} local a, p = plan() \
    p.arm = 'arm at ' .. bi.position.x .. ',' .. bi.position.y \
    bi.get_fuel_inventory().insert{name = 'coal', count = 5} rec.entity.remove_item{name = 'rocket-fuel', count = 100} \
    if had.pack > 0 then rec.entity.insert{name = 'coal', count = had.pack} end \
    for _, x in ipairs(had.chests) do x[1].insert{name = 'coal', count = x[2]} end \
    rcon.print(helpers.table_to_json(p))";

/// The first input chest empty, its item carried and every one of it set aside for a build.
const FREE: &str = "local i1 = F.inputs[1] local c = s.find_entities_filtered{type = 'container', position = i1.chest, radius = 0.4}[1] \
    local inv = c.get_inventory(defines.inventory.chest) local kept = inv.get_item_count(i1.item) inv.clear() \
    local carried = rec.entity.get_item_count(i1.item) rec.entity.remove_item{name = i1.item, count = 100000} \
    local held = rec.entity.insert{name = i1.item, count = 2 * prototypes.item[i1.item].stack_size} \
    local was = rec.crafts rec.crafts = {build = {items = {[i1.item] = held}, list = {{i1.item, held}}, key = 'read', label = 'read', till = game.tick + 3600}} \
    local free = mod('crafts').free(rec, i1.item) local a, p = plan() rec.crafts = was \
    p.item, p.held, p.free, p.chest = i1.item, held, free, 'chest at ' .. c.position.x .. ',' .. c.position.y \
    rec.entity.remove_item{name = i1.item, count = 100000} if carried > 0 then rec.entity.insert{name = i1.item, count = carried} end \
    if kept > 0 then inv.insert{name = i1.item, count = kept} end rcon.print(helpers.table_to_json(p))";

pub(super) async fn cases(cx: &Cx<'_>) -> R<()> {
    // (A world with nothing to burn: what is held that burns goes in, as the round gives it to a furnace.)
    let bare = ARM.replace("rocket-fuel", "solid-fuel").replace(
        "local a, p = plan()",
        "local was = storage.fuel_items storage.fuel_items = {[s.name .. '|' .. rec.entity.force.index] = {fuel = 'coal', till = game.tick + 600, none = true}} local wood = rec.entity.remove_item{name = 'wood', count = 100000} local a, p = plan() storage.fuel_items = was if wood > 0 then rec.entity.insert{name = 'wood', count = wood} end",
    );
    for (case, code) in [
        ("armfuel", ARM),
        ("armbare", bare.as_str()),
        ("feedfree", FREE),
    ] {
        let v = cx.json(&format!("@GOAL@{PLAN}{code}")).await?;
        println!("read\t{case}\t{v}");
        if case != "feedfree" {
            let arm = v["arm"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches("arm at ");
            let burnt = v["steps"].as_array().into_iter().flatten().any(|st| {
                st.as_str()
                    .is_some_and(|st| st.contains("-fuel") && st.ends_with(arm))
            });
            if case == "armbare" {
                check!(
                    "fluid-lines",
                    burnt,
                    "armbare: with nothing to burn on the world an arm gets the solid fuel held: {v}"
                );
                continue;
            }
            check!(
                "fluid-lines",
                !arm.is_empty() && !burnt,
                "armfuel: an arm waits for coal, rocket fuel isn't burnt in it: {v}"
            );
        }
    }
    Ok(())
}

//! The fuel round itself (auto/autopilot_upkeep.lua's `maintenance`), planned and walked: what a drill is given.
use super::T;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};
use crate::{R, check};

/// `plan()`: the round as it would start now. The engineer at (0, 0) with `coal` in the pack, its own burners in storage.round.
const PRELUDE: &str = "local s, rec = game.surfaces[1], storage.engineers[0] local e = rec.entity \
    local function own(name, x, y) local m = s.create_entity{name = name, position = {x, y}, force = e.force} \
      mod('core.built').add(rec, m) rec.built = rec.built or {} rec.built[m.unit_number] = m storage.round[#storage.round + 1] = m return m end \
    local function pack(coal) mod('jobs').cancel(rec) e.teleport({0, 0}) e.clear_items_inside() e.insert{name = 'coal', count = coal} end \
    local function plan() rec.own_view = nil storage.sources_seen = nil \
      return mod('autopilot_core').open(rec, mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), true)) end ";

const CLEAN: &str = "pack(1) for _, m in ipairs(storage.round) do mod('core.built').remove(rec, m.unit_number) rec.built[m.unit_number] = nil m.destroy() end \
    storage.round, storage.fuel_items, rec.own_view = nil, nil, nil rcon.print(1)";

/// A coal map whose fuel ore gives wood beside it (a tree stands in for the ore), some of it in the pack: the round uses that up, but not in a
/// drill, which `insert` keeps it out of. What lies in the drill's and the furnace's slots once it is walked.
const BESIDE: &str = "storage.round = {} rec.auto.tries, rec.auto.aside = nil, nil pack(100) e.insert{name = 'wood', count = 50} \
    storage.fuel_items = {[s.name] = 'coal'} \
    for x = -1, 0 do for y = -1, 0 do s.create_entity{name = 'iron-ore', position = {4 + x + 0.5, 4 + y + 0.5}, amount = 1000} end end \
    own('burner-mining-drill', 4, 4) own('stone-furnace', 8, 4) local ap = mod('autopilot') local was = ap.fuel_resource \
    ap.fuel_resource = function() return 'tree-01' end local ok, a = pcall(plan) ap.fuel_resource = was if not ok then error(a) end \
    mod('jobs').start(rec, a.kind, a.args, {upkeep = game.tick, what = a.describe}) rcon.print(#a.args.steps)";
const SLOTS: &str = "local o = {} for i, m in ipairs(storage.round) do local c = m.get_fuel_inventory().get_contents()[1] \
      o[i] = c and c.name or m.burner.currently_burning and m.burner.currently_burning.name.name or 'empty' end \
    for _, r in ipairs(s.find_entities_filtered{name = 'iron-ore', area = {{3, 3}, {5, 5}}}) do r.destroy() end rcon.print(table.concat(o, ' '))";

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = async |code: &str| modl(server, &format!("{PRELUDE}{code}")).await;
    run(BESIDE).await?;
    wait_ticks(server, 600).await?;
    let beside = run(SLOTS).await?;
    run(CLEAN).await?;
    println!("  wood beside the fuel, drill and furnace: {beside}");
    check!(
        T,
        beside.trim() == "coal wood",
        "a drill isn't offered the wood that insert keeps out of it: {beside}"
    );
    Ok(())
}

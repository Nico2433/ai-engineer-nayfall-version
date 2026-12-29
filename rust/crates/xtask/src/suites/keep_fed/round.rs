//! The fuel round itself (auto/autopilot_upkeep.lua's `maintenance`), planned and walked: a stop that refuses doesn't end it nor rest the
//! others, and a round too long for one trip keeps the boiler.
use super::T;
use crate::server::Server;
use crate::suites::util::{modj, modl, wait_ticks};
use crate::{R, check};
use serde_json::{Value, json};

/// `plan()`: the round as it would start now. The engineer at (0, 0) with `coal` in the pack, its own burners in storage.round.
const PRELUDE: &str = "local s, rec = game.surfaces[1], storage.engineers[0] local e = rec.entity \
    local function own(name, x, y) local m = s.create_entity{name = name, position = {x, y}, force = e.force} \
      mod('core.built').add(rec, m) rec.built = rec.built or {} rec.built[m.unit_number] = m storage.round[#storage.round + 1] = m return m end \
    local function pack(coal) mod('jobs').cancel(rec) e.teleport({0, 0}) e.clear_items_inside() e.insert{name = 'coal', count = coal} end \
    local function plan() rec.own_view = nil storage.sources_seen = nil \
      return mod('autopilot_core').open(rec, mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), true)) end ";

/// Three furnaces about to go out; the nearest is given wood once the round is planned, so its slot refuses the coal.
const REFUSER: &str = "storage.round = {} own('stone-furnace', 3, 3) own('stone-furnace', 6, 3) own('stone-furnace', 9, 3) rcon.print(#storage.round)";
const ROUND: &str = "pack(200) for _, m in ipairs(storage.round) do m.get_fuel_inventory().clear() end \
    local a = plan() if a then local whose = {upkeep = game.tick, what = a.describe} mod('jobs').start(rec, a.kind, a.args, whose) end \
    storage.round[1].get_fuel_inventory().insert{name = 'wood', count = 1} rcon.print(a and #a.args.steps or 0)";
const FUELS: &str = "local o = {} for i, m in ipairs(storage.round) do o[i] = m.get_fuel_inventory().get_item_count('coal') end \
    rcon.print(helpers.table_to_json{coal = o, busy = rec.job ~= nil})";
/// The next round after it: which of the three it goes to, and what was told.
const AFTER: &str = "pack(200) for _, m in ipairs(storage.round) do m.get_fuel_inventory().clear() end local a = plan() local o = {} \
    for i, m in ipairs(storage.round) do o[i] = false for _, st in ipairs(a and a.args.steps or {}) do \
      if st.x == m.position.x and st.y == m.position.y then o[i] = true end end end \
    local told = 0 for _, l in ipairs(rec.auto.log or {}) do if l.text:find('failed 3 times', 1, true) then told = told + 1 end end \
    rcon.print(helpers.table_to_json{goes = o, told = told})";
const CLEAN: &str = "pack(1) for _, m in ipairs(storage.round) do mod('core.built').remove(rec, m.unit_number) rec.built[m.unit_number] = nil m.destroy() end \
    storage.round, storage.fuel_items, rec.own_view = nil, nil, nil rcon.print(1)";

/// Twenty-five empty furnaces near by and an empty boiler behind them. In the plan: its stops, the boiler's place, and whether the nearest
/// stop still comes first.
const MANY: &str = "storage.round = {} pack(1000) rec.auto.tries, rec.auto.aside = nil, nil for i = 0, 24 do own('stone-furnace', -16 + i % 5 * 3, 10 + math.floor(i / 5) * 3) end \
    local b = own('boiler', -10.5, 40) local a = plan() local at, first, near = 0, nil, nil \
    for i, st in ipairs(a.args.steps) do local d = st.x ^ 2 + st.y ^ 2 first = first or d near = math.min(near or d, d) \
      if st.x == b.position.x and st.y == b.position.y then at = i end end \
    rcon.print(helpers.table_to_json{steps = #a.args.steps, boiler = at, near_first = first == near})";

/// A coal map whose fuel ore gives wood beside it (a tree stands in for the ore), some of it in the pack: the round uses that up, but not in a
/// drill, which `insert` keeps it out of. What lies in the drill's and the furnace's slots once it is walked.
const BESIDE: &str = "storage.round = {} rec.auto.tries, rec.auto.aside = nil, nil pack(100) e.insert{name = 'wood', count = 50} \
    storage.fuel_items = {[s.name] = {fuel = 'coal', till = game.tick + 100000}} \
    for x = -1, 0 do for y = -1, 0 do s.create_entity{name = 'iron-ore', position = {4 + x + 0.5, 4 + y + 0.5}, amount = 1000} end end \
    own('burner-mining-drill', 4, 4) own('stone-furnace', 8, 4) local ap = mod('autopilot') local was = ap.fuel_resource \
    ap.fuel_resource = function() return 'tree-01' end local ok, a = pcall(plan) ap.fuel_resource = was if not ok then error(a) end \
    mod('jobs').start(rec, a.kind, a.args, {upkeep = game.tick, what = a.describe}) rcon.print(#a.args.steps)";
const SLOTS: &str = "local o = {} for i, m in ipairs(storage.round) do local c = m.get_fuel_inventory().get_contents()[1] \
      o[i] = c and c.name or m.burner.currently_burning and m.burner.currently_burning.name.name or 'empty' end \
    for _, r in ipairs(s.find_entities_filtered{name = 'iron-ore', area = {{3, 3}, {5, 5}}}) do r.destroy() end rcon.print(table.concat(o, ' '))";

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = async |code: &str| modl(server, &format!("{PRELUDE}{code}")).await;
    let read = async |code: &str| modj(server, &format!("{PRELUDE}{code}")).await;
    run(REFUSER).await?;
    let mut rounds: Vec<Value> = vec![];
    for _ in 0..3 {
        let stops = run(ROUND).await?;
        wait_ticks(server, 600).await?;
        let mut v = read(FUELS).await?;
        v["stops"] = json!(stops.trim());
        rounds.push(v);
    }
    let after = read(AFTER).await?;
    run(CLEAN).await?;
    let many = read(MANY).await?;
    run(CLEAN).await?;
    run(BESIDE).await?;
    wait_ticks(server, 600).await?;
    let beside = run(SLOTS).await?;
    run(CLEAN).await?;
    println!(
        "  a stop that refuses: {rounds:?}, then {after}\n  26 low burners: {many}\n  wood beside the fuel, drill and furnace: {beside}"
    );
    // (Read together before the first is judged: a red run shows them all.)
    check!(
        T,
        beside.trim() == "coal wood",
        "a drill isn't offered the wood that insert keeps out of it: {beside}"
    );
    let fuelled = |v: &Value| {
        v["busy"] == json!(false)
            && v["coal"][0] == json!(0)
            && (1..3).all(|i| v["coal"][i].as_i64().is_some_and(|n| n > 0))
    };
    check!(
        T,
        rounds.iter().all(fuelled),
        "the furnaces after one that refuses are fuelled in the same round: {rounds:?}"
    );
    check!(
        T,
        after["goes"] == json!([false, true, true]),
        "only the furnace that kept refusing is left a while: {after}"
    );
    check!(
        T,
        after["told"] == json!(1),
        "and that is said once: {after}"
    );
    check!(
        T,
        many["steps"] == json!(20) && many["boiler"].as_i64().is_some_and(|n| n > 1),
        "the empty boiler is among the 20 stops: {many}"
    );
    check!(
        T,
        many["near_first"] == json!(true),
        "the walk still goes to the nearest first: {many}"
    );
    Ok(())
}

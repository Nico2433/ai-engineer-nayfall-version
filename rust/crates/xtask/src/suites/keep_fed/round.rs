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

/// A second engineer's coal is in the furnace by the time this one gets there: the round said how full, not how many.
const FILLED: &str = "pack(200) rec.auto.tries, rec.auto.aside = nil, nil for _, m in ipairs(storage.round) do m.get_fuel_inventory().clear() end \
    local a = plan() local whose = {upkeep = game.tick, what = a.describe} mod('jobs').start(rec, a.kind, a.args, whose) \
    storage.round[1].get_fuel_inventory().insert{name = 'coal', count = 20} rcon.print(#a.args.steps)";

/// All the coal it holds goes to one furnace, which burns one while it is walked to; a chest of its own beside it holds more.
const BURNT: &str = "storage.round = {} pack(10) rec.auto.tries, rec.auto.aside = nil, nil local m = own('stone-furnace', 9, 3) \
    m.get_fuel_inventory().insert{name = 'coal', count = 2} local c = own('steel-chest', 12.5, 3.5) c.insert{name = 'coal', count = 100} \
    local a = plan() mod('jobs').start(rec, a.kind, a.args, {upkeep = game.tick, what = a.describe}) m.get_fuel_inventory().remove{name = 'coal', count = 1} rcon.print(1)";
const BURNT_LOOK: &str = "rcon.print(helpers.table_to_json{fuel = storage.round[1].get_fuel_inventory().get_item_count('coal'), \
    chest = storage.round[2].get_item_count('coal'), busy = rec.job ~= nil})";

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
    storage.fuel_items = {[s.name .. '|' .. game.forces.player.index] = {fuel = 'coal', till = game.tick + 100000}} \
    for x = -1, 0 do for y = -1, 0 do s.create_entity{name = 'iron-ore', position = {4 + x + 0.5, 4 + y + 0.5}, amount = 1000} end end \
    own('burner-mining-drill', 4, 4) own('stone-furnace', 8, 4) local ap = mod('autopilot') local was = ap.fuel_resource \
    ap.fuel_resource = function() return 'tree-01' end local ok, a = pcall(plan) ap.fuel_resource = was if not ok then error(a) end \
    mod('jobs').start(rec, a.kind, a.args, {upkeep = game.tick, what = a.describe}) rcon.print(#a.args.steps)";
const SLOTS: &str = "local o = {} for i, m in ipairs(storage.round) do local c = m.get_fuel_inventory().get_contents()[1] \
      o[i] = c and c.name or m.burner.currently_burning and m.burner.currently_burning.name.name or 'empty' end \
    for _, r in ipairs(s.find_entities_filtered{name = 'iron-ore', area = {{3, 3}, {5, 5}}}) do r.destroy() end rcon.print(table.concat(o, ' '))";

/// Two standing orders looked at in one pass, in one 32-tile square: an own furnace on its safe side, a lab whose walk is sure death. The
/// lab's round takes nothing from what was said of the furnace's walk, nor the furnace's from the lab's, whichever is asked first.
const SIDES: &str = "storage.round = {} pack(100) e.insert{name = 'automation-science-pack', count = 50} rec.auto.tries, rec.auto.aside = nil, nil \
    local fu, lab = own('stone-furnace', 34, 16), own('lab', 60, 16) own('substation', 60, 20) own('electric-energy-interface', 63, 20) \
    local worms = {} for i = 1, 4 do worms[i] = s.create_entity{name = 'behemoth-worm-turret', position = {100, 4 + i * 4}, force = 'enemy'} end \
    local calm, memory, had = mod('knowledge/calm'), mod('memory'), rec.memory \
    local o = {furnace = calm.may(e, fu.position, 'work').code or 'safe', lab = calm.may(e, lab.position, 'work').code or 'safe'} \
    local function pass(first, second) rec.memory, rec.keep_at, rec.own_view, storage.sources_seen = nil, nil, nil, nil \
      for i, k in ipairs({first, second}) do memory.add(rec, 'order', 'keep fed ' .. i, nil, nil, nil, k) end \
      local a = mod('autopilot_keep').action(rec) return a and a.args.steps[1].item or 'nothing' end \
    local fuel, labs = {what = 'fuel', x = 34, y = 16, r = 4}, {what = 'labs', x = 60, y = 16, r = 4} \
    fu.get_fuel_inventory().insert{name = 'wood', count = 1} o.safe_first = pass(fuel, labs) \
    fu.get_fuel_inventory().clear() o.death_first = pass(labs, fuel) \
    rec.memory, rec.keep_at = had, nil for _, w in ipairs(worms) do w.destroy() end rcon.print(helpers.table_to_json(o))";

/// Three empty furnaces, no coal, ores in the pack: how often the round asks FEED about what doesn't burn (each asking looks through every
/// recipe of the ore: 12 ms a furnace with the owner's mods).
const ASKS: &str = "storage.round = {} rec.auto.tries, rec.auto.aside = nil, nil pack(1) e.clear_items_inside() \
    for _, k in ipairs({'iron-ore', 'copper-ore', 'stone'}) do e.insert{name = k, count = 20} end for i = 0, 2 do own('stone-furnace', 3 + i * 3, 3) end \
    local feed = mod('job/feed') local may, n = feed.may, 0 feed.may = function(r, m, item, ...) if item == 'iron-ore' or item == 'copper-ore' or item == 'stone' then n = n + 1 end return may(r, m, item, ...) end \
    local ok, err = pcall(plan) feed.may = may if not ok then error(err) end rcon.print(n)";

/// An electric furnace of the engineer's own, coal held.
const NO_BURNER: &str = "storage.round = {} rec.auto.tries, rec.auto.aside = nil, nil pack(50) own('electric-furnace', 4, 4) \
    local a = plan() rcon.print(a and a.describe or 'nothing')";

/// Uncommon ore into a boiler, which takes none: refused with the ore in the pack, so it counts against the boiler.
const REFUSED: &str = "storage.round = {} pack(1) e.insert{name = 'iron-ore', count = 5, quality = 'uncommon'} local b = own('boiler', 4, 4) \
    mod('jobs').start(rec, 'steps', {steps = {{action = 'insert', item = 'iron-ore', quality = 'uncommon', count = 5, x = b.position.x, y = b.position.y}, \
      {action = 'insert', item = 'coal', count = 1, x = b.position.x, y = b.position.y}}, tolerant = true}, {what = 'refueling machines', upkeep = game.tick}) \
    storage.refused = rec.job rcon.print(1)";
const REFUSED_NO: &str = "local x = storage.refused.skipped[1] storage.refused = nil rcon.print(x and (tostring(x.no) .. ': ' .. x.why) or 'not skipped')";

/// An iron drill and furnace pair of its own, and what the round brings each of the two, both holding `held`: with no ore lines planned,
/// with a part of them to be built on the furnace's ground, with the lines making plates, and with them given up.
const PAIR: &str = "storage.round = {} rec.auto.tries, rec.auto.aside = nil, nil pack(200) \
    for x = -1, 0 do for y = -1, 0 do s.create_entity{name = 'iron-ore', position = {6 + x + 0.5, 6 + y + 0.5}, amount = 1000} end end \
    local d, m = own('burner-mining-drill', 6, 6), own('stone-furnace', 6, 4) \
    local ap = mod('autopilot') local function lines(done) return {surface = s.name, done = done, places = {{'transport-belt', {position = m.position, direction = 0}}}} end \
    local function brings(ore_plan, held, given_up) rec.auto.ore_plan = ore_plan rec.auto.fails.ore_lines = given_up and 99 or nil \
      for _, x in ipairs({d, m}) do x.get_fuel_inventory().clear() if held > 0 then x.get_fuel_inventory().insert{name = 'coal', count = held} end end \
      pack(200) local a = plan() local o = {0, 0} for _, st in ipairs(a and a.args.steps or {}) do \
        for i, x in ipairs({d, m}) do if st.x == x.position.x and st.y == x.position.y then o[i] = st.count end end end return o end \
    local o = {none = brings(nil, 0), wanted = brings(lines(false), 0), some = brings(lines(false), 4), given_up = brings(lines(false), 0, true)} \
    local was = ap.lines_make ap.lines_make = function() return true end o.made = brings(lines(true), 0) ap.lines_make = was \
    rec.auto.ore_plan, rec.auto.fails.ore_lines = nil, nil \
    for _, x in ipairs(s.find_entities_filtered{name = 'iron-ore', area = {{4, 4}, {8, 8}}}) do x.destroy() end rcon.print(helpers.table_to_json(o))";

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
    run(REFUSER).await?;
    run(FILLED).await?;
    wait_ticks(server, 1800).await?;
    let filled = modj(server, &format!("{PRELUDE}{FUELS}")).await?;
    println!("two engineers' coal in one furnace: {filled}");
    check!(
        T,
        filled["coal"] == json!([20, 20, 20]) && filled["busy"] == false,
        "a furnace filled meanwhile is left at its level: {filled}"
    );
    run(CLEAN).await?;
    run(BURNT).await?;
    wait_ticks(server, 600).await?;
    let burnt = read(BURNT_LOOK).await?;
    println!("a coal burnt on the way: {burnt}");
    check!(
        T,
        burnt == json!({"fuel": 11, "chest": 100, "busy": false}),
        "what burns while it walks there isn't gone for: {burnt}"
    );
    run(CLEAN).await?;
    let many = read(MANY).await?;
    run(CLEAN).await?;
    run(BESIDE).await?;
    wait_ticks(server, 600).await?;
    let beside = run(SLOTS).await?;
    run(CLEAN).await?;
    let sides = read(SIDES).await?;
    run(CLEAN).await?;
    let pair = read(PAIR).await?;
    println!("  a drill and furnace pair and the ore lines: {pair}");
    run(CLEAN).await?;
    let asks = run(ASKS).await?.trim().to_string();
    run(CLEAN).await?;
    let no_burner = run(NO_BURNER).await?.trim().to_string();
    run(CLEAN).await?;
    let uncommon = run("rcon.print(prototypes.quality.uncommon and 1 or 0)")
        .await?
        .trim()
        == "1";
    let mut refused = "no quality here".to_string();
    if uncommon {
        run(REFUSED).await?;
        wait_ticks(server, 300).await?;
        refused = run(REFUSED_NO).await?;
        run(CLEAN).await?;
    }
    println!(
        "  two sides of a square in one pass: {sides}\n  ores asked of FEED: {asks}, an electric furnace: {no_burner}, uncommon ore refused: {refused}"
    );
    println!(
        "  a stop that refuses: {rounds:?}, then {after}\n  26 low burners: {many}\n  wood beside the fuel, drill and furnace: {beside}"
    );
    // (Read together before the first is judged: a red run shows them all.)
    check!(
        T,
        beside.trim() == "coal wood",
        "a drill isn't offered the wood that insert keeps out of it: {beside}"
    );
    check!(
        T,
        pair["none"] == pair["given_up"]
            && pair["none"][0].as_i64().is_some_and(|n| n > 5)
            && pair["wanted"] == json!([5, 5])
            && pair["some"] == json!([0, 0]),
        "a pair the lines are taking out isn't filled: {pair}"
    );
    check!(
        T,
        pair["made"] == json!([0, 0]),
        "one the lines have replaced gets nothing: {pair}"
    );
    check!(
        T,
        sides["furnace"] == json!("safe") && sides["lab"] == json!("death"),
        "one side of the square is safe, the other death: {sides}"
    );
    check!(
        T,
        sides["safe_first"] == json!("nothing"),
        "a safe walk asked first doesn't send it into a sure death: {sides}"
    );
    check!(
        T,
        sides["death_first"] == json!("coal"),
        "a deadly walk asked first doesn't leave the safe furnace cold: {sides}"
    );
    check!(
        T,
        asks == "0",
        "FEED is asked only of what burns in the machine: {asks}"
    );
    check!(
        T,
        no_burner == "nothing",
        "an electric furnace is no stop of the fuel round: {no_burner}"
    );
    check!(
        T,
        !refused.starts_with("none"),
        "a refusal with the item held in the quality asked counts: {refused}"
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

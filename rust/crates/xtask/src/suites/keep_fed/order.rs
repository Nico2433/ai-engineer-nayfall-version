//! What the standing order takes and says: a chest with an arm into one of its labs is for them all, a far chest is walked to for
//! enough only, and what it can't get is said once, by the chest that keeps it.
use super::read::{PRELUDE, WIPE};
use crate::server::Server;
use crate::suites::util::{int, modj, modl, tick, wait_ticks};
use crate::{R, check, check_eq};

const T: &str = "keep-fed";

/// Grass from the far chests' places to the labs, and the helpers of these cases.
const GROUND: &str = "settings.global['ai-engineer-use-force-production'] = {value = true} s.request_to_generate_chunks({-150, 0}, 7) s.force_generate_chunk_requests() \
    local t = {} for x = -310, 30 do for y = -6, 10 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
    for _, o in ipairs(s.find_entities_filtered{area = {{-310, -6}, {30, 10}}}) do if o ~= e then o.destroy() end end rcon.print(1)";

/// After WIPE: no far chest left, a research on red packs, and no order. `theirs`: of the force, but not the engineer's.
const START: &str = "for _, o in ipairs(s.find_entities_filtered{area = {{-310, -6}, {-60, 10}}}) do if o ~= e then o.destroy() end end \
    rec.memory, rec.keep_at, storage.m = nil, nil, {} f.technologies['automation-science-pack'].researched = true \
    f.technologies['logistic-science-pack'].researched = false f.research_queue = {} f.add_research('logistic-science-pack') f.research_progress = 0 ";
const HELP: &str = "local P = 'automation-science-pack' \
    local function theirs(name, x, y) return assert(s.create_entity{name = name, position = {x, y}, force = f}, name) end \
    local function arm(x) local a = theirs('inserter', x, 2.5) a.direction = defines.direction.north return a end \
    local function order(r) mod('memory').add(rec, 'order', 'keep the labs fed', nil, nil, nil, {what = 'labs', x = 0, y = 0, r = r}) end \
    local function told() local n, last = 0, '' for _, l in ipairs(storage.chat_log[rec.id] or {}) do \
      if l.text:find('keep the machines fed yet', 1, true) then n, last = n + 1, l.text end end return n, last end \
    local function round() mod('jobs').cancel(rec) rec.keep_at = nil local a = mod('autopilot_keep').action(rec) rec.keep_at = game.tick + 1000000 return a end ";

/// Three labs and an arm from the chest into the first.
fn three(maker: &str) -> String {
    format!(
        "{START} for i, x in ipairs({{-4.5, 0.5, 5.5}}) do storage.m[i] = own('lab', x, 4.5) end arm(-4.5) \
         {maker}('steel-chest', -4.5, 1.5).insert{{name = P, count = 1000}} order(30) rcon.print(1)"
    )
}
const LABS: &str = "local o = {} for i, m in ipairs(storage.m) do o[i] = m.get_item_count(P) end rcon.print(helpers.table_to_json(o))";

/// One working lab, and a chest `x` tiles off with `n` packs.
fn far(x: f64, n: i64) -> String {
    format!(
        "{START} storage.m[1] = own('lab', 5.5, 4.5) theirs('medium-electric-pole', 8.5, 2.5) \
         local p = theirs('electric-energy-interface', 11, 3) p.power_production = 1000000 / 60 p.electric_buffer_size = 10000000 \
         local c = own('steel-chest', {x}, 0.5) c.insert{{name = P, count = {n}}} \
         storage.far = {{c = c, was = {n}, trips = 0, at = game.tick, more = 0}} order(30) rcon.print(1)"
    )
}
/// 5 more a minute, eleven times; a trip is a look that finds fewer in the chest than the one before left.
const FAR_LOOK: &str = "local a = storage.far local n = a.c.get_item_count(P) if n < a.was then a.trips = a.trips + 1 end \
    while a.more < 11 and game.tick >= a.at + (a.more + 1) * 3600 do a.more = a.more + 1 n = n + a.c.insert{name = P, count = 5} end a.was = n \
    if f.research_progress > 0.3 then f.research_progress = 0 end \
    rcon.print(helpers.table_to_json{trips = a.trips, left = n, lab = storage.m[1].get_item_count(P)})";

/// Two empty labs and an empty chest, looked at once so that the base is read by the time the rounds are asked.
const TRICKLE_SET: &str = "for i, x in ipairs({0.5, 5.5}) do storage.m[i] = own('lab', x, 4.5) end storage.c = own('steel-chest', -4.5, 1.5) order(30) round() rcon.print(1)";
/// Ten rounds, the chest empty and with ten packs by turns; then the labs filled, run dry, and one round more.
const TRICKLE: &str = "local was = told() local c = storage.c \
    for i = 1, 10 do c.get_inventory(defines.inventory.chest).clear() if i % 2 == 0 then c.insert{name = P, count = 10} end round() end \
    local once = told() - was for _, m in ipairs(storage.m) do m.insert{name = P, count = 50} end round() \
    for _, m in ipairs(storage.m) do m.clear_items_inside() end c.get_inventory(defines.inventory.chest).clear() round() \
    rcon.print(once .. ' ' .. told() - was)";

/// A lab of the order's, and a chest of the force's with an arm into a lab outside it, less than a stack in it (so all of it stays
/// for that lab): first asked before the base is read.
const KEPT_SET: &str = "storage.m[1] = own('lab', 0.5, 4.5) theirs('lab', 20.5, 4.5) arm(20.5) \
    theirs('steel-chest', 20.5, 1.5).insert{name = P, count = 150} order(8) storage.was = told() \
    rec.own_view, storage.sources_seen, storage.base_supply = nil, nil, nil round() local k = mod('memory').keeping(rec)[1].keep \
    rcon.print(helpers.table_to_json{told = told() - storage.was, missing = tostring(k.missing)})";
/// Two cold furnaces, no coal to dig and no wood to fell, and the only coal in a requester chest: first asked before the base is read.
const ASKED_FUEL: &str = "for _, o in ipairs(s.find_entities_filtered{name = 'coal'}) do o.destroy() end \
    for _, o in ipairs(s.find_entities_filtered{type = {'tree', 'simple-entity', 'fish'}}) do o.destroy() end \
    for i, x in ipairs({0, 4}) do storage.m[i] = own('stone-furnace', x, 4) end theirs('requester-chest', -4.5, 1.5).insert{name = 'coal', count = 50} \
    mod('memory').add(rec, 'order', 'keep the burners fed', nil, nil, nil, {what = 'fuel', x = 0, y = 0, r = 30}) storage.was = told() \
    rec.own_view, storage.sources_seen, storage.base_supply = nil, nil, nil round() rcon.print(1)";
const KEPT: &str = "round() local n, last = told() rcon.print(helpers.table_to_json{told = n - storage.was, last = last})";

/// Two cold furnaces and an empty chest, no coal to dig and no wood to fell; looked at once so that the base is read.
const FUEL_SET: &str = "for _, o in ipairs(s.find_entities_filtered{name = 'coal'}) do o.destroy() end \
    for _, o in ipairs(s.find_entities_filtered{type = {'tree', 'simple-entity'}}) do o.destroy() end \
    for i, x in ipairs({0, 4}) do storage.m[i] = own('stone-furnace', x, 4) end storage.c = own('steel-chest', -4.5, 1.5) \
    mod('memory').add(rec, 'order', 'keep the burners fed', nil, nil, nil, {what = 'fuel', x = 0, y = 0, r = 30}) storage.was = told() round() rcon.print(1)";
/// The same ten rounds with a coal at a time; then the furnaces filled, gone cold, and one round more.
const FUEL: &str = "local was = storage.was local c = storage.c \
    local function empty() c.get_inventory(defines.inventory.chest).clear() end \
    for i = 1, 10 do empty() if i % 2 == 0 then c.insert{name = 'coal', count = 1} end round() end \
    local once = told() - was for _, m in ipairs(storage.m) do m.get_fuel_inventory().insert{name = 'coal', count = 40} end round() \
    for _, m in ipairs(storage.m) do m.get_fuel_inventory().clear() end empty() round() \
    local _, last = told() rcon.print(helpers.table_to_json{once = once, again = told() - was, last = last})";
/// Coal in a chest with an arm into the first of three furnaces the order is for; that one is full, the others empty. A tree stands by.
const ARM_FUEL: &str = "storage.was = told() storage.m = {} for i, x in ipairs({-4, 1, 6}) do storage.m[i] = own('stone-furnace', x, 4) end \
    storage.c = own('steel-chest', -4.5, 1.5) storage.c.insert{name = 'coal', count = 1000} arm(-4.5) storage.m[1].get_fuel_inventory().insert{name = 'coal', count = 20} \
    s.create_entity{name = 'tree-01', position = {-10, 4}} mod('memory').add(rec, 'order', 'keep fed', nil, nil, nil, {what = 'fuel', x = 0, y = 0, r = 12}) \
    rcon.print(1)";
/// The same with no coal to be dug (no deposit, no rock): the arm feeds a furnace outside the order, so the coal stays; the wood is chopped.
const WOOD: &str = "storage.was = told() storage.m = {} for i, x in ipairs({-4, 1}) do storage.m[i] = own('stone-furnace', x, 4) end \
    storage.c = own('steel-chest', 20.5, 1.5) storage.c.insert{name = 'coal', count = 30} arm(20.5) own('stone-furnace', 21, 4).get_fuel_inventory().insert{name = 'coal', count = 20} \
    for y = 0, 8, 2 do s.create_entity{name = 'tree-01', position = {-10, y}} end for _, r in ipairs(s.find_entities_filtered{type = {'resource', 'simple-entity'}}) do r.destroy() end storage.fuel_items = nil mod('memory').add(rec, 'order', 'keep fed', nil, nil, nil, {what = 'fuel', x = 0, y = 0, r = 12}) \
    rcon.print(1)";
/// What the order's own rounds have done by now: what is left in the chest, what burns in the two cold furnaces, and whether it told.
const FUELLED: &str = "local o = {chest = storage.c.get_item_count('coal'), told = told() - storage.was, fuel = {}} for i = 1, 2 do \
    local m = storage.m[i + (#storage.m - 2)] local x = m.get_fuel_inventory().get_contents()[1] \
    o.fuel[i] = x and x.name or m.burner.currently_burning and m.burner.currently_burning.name.name or 'none' end \
    rcon.print(helpers.table_to_json(o))";

async fn run(server: &Server, code: &str) -> R<String> {
    modl(server, &format!("{PRELUDE}{HELP}{code}")).await
}

async fn case(server: &Server, code: &str) -> R<()> {
    modl(server, &format!("{PRELUDE}{WIPE}")).await?;
    check_eq!(T, run(server, code).await?.trim(), "1", "the scene");
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    modl(server, &format!("{PRELUDE}{GROUND}")).await?;
    server.lua("game.speed=30").await?;

    for (whose, maker) in [("own", "own"), ("the force's", "theirs")] {
        case(server, &three(maker)).await?;
        let from = tick(server).await?;
        let full = loop {
            let v = modj(server, &format!("{PRELUDE}{HELP}{LABS}")).await?;
            let full = v.as_array().is_some_and(|a| a.iter().all(|n| int(n) >= 40));
            if full || tick(server).await? >= from + 3600 {
                break (full, v);
            }
            wait_ticks(server, 60).await?;
        };
        check!(
            T,
            full.0,
            "{whose} chest with an arm into one of the order's labs fills all three: {}",
            full.1
        );
    }

    for (name, set) in [("arm", ARM_FUEL), ("wood", WOOD)] {
        case(server, &format!("{START}{set}")).await?;
        // (Chopping what it burns takes most of a minute: waited for, not timed.)
        let from = tick(server).await?;
        let v = loop {
            wait_ticks(server, 300).await?;
            let v = modj(server, &format!("{PRELUDE}{HELP}{FUELLED}")).await?;
            let fed = v["fuel"]
                .as_array()
                .is_some_and(|a| a.iter().all(|f| f != "none"));
            if fed || tick(server).await? >= from + 7200 {
                break v;
            }
        };
        println!("  fuel order, {name}: {v}");
        // (The arm takes a few itself: what the engineer fetched is far more.)
        let fetched = int(&v["chest"]) != if name == "arm" { 1000 } else { 30 };
        let burns = if name == "arm" { "coal" } else { "wood" };
        check!(
            T,
            v["told"] == 0
                && fetched == (name == "arm")
                && v["fuel"] == serde_json::json!([burns, burns]),
            "{name}: coal the chest's arm feeds to the order's own furnace is fetched; with it kept for another, the wood that is the world's fuel is chopped: {v}"
        );
    }

    // Lying far off: walked for when there is enough of it, not for every five.
    case(server, &far(-190.5, 5)).await?;
    let from = tick(server).await?;
    let v = loop {
        let v = modj(server, &format!("{PRELUDE}{HELP}{FAR_LOOK}")).await?;
        if tick(server).await? >= from + 12 * 3600 {
            break v;
        }
        wait_ticks(server, 300).await?;
    };
    check!(
        T,
        (1..=3).contains(&int(&v["trips"])),
        "12 minutes, a chest 200 tiles off that gets 5 a minute, at most 3 trips: {v}"
    );
    case(server, &far(-299.5, 20)).await?;
    let from = tick(server).await?;
    let v = loop {
        let v = modj(server, &format!("{PRELUDE}{HELP}{FAR_LOOK}")).await?;
        if int(&v["trips"]) > 0 && int(&v["lab"]) > 0 || tick(server).await? >= from + 7200 {
            break v;
        }
        wait_ticks(server, 120).await?;
    };
    check!(
        T,
        int(&v["trips"]) > 0 && int(&v["lab"]) > 0,
        "20 lying 300 tiles off are fetched: {v}"
    );

    server.lua("game.speed=10").await?;
    case(server, &format!("{START}{TRICKLE_SET}")).await?;
    wait_ticks(server, 120).await?;
    check_eq!(
        T,
        run(server, TRICKLE).await?.trim(),
        "1 2",
        "packs trickling in: told once, and again only after no lab was low"
    );

    case(server, &format!("{START}{FUEL_SET}")).await?;
    wait_ticks(server, 120).await?;
    let v = modj(server, &format!("{PRELUDE}{HELP}{FUEL}")).await?;
    check!(
        T,
        int(&v["once"]) == 1 && int(&v["again"]) == 2,
        "coal trickling in: told once, and again only after nothing was short: {v}"
    );

    modl(server, &format!("{PRELUDE}{WIPE}")).await?;
    let v = modj(server, &format!("{PRELUDE}{HELP}{START}{KEPT_SET}")).await?;
    check!(
        T,
        int(&v["told"]) == 0
            && v["missing"]
                .as_str()
                .is_some_and(|t| t.contains("looking through")),
        "nothing is said while it only looks: {v}"
    );
    wait_ticks(server, 120).await?;
    let v = modj(server, &format!("{PRELUDE}{HELP}{KEPT}")).await?;
    let last = v["last"].as_str().unwrap_or_default();
    check!(
        T,
        int(&v["told"]) == 1
            && last.contains("150 automation-science-pack in the steel-chest at (20.5,1.5): that chest keeps it for a machine that uses it")
            && !last.contains("left to take"),
        "a chest that has them is named with why, not said to have none left: {v}"
    );
    case(server, &format!("{START}{ASKED_FUEL}")).await?;
    wait_ticks(server, 120).await?;
    let v = modj(server, &format!("{PRELUDE}{HELP}{KEPT}")).await?;
    let last = v["last"].as_str().unwrap_or_default();
    check!(
        T,
        int(&v["told"]) == 1 && last.contains("requester") && !last.contains("left to take"),
        "fuel in a chest it may not take from is named with why, not said to have none left: {v}"
    );
    modl(
        server,
        &format!("{PRELUDE}{HELP}rec.memory = nil rcon.print(1)"),
    )
    .await?;
    Ok(())
}

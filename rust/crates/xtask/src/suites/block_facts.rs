//! What inserters really move, against what production/block_facts.lua says: every inserter kind at no, some and all of the
//! stack research, chest to chest (machines take the same), belt to chest (near and far lane, items moving or standing) and
//! chest to belt (an empty lane, a half busy one, two inserters on one lane). Printed as a table; docs/plans/bus-blocks.md
//! keeps it.
use super::util::{modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::Value;

const T: &str = "block-facts";

const INSERTERS: [&str; 5] = [
    "inserter",
    "long-handed-inserter",
    "fast-inserter",
    "bulk-inserter",
    "stack-inserter",
];
/// (case, what it is)
const CASES: [&str; 12] = [
    "chest",
    "near moving",
    "near standing",
    "far moving",
    "far standing",
    "empty lane",
    "busy lane",
    "two on a lane",
    // (Both lanes full, fed head on: what a machine takes off a main bus's line that stands or flows.)
    "full moving",
    "full standing",
    "fast full moving",
    "fast full standing",
];

/// A rig at (ox, oy): the inserter at its origin, facing north (it takes from the north and drops south). Belts run east;
/// the side a feeder joins from is the lane it fills, and the inserter drops on the far (south) one.
const RIGS: &str = r#"local s = game.surfaces[1] local f = game.forces.player
local function make(name, x, y, dir, extra) local t = {name = name, position = {x + 0.5, y + 0.5}, direction = dir, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), 'not placed: ' .. name) end
local E, SO, N, W = 4, 8, 0, 12
local function source(x, y, dir, item) local dx, dy = 0, 0 if dir == SO then dy = -1 elseif dir == N then dy = 1 else dx = -1 end local c = make('infinity-chest', x + dx, y + dy, 0) c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) make('loader-1x1', x, y, dir, {type = 'output'}) end
local function sink(x, y) make('loader-1x1', x, y, E, {type = 'input'}) return make('steel-chest', x + 1, y, 0) end
local function rig(ins, case, ox, oy)
  local r = prototypes.entity[ins].inserter_pickup_position
  r = math.floor(math.max(math.abs(r[1] or r.x), math.abs(r[2] or r.y)) + 0.5)
  make(ins, ox, oy, N)
  local function chest_source(x) local c = make('infinity-chest', x, oy - r, 0) c.set_infinity_container_filter(1, {name = 'iron-plate', count = 100, mode = 'at-least', index = 1}) end
  local function belt(y, from, to) for x = from, to do make('transport-belt', x, y, E) end end
  if case == 'chest' then chest_source(ox) return make('steel-chest', ox, oy + r, 0) end
  if case:find('full') then
    local y, fast = oy - r, case:find('^fast') ~= nil
    for x = ox - 7, ox + 6 do make(fast and 'fast-transport-belt' or 'transport-belt', x, y, E) end
    -- (The fast loader is two tiles long: its middle is on a tile's edge.)
    local function loader(x, kind) if fast then make('fast-loader', x, y, E, {position = {x + (kind == 'input' and 1 or 0), y + 0.5}, type = kind}) else make('loader-1x1', x, y, E, {type = kind}) end end
    local c = make('infinity-chest', ox - (fast and 10 or 9), y, 0) c.set_infinity_container_filter(1, {name = 'iron-plate', count = 100, mode = 'at-least', index = 1})
    loader(ox - 8, 'output')
    if case:find('moving') then loader(ox + 7, 'input') make('steel-chest', ox + (fast and 9 or 8), y, 0) end
    return make('steel-chest', ox, oy + r, 0)
  end
  local near, far = case:find('^near'), case:find('^far')
  if near or far then
    local y = oy - r
    belt(y, ox - 7, ox + 6)
    if near then source(ox - 6, y + 2, N, 'iron-plate') make('transport-belt', ox - 6, y + 1, N)
    else source(ox - 6, y - 2, SO, 'iron-plate') make('transport-belt', ox - 6, y - 1, SO) end
    if case:find('moving') then sink(ox + 7, y) end
    return make('steel-chest', ox, oy + r, 0)
  end
  local y = oy + r
  chest_source(ox)
  belt(y, ox - 7, ox + 6)
  if case == 'two on a lane' then make(ins, ox + 1, oy, N) chest_source(ox + 1) end
  if case == 'busy lane' then
    -- Another item on the same lane at half its rate: a side-load puts both lanes of a feeder on one, so a full feeder is
    -- halved twice by splitters, the other halves drained.
    source(ox - 6, y + 8, N, 'copper-plate') make('transport-belt', ox - 6, y + 7, N)
    make('splitter', ox - 6, y + 6, N, {position = {ox - 5, y + 6.5}})
    make('loader-1x1', ox - 5, y + 5, N, {type = 'input'}) make('steel-chest', ox - 5, y + 4, 0)
    make('transport-belt', ox - 6, y + 5, N) make('transport-belt', ox - 6, y + 4, N)
    make('splitter', ox - 6, y + 3, N, {position = {ox - 5, y + 3.5}})
    make('transport-belt', ox - 6, y + 2, N) make('transport-belt', ox - 6, y + 1, N)
    make('loader-1x1', ox - 5, y + 2, N, {type = 'input'}) make('steel-chest', ox - 5, y + 1, 0)
  end
  return sink(ox + 7, y)
end
"#;

/// What block_rates.lua plans for each case of one inserter: a source of one lane fills the belts.
const PLANNED: &str = "local F, R = mod('block_facts'), mod('block_rates') local out = {} local lane = 7.5 \
    for i, name in ipairs(storage.rig_inserters) do local f = F.inserter(name, game.forces.player) local one = R.put(f, lane) \
      out[i] = {f.rate, R.take(f, lane), R.take(f, lane), R.take(f, lane), R.take(f, lane), one, R.put(f, lane, lane / 2), one + R.put(f, lane, one / f.stack)} \
      local function full(supply) return (f.bulk or name == 'stack-inserter') and 0 or R.take(f, supply) end \
      for _, supply in ipairs({2 * lane, 2 * lane, 4 * lane, 4 * lane}) do out[i][#out[i] + 1] = full(supply) end end \
    rcon.print(helpers.table_to_json(out))";

/// The same edge planned at each level of research: 1.25 a second from a machine onto an empty lane.
const EDGE: &str = "local F, R = mod('block_facts'), mod('block_rates') local list = F.inserters(game.forces.player, function() return true end) \
    local got = R.pick(list, 1, 1.25, function(f) return R.put(f, 7.5) end, function(f, one) return R.put(f, 7.5, one / f.stack) end) \
    rcon.print(helpers.table_to_json({name = got.inserter.name, count = got.count}))";

/// Green science as the base game has it, planned on assembling machine 1 with both plates from the bus.
const GREEN: &str = "local F, R = mod('block_facts'), mod('block_rates') local f = game.forces.player local steps = {} \
    for _, item in ipairs({'logistic-science-pack', 'inserter', 'transport-belt', 'electronic-circuit', 'copper-cable', 'iron-gear-wheel'}) do \
      steps[item] = F.step(item, item, 'assembling-machine-1', f) end \
    local plan = {product = 'logistic-science-pack', steps = steps} local rate = assert(R.rate(plan, {})) \
    local made, takes, total = R.counts(plan, rate) local _, why = R.rate(plan, {['iron-plate'] = 2.1}, 0.67) \
    rcon.print(helpers.table_to_json({rate = rate, made = made, takes = takes, total = total, short = why}))";

/// The force's bonuses: (name, inserter, bulk, belt stack).
async fn level(server: &Server, i: i64, b: i64, s: i64) -> R<()> {
    modl(
        server,
        &format!(
            "local f = game.forces.player f.inserter_stack_size_bonus = {i} f.bulk_inserter_capacity_bonus = {b} f.belt_stack_size_bonus = {s} rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}

async fn tick(server: &Server) -> R<i64> {
    Ok(server
        .lua("rcon.print(game.tick)")
        .await?
        .trim()
        .parse()
        .unwrap_or(0))
}

async fn wait_ticks(server: &Server, n: i64) -> R<()> {
    let until = tick(server).await? + n;
    server
        .until("the game to run on", 180.0, async || {
            Ok((tick(server).await? >= until).then_some(()))
        })
        .await
}

/// What each rig's chest holds of iron plates, the tick, and what the facts say of each inserter.
async fn read(server: &Server) -> R<Value> {
    modj(
        server,
        "local n = {} for i, c in ipairs(storage.rigs) do n[i] = c.get_item_count('iron-plate') end \
         local facts = {} local F = mod('block_facts') for i, name in ipairs(storage.rig_inserters) do facts[i] = F.inserter(name, game.forces.player) end \
         rcon.print(helpers.table_to_json({tick = game.tick, n = n, facts = facts}))",
    )
    .await
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BLOCK_FACTS);
        o.space_age = true;
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let names = INSERTERS.map(|n| format!("'{n}'")).join(", ");
            let cases = CASES.map(|c| format!("'{c}'")).join(", ");
            // (The bonuses all of research gives, read before anything sets them.)
            let top = modj(
                server,
                "local f = game.forces.player f.research_all_technologies() rcon.print(helpers.table_to_json({i = f.inserter_stack_size_bonus, b = f.bulk_inserter_capacity_bonus, s = f.belt_stack_size_bonus}))",
            )
            .await?;
            let at = |k: &str| top[k].as_i64().unwrap_or(0);
            let levels = [
                ("none", 0, 0, 0),
                ("some", at("i").min(1), at("b") / 2, at("s").min(1)),
                ("all", at("i"), at("b"), at("s")),
            ];
            let green = modj(server, GREEN).await?;
            println!("vanilla green on assembling-machine-1: {green}");
            modj(
                server,
                &format!(
                    "{RIGS} local g = game.surfaces[1] g.peaceful_mode = true g.always_day = true g.request_to_generate_chunks({{180, 60}}, 8) g.force_generate_chunk_requests() \
                     for _, e in pairs(g.find_entities_filtered{{area = {{{{-40, -40}}, {{400, 160}}}}}}) do if e.type ~= 'character' then e.destroy() end end \
                     local t = {{}} for x = -40, 400 do for y = -40, 160 do t[#t + 1] = {{name = 'grass-1', position = {{x, y}}}} end end g.set_tiles(t) \
                     g.create_global_electric_network() make('electric-energy-interface', -20, -20, 0) \
                     storage.rigs, storage.rig_inserters = {{}}, {{{names}}} \
                     for i, ins in ipairs(storage.rig_inserters) do for c, case in ipairs({{{cases}}}) do storage.rigs[#storage.rigs + 1] = rig(ins, case, (c - 1) * 30, (i - 1) * 20) end end \
                     rcon.print(helpers.table_to_json({{n = #storage.rigs}}))"
                ),
            )
            .await?;
            server.lua("game.speed = 30 rcon.print(1)").await?;
            let mut slow = vec![];
            for (label, i, b, st) in levels {
                level(server, i, b, st).await?;
                // (A chest filled by one level would hold the next one back.)
                modj(server, "for _, c in ipairs(storage.rigs) do c.get_inventory(defines.inventory.chest).clear() end rcon.print('{}')").await?;
                wait_ticks(server, 900).await?;
                let first = read(server).await?;
                wait_ticks(server, 3600).await?;
                let last = read(server).await?;
                let planned = modj(server, PLANNED).await?;
                println!("research {label}: the edge of 1.25/s takes {}", modj(server, EDGE).await?);
                let seconds = (last["tick"].as_i64().unwrap_or(0) - first["tick"].as_i64().unwrap_or(0)) as f64 / 60.0;
                println!("\nresearch {label}: inserter +{i}, bulk +{b}, belt stack +{st}; items/s (and share of chest to chest by the formula)");
                println!("{:<22}{:>6}{:>7}  {}", "", "hand", "formula", CASES.map(|c| format!("{c:>15}")).join(""));
                for (k, name) in INSERTERS.iter().enumerate() {
                    let fact = &last["facts"][k];
                    let formula = fact["rate"].as_f64().unwrap_or(0.0);
                    let mut row = format!("{name:<22}{:>6}{formula:>7.2}  ", fact["hand"]);
                    for (c, case) in CASES.iter().enumerate() {
                        let at = k * CASES.len() + c;
                        let moved = last["n"][at].as_f64().unwrap_or(0.0) - first["n"][at].as_f64().unwrap_or(0.0);
                        let rate = moved / seconds;
                        row.push_str(&format!("{:>9.2} ({:>3.0}%)", rate, 100.0 * rate / formula));
                        // (A window counts whole swings: a hand of items, and two more, either way.)
                        let slack = (fact["hand"].as_f64().unwrap_or(1.0) + 2.0) / seconds;
                        let plan = planned[k][c].as_f64().unwrap_or(f64::MAX);
                        if plan > rate + slack {
                            slow.push(format!("{label} {name} {case}: planned {plan:.2}, moved {rate:.2}"));
                        }
                        if moved <= 0.0 {
                            slow.push(format!("{label} {name} {case}: nothing moved"));
                        }
                        if *case == "chest" && rate < formula - 0.03 {
                            slow.push(format!("{label} {name}: {rate:.2} under {formula:.2}"));
                        }
                    }
                    println!("{row}");
                }
            }
            server.lua("game.speed = 1 rcon.print(1)").await?;
            // Green science as the base game has it, from a bus of iron and copper.
            level(server, 0, 0, 0).await?;
            modj(server, super::block_world::FIRST_MACHINE).await?;
            let (planned, measured) = super::block_world::shaped(server, "logistic-science-pack", &["iron-plate", "copper-plate"], "function(n) return n ~= 'stack-inserter' and n ~= 'bulk-inserter' end").await?;
            check!(T, planned > 0.6 && measured >= planned * 0.96, "green built gives {measured:.2}/s of {planned:.2} planned");
            check!(T, slow.is_empty(), "{slow:?}");
            println!("Block facts test passed.");
            Ok(())
        })
        .await
    })
    .await
}

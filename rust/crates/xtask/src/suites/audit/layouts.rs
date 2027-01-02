//! The layouts' answers where two files had their own (a block's machines, a player's ghosts...).
use super::columns::{RUN, SORT, SORT_END};
use super::wanted;
use crate::R;
use crate::case::skip;
use crate::server::Server;

/// A block's machines are of one size, the only kind `block_shape` draws: a lightning rod's fastest maker is the 4x4
/// electromagnetic plant and its cable's the 3x3 assembler, so the plan takes assemblers, also when one of them can't be had.
/// Needs Space Age.
const BLOCK_SIZES: &str = r#"local P, Sh = mod('block_plan'), mod('block_shape') local pole = prototypes.entity['small-electric-pole']
    s.set_property('magnetic-field', 99) -- (what lightning rods are made under)
    local found, why = P.spec{item = 'lightning-rod', bus = {['steel-plate'] = true, ['stone-brick'] = true, ['copper-plate'] = true}, force = f, surface = s,
      center = {x = 0, y = 0}, belt = 'transport-belt', pole = {name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}
    assert(found, serpent.line(why))
    local search = Sh.start(found) while not Sh.step(search) do end
    assert(search.block, 'refused: ' .. serpent.line(search.why))
    local held = P.had({steps = found.plan.steps, machines = found.machines}, f, s, function(item) return item == 'assembling-machine-3' and 1 or 0 end)
    local w for _, m in pairs(held.machines) do assert(not w or w == m.w, 'sizes after had: ' .. serpent.line(held.machines)) w = m.w end
    s.set_property('magnetic-field', 90)"#;

/// A player's blueprint ghosts round an ore patch are ground taken: an outpost there puts no part on one, and with no
/// room left says it is them. The engineer's own ghosts are no such ground.
const GHOSTS: &str = r#"local claims = mod('claims')
    for _, x in pairs(s.find_entities_filtered{area = {{-58, -58}, {58, 58}}}) do if x ~= e then x.destroy() end end
    mod('jobs').stop(rec) e.clear_items_inside() e.teleport({-40, 0}) storage.goals, storage.parts, rec.auto = {}, nil, {fails = {}, skip = {}, skipped = {}, home = {x = -30, y = 0}}
    for x = 0, 9 do for y = -5, 4 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
    local function ghosts(x0, y0, x1, y1, tags)
      for x = x0, x1 do for y = y0, y1 do
        if x < 0 or x > 9 or y < -5 or y > 4 then s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = f, tags = tags} end
      end end
    end
    local function plan()
      storage.goals, storage.ghost_ground = {}, nil -- (ghosts are looked at once a second)
      mod('tools').run(0, 'mine_patch', {resource = 'iron-ore', per_second = 0.5})
      local goal = storage.goals[rec.id].list[1] rec.deciding_goal = goal
      local done, code, why
      for i = 1, 3000 do
        storage.tick_budget, storage.outpost_turn = nil, nil
        done, code, why = mod('outpost').step(rec, goal, function() return claims.site_keep_out(rec) end, mod('cells'))
        if done or code then break end
      end
      rec.deciding_goal = nil
      return goal, done, code, why
    end
    ghosts(-12, -18, 22, 4)
    local goal, done, code, why = plan()
    assert(done, 'no plan beside the ghosts: ' .. tostring(code) .. ' ' .. serpent.line(why))
    for _, pl in ipairs(goal.outpost.places) do
      local n = s.count_entities_filtered{type = 'entity-ghost', area = claims.place_box(pl)}
      assert(n == 0, 'a ' .. pl[1] .. ' goes on a ghost at ' .. serpent.line(pl[2].position))
    end
    for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end
    -- (and a row of them across the patch every other tile: no drill's 2x2 between)
    local function rows(tags)
      for x = 0, 9, 2 do for y = -5, 4 do s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = f, tags = tags} end end
    end
    ghosts(-55, -55, 55, 55) rows()
    goal, done, code, why = plan()
    assert(not done and code, 'planned with no room')
    G.block(rec, goal, code, why)
    assert(goal.reason:find('ghosts', 1, true), 'the ghosts unsaid: ' .. goal.reason)
    for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end
    storage.ghost_ground = nil
    ghosts(-55, -55, 55, 55, {aie = true}) rows({aie = true})
    assert(#claims.keep_out(rec) == 0 or not claims.keep_out(rec).ghosts, 'the engineer\'s own ghosts are taken ground')
    local function clear() for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end storage.ghost_ground = nil end
    clear() f.create_ghost_on_entity_death = true
    local function left_of(x, goal)
      local m = put('assembling-machine-1', x, -30.5)
      if goal then mod('parts').bind(rec.id, goal, m) end
      storage.ghost_ground = nil m.die()
      assert(s.count_entities_filtered{type = 'entity-ghost', position = {x, -30.5}} == 1, 'the game left no ghost')
    end
    local goal = {id = 'g5', item = 'iron-gear-wheel', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0, block = {outputs = {}}}
    storage.goals, storage.parts = {[rec.id] = {next = 6, list = {goal}}}, nil
    left_of(-30.5, goal)
    assert(not claims.keep_out(rec).ghosts, "the ghost of a goal's own destroyed machine is taken ground")
    left_of(-20.5)
    assert(claims.keep_out(rec).ghosts, 'the ghost of a destroyed building that is no part of ours is free ground')
    clear() storage.goals, storage.parts = {}, nil
    s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {-20.5, -20.5}, force = f}
    assert(claims.keep_out(rec).ghosts, 'an unmarked ghost is free ground')
    claims.mark_saved() storage.ghost_ground = nil
    assert(not claims.keep_out(rec).ghosts, "a ghost laid before the mark, by no player, is taken ground")
    clear() storage.goals, rec.auto = {}, nil"#;

/// Ghosts pasted on a column's ground after it was chosen, before anything is laid: nothing goes over them.
const LATE_CELL: &str = r#"fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000}
  put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') plan_out(rec)
  rec.t_most = 0 for i = 1, 900 do decide(goal) if goal.block then break end end rec.t_most = nil
  assert(goal.block and not goal.block.placed, 'no column chosen: ' .. goal.status .. ' ' .. tostring(goal.reason))
  local at = G.machine_pos(goal.block, 1)
  s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = at, force = f}
  local spot = {{math.floor(at.x), math.floor(at.y)}, {math.floor(at.x) + 1, math.floor(at.y) + 1}}
  for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or (goal.block and goal.block.placed) then break end end
  local over = s.count_entities_filtered{area = spot, force = f, name = {'assembling-machine-1', 'assembling-machine-2', 'assembling-machine-3'}}
  assert(over == 0, 'a machine was laid over the ghost')
  assert(goal.block and goal.block.placed, 'no column elsewhere: ' .. goal.status .. ' ' .. tostring(goal.reason))
  fresh(58)"#;

/// The same for a bus block: a ghost put down on a chosen spot before the block's own ghosts are laid there.
const LATE_BLOCK: &str = r#"fresh(58) e.teleport({-10, 0}) storage.blocks = nil
  for _, n in ipairs({'assembling-machine-1', 'inserter', 'long-handed-inserter', 'iron-chest', 'wooden-chest', 'transport-belt', 'underground-belt', 'splitter', 'small-electric-pole', 'medium-electric-pole'}) do e.insert{name = n, count = 200} end
  for x = -30, 30 do
    for _, line in ipairs({{10.5, 'iron-plate'}, {12.5, 'copper-plate'}}) do
      local belt = s.create_entity{name = 'transport-belt', position = {x + 0.5, line[1]}, direction = defines.direction.east, force = f}
      for lane = 1, 2 do belt.get_transport_line(lane).insert_at_back({name = line[2]}) end
    end
  end
  put('electric-energy-interface', -3, -2) put('small-electric-pole', -1.5, -1.5)
  local B = mod('block_build')
  local id = B.start(rec, {item = 'iron-gear-wheel', x = 0.5, y = 10.5, rate = 1})
  local b = B.get(id)
  -- (The bus is watched for a game minute, which a case has no ticks for: told what it would have found.)
  local function tick() storage.tick_budget, storage.outpost_turn = nil, nil
    if b.phase == 'budget' then b.left, b.totals, b.budget, b.phase = {['iron-plate'] = 15}, {}, nil, 'plan' end
    B.tick() end
  for i = 1, 3000 do tick() if b.phase == 'ghosts' or b.phase == 'blocked' or b.phase == 'cancelled' then break end end
  assert(b.phase == 'ghosts' and b.made == 0, 'no site chosen: ' .. b.phase .. ' ' .. tostring(b.why) .. serpent.line(b.siting and {b.siting.done, b.siting.code, b.siting.site, b.siting.i, b.siting.x} or {b.run ~= nil}))
  local t for _, x in ipairs(b.todo) do if x.name == 'assembling-machine-1' then t = x end end
  t = t or b.todo[#b.todo]
  local at = t.position
  local late = s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = at, force = f}
  for i = 1, 5 do tick() end
  local over = 0
  for _, g in ipairs(s.find_entities_filtered{type = 'entity-ghost', area = {{at.x - 0.4, at.y - 0.4}, {at.x + 0.4, at.y + 0.4}}}) do if g ~= late then over = over + 1 end end
  assert(late.valid and over == 0 and b.resited, 'the block was laid over the ghost: ' .. b.phase .. ' ' .. over)
  B.cancel({hung = {block = id}}) fresh(58)"#;

/// A block of one ingredient has both lanes of its belt: what one lane can't feed it is built for, as `block_check` counts
/// it once it stands.
const BOTH_LANES: &str = r#"local P, Sh = mod('block_plan'), mod('block_shape') local pole = prototypes.entity['small-electric-pole']
    local found, why = P.spec{item = 'iron-gear-wheel', bus = {['iron-plate'] = 15}, rate = 6, force = f, surface = s, can = function() return true end,
      center = {x = 0, y = 0}, belt = 'transport-belt', pole = {name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}
    assert(found, serpent.line(why))
    local search = Sh.start(found) while not Sh.step(search) do end
    assert(search.block, 'refused: ' .. serpent.line(search.why))
    assert(search.rate == nil or search.rate >= 5.9, 'rate ' .. tostring(search.rate))"#;

/// A sorting cell that found no room for its drill at the scrap patch looks there again: the ground may be free since.
/// Needs Space Age.
const SORT_AGAIN: &str = r#"for _, x in pairs(s.find_entities_filtered{name = 'scrap'}) do
    local p = x.position if p.x < 40 or p.x > 51 or p.y < 40 or p.y > 51 then x.destroy() end end -- (the map's own patches)
  drill.enabled = true e.insert{name = 'electric-mining-drill', count = 1}
  local other = {id = 'g1', item = 'pipe', origin = 'PLAYER', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0,
    block = {area = {left_top = {x = 20, y = 20}, right_bottom = {x = 70, y = 70}}, outputs = {}, cells = {}, inputs = {}}}
  storage.goals[7] = {next = 2, list = {other}} G.touch(other)
  rec.t_most = 0 go(60)
  local o = h.state(rec).sort and h.state(rec).sort[s.name]
  assert(o and not o.patch, 'no cell away from the patch: ' .. serpent.line(o and {o.x, o.y, o.patch}) .. ' ' .. tostring(goal.reason))
  storage.goals[7] = nil G.touch(other)
  h.state(rec).sort_patch_again = 0 -- (a while later)
  go(60) rec.t_most = nil
  o = h.state(rec).sort[s.name]
  assert(o.patch, 'the patch was not looked at again: the cell stays at ' .. o.x .. ',' .. o.y)"#;

/// Runs what follows with made-up prototypes beside the game's: no mod of the audit has a building of such a size.
const FAKES: &str = r#"local real = prototypes
  local fakes = {['fake-2x2'] = {tile_width = 2, tile_height = 2, type = 'assembling-machine', name = 'fake-2x2', crafting_categories = {}},
    ['fake-pump'] = {tile_width = 7, tile_height = 7}}
  prototypes = setmetatable({entity = setmetatable(fakes, {__index = function(_, k) return real.entity[k] end})}, {__index = function(_, k) return real[k] end})
  local ok, err = pcall(function()
"#;

const FAKES_END: &str = r#"
  end) prototypes = real assert(ok, err)"#;

/// Every inserter of a column's parts belt meets its machine, also a 2x2's, which covers one row above its middle.
const PARTS_ARMS: &str = r#"local sh, goals = {}, mod('goals') mod('cells_geometry').init({}, sh)
  local c = {recipes = {'copper-cable', 'electronic-circuit'}, machines = {'fake-2x2', 'fake-2x2'}, cells = {{x = 0.5, y = 0.5}, {x = 0.5, y = 4.5}},
    product = 'electronic-circuit', outputs = {}, kit = {inserter = 'inserter', long = 'long-handed-inserter', chest = 'iron-chest', pole = 'small-electric-pole'}}
  sh.settle(c, false, true, true, true)
  local places = sh.parts_places(c)
  for _, pl in ipairs(places) do
    if pl[1] == 'inserter' then
      local p, met = pl[2].position, false
      for i in ipairs(c.recipes) do
        local at = goals.machine_pos(c, i)
        met = met or (math.abs(p.x - 1 - at.x) < 1 and math.abs(p.y - at.y) < 1)
      end
      assert(met, 'an inserter off the parts belt meets no machine at ' .. p.x .. ',' .. p.y)
    end
  end"#;

/// The order of a column's cells is worked out from what each makes and takes (cells_geometry's arrange): the orders that laying
/// every try out as a column gave, up to v0.2.79 and since, for a mall, packs of steel and brick from furnaces, and columns where an
/// output that can't cross the parts belt costs them the belt, or none can be built; asked again, and after another, the same.
const COLUMN_ORDER: &str = r#"local sh = {} mod('cells_geometry').init({}, sh)
  local A, F = 'assembling-machine-3', 'stone-furnace'
  local mall, mall_makes = {}, {}
  for _, n in ipairs({'iron-gear-wheel', 'transport-belt', 'copper-cable', 'electronic-circuit', 'inserter', 'small-electric-pole', 'pipe', 'underground-belt',
    'splitter', 'long-handed-inserter', 'electric-mining-drill', 'stone-furnace', 'assembling-machine-1'}) do mall[#mall + 1] = {n, A, 1} mall_makes[n] = true end
  for _, n in ipairs({'iron-gear-wheel', 'copper-cable', 'electronic-circuit'}) do mall_makes[n] = nil end
  local packs = {{'steel-plate', F, 2}, {'firearm-magazine', A, 1}, {'piercing-rounds-magazine', A, 1}, {'grenade', A, 2}, {'stone-brick', F, 8}, {'stone-wall', A, 1},
    {'military-science-pack', A, 2}}
  local sticks = {{'refined-concrete', 'assembling-machine-1', 1}, {'refined-concrete', 'chemical-plant', 1}, {'iron-plate', F, 1}, {'steel-plate', F, 1},
    {'iron-stick', 'assembling-machine-1', 1}, {'refined-concrete', F, 1}, {'iron-plate', F, 1}, {'iron-stick', F, 1}, {'steel-plate', 'assembling-machine-1', 1},
    {'refined-concrete', F, 1}, {'iron-stick', 'assembling-machine-1', 1}, {'refined-concrete', 'chemical-plant', 1}}
  local stick_makes = {['iron-stick'] = true, ['steel-plate'] = true}
  for _, x in ipairs({
    {mall, mall_makes, true, true, '1 6 3 10 5 7 8 2 9 4 11 12 13'},
    {mall, mall_makes, false, false, '9 2 8 12 3 6 7 11 1 10 5 4 13'},
    {packs, 'military-science-pack', true, true, '1 4 3 17 5 2 7 8 9 10 11 12 13 14 15 16 6'},
    {sticks, stick_makes, true, true, '4 2 3 6 5 1 9 8 7 10 11 12'},
    {sticks, stick_makes, false, true, '4 8 3 6 5 1 9 2 7 10 11 12'},
  }) do
    local recipes, machines = {}, {}
    for _, r in ipairs(x[1]) do for _ = 1, r[3] do recipes[#recipes + 1], machines[#machines + 1] = r[1], r[2] end end
    for _ = 1, 2 do
      local got = table.concat(sh.arrange(recipes, machines, x[3], x[4], x[2], true), ' ')
      assert(got == x[5], x[1][#x[1]][1] .. ', ' .. tostring(x[3]) .. ': ' .. got .. ', not ' .. x[5])
    end
  end"#;

/// A lane another goal planned is seen as far as an underground pipe reaches, a mod's long one too.
const LONG_UNDERGROUND: &str = r#"local sh = {cats_share = function() return true end, ug_proto = function() return {reach = 30, cats = {'default'}} end,
    box_ids = function() return {} end, connections = function() return {} end, fluid_neighbourhood = function() return {}, {} end,
    key = function(x, y) return math.floor(x) .. ',' .. math.floor(y) end}
  mod('fluid_line_routes').init({}, sh)
  local lane = {axis = 'x', line = 0, lo = 50, hi = 60, cats = {'default'}}
  local ctx = {surface = s, lanes = function(a) return (lane.lo <= a.x1 and lane.hi >= a.x0) and {lane} or {} end}
  local L = {pipes = {}, grounds = {{a = {x = 0.5, y = 0.5}, b = {x = 25.5, y = 0.5}, axis = 'x', line = 0, lo = 0, hi = 25, cats = {'default'}}},
    machine = {position = {x = 0, y = 0}}, area = {left_top = {x = 0, y = 0}, right_bottom = {x = 26, y = 1}}}
  assert(sh.publish_clash({o = {ground = 'pipe-to-ground', machine = 'chemical-plant'}}, ctx, L), "another goal's lane 25 tiles on, in reach of the pair, is not seen")"#;

/// A big electric pump gets its pole outside its own footprint.
const BIG_PUMP: &str = r#"local key = function(x, y) return math.floor(x) .. ',' .. math.floor(y) end
  local sh = {ENGINE_LIMIT = 1000000, COST = {power = 0}, key = key, memo = function(S) S.m = S.m or {power = {}} return S.m end,
    can_build = function() return true end, warm_at = function() return true end, find_out_parts = function() return {} end, find_inputs = function() return {} end,
    footprint_tiles = function() local t = {} for x = -3, 3 do for y = -3, 3 do t[#t + 1] = {x, y} end end return t end}
  mod('fluid_line_routes').init({}, sh)
  local S = {o = {pump_pole = true, pump = 'fake-pump', pole = 'small-electric-pole'}, spots = {{position = {x = 0.5, y = 0.5}, direction = 0}}, pi = 1}
  local parts = sh.find_parts(S, {power = function() return {} end}, {}, {free = function() return true end}, {})
  assert(parts and parts.pump_pole, 'no pole for a 7x7 pump with all the ground free')
  assert(math.max(math.abs(parts.pump_pole.x - 0.5), math.abs(parts.pump_pole.y - 0.5)) > 3, 'the pole stands on the pump')"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    if wanted("block_sizes") {
        if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            super::case_now(server, "block_sizes", BLOCK_SIZES).await?;
        } else {
            skip("block_sizes", "needs TEST_SPACE_AGE=1");
        }
    }
    super::case(server, "ghost_ground", GHOSTS).await?;
    if wanted("both_lanes") {
        super::case(server, "both_lanes", BOTH_LANES).await?;
    }
    if wanted("sort_again") && super::columns::space_age(server, "sort_again").await? {
        super::case(
            server,
            "sort_again",
            &[RUN, SORT, SORT_AGAIN, SORT_END].concat(),
        )
        .await?;
    }
    if wanted("late_cell") {
        super::case(server, "late_cell", &[RUN, LATE_CELL].concat()).await?;
    }
    if wanted("late_block") {
        super::case(server, "late_block", &[RUN, LATE_BLOCK].concat()).await?;
    }
    for (name, code) in [
        ("parts_arms", PARTS_ARMS),
        ("column_order", COLUMN_ORDER),
        ("long_underground", LONG_UNDERGROUND),
        ("big_pump", BIG_PUMP),
    ] {
        if wanted(name) {
            super::case(server, name, &[FAKES, code, FAKES_END].concat()).await?;
        }
    }
    Ok(())
}

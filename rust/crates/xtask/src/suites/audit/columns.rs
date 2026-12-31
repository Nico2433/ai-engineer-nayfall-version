//! The audit's cases of columns, belt lines, outposts and the recycler's sites: what stands is never forgotten, nothing is
//! planned where it freezes or on another's ground, what a player takes out stays out, a refusal says what was looked at.
mod lanes;
mod rows;
mod upgraded;

use super::{case, wanted};
use crate::R;
use crate::case::skip;
use crate::server::Server;
use crate::suites::util::modl;

/// A clean engineer, a kit for columns, and `apply`: a job's `place` steps put down by script (at most `rec.t_most`).
pub(in crate::suites) const RUN: &str = r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
  rec.t_most = nil -- (kept on the record from one case to the next)
  local function clean(r) for _, x in pairs(s.find_entities_filtered{area = {{-r, -r}, {r, r}}}) do if x ~= e then x.destroy() end end end
  -- (Ore put down by script tells nobody: what was read of the ground before goes.)
  local function fresh(r) storage.sources_seen, storage.sources_counts = nil, nil mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
    clean(r) rec.built, rec.auto, storage.goals, storage.parts = {}, nil, {}, nil end
  local function kit() for _, n in ipairs({'assembling-machine-1', 'assembling-machine-2', 'assembling-machine-3', 'inserter', 'long-handed-inserter', 'iron-chest', 'wooden-chest', 'steel-chest',
      'transport-belt', 'small-electric-pole', 'medium-electric-pole'}) do e.insert{name = n, count = 60} end end
  local function apply(a, goal)
    local n = 0
    for _, st in ipairs(a and a.args and a.args.steps or {}) do
      if st.action == 'place' and n < (rec.t_most or 999) then
        local pn = prototypes.item[st.item].place_result.name
        local was = e.position e.teleport({was.x + 55, was.y + 5})
        local can = s.can_place_entity{name = pn, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f, build_check_type = defines.build_check_type.manual}
        e.teleport(was)
        local m = can and s.create_entity{name = pn, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f, recipe = st.recipe, type = st.belt_type}
        if m then n = n + 1 rec.built[m.unit_number] = m mod('outpost').placed(rec, m) mod('parts').bind(rec.id, goal, m) end
      end
    end
    return n
  end
  local function decide(goal)
    storage.tick_budget, storage.outpost_turn = nil, nil
    local a, why = mod('util').during(rec, 'deciding_goal', goal, cells.decide, rec, mod('autopilot').survey(rec), goal, h)
    return a, why, apply(a, goal)
  end
"#;

/// A column whose power goes is kept, says INSUFFICIENT_POWER, and goes on once the power is back.
const KEPT: &str = r#"fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000}
  local power = put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') plan_out(rec)
  for i = 1, 900 do
    local _, _, n = decide(goal)
    if n > 0 and power.valid then power.destroy() end
    if goal.status ~= 'ACTIVE' then break end
  end
  assert(goal.status == 'BLOCKED' and G.blocked_by(goal, 'INSUFFICIENT_POWER'), goal.status .. ' ' .. tostring(goal.reason))
  assert(goal.block, 'the column was forgotten')
  local at = goal.block.o
  assert(not G.take_again(rec, goal), 'taken up while still dark')
  put('electric-energy-interface', 0, -2)
  assert(G.take_again(rec, goal), 'not taken up once the power is back')
  for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or goal.block.placed then break end end
  local n = s.count_entities_filtered{type = 'assembling-machine'}
  assert(goal.block.placed and goal.block.o.x == at.x and goal.block.o.y == at.y and n == 1, goal.status .. ' ' .. tostring(goal.reason) .. ' machines ' .. n)
  fresh(58)"#;

/// The spot check says no where the game does for something that stays: a drill with no ore under it, a tree it would still clear.
/// A box that isn't centred keeps its own sides, turned with the building.
const BARE: &str = r#"fresh(30)
  local u, geometry = mod('util'), mod('geometry')
  assert(not u.can_build(s, f, 'electric-mining-drill', {x = 4.5, y = 4.5}, 0), 'a drill with no ore under it')
  put('tree-01', 8.5, 8.5)
  assert(u.can_build(s, f, 'assembling-machine-1', {x = 8.5, y = 8.5}, 0), 'a tree is cleared first')
  local proto = prototypes.entity['offshore-pump']
  local b = proto.collision_box
  local l, t, r, d = b.left_top.x + 0.05, b.left_top.y + 0.05, b.right_bottom.x - 0.05, b.right_bottom.y - 0.05
  for dir, want in pairs({[0] = {l, t, r, d}, {-d, l, -t, r}, {-r, -d, -l, -t}, {t, -r, d, -l}}) do
    local x = geometry.footprint(proto, {x = 0, y = 0}, dir)
    local got = {x.left_top.x, x.left_top.y, x.right_bottom.x, x.right_bottom.y}
    for i = 1, 4 do assert(math.abs(got[i] - want[i]) < 0.001, 'box facing ' .. dir .. ': ' .. serpent.line(got) .. ' not ' .. serpent.line(want)) end
  end
  fresh(30)"#;

/// The game refuses a machine on Aquilo's ice with nothing on it (tried on Nauvis, where no freezing hides it): a column goal
/// beside a floor of it goes on plain ground.
const ICE: &str = r#"fresh(58) e.teleport({-20, 20})
  local was, t = {}, {} for x = -24, 24 do for y = -24, 24 do was[#was + 1] = {name = s.get_tile(x, y).name, position = {x, y}} t[#t + 1] = {name = x <= 6 and 'ice-rough' or s.get_tile(x, y).name, position = {x, y}} end end
  s.set_tiles(t)
  local ok, err = pcall(function()
  assert(not mod('util').can_build(s, f, 'assembling-machine-1', {x = 2.5, y = 6.5}, 0), 'bare ice')
  kit() e.insert{name = 'iron-plate', count = 2000}
  put('electric-energy-interface', 0, -2) put('medium-electric-pole', 0.5, 0.5)
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
  local asked = 0
  for i = 1, 900 do
    local a = decide(goal)
    for _, st in ipairs(a and a.args and a.args.steps or {}) do
      if st.action == 'place' then
        asked = asked + 1
        assert(s.get_tile(st.x, st.y).name ~= 'ice-rough' or st.item:find('pole', 1, true), st.item .. ' planned on the ice at ' .. st.x .. ',' .. st.y)
      end
    end
    if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end
  end
  assert(asked > 0, 'nothing planned: ' .. goal.status .. ' ' .. tostring(goal.reason))
  end) fresh(58) s.set_tiles(was) assert(ok, err)"#;

/// No pole line takes a tile of the bus, its slots, the ways up to the labs, the labs themselves or their belt, whichever way it
/// runs: bus.corridor covers every part of them but their own poles.
const BUS_POLES: &str = r#"local bus = mod('bus')
  for i, m in ipairs(bus.FRAMES) do
    local g = {m = m, x0 = -30, y0 = 0, X = 20, top = 6, bottom = 6, width = 19, columns = true, turned = true}
    local keep = bus.corridor(g)
    local function kept(p)
      for _, b in ipairs(keep) do
        if p.x > b.left_top.x and p.x < b.right_bottom.x and p.y > b.left_top.y and p.y < b.right_bottom.y then return true end
      end
    end
    for k = 0, bus.SLOTS - 1 do
      for _, lane in ipairs({'south', 'north'}) do
        local riser, x = bus.riser(g, k, lane, 25)
        for what, places in pairs({slot = (bus.slot(g, k, {}, 25)), riser = riser, labs = bus.labs(g, x + 1)}) do
          for _, pl in ipairs(places) do
            assert(pl[1] == 'small-electric-pole' or kept(pl[2].position), 'frame ' .. i .. ', slot ' .. k .. ', ' .. lane .. ': a pole may take the ' .. what .. "'s " .. pl[1])
          end
        end
      end
    end
  end"#;

/// A bus whose belts, arms and poles a player upgraded still takes a new column: what stands in a part's place counts, and the
/// column's splitters go into the fast rows (a tap, not a downgrade of the belt).
const BUS: &str = r#"fresh(58) e.teleport({-30, 20}) kit() e.insert{name = 'iron-plate', count = 2000}
  local bus, B = mod('bus'), mod('build_site')
  rec.auto = {fails = {}, skip = {}, skipped = {}, ore_plan = {done = true, surface = s.name, parts = {}, frame = {m = mod('frame').make(1), x0 = -30, y0 = 0, X = 20, top = 6, bottom = 6, width = 18}}}
  local g = bus.geometry(rec.auto.ore_plan)
  local better = {['transport-belt'] = 'fast-transport-belt', ['underground-belt'] = 'fast-underground-belt', splitter = 'fast-splitter',
    inserter = 'fast-inserter', ['small-electric-pole'] = 'medium-electric-pole'}
  local function lay(pl)
    local n = prototypes.item[pl[1]].place_result.name
    s.create_entity{name = better[n] or n, position = pl[2].position, direction = (pl[2].direction or 0) * 4, force = f, type = pl[2].belt_type}
  end
  for _, pl in ipairs((bus.base(g))) do lay(pl) end
  for _, pl in ipairs(bus.power(g, 0)) do lay(pl) end
  for tx = g.X + 1, g.X + 40 do for _, ty in ipairs({5, 6, 7}) do lay({'transport-belt', {position = bus.tile(g, tx, ty), direction = bus.dir(g, 1)}}) end end
  put('electric-energy-interface', -20, 14) put('medium-electric-pole', -17.5, 14.5)
  for _, n in ipairs({'splitter', 'fast-transport-belt', 'underground-belt'}) do e.insert{name = n, count = 100} end
  e.insert{name = 'transport-belt', count = 400}
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
  local refused
  for i = 1, 900 do
    storage.tick_budget, storage.outpost_turn = nil, nil
    local a = mod('util').during(rec, 'deciding_goal', goal, cells.decide, rec, mod('autopilot').survey(rec), goal, h)
    for _, st in ipairs(a and a.args and a.args.steps or {}) do
      if st.action == 'place' then
        local n = prototypes.item[st.item].place_result.name
        if e.get_item_count(st.item) == 0 then e.insert{name = st.item, count = 20} end
        local m, _, why = B.create(e, {name = n, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f, recipe = st.recipe, type = st.belt_type}, st.item, {rec = rec})
        if m then e.remove_item{name = st.item, count = 1} rec.built[m.unit_number] = m mod('parts').bind(rec.id, goal, m) else refused = refused or mod('words.init').say(why) end
      end
    end
    assert(not refused, 'refused: ' .. tostring(refused))
    if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end
  end
  assert(goal.block and goal.block.bus, 'no column on the bus: ' .. goal.status .. ' ' .. tostring(goal.reason))
  assert(goal.block.placed, 'not built: ' .. goal.status .. ' ' .. tostring(goal.reason))
  assert(s.count_entities_filtered{type = 'splitter'} == 2, 'splitters into the fast rows: ' .. s.count_entities_filtered{type = 'splitter'})
  rec.auto = nil fresh(58)"#;

/// A column and a mall that stand and have given nothing yet lose a chest and an inserter: put back at the next decision, but for what a player
/// took out. A finished one doesn't wait for its ten minutes' look either.
const LOST_PARTS: &str = r#"for _, item in ipairs({'iron-gear-wheel', 'mall'}) do
    fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000}
    put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
    local goal = item == 'mall' and G.add_mall(rec, 'PLAYER') or G.add(rec, item, 30, 'PLAYER') plan_out(rec)
    for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end end
    assert(goal.status == 'ACTIVE' and goal.block.placed and not goal.lets_on, item .. ' ' .. goal.status .. ' ' .. tostring(goal.reason))
    -- (Its machines are measured as built; in this one tick they have no power yet.)
    for _, t in ipairs(goal.tasks) do if t.kind == 'BUILD' then t.status, t.built = 'COMPLETE', t.count or 1 end end goal.evaluated = game.tick
    local function lose(kind, how)
      for _, x in ipairs(s.find_entities_filtered{type = kind, force = f, area = goal.block.area}) do
        if rec.built[x.unit_number] then local at = {x = x.position.x, y = x.position.y}
          if how == 'taken' then mod('parts').taken(x.unit_number) x.destroy() else x.die() end return at end
      end
      error('no ' .. kind .. ' of the ' .. item)
    end
    local function there(kind, at) return s.find_entities_filtered{type = kind, force = f, position = at}[1] ~= nil end
    local out = item == 'mall' and lose('inserter', 'taken')
    local chest, arm = lose('container'), lose('inserter')
    for _ = 1, 3 do decide(goal) end
    assert(goal.status == 'ACTIVE', item .. ' ' .. goal.status .. ' ' .. tostring(goal.reason))
    for _, t in ipairs(goal.tasks) do assert(t.kind ~= 'BUILD' or t.status == 'COMPLETE', 'measured again: the case shows nothing') end
    assert(there('container', chest) and there('inserter', arm), item .. ': chest ' .. tostring(there('container', chest)) .. ', inserter ' .. tostring(there('inserter', arm)))
    assert(not out or not there('inserter', out), 'what a player took out is put back')
    decide(goal) assert(not goal.lost, 'still said to be lost')
    -- (None to be had: it says so, tries every minute, and puts it up once there is one.)
    chest = lose('container') e.clear_items_inside() decide(goal)
    for _ = 1, 3 do mod('autopilot').finished(rec, {describe = 'getting wood', auto = {goal_id = goal.id, label = 'feeding'}}, false, 'no wood within reach') end
    local a, why = decide(goal) why = why and mod('words.init').say(why) assert(goal.lost_why == 'no wood within reach', tostring(goal.lost_why))
    assert(a or why:find('destroyed (1 ', 1, true) and why:find('no wood within reach', 1, true), why)
    kit() decide(goal) assert(not there('container', chest), 'asked at every decision') goal.parts_checked = game.tick - 3600 decide(goal)
    assert(there('container', chest), item .. ': it waits ten minutes for the next try') decide(goal)
    -- (Blocked for something else: all its chests go up again, and it stays blocked.)
    G.block(rec, goal, 'NO_MATERIAL', 'set by the case') local lost = {}
    for _ = 1, item == 'mall' and 9 or 1 do lost[#lost + 1] = lose('container') end
    for _ = 1, 3 do for _, g in ipairs(G.hurt(rec, false)) do decide(g) end end
    for i, at in ipairs(lost) do assert(there('container', at), item .. ' blocked: chest ' .. i .. ' of ' .. #lost .. ' is not back') end
    assert(goal.status == 'BLOCKED' and G.blocked_by(goal, 'NO_MATERIAL') and not G.hurt(rec, false)[1], goal.status .. ' ' .. tostring(goal.reason))
    -- (Stopped because what it builds doesn't stay: left alone until it is resumed.)
    goal.status = 'ACTIVE' G.block(rec, goal, 'LAYOUT_CONFLICT', 'set by the case') lose('container')
    assert(goal.lost and not G.hurt(rec, false)[1], 'a goal stopped for its plan builds on')
    goal.status = 'COMPLETE' for _ = 1, 3 do decide(goal) end -- (Taken up, it is put back: a column has only the one.)
    goal.status = 'COMPLETE' goal.parts_checked = game.tick chest = lose('container') for _ = 1, 3 do decide(goal) end
    assert(there('container', chest), item .. ': a finished one waits for its next look')
    -- (A finished one short of a part that can't be had says so itself, in the words of the status line.)
    decide(goal) chest = lose('container') goal.lost_why, goal.parts_checked = 'no wood within reach', game.tick decide(goal)
    local said = tostring(G.describe(goal, true).problem) assert(said:find('destroyed (1 ', 1, true) and said:find('no wood within reach', 1, true), said)
    kit() goal.parts_checked = nil decide(goal) decide(goal) assert(there('container', chest) and not G.describe(goal, true).problem, 'said after it is back')
    -- (And with something put on the lost part's spot, in those words too: what the column answers then is a reason, not a sentence.)
    goal.status = 'COMPLETE' chest = lose('container') local pipe = s.create_entity{name = 'pipe', position = chest, force = f} goal.parts_checked = nil decide(goal)
    local stands = tostring(G.describe(goal, true).problem) assert(stands:find('pipe at (', 1, true) and stands:find('stands where', 1, true), stands) -- (It goes on now, so it says where the part goes, as every kind does: the part's spot, not the machines'.)
    assert(goal.status == 'COMPLETE', goal.status) pipe.destroy()
  end fresh(58)"#;

/// A column that stood and lost a part with something on its spot goes on with its other machines, says so once, shows it until the thing is
/// gone and then puts the part back: finished, and still being measured. It is counted on for what its machines give meanwhile. A save
/// with such a column BLOCKED comes back.
const STAYS: &str = r#"local news = mod('news')
  local tell, told = news.tell, {}
  news.tell = function(r, text, ...) told[#told + 1] = text return tell(r, text, ...) end
  local ok, err = pcall(function()
  for _, how in ipairs({'COMPLETE', 'measured'}) do
    fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000} told = {}
    put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
    local goal = G.add(rec, 'iron-gear-wheel', 240, 'PLAYER') plan_out(rec)
    for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end end
    local b = goal.block
    assert(b and b.placed and #b.machines >= 2, how .. ': ' .. goal.status .. ' ' .. tostring(goal.reason) .. ' ' .. serpent.line({b and b.placed, b and b.machines, goal.waiting, select(2, decide(goal))}))
    local function at(kind, p) return s.find_entities_filtered{type = kind, force = f, position = p}[1] end
    local function count(kind) return s.count_entities_filtered{type = kind, force = f, area = b.area} end
    local machines, arms = count('assembling-machine'), count('inserter')
    if how == 'COMPLETE' then
      for _, t in ipairs(goal.tasks) do if t.kind == 'BUILD' then t.status, t.built = 'COMPLETE', t.count or 1 end end
      goal.evaluated, goal.status = game.tick, 'COMPLETE'
    end
    local spot = G.machine_pos(b, #b.machines)
    local lost = assert(at('assembling-machine', spot), how .. ': no machine')
    spot = {x = lost.position.x, y = lost.position.y}
    lost.die()
    local chest = assert(s.create_entity{name = 'wooden-chest', position = spot, force = f}, how .. ': no chest')
    local arm for _, x in ipairs(s.find_entities_filtered{type = 'inserter', force = f, area = b.area}) do
      if not arm or math.abs(x.position.y - spot.y) > math.abs(arm.position.y - spot.y) then arm = x end
    end
    local arm_at = {x = arm.position.x, y = arm.position.y} arm.die()
    for _ = 1, 8 do decide(goal) end
    local state = how .. ': ' .. goal.status .. ' ' .. tostring(goal.reason)
    assert(goal.status ~= 'BLOCKED' and goal.block == b, state)
    assert(at('inserter', arm_at), state .. ': the other parts are not put back')
    local shows = tostring(G.describe(goal, true).problem)
    assert(shows:find('wooden-chest at', 1, true) and not shows:find('resume', 1, true), state .. ': ' .. shows)
    local n = 0 for _, t in ipairs(told) do if t:find('wooden-chest at', 1, true) then n = n + 1 end assert(not t:find('resume', 1, true), t) end
    assert(n == 1, state .. ': said ' .. n .. ' times: ' .. serpent.line(told))
    local gives = G.counts_for(rec, goal)
    assert(math.abs(gives - goal.rate * (machines - 1) / machines) < 0.01, how .. ': counted on for ' .. gives .. ' of ' .. goal.rate)
    chest.destroy()
    for _ = 1, 8 do decide(goal) end
    assert(at('assembling-machine', spot) and count('assembling-machine') == machines and count('inserter') == arms, how .. ': not back')
    -- (A goal still being measured says it is short of the plates the case brings by hand.)
    local after = tostring(G.describe(goal, true).problem) assert(not after:find('wooden-chest at', 1, true), how .. ': still said: ' .. after)
    assert(G.counts_for(rec, goal) == goal.rate, how .. ': counted on for less with all back')
    -- (As an earlier build left one: BLOCKED for the chest, which may still stand there.)
    goal.status = 'COMPLETE' at('assembling-machine', spot).die()
    chest = assert(s.create_entity{name = 'wooden-chest', position = spot, force = f}, how .. ': no chest again')
    G.block(rec, goal, 'NO_PLACEMENT', 'set by the case') goal.was_complete, goal.ground_taken = true, game.tick
    G.unstop_columns()
    assert(goal.status == 'COMPLETE' and not goal.blockers and not goal.was_complete, how .. ' loaded: ' .. goal.status)
    goal.parts_checked = nil for _ = 1, 3 do decide(goal) end
    assert(goal.status ~= 'BLOCKED', how .. ' loaded, then: ' .. tostring(goal.reason))
    chest.destroy() for _ = 1, 8 do decide(goal) end
    assert(at('assembling-machine', spot), how .. ' loaded: not back')
  end
  end) news.tell = tell fresh(58) assert(ok, err)"#;

/// A belt laid across a planned ore line, a drill or an arm facing another way, is not the line's own part: it is planned again.
/// The same way (a player's faster belt) it is.
const CROSSING: &str = r#"fresh(30) e.teleport({0, 20})
  local ore = mod('autopilot')
  local bad = {}
  for _, t in ipairs({{'free ground', 'transport-belt', 1}, {'a belt across', 'transport-belt', 1, 'transport-belt', 0, true},
      {'a belt against it', 'transport-belt', 1, 'transport-belt', 3, true}, {'a fast belt across', 'transport-belt', 1, 'fast-transport-belt', 0, true},
      {'a fast belt the same way', 'transport-belt', 1, 'fast-transport-belt', 1}, {'a drill turned', 'electric-mining-drill', 1, 'electric-mining-drill', 3, true},
      {'an arm turned', 'inserter', 0, 'inserter', 2, true}, {'a chest', 'iron-chest', 0, 'iron-chest', 0}, {'a furnace', 'stone-furnace', 0, 'stone-furnace', 0, false, 1, 9}}) do
    clean(30)
    local label, item, dir, name, turned, stale, x, y = table.unpack(t)
    x, y = x or 0.5, y or 8.5
    if name then assert(s.create_entity{name = name, position = {x, y}, direction = turned * 4, force = f}, label) end
    local why = ore.lines_clash(rec, {removable = {}, plan = {places = {{item, {position = {x = x, y = y}, direction = dir}}}, parts = {}, chests = {}}})
    if (why ~= nil) ~= (stale == true) then bad[#bad + 1] = label .. ': ' .. tostring(mod('words.init').made(why)) end
  end
  assert(#bad == 0, table.concat(bad, '; '))
  fresh(30)"#;

/// Another force's building on a lost part's spot is no part of the goal.
const FOREIGN: &str = r#"fresh(30)
  local m = put('assembling-machine-1', 0.5, 0.5)
  local goal = {id = 'g5', item = 'iron-gear-wheel', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0, block = {outputs = {}}}
  storage.goals = {[rec.id] = {next = 6, list = {goal}}} mod('parts').bind(rec.id, goal, m) mod('parts').died(m) m.destroy()
  local other = s.create_entity{name = 'assembling-machine-1', position = {0.5, 0.5}, force = 'enemy', raise_built = false} mod('parts').built(other)
  local unit = goal.parts['0,0'].unit
  other.destroy() storage.goals, storage.parts = {}, nil
  assert(unit == nil, "another force's machine was taken for the goal's part")"#;

/// Each bounded search says how much of the patch it tried: the direct line, the belt line, the outpost.
const BOUNDED: &str = r#"fresh(58) e.teleport({-55, 55})
  for x = 5, 54 do for y = -20, 19 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
  local all = {{left_top = {x = -200, y = -200}, right_bottom = {x = 200, y = 200}}}
  local goal = {id = 'g9', item = 'iron-plate', kit = {inserter = 'burner-inserter', chest = 'wooden-chest'},
    line = {resource = 'iron-ore', drill = 'burner-mining-drill', furnace = 'stone-furnace', recipe = 'iron-plate', units = 2, unit_rate = 15}}
  local _, why for i = 1, 6 do _, why = mod('lines').place(rec, goal, {x = 0, y = 0}, all) assert((why ~= nil) == (i == 6), 'a hundred corners a call: ' .. i) end
  why = why and mod('words.init').say(why)
  assert(why:find('600 iron-ore tiles nearest', 1, true) and why:find('of 2000', 1, true), 'line: ' .. why)
  -- (Few enough for the coal the engineer brings by hand: the coal patch a fuel drill would stand on is there or not by the cases before.)
  local belted = G.add(rec, 'iron-plate', 130, 'PLAYER')
  assert(belted.line and belted.line.mode == 'belt', 'not a belt line: ' .. belted.status .. ' ' .. tostring(belted.no_line or belted.reason))
  local code
  for i = 1, 3000 do _, code, why = mod('belt_line').step(rec, belted, {x = 0, y = 0}, all) if code then break end end
  why = why and mod('words.init').say(why)
  assert(code and why:find('800 iron-ore tiles nearest', 1, true), 'belt: ' .. tostring(code) .. ' ' .. tostring(why))
  storage.goals = {}
  mod('tools').run(0, 'mine_patch', {resource = 'iron-ore', per_second = 0.5})
  local out = storage.goals[rec.id].list[1]
  for i = 1, 3000 do
    storage.tick_budget, storage.outpost_turn = nil, nil
    local done
    done, code, why = mod('outpost').step(rec, out, all, mod('cells'))
    if done or code then break end
  end
  why = why and mod('words.init').say(why)
  assert(code == 'NO_ROOM' and why:find('600 iron-ore tiles nearest', 1, true), 'outpost: ' .. tostring(code) .. ' ' .. tostring(why))
  fresh(58)"#;

/// Fulgora with a scrap patch, the recycling parts in the pack and a copper plate goal; `go(n)` decides and builds.
pub(super) const SORT: &str = r#"local a = game.planets.fulgora.surface or game.planets.fulgora.create_surface()
  a.request_to_generate_chunks({0, 0}, 3) a.force_generate_chunk_requests()
  local t = {} for x = -60, 60 do for y = -60, 60 do t[#t + 1] = {name = 'fulgoran-dust', position = {x, y}} end end a.set_tiles(t)
  for _, x in pairs(a.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x.type ~= 'character' then x.destroy() end end
  local back = e.position fresh(10) e.teleport({-38, 38}, a) s = e.surface
  local drill = f.recipes['electric-mining-drill']
  -- (Without the big poles the cell takes the small one of the pack.)
  local big, sub = f.recipes['big-electric-pole'], f.recipes.substation
  big.enabled, sub.enabled = false, false
  local ok, err = pcall(function()
  for x = 40, 50 do for y = 40, 50 do s.create_entity{name = 'scrap', position = {x + 0.5, y + 0.5}, amount = 5000} end end
  for _, n in ipairs({'recycler', 'inserter', 'fast-inserter', 'iron-chest', 'wooden-chest', 'steel-chest', 'small-electric-pole', 'medium-electric-pole', 'lightning-rod'}) do e.insert{name = n, count = 50} end
  local goal = G.add(rec, 'copper-plate', 1, 'PLAYER')
  drill.enabled = false
  local function go(n) for i = 1, n do decide(goal) if goal.status ~= 'ACTIVE' then break end end end
  local function claimed(x, y)
    local claims = mod('claims')
    return not claims.free(claims.keep_out(rec), mod('geometry').box(x - 0.4, y - 0.4, x + 0.4, y + 0.4))
  end
"#;

pub(super) const SORT_END: &str = r#"
  end) drill.enabled, big.enabled, sub.enabled = true, true, true storage.goals = {} clean(58) e.teleport(back, 1) s = e.surface assert(ok, err)"#;

/// The sorting cell's ground is held before it all stands, the cell stays where it was planned, and a chest a player takes
/// stays out without a word against the goal.
const CELL_TAKEN: &str = r#"rec.t_most = 4 go(1) rec.t_most = nil
  local o = h.state(rec).sort[s.name]
  local x, y = o.x, o.y
  assert(claimed(x - 3, y - 1) and claimed(x - 5.5, y - 3.5), 'the sorting cell holds no ground')
  go(60)
  local now = h.state(rec).sort[s.name]
  assert(now.x == x and now.y == y and s.count_entities_filtered{name = 'recycler'} == 2, 'the cell moved or stands short')
  local c = s.find_entities_filtered{type = 'container', position = {x - 5.5, y - 3.5}, radius = 0.3}[1]
  assert(c, 'no overflow chest') mod('parts').taken(c.unit_number) c.destroy()
  go(14)
  assert(goal.status == 'ACTIVE', goal.status .. ' ' .. tostring(goal.reason))
  assert(s.count_entities_filtered{type = 'container', position = {x - 5.5, y - 3.5}, radius = 0.3} == 0, 'put back')"#;

/// The same for the hand-fed recycler's site.
const SITE_TAKEN: &str = r#"goal.recycle.sort = nil
  rec.t_most = 1 go(1) rec.t_most = nil
  local tile = h.state(rec).salvage[s.name]
  assert(claimed(tile.x + 0.5, tile.y + 1.5), "the recycler's site holds no ground")
  go(60)
  local c = s.find_entities_filtered{type = 'container', position = {tile.x + 0.5, tile.y + 1.5}, radius = 0.3}[1]
  assert(c, 'no chest') mod('parts').taken(c.unit_number) c.destroy()
  go(14)
  assert(goal.status == 'ACTIVE', goal.status .. ' ' .. tostring(goal.reason))"#;

/// The sorting cell's and the hand-fed recycler's ground is held only while it is in use: given back after a cancel with
/// nothing placed and once everything of it is picked up, held while something stands or an unlock step looked lately.
const GIVEN_BACK: &str = r#"local kind_now
  -- (Over a recycler's spot of the site.)
  local function round(spot) return claimed(spot.x + (kind_now == 'sort' and -3 or 2), spot.y - (kind_now == 'sort' and 1 or 0)) end
  local function clear_all() for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do
    if x ~= e and x.force == f and x.name ~= 'entity-ghost' then x.destroy() end end end
  for _, kind in ipairs({'sort', 'salvage'}) do
    kind_now = kind
    if kind == 'salvage' then goal.status = 'CANCELLED' goal = G.add(rec, 'copper-plate', 1, 'PLAYER') goal.recycle.sort = nil end
    rec.t_most = 0 go(1)
    local spot = h.state(rec)[kind][s.name]
    assert(round(spot), kind .. ': not held for the goal')
    G.cancel(rec.id, goal)
    assert(not round(spot), kind .. ': held after a cancel with nothing placed')
    spot.used = game.tick
    assert(round(spot), kind .. ': not held for a step under way')
    spot.used = game.tick - 36001
    assert(not round(spot), kind .. ': held for a step long gone')
    goal = G.add(rec, 'copper-plate', 1, 'PLAYER') if kind == 'salvage' then goal.recycle.sort = nil end
    rec.t_most = nil go(20)
    spot = h.state(rec)[kind][s.name]
    G.cancel(rec.id, goal)
    assert(round(spot), kind .. ': not held while it stands')
    clear_all()
    assert(not round(spot), kind .. ': held after everything was picked up')
    goal = G.add(rec, 'copper-plate', 1, 'PLAYER')
  end"#;

/// A pole or recycler standing on a site's own spot stands for the site only off other goals' ground.
const CLAIMED_SPOT: &str = r#"local geo = mod('geometry')
  local wrong = {}
  -- (The medium pole only: the one the site is planned with.)
  e.remove_item{name = 'small-electric-pole', count = 1000}
  for _, kind in ipairs({'sort', 'salvage'}) do
    for _, what in ipairs({'medium-electric-pole', 'recycler'}) do
      storage.goals, storage.parts = {}, nil h.state(rec).sort, h.state(rec).salvage = nil, nil
      for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e and x.force == f then x.destroy() end end
      goal = G.add(rec, 'copper-plate', 1, 'PLAYER') if kind == 'salvage' then goal.recycle.sort = nil end
      rec.t_most = 0 go(1) rec.t_most = nil
      local o = h.state(rec)[kind][s.name]
      local q = {x = o.x + (kind == 'sort' and 0 or 2), y = o.y}
      if what ~= 'recycler' then for _, p in ipairs(o.parts) do if p.type == 'electric-pole' then q = p break end end end
      local area = geo.box(o.box.left_top.x - 1, o.box.left_top.y - 1, o.box.right_bottom.x + 1, o.box.right_bottom.y + 1)
      local other = {id = 'g1', item = 'pipe', origin = 'PLAYER', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0,
        block = {area = area, outputs = {}, cells = {}, inputs = {}}}
      storage.goals[7] = {next = 2, list = {other}} G.touch(other)
      local theirs = put(what, q.x, q.y)
      go(60)
      local on = 0
      for _, x in ipairs(s.find_entities_filtered{force = f, area = {{area.left_top.x, area.left_top.y}, {area.right_bottom.x, area.right_bottom.y}}}) do
        if x ~= theirs and x ~= e then on = on + 1 end
      end
      if on > 0 then wrong[#wrong + 1] = kind .. ' with a ' .. what .. ': ' .. on .. ' parts' end
      G.cancel(rec.id, goal)
    end
  end
  assert(not wrong[1], "built on another goal's ground: " .. table.concat(wrong, '; '))"#;

/// Given back, a site's ground stays so under a player's building, or another goal's, on one of its old spots.
const STRAY: &str = r#"rec.t_most = 0 go(1) rec.t_most = nil
  local spot = h.state(rec).sort[s.name]
  G.cancel(rec.id, goal)
  local p = spot.parts[1]
  local function held() return claimed(spot.x - 3, spot.y - 1) end
  assert(not held(), 'held after a cancel with nothing placed')
  local x = put('small-electric-pole', p.x, p.y)
  assert(not held(), "held for a player's building")
  rec.built[x.unit_number] = x
  local column = {id = 'g5', item = 'iron-gear-wheel', status = 'COMPLETE', surface = s.name, tasks = {}, trace = {}, made = 0, block = {outputs = {}}}
  mod('parts').bind(rec.id, column, x)
  assert(not held(), "held for another goal's part")"#;

/// A recycler the player places by hand inside the recycler's site, beside its spot: the site is found again round it.
const BY_HAND: &str = r#"goal.recycle.sort = nil rec.t_most = 0 go(1) rec.t_most = nil
  local tile = h.state(rec).salvage[s.name]
  local hand = put('recycler', tile.x + 1, tile.y - 2)
  go(20)
  assert(goal.status == 'ACTIVE', goal.status .. ' ' .. tostring(goal.reason))
  assert(hand.valid and s.count_entities_filtered{name = 'recycler'} == 1, 'recyclers ' .. s.count_entities_filtered{name = 'recycler'})
  local now = h.state(rec).salvage[s.name]
  assert(claimed(now.x + 2, now.y), 'the site round it is not held')"#;

/// No electric column where its machines would freeze: the refusal says the ground does.
const COLD: &str = r#"local a = game.planets.aquilo.surface or game.planets.aquilo.create_surface()
  a.request_to_generate_chunks({0, 0}, 3) a.force_generate_chunk_requests()
  local t = {} for x = -60, 60 do for y = -60, 60 do t[#t + 1] = {name = 'ice-platform', position = {x, y}} end end a.set_tiles(t)
  for _, v in ipairs(t) do v.name = 'concrete' end a.set_tiles(t)
  for _, x in pairs(a.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x.type ~= 'character' then x.destroy() end end
  local back = e.position fresh(10) e.teleport({-20, 20}, a) s = e.surface
  local ok, err = pcall(function()
  kit() e.insert{name = 'iron-plate', count = 2000}
  put('electric-energy-interface', 0, -2) put('medium-electric-pole', 0.5, 0.5)
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
  for i = 1, 900 do
    decide(goal)
    assert(s.count_entities_filtered{type = 'assembling-machine'} == 0, 'a machine was put where it freezes')
    if goal.status ~= 'ACTIVE' then break end
  end
  assert(goal.status == 'BLOCKED' and goal.reason:find('freezes', 1, true), goal.status .. ' ' .. tostring(goal.reason))
  end) storage.goals = {} clean(40) e.teleport(back, 1) s = e.surface assert(ok, err)"#;

/// Whether the server runs Space Age; says `name` is skipped when not.
pub(super) async fn space_age(server: &Server, name: &str) -> R<bool> {
    let out = modl(
        server,
        "rcon.print(tostring(script.active_mods['space-age'] ~= nil))",
    )
    .await?;
    if out.trim() == "true" {
        return Ok(true);
    }
    skip(name, "needs TEST_SPACE_AGE=1");
    Ok(false)
}

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, body) in [
        ("bare_ground", BARE),
        ("upgraded_bus", BUS),
        ("bus_poles", BUS_POLES),
        ("crossing_line", CROSSING),
        ("kept_column", KEPT),
        ("lost_parts", LOST_PARTS),
        ("column_stays", STAYS),
        ("foreign_part", FOREIGN),
        ("bounded_said", BOUNDED),
    ] {
        case(server, name, &[RUN, body].concat()).await?;
    }
    for (name, code) in [
        ("cell_taken", [RUN, SORT, CELL_TAKEN, SORT_END].concat()),
        ("site_taken", [RUN, SORT, SITE_TAKEN, SORT_END].concat()),
        ("ground_back", [RUN, SORT, GIVEN_BACK, SORT_END].concat()),
        ("by_hand", [RUN, SORT, BY_HAND, SORT_END].concat()),
        ("claimed_spot", [RUN, SORT, CLAIMED_SPOT, SORT_END].concat()),
        ("stray_building", [RUN, SORT, STRAY, SORT_END].concat()),
        ("cold_column", [RUN, COLD].concat()),
        ("bare_ice", [RUN, ICE].concat()),
    ] {
        if wanted(name) && space_age(server, name).await? {
            case(server, name, &code).await?;
        }
    }
    upgraded::cases(server).await?;
    lanes::cases(server).await?;
    rows::cases(server).await
}

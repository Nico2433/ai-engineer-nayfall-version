//! The audit's cases of what a player changes under a goal (an upgraded part, a part taken out), of the pole and the
//! tries of the recycler's plans, and of a bus slot given back from away.
use super::super::{case, wanted};
use super::{RUN, SORT, SORT_END, space_age};
use crate::R;
use crate::server::Server;

/// `upgrade(name, to)`: a player puts `to` where each `name` stands; `things()`: how many of the force's buildings stand.
const UPGRADE: &str = r#"local function upgrade(name, to)
    local n = 0
    for _, x in ipairs(s.find_entities_filtered{name = name, force = f}) do
      local m = s.create_entity{name = to, position = x.position, direction = x.direction, force = f, fast_replace = true, spill = false}
      assert(m and not x.valid, name .. ' not replaced') mod('parts').built(m) n = n + 1
    end
    return n
  end
  local function things() return s.count_entities_filtered{force = f, type = {'container', 'inserter', 'furnace', 'electric-pole', 'lightning-attractor'}} end
"#;

/// A sorting cell whose chests and arms a player upgraded is still the cell: it reads its input chest and goes on.
const CELL_UPGRADED: &str = r#"go(60)
  assert(s.count_entities_filtered{name = 'recycler'} == 2, 'the cell stands short')
  local chest = prototypes.item[goal.recycle.chest].place_result.name
  local arm = prototypes.item[goal.recycle.sort.inserter].place_result.name
  assert(upgrade(chest, 'steel-chest') > 0 and upgrade(arm, 'fast-inserter') > 0, 'nothing upgraded')
  local before = things()
  local o = h.state(rec).sort[s.name]
  s.find_entities_filtered{name = 'steel-chest', position = {o.x - 0.5, o.y + 3.5}, radius = 0.3}[1].insert{name = 'scrap', count = 117}
  local a, why
  for i = 1, 10 do a, why = decide(goal) end
  assert(goal.status == 'ACTIVE' and things() == before, goal.status .. ' ' .. tostring(goal.reason) .. ' ' .. before .. ' then ' .. things())
  assert(why and mod('words.init').say(why):find('117 scrap', 1, true), 'the cell is not read: ' .. tostring(why and mod('words.init').say(why) or a and a.describe))"#;

/// The same for the hand-fed recycler's site: what its recycler made goes on into the upgraded chest.
const SITE_UPGRADED: &str = r#"goal.recycle.sort = nil
  go(60)
  assert(upgrade(prototypes.item[goal.recycle.chest].place_result.name, 'steel-chest') > 0, 'no chest upgraded')
  local before = things()
  local r = s.find_entities_filtered{name = 'recycler'}[1]
  r.get_output_inventory().insert{name = 'copper-plate', count = 5}
  local a, why = decide(goal)
  assert(goal.status == 'ACTIVE' and things() == before, goal.status .. ' ' .. tostring(goal.reason) .. ' ' .. before .. ' then ' .. things())
  assert(a and tostring(a.describe):find('into the goal', 1, true), 'the site is not run: ' .. tostring(a and a.describe or why))"#;

/// The cell with the big poles and the lightning collector researched: what goes up fits side by side.
const CELL_POLES: &str = r#"big.enabled, sub.enabled = true, true
  local collector = f.recipes['lightning-collector']
  local was = collector.enabled collector.enabled = true
  e.insert{name = 'big-electric-pole', count = 50} e.insert{name = 'lightning-collector', count = 50}
  go(60) collector.enabled = was
  assert(goal.status == 'ACTIVE' and s.count_entities_filtered{name = 'recycler'} == 2,
    goal.status .. ' ' .. tostring(goal.reason) .. ' recyclers ' .. s.count_entities_filtered{name = 'recycler'})
  assert(s.count_entities_filtered{name = {'big-electric-pole', 'lightning-collector'}} == 0, 'a 2x2 part in a 1x1 spot')"#;

/// Jobs that were cut (never run to their end) use up no tries; ones that ran do, and a resume or a new goal starts over.
const CUT_TRIES: &str = r#"rec.t_most = 0
  local function job()
    local a = decide(goal)
    local places = false
    for _, st in ipairs(a and a.args and a.args.steps or {}) do places = places or st.action == 'place' end
    assert(places, 'no place job: ' .. goal.status .. ' ' .. tostring(goal.reason))
    return a
  end
  for i = 1, 9 do job() end
  for i = 1, 6 do local a = job() mod('autopilot').finished(rec, {auto = a.info, describe = a.describe}, true, {}) end
  decide(goal)
  assert(goal.status == 'BLOCKED', 'six jobs ran and it goes on: ' .. goal.status)
  mod('tools').run(0, 'goal', {action = 'resume', id = goal.id})
  job()"#;

/// A farm whose harvest chest and arm a player upgraded still has them.
const FARM_UPGRADED: &str = r#"fresh(30)
  local tower, arm, chest = put('agricultural-tower', 0.5, 0.5), put('inserter', 2.5, 0.5), put('iron-chest', 3.5, 0.5)
  local goal = {id = 'g7', item = 'yumako', status = 'ACTIVE', surface = s.name, trace = {}, tasks = {{kind = 'BUILD'}, {kind = 'VERIFY'}},
    farm = {tower = 'agricultural-tower', chest = 'iron-chest', inserter = 'inserter', seed = 'yumako-seed', plant = 'yumako-tree',
      unit = tower.unit_number, force = f.name, home = {x = 0, y = 0}, harvested = 0, seen = 0,
      site = {tower = tower.position, inserter = arm.position, chest = chest.position, dir = 0}}}
  storage.goals = {[rec.id] = {next = 8, list = {goal}}}
  G.evaluate(rec, goal)
  assert(goal.tasks[1].status == 'COMPLETE', 'not built to begin with')
  upgrade('iron-chest', 'steel-chest') upgrade('inserter', 'fast-inserter')
  goal.evaluated = nil G.evaluate(rec, goal)
  local state = goal.tasks[1].status
  storage.goals = {} fresh(30)
  assert(state == 'COMPLETE', 'the upgraded farm is not there: ' .. state)"#;

/// A bus goal cancelled while its engineer is on another planet, or has no body, gives its slot and lane back.
const SLOT_AWAY: &str = r#"fresh(30)
  local function goal_on_bus()
    local goal = {id = 'g8', item = 'automation-science-pack', status = 'ACTIVE', surface = s.name, force = f.name, trace = {}, tasks = {},
      block = {bus = {slot = 0}, area = {{40, 40}, {43, 43}}, recipes = {'x'}, science = {pack = 'automation-science-pack', lane = 'south'}, outputs = {{cell = 1}}}}
    storage.goals = {[rec.id] = {next = 9, list = {goal}}}
    rec.auto.bus_slots, rec.auto.science_lanes = {['0'] = 'g8'}, {['automation-science-pack'] = 'south'}
    return goal
  end
  h.state(rec)
  rec.auto.ore_plan = {done = true, site = {x = -20, y = -20}, chests = {{x = -12.5, y = -20}, {x = -12.5, y = -8}}}
  local auto, body = rec.auto, rec.entity
  local goal = goal_on_bus()
  rec.auto, rec.auto_at, rec.auto_by_surface = {}, 'elsewhere', {[s.name] = auto}
  G.cancel(rec.id, goal)
  local away = next(auto.bus_slots) == nil and next(auto.science_lanes) == nil
  rec.auto, rec.auto_at, rec.auto_by_surface = auto, nil, nil
  goal = goal_on_bus()
  rec.entity, rec.died_on = nil, s.name
  local ok, err = pcall(G.cancel, rec.id, goal)
  rec.entity, rec.died_on = body, nil
  local dead = next(auto.bus_slots) == nil
  storage.goals = {} fresh(30)
  assert(ok, err) assert(away, 'kept the slot, cancelled from away') assert(dead, 'kept the slot, cancelled without a body')"#;

/// An outpost short of a belt a player took carries on if ore arrives all the same, else says so.
const OUTPOST_SHORT: &str = r#"fresh(58) e.teleport({-30, 30})
  for _, n in ipairs({'burner-mining-drill', 'transport-belt', 'underground-belt', 'splitter', 'inserter', 'burner-inserter', 'wooden-chest', 'iron-chest', 'small-electric-pole'}) do e.insert{name = n, count = 60} end
  e.insert{name = 'coal', count = 200}
  for x = 5, 24 do for y = -10, 9 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
  mod('tools').run(0, 'mine_patch', {resource = 'iron-ore', drills = 3})
  local goal = storage.goals[rec.id].list[1]
  local last, built = nil, 0
  for i = 1, 600 do
    local a, why, n = decide(goal)
    last, built = why or a and a.describe or last, built + n
    if goal.status ~= 'ACTIVE' or goal.outpost.placed then break end
  end
  assert(goal.outpost.placed, 'not built: ' .. goal.status .. ' ' .. tostring(goal.reason) .. '; last ' .. tostring(last) .. '; put up ' .. built ..
    '; surface ' .. s.name .. ' ' .. serpent.line(e.position) .. ' places ' .. #(goal.outpost.places or {}))
  local belt = s.find_entities_filtered{type = 'transport-belt', force = f}[1]
  assert(belt, 'no belt: ' .. goal.status .. ' ' .. tostring(goal.reason) .. ' placed ' .. tostring(goal.outpost.placed) .. ' places ' .. #(goal.outpost.places or {}) .. ' surface ' .. s.name .. ' notes ' .. tostring(select(2, decide(goal))))
  mod('parts').taken(belt.unit_number) belt.destroy()
  local O = goal.outpost
  -- (Its drills burning: one with no fuel would be the reason for too little, and the part taken out isn't blamed then.)
  for _, d in ipairs(s.find_entities_filtered{type = 'mining-drill', force = f}) do
    d.get_fuel_inventory().insert{name = 'coal', count = 5}
    d.burner.currently_burning = 'coal' d.burner.remaining_burning_fuel = 4000000
    assert(d.status ~= defines.entity_status.no_fuel, 'the scene: a drill has no fuel')
  end
  local function judge(whole_since)
    O.whole_since = whole_since
    goal.evaluated, goal.samples = nil, {{tick = game.tick - 3600, delivered = O.delivered or 0}}
    G.evaluate(rec, goal)
    return goal.status
  end
  local early = judge(game.tick - 3600)
  local late, reason = judge(game.tick - 100000), tostring(goal.reason)
  local want = mod('util').rate_text(O.expect_s * 60)
  -- (Resumed, then a drill taken from the finished outpost.)
  mod('tools').run(0, 'goal', {action = 'resume', id = goal.id})
  local drill = s.find_entities_filtered{type = 'mining-drill', force = f}[1]
  mod('parts').taken(drill.unit_number) drill.destroy()
  goal.status, goal.evaluated = 'COMPLETE', nil
  G.evaluate(rec, goal)
  local problem = tostring(O.problem)
  storage.goals = {} fresh(58)
  assert(early == 'ACTIVE', 'paused over its first minute: ' .. early)
  assert(late == 'PAUSED_BY_OWNER' and reason:find('of the ' .. want .. ' ', 1, true), late .. ' ' .. reason .. ' (wanted ' .. want .. ')')
  assert(not problem:find('powered', 1, true), 'a drill taken out: ' .. problem)"#;

/// Keep-busy's own recycler site counts its tries beside the failed jobs autopilot keeps, not in their place.
const OWN_TRIES: &str = r#"local tally = mod('autopilot_core')
  local salvage = mod('salvage')
  local e_ = rec.entity
  local ctx = mod('reach').context(e_.force, e_.surface, h.state(rec).home or e_.position, {fluids = true})
  local intent = {tech = 'automation', recycle = mod('reach').recycle_for(ctx, 'copper-plate')}
  local tech = f.technologies.automation
  local was = tech.researched tech.researched = false
  local ok2, err2 = pcall(function()
    tally.tally(rec, 'anything', false, 'no way there')
    local function look()
      storage.tick_budget, storage.outpost_turn = nil, nil
      local a, why, cant, code = salvage.advance(rec, mod('autopilot').survey(rec), intent, h, h.unlock_advance)
      return a, why or cant, code
    end
    for i = 1, 6 do
      local a, why
      for n = 1, 20 do a, why = look() if a and a.tries then break end end
      assert(a and a.tries, 'no place job: ' .. tostring(why or a and a.describe))
      mod('autopilot').finished(rec, {auto = {goal = 'recycle', label = 'recycling', what = a.describe, tries = a.tries}, describe = a.describe}, i % 2 == 0, {})
      tally.tally(rec, 'anything', false, 'no way there')
    end
    local _, why, code = look()
    assert(code == 'NO_PLACEMENT', 'six jobs ran and it goes on: ' .. tostring(why))
  end)
  tech.researched = was
  assert(ok2, err2)"#;

/// A chest of a site made a logistic one is still its chest: nothing goes on the same tile, and what is in it counts.
const MADE_LOGISTIC: &str = r#"goal.recycle.sort = nil
  go(60)
  assert(upgrade(prototypes.item[goal.recycle.chest].place_result.name, 'passive-provider-chest') == 1, 'no chest to change')
  local c = s.find_entities_filtered{name = 'passive-provider-chest'}[1]
  local at = c.position
  local r = s.find_entities_filtered{name = 'recycler'}[1]
  r.get_output_inventory().insert{name = 'copper-plate', count = 5}
  local a, why = decide(goal)
  local function on_tile() return s.count_entities_filtered{force = f, position = at, radius = 0.3} end
  assert(on_tile() == 1, on_tile() .. ' buildings on the chest tile')
  assert(a and tostring(a.describe):find('into the goal', 1, true), 'the site is not run: ' .. tostring(a and a.describe or why))
  c.insert{name = 'copper-plate', count = 7}
  goal.evaluated = nil G.evaluate(rec, goal)
  assert(goal.recycle.collected >= 1, 'what the provider holds is not counted')
  local state, steps = h.stage(rec, mod('autopilot').survey(rec), {label = 'test', places = {{'wooden-chest', {position = at}}}, row = 'try', as_stands = true})
  assert(state == 'done' and #steps == 0, 'a wooden chest planned on the provider: ' .. tostring(state))
  -- (A way under the ground is not the belt on it.)
  put('underground-belt', at.x, at.y + 6)
  assert(not mod('parts').on_spot(s, f, 'transport-belt', {x = at.x, y = at.y + 6}), 'an underground belt taken for a belt')"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, body) in [("slot_away", SLOT_AWAY), ("outpost_short", OUTPOST_SHORT)] {
        case(server, name, &[RUN, body].concat()).await?;
    }
    for (name, code) in [
        (
            "cell_upgraded",
            [RUN, SORT, UPGRADE, CELL_UPGRADED, SORT_END].concat(),
        ),
        (
            "site_upgraded",
            [RUN, SORT, UPGRADE, SITE_UPGRADED, SORT_END].concat(),
        ),
        ("cell_poles", [RUN, SORT, CELL_POLES, SORT_END].concat()),
        ("cut_tries", [RUN, SORT, CUT_TRIES, SORT_END].concat()),
        ("farm_upgraded", [RUN, UPGRADE, FARM_UPGRADED].concat()),
        ("own_site_tries", [RUN, SORT, OWN_TRIES, SORT_END].concat()),
        (
            "chest_logistic",
            [RUN, SORT, UPGRADE, MADE_LOGISTIC, SORT_END].concat(),
        ),
    ] {
        if wanted(name) && space_age(server, name).await? {
            case(server, name, &code).await?;
        }
    }
    Ok(())
}

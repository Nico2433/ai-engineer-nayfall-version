//! The audit's cases of who may change a goal: a blocked one goes on with what stands, only an asking puts back, resumes or
//! changes one, a pause is its pauser's to end, and a site search is asked again by itself.
use super::case;
use super::columns::RUN;
use crate::R;
use crate::server::Server;

/// A powered gear column that stands (`build`), the replan pass (`pass`) and a site search run to its end (`search`).
const SET: &str = r#"fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000}
  put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
  -- (A case's decisions all come in one tick: keep-busy's guard against a step that comes round in one is for a real tick.)
  do local once = decide decide = function(goal) local st = h.state(rec) st.rounds, st.resting = nil, nil return once(goal) end end
  local function build(rate)
    local goal = G.add(rec, 'iron-gear-wheel', rate, 'PLAYER', nil, nil, true) plan_out(rec)
    for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end end
    assert(goal.block and goal.block.placed, 'no column: ' .. goal.status .. ' ' .. tostring(goal.reason))
    return goal
  end
  local function pass()
    storage.goals[rec.id].replan_at = 0
    for i = 1, 6 do storage.tick_budget, storage.outpost_turn = nil, nil G.replan_tick(rec, h.gathers) plan_out(rec) end
  end
  local function search(goal)
    local last
    for i = 1, 3000 do
      storage.tick_budget, storage.outpost_turn = nil, nil
      local done, why, stuck, code = cells.plan_site(rec, goal, h)
      if done then return 'found' end
      if stuck then goal.block = nil G.block(rec, goal, code or 'NO_PLACEMENT', why) return code end
      last = why
    end
    local S = goal.fluid_search or {}
    return 'searching: ' .. tostring(last) .. ' ' .. serpent.line({S.stage, S.what, S.steps, S.work, S.fi, S.step})
  end
"#;

/// A blocked goal planned again, or asked for again, goes on with the column that stands; what a player took stays out.
const KEPT_AGAIN: &str = r#"local goal = build(30)
  local at, id = goal.block.o, goal.id
  local function count(kind) return s.count_entities_filtered{type = kind} end
  local inserters = count('inserter')
  local function same(how, parts)
    assert(goal.id == id and goal.status == 'ACTIVE' and goal.block and goal.block.o.x == at.x and goal.block.o.y == at.y
      and mod('parts').stands(goal), how .. ': ' .. goal.status .. ' block ' .. serpent.line(goal.block and goal.block.o))
    for i = 1, 60 do decide(goal) end
    assert(count('assembling-machine') == 1 and count('inserter') == parts, how .. ': ' .. count('assembling-machine') .. ' machines, ' .. count('inserter') .. ' inserters')
  end
  G.block(rec, goal, 'NO_MATERIAL', 'the test') pass() same('planned again', inserters)
  for _, rate in ipairs({30, 60}) do
    G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
    local got, there = G.add(rec, 'iron-gear-wheel', rate, 'PLAYER', nil, nil, true)
    assert(got == goal and there, 'asked at ' .. rate .. ': another goal ' .. got.id .. ' beside ' .. id)
    same('asked again at ' .. rate, inserters)
  end
  local taken = s.find_entities_filtered{type = 'inserter'}[1]
  mod('parts').taken(taken.unit_number, nil) taken.destroy()
  G.block(rec, goal, 'NO_MATERIAL', 'the test') pass() same('planned again, a part taken', inserters - 1)
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
  G.add(rec, 'iron-gear-wheel', 30, 'PLAYER', nil, nil, true)
  assert(mod('parts').removed(goal) == 0, 'asked again: the taken part is not wanted back')
  fresh(58)"#;

/// A goal added to feed another, or keep-busy's own, leaves a paused or blocked one as it is and makes its own.
const ASKED_ONLY: &str = r#"for x = 25, 44 do for y = -5, 14 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 100000} end end
  for x = -45, -31 do for y = 10, 24 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 100000} end end
  -- (Put down by script: what an earlier case found absent round home is still kept for a minute.)
  storage.sources_seen = nil
  local made = G.add(rec, 'iron-plate', 60, 'PLAYER', nil, nil, true) plan_out(rec)
  assert(made.status == 'ACTIVE', 'no plate goal: ' .. made.status .. ' ' .. tostring(made.reason))
  mod('tools').run(0, 'goal', {action = 'pause', id = made.id})
  local parent = build(30)
  local said, supply = {}, mod('supply_goals')
  local was = G.supply_short
  G.supply_short = function() return {{item = 'iron-plate', have = 0, need = 60, ore = {name = 'iron-ore'}}} end
  local function needs()
    parent.supply_at, rec.supply_tried, said = nil, nil, {}
    for i = 1, 3 do plan_out(rec) parent.supply_at = nil supply.step(rec, parent, function(_, text) said[#said + 1] = text end) end
    local own
    for _, g in ipairs(G.list(rec.id)) do if g.item == 'iron-plate' and g.id ~= made.id and g.status ~= 'CANCELLED' then own = g end end
    return own, table.concat(said, ' | ')
  end
  local function check(status, why)
    local own, text = needs()
    assert(made.status == status and made.rate == 60, why .. ': the player\'s goal is ' .. made.status .. ' at ' .. made.rate)
    assert(own, why .. ': no part of its own; ' .. tostring(parent.short))
    assert(text:find(made.id .. ' makes iron-plate but is ' .. why, 1, true) and text:find('resume ' .. made.id, 1, true) or why == 'blocked'
      and text:find(made.id .. ' makes iron-plate but is blocked', 1, true), why .. ': said ' .. text)
    G.cancel(rec.id, own) G.supply_short = was
    G.supply_short = function() return {{item = 'iron-plate', have = 0, need = 60, ore = {name = 'iron-ore'}}} end
  end
  local ok, err = pcall(function()
    check('PAUSED', 'paused by you')
    G.take_up(rec.id, made)
    local chest = put('wooden-chest', 40.5, 20.5) rec.built[chest.unit_number] = chest
    made.block = {outputs = {{chest = {x = 40.5, y = 20.5}}}}
    mod('parts').bind(rec.id, made, chest) mod('parts').taken(chest.unit_number, nil) chest.destroy() G.parts_watch()
    assert(made.status == 'PAUSED_BY_OWNER', 'not paused for its chest: ' .. made.status)
    check('PAUSED_BY_OWNER', 'paused')
    assert(mod('parts').removed(made) == 1, 'the taken chest was put back')
    mod('parts').restore(made) G.take_up(rec.id, made) made.block = nil
    G.block(rec, made, 'NO_PLACEMENT', 'the test')
    check('BLOCKED', 'blocked')
  end)
  G.supply_short = was
  assert(ok, err)
  -- a maker long blocked: what counted on it makes its own, and the player's keeps its rate
  storage.goals[rec.id].list = {parent}
  local gears = parent
  G.block(rec, gears, 'NO_PLACEMENT', 'the test') gears.finished = game.tick - 100000
  local counting = {id = 'g90', item = 'automation-science-pack', kind = 'automate', surface = s.name, origin = 'PLAYER', status = 'ACTIVE', tasks = {}, trace = {},
    counts_on = {['iron-gear-wheel'] = {goal = gears.id, need = 10}}}
  table.insert(storage.goals[rec.id].list, counting)
  storage.tick_budget = nil
  G.check_makers(rec, counting)
  assert(gears.status == 'BLOCKED' and gears.rate == 30, 'the maker is ' .. gears.status .. ' at ' .. gears.rate)
  assert(counting.counts_on['iron-gear-wheel'] and counting.counts_on['iron-gear-wheel'].goal ~= gears.id, 'no maker of its own: ' .. serpent.line(counting.counts_on))
  local same = G.add(rec, 'iron-gear-wheel', 30, 'AUTONOMOUS')
  assert(gears.status == 'BLOCKED' and gears.origin == 'PLAYER' and same == gears, 'keep-busy changed the player\'s blocked goal: ' .. gears.status .. ' ' .. same.id)
  fresh(58)"#;

/// A goal of keep-busy's a player paused holds nothing up and stays paused through off and on.
const PAUSED_BY: &str = r#"local A = mod('autopilot')
  local first = G.next_autonomous(rec, false, false)
  assert(first and first ~= 'mall', 'nothing to start: ' .. tostring(first))
  local a = G.add(rec, first, 10, 'AUTONOMOUS')
  mod('tools').run(0, 'goal', {action = 'pause', id = a.id})
  local next_item = G.next_autonomous(rec, false, false)
  assert(next_item and next_item ~= first, 'a paused one holds back the next: ' .. tostring(next_item))
  local b = G.add(rec, next_item, 10, 'AUTONOMOUS')
  local ok, err = pcall(function()
    A.reset(rec, false)
    assert(b.status == 'PAUSED', 'off: ' .. b.status)
    A.reset(rec, true)
    assert(a.status == 'PAUSED', 'off and on undid the player\'s pause: ' .. a.status)
    assert(b.status ~= 'PAUSED', 'off and on left keep-busy\'s own pause: ' .. b.status)
    -- (A block on the bus that no longer gives it: the player's pause stays.)
    a.superseded, storage.keep_busy = 'hung', {[rec.id] = true}
    mod('block_goal').released(rec, 'hung')
    assert(a.status == 'PAUSED' and not a.superseded, 'released: ' .. a.status)
    -- (A save from before: no note of who paused it. With the switch off then, it was the switch; with it on, a player.)
    local function old() b.status, b.paused_from, b.paused_by = 'PAUSED', 'ACTIVE', nil end
    old() storage.keep_busy = {} G.migrate_pauses()
    A.reset(rec, true)
    assert(b.status ~= 'PAUSED', 'an old save\'s switch pause stays for good: ' .. b.status)
    old() storage.keep_busy = {[rec.id] = true} G.migrate_pauses()
    A.reset(rec, false) A.reset(rec, true)
    assert(b.status == 'PAUSED', 'an old save\'s player pause was undone: ' .. b.status)
    -- (One a block stood in for was paused by the block, switch on or not: it comes back once the block gives no more.)
    old() b.superseded, storage.keep_busy = 'hung', {[rec.id] = true} G.migrate_pauses()
    mod('block_goal').released(rec, 'hung')
    assert(b.status == 'ACTIVE' and not b.superseded, 'an old save\'s superseded goal never comes back: ' .. b.status)
    a.paused_by, storage.keep_busy = nil, {} G.migrate_pauses()
    assert(a.origin == 'PLAYER' or a.paused_by == 'autopilot', a.paused_by)
    old() b.origin = 'PLAYER' G.migrate_pauses()
    assert(b.paused_by == 'player', 'a player\'s own goal: ' .. tostring(b.paused_by))
  end)
  storage.keep_busy, rec.auto = {}, nil
  assert(ok, err)
  fresh(58)"#;

/// A goal blocked for want of a site is searched for again by itself once something changed, further apart each time,
/// and nothing is said until it is found.
const SITE_WAKES: &str = r#"local function ore(x1, x2, y1, y2) for x = x1, x2 do for y = y1, y2 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 100000} end end storage.sources_seen = nil end
  local function told() local n = 0 for _, v in ipairs(storage.events) do if v.kind == 'goal_blocked' then n = n + 1 end end return n end
  local function something_removed() local w = put('stone-wall', -55.5, -55.5) w.destroy{raise_destroy = true} end
  local function due(goal) goal.finished = game.tick - 200000 if goal.wake then goal.wake.from = goal.finished end end
  ore(30, 32, 0, 2)
  -- (140 a minute, not 150: above 144 the line needs a coal patch near home for its fuel, and another case may have taken the map's.)
  local plates = G.add(rec, 'iron-plate', 140, 'PLAYER', nil, nil, true) plan_out(rec)
  assert(plates.line and plates.line.mode == 'belt', 'no belt line: ' .. plates.status .. ' ' .. tostring(plates.reason or plates.no_line))
  local code = search(plates)
  assert(code == 'NO_SITE' and plates.status == 'BLOCKED', 'no refusal to start from: ' .. tostring(code) .. ' ' .. tostring(plates.reason))
  local before = told()
  due(plates) pass()
  assert(plates.status == 'BLOCKED', 'searched again with nothing built or removed since')
  something_removed() due(plates) pass()
  assert(plates.status == 'ACTIVE', 'not searched for again: ' .. plates.status)
  assert(search(plates) == 'NO_SITE' and told() == before, 'said again: ' .. (told() - before) .. ' ' .. tostring(plates.reason))
  assert(plates.wake.wait == 2 * 18000, 'no longer pause: ' .. tostring(plates.wake.wait))
  something_removed() pass()
  assert(plates.status == 'BLOCKED', 'searched again before its pause was over')
  ore(5, 54, -20, 19)
  something_removed() due(plates) pass()
  assert(plates.status == 'ACTIVE' and search(plates) == 'found', 'not found once there is room: ' .. plates.status .. ' ' .. tostring(plates.reason))
  G.note_waiting(rec, plates, nil, nil)
  assert(not plates.wake, 'still marked as waiting for a site')
  -- the same for a fluid line that had no well
  storage.goals = {} clean(58) put('electric-energy-interface', -12, -12) put('small-electric-pole', -10.5, -10.5)
  for x = -45, -31 do for y = 10, 24 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 100000} end end
  storage.sources_seen = nil
  local tiles, old = {}, {}
  for x = -55, -35 do for y = -40, -25 do tiles[#tiles + 1] = {name = 'water', position = {x, y}} old[#old + 1] = {name = s.get_tile(x, y).name, position = {x, y}} end end
  s.set_tiles(tiles)
  local ok, err = pcall(function()
    local plastic = G.add(rec, 'plastic-bar', 15, 'PLAYER', nil, nil, true) plan_out(rec)
    local code = search(plastic)
    assert(code == 'NO_WELL', 'no refusal to start from: ' .. tostring(code) .. ' ' .. tostring(plastic.reason))
    for i = 0, 2 do s.create_entity{name = 'crude-oil', position = {-20 + i * 9, 40}, amount = 3000000} end
    something_removed() due(plastic) pass()
    assert(plastic.status == 'ACTIVE', 'not searched for again: ' .. plastic.status)
    -- (The layout itself is long: what counts here is that the search finds the wells and goes on to lay the line out.)
    code = search(plastic)
    assert(plastic.status == 'ACTIVE' and (code == 'found' or code:find('"sites"', 1, true)), 'not past the wells: ' .. code .. ' ' .. tostring(plastic.reason))
  end)
  s.set_tiles(old)
  assert(ok, err)
  fresh(58)"#;

/// Keep-busy's own goal, blocked half built, stays its goal for the item: at another rate, through off and on, and no block
/// is hung beside it.
const OWN_AGAIN: &str = r#"local goal = build(30)
  goal.origin = 'AUTONOMOUS'
  local id = goal.id
  local function same(how)
    assert(goal.id == id and goal.status == 'ACTIVE' and goal.block and mod('parts').stands(goal), how .. ': ' .. goal.status)
    local live = 0
    for _, g in ipairs(G.list(rec.id)) do if g.item == goal.item and g.status ~= 'CANCELLED' then live = live + 1 end end
    assert(live == 1, how .. ': ' .. live .. ' goals')
  end
  assert(G.building(goal) and G.add(rec, 'iron-gear-wheel', 45, 'AUTONOMOUS') == goal, 'a second set while the first is built')
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
  local got = G.add(rec, 'iron-gear-wheel', 60, 'AUTONOMOUS') plan_out(rec)
  assert(got == goal, 'at another rate: ' .. got.id .. ' beside ' .. id)
  same('at another rate')
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test') G.retry_blocked(rec) same('off and on')
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
  local BF, setting = mod('bus_find'), settings.global['ai-engineer-use-force-production'].value
  local was = BF.possible
  BF.possible = function() return true end
  settings.global['ai-engineer-use-force-production'] = {value = true}
  local hung = mod('block_goal').auto(rec, 'iron-gear-wheel', 60, 1e9)
  BF.possible = was settings.global['ai-engineer-use-force-production'] = {value = setting}
  assert(hung == nil, 'a block beside the half built column: ' .. serpent.line(hung))
  fresh(58)"#;

/// A block asked for again with the place it was first given goes on; only another place replaces it.
const SAME_PLACE: &str = r#"local goal = G.add_custom(rec, {kind = 'automate', item = 'iron-plate', rate = 60, origin = 'PLAYER', surface = s.name, force = f.name,
    key = 'hung:iron-plate:' .. s.name, status = 'ACTIVE', trace = {}, hung = {boxes = {}}, tasks = {{kind = 'BUILD', target = 'iron-plate', item = 'iron-plate',
    executor = 'hung', rate = 60}, {kind = 'VERIFY', target = 'iron-plate', rate = 60}}})
  goal.hung.block = mod('block_build').start(rec, {item = 'iron-plate', x = 10.5, y = 4.5, rate = 1, goal_id = goal.id})
  local part = put('wooden-chest', 20.5, 20.5) mod('parts').bind(rec.id, goal, part)
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
  local got = mod('block_goal').try(rec, 'iron-plate', {x = 10.5, y = 4.5}, 60)
  assert(got == goal and goal.status == 'ACTIVE', 'the same words let it go: ' .. goal.status)
  G.block(rec, goal, 'EXECUTOR_ERROR', 'the test')
  mod('block_goal').try(rec, 'iron-plate', {x = 40.5, y = 4.5}, 60)
  assert(goal.status == 'CANCELLED', 'another place kept the old block: ' .. goal.status)
  fresh(58)"#;

/// A supply line the player paused, or whose parts they took, is waited for: not built beside, not dropped with a goal they only paused.
const LINE_PAUSED: &str = r#"for x = 25, 44 do for y = -5, 14 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 100000} end end
  for x = -45, -31 do for y = 10, 24 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 100000} end end
  storage.sources_seen = nil
  local supply, was = mod('supply_goals'), G.supply_short
  G.supply_short = function() return {{item = 'iron-plate', have = 0, need = 60, ore = {name = 'iron-ore'}}} end
  local ok, err = pcall(function()
    local parent = build(30)
    local function step() for i = 1, 3 do rec.supply_tried, parent.supply_at = nil, nil supply.step(rec, parent, function() end) plan_out(rec) end end
    local function lines()
      local all = {}
      for _, g in ipairs(G.list(rec.id)) do if g.item == 'iron-plate' and g.status ~= 'CANCELLED' then all[#all + 1] = g end end
      return all
    end
    step()
    local own = lines()[1]
    assert(#lines() == 1 and G.is_supply(own) and own.line and own.status == 'ACTIVE', 'no supply line: ' .. #lines() .. ' ' .. tostring(parent.short))
    local function waits(what)
      step()
      assert(#lines() == 1, what .. ': a second line beside the paused one')
      assert(parent.short:find(own.id .. ', which makes it, is paused', 1, true), what .. ': ' .. parent.short)
    end
    own.block = {placed = true}
    G.pause(rec.id, own, nil, 'player')
    waits('built, paused')
    own.block = nil G.take_up(rec.id, own)
    G.pause(rec.id, own, 'PAUSED_BY_OWNER')
    waits('a part taken')
    G.take_up(rec.id, own)
    G.pause(rec.id, parent, 'PAUSED_BY_OWNER')
    supply.release(rec)
    assert(own.status ~= 'CANCELLED', 'its unbuilt line was dropped though the goal is only paused')
  end)
  G.supply_short = was
  assert(ok, err)
  fresh(58)"#;

/// A machine of a hand-fed goal whose recipe the player changed (to one with a fluid): left alone and said, the goal goes on.
/// (Two steps: the machine put there has its power a tick later.)
const RECIPE_SET: &str = r#"e.remove_item{name = 'assembling-machine-3', count = 1000} f.recipes['assembling-machine-3'].enabled = false
  local goal = build(30)
  f.recipes['assembling-machine-3'].enabled, f.recipes['concrete'].enabled = true, true
  local m = s.find_entities_filtered{type = 'assembling-machine'}[1]
  assert(m.name == 'assembling-machine-2', 'the scene: built with ' .. m.name)
  m.set_recipe('concrete')
  assert(m.get_recipe().name == 'concrete', 'not set')
  storage.changed = {goal = goal.id, machine = m}"#;

const RECIPE_CHANGED: &str = r#"do local once = decide decide = function(goal) local st = h.state(rec) st.rounds, st.resting = nil, nil return once(goal) end end
  local goal, m = G.get(rec.id, storage.changed.goal), storage.changed.machine
  storage.changed = nil
  for i = 1, 60 do decide(goal) end
  assert(goal.status == 'ACTIVE', goal.status .. ': ' .. tostring(goal.reason))
  assert(m.get_inventory(defines.inventory.crafter_input).is_empty(), 'the changed machine was fed')
  local said = table.concat(G.lacks(rec, goal, {}), '; ')
  assert(said:find('another recipe', 1, true), 'not said: ' .. said)
  local seen = tostring(G.describe(goal, true, rec).problem)
  assert(seen:find('another recipe', 1, true), 'not in its status: ' .. seen)
  fresh(58)"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, body) in [
        ("kept_again", KEPT_AGAIN),
        ("asked_only", ASKED_ONLY),
        ("paused_by", PAUSED_BY),
        ("site_wakes", SITE_WAKES),
        ("own_again", OWN_AGAIN),
        ("same_place", SAME_PLACE),
        ("line_paused", LINE_PAUSED),
    ] {
        case(server, name, &[RUN, SET, body].concat()).await?;
    }
    case(server, "recipe_changed", &[RUN, SET, RECIPE_SET].concat()).await?;
    crate::suites::util::wait_ticks(server, 60).await?;
    case(server, "recipe_changed", &[RUN, RECIPE_CHANGED].concat()).await?;
    Ok(())
}

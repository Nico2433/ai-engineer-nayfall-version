//! The audit's cases of `standing-22`'s rows: each upgrades a part as a player does and asks the thing that went wrong.
use super::super::{case, wanted};
use super::{RUN, space_age};
use crate::R;
use crate::server::Server;

/// A player's upgrade of `old` to `to`, as the events tell it: before the build, the build, the part's.
const HAND: &str = r#"local function upgrade(old, to)
    local pos, dir = old.position, old.direction
    local recipe = old.type == 'assembling-machine' and old.get_recipe()
    mod('built').replacing(old)
    local new = s.create_entity{name = to, position = pos, direction = dir, force = f, fast_replace = true, spill = false}
    assert(new and not old.valid, to .. ' is not in its place')
    if recipe then new.set_recipe(recipe.name) end
    mod('built').replaced(new) mod('parts').built(new)
    return new
  end
  local function has_step(a, action, at)
    for _, st in ipairs(a and a.args and a.args.steps or {}) do
      if st.action == action and (not at or math.abs(st.x - at.x) < 0.1 and math.abs(st.y - at.y) < 0.1) then return true end
    end
    return false
  end
"#;

/// A column of `item` built by the goal, powered; `finish` false stops before it is told placed.
const COLUMN: &str = r#"local function column(item, finish)
    fresh(58) e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000} e.insert{name = 'copper-plate', count = 2000}
    put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5)
    local goal = G.add(rec, item, 30, 'PLAYER') plan_out(rec)
    for i = 1, 900 do
      local _, _, n = decide(goal)
      if goal.status ~= 'ACTIVE' or goal.block and (finish and goal.block.placed or not finish and n > 0) then break end
    end
    if finish then assert(goal.block and goal.block.placed, 'no column: ' .. goal.status .. ' ' .. tostring(goal.reason)) end
    return goal
  end
"#;

/// Row 1: a finished column's upgraded machine goes to the bus with the rest.
const TO_BUS: &str = r#"local goal = column('iron-gear-wheel', true)
  goal.status = 'COMPLETE'
  local asm = upgrade(s.find_entities_filtered{type = 'assembling-machine'}[1], 'assembling-machine-2')
  local a = cells.move_to_bus(rec, mod('autopilot').survey(rec), h, false)
  local took = has_step(a, 'pick_up', asm.position)
  local said = tostring(a and a.describe)
  storage.goals = {} fresh(58)
  assert(took, 'the upgraded machine is left behind: ' .. said)"#;

/// Row 2: a column that moves off a taken site takes its upgraded machine.
const TO_SITE: &str = r#"local goal = column('iron-gear-wheel', true)
  local asm = upgrade(s.find_entities_filtered{type = 'assembling-machine'}[1], 'assembling-machine-2')
  goal.block.placed, goal.moving = nil, true
  local a = decide(goal)
  local took = has_step(a, 'pick_up', asm.position)
  local said = tostring(a and a.describe)
  storage.goals = {} fresh(58)
  assert(took, 'the upgraded machine is left behind: ' .. said)"#;

/// Row 4: an upgraded hand-over arm still hands over: its ingredient isn't carried by hand.
const HANDOVER: &str = r#"local goal = column('electronic-circuit', true)
  -- (A craft's worth: with plenty of it held, a machine an arm feeds is topped up all the same.)
  e.insert{name = 'copper-cable', count = 5}
  local arm, fed
  for _, x in ipairs(s.find_entities_filtered{type = 'inserter'}) do
    local from = s.find_entities_filtered{position = x.pickup_position, type = 'assembling-machine'}[1]
    local to = s.find_entities_filtered{position = x.drop_position, type = 'assembling-machine'}[1]
    if from and to and from.get_recipe().name == 'copper-cable' then arm, fed = x, to.position end
  end
  assert(arm, 'no hand-over arm in the column')
  local function carried()
    local a = decide(goal)
    for _, st in ipairs(a and a.args and a.args.steps or {}) do -- (Into the machine this arm feeds: others of the column have no cable cell beside them.)
      if st.item == 'copper-cable' and st.action == 'insert' and math.abs(st.x - fed.x) < 0.6 and math.abs(st.y - fed.y) < 0.6 then return true end
    end
    return false
  end
  local before = carried()
  upgrade(arm, 'fast-inserter')
  local after = carried()
  storage.goals = {} fresh(58)
  assert(not before, 'cable carried beside a plain arm')
  assert(not after, 'cable carried beside the upgraded arm')"#;

/// Row 6: a mall chest made a passive provider before the mall is told placed still gets its limit.
const MALL_BAR: &str = r#"local goal = column('iron-gear-wheel', false)
  goal.block.placed = nil
  local c
  for i = 1, 50 do
    c = s.find_entities_filtered{type = 'container'}[1]
    if c then break end
    decide(goal)
  end
  assert(c and not goal.block.placed, 'no chest before the column is told placed')
  local out = upgrade(c, 'passive-provider-chest')
  goal.products = {'iron-gear-wheel'}
  for i = 1, 900 do decide(goal) if goal.block.placed or goal.status ~= 'ACTIVE' then break end end
  local placed = goal.block.placed
  local inv = out.get_inventory(defines.inventory.chest)
  local bar, size = inv.get_bar(), #inv
  storage.goals = {} fresh(58)
  assert(placed, 'not placed') assert(bar <= size, 'the provider has no limit')"#;

/// Row 13: a building of the engineer's upgraded before the goal recorded it is the goal's part.
const UNRECORDED: &str = r#"fresh(30)
  local old = put('stone-furnace', 3, 3) rec.built[old.unit_number] = old
  local at = old.position
  local new = upgrade(old, 'steel-furnace')
  local goal = {id = 'g9', item = 'iron-plate', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}}
  mod('parts').filter(rec, goal, {{'stone-furnace', {position = at}}})
  local part = goal.parts and goal.parts[math.floor(at.x) .. ',' .. math.floor(at.y)]
  fresh(30)
  assert(part and part.name == 'steel-furnace', 'not recorded: ' .. serpent.line(part))"#;

/// The engineer's chest made a logistic or a steel one is still its to feed and empty; a chest a player put there after taking
/// the engineer's out is the player's.
const OWN_CHEST: &str = r#"fresh(30)
  local function surveyed(c)
    for _, x in ipairs(mod('autopilot').survey(rec).chests) do if x == c then return true end end
    return false
  end
  for i, to in ipairs({'passive-provider-chest', 'requester-chest', 'steel-chest'}) do
    local old = put('iron-chest', 3 * i + 0.5, 3.5) mod('built').add(rec, old)
    local new = upgrade(old, to)
    assert(rec.built[new.unit_number] == new, to .. ' is not the engineer\'s')
    assert(surveyed(new), to .. ' is not read by the survey')
  end
  local old = put('iron-chest', 12.5, 3.5) mod('built').add(rec, old)
  mod('built').replacing(old) mod('built').remove(rec, old.unit_number) old.destroy()
  -- (A later tick: the note is this tick's only.)
  for _, note in pairs(storage.replacing or {}) do note.tick = note.tick - 1 end
  local theirs = put('passive-provider-chest', 12.5, 3.5)
  mod('built').replaced(theirs)
  local taken = rec.built[theirs.unit_number] ~= nil
  fresh(30)
  assert(not taken, 'the player\'s chest was taken for the engineer\'s')"#;

/// A fluid line's machine upgraded in quality only is still the line's machine, by a player's hand and by the robots.
const FLUID_QUALITY: &str = r#"local told = {}
  for i, hand in ipairs({true, false}) do
    fresh(30)
    local old = put('chemical-plant', 5.5, 5.5) rec.built[old.unit_number] = old
    local at = old.position
    local key = 'chemical-plant@' .. math.floor(at.x) .. ',' .. math.floor(at.y)
    local goal = {id = 'g9', item = 'sulfur', fluid = true, status = 'ACTIVE', surface = s.name, tasks = {}, trace = {},
      -- (With the pipes and the facing other goals' layouts read of it, should one look.)
      block = {fluid = {pipes = {}, machine = {entity = 'chemical-plant', position = at, direction = 0}, units = {[key] = old.unit_number}}}}
    storage.goals = {[rec.id] = {next = 10, list = {goal}}}
    mod('parts').bind(rec.id, goal, old)
    mod('built').replacing(old)
    -- (The robots mine the old one first: the mined event.)
    if not hand then mod('parts').taken(old.unit_number, nil, old) end
    local new = s.create_entity{name = 'chemical-plant', quality = 'uncommon', position = at, force = f, fast_replace = true, spill = false}
    assert(new and not old.valid, 'not replaced')
    mod('built').replaced(new) mod('parts').built(new)
    local got = mod('fluid_line').machine(rec, goal)
    told[#told + 1] = (hand and 'hand ' or 'robots ') .. tostring(got == new)
  end
  fresh(30)
  local all = table.concat(told, ', ')
  assert(all == 'hand true, robots true', all)"#;

/// Row 3: an outpost's drills are each read by what they are: one upgraded leaves the others counted.
const ONE_DRILL: &str = r#"fresh(58) e.teleport({-30, 30})
  for _, n in ipairs({'burner-mining-drill', 'transport-belt', 'underground-belt', 'splitter', 'inserter', 'burner-inserter', 'wooden-chest', 'iron-chest', 'small-electric-pole'}) do e.insert{name = n, count = 60} end
  e.insert{name = 'coal', count = 200}
  for x = 5, 24 do for y = -10, 9 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
  mod('tools').run(0, 'mine_patch', {resource = 'iron-ore', drills = 3})
  local goal = storage.goals[rec.id].list[1]
  for i = 1, 600 do decide(goal) if goal.status ~= 'ACTIVE' or goal.outpost.placed then break end end
  assert(goal.outpost.placed, 'not built: ' .. goal.status .. ' ' .. tostring(goal.reason))
  upgrade(s.find_entities_filtered{name = 'burner-mining-drill'}[1], 'aie-test-drill')
  goal.evaluated = nil G.evaluate(rec, goal)
  local built, all, op = goal.outpost.drills_built, #goal.outpost.drills, tostring(goal.outpost.operating)
  storage.goals = {} fresh(58)
  assert(built == all, built .. ' of ' .. all .. ' drills counted, ' .. op)"#;

/// Row 10: the joint pipe upgraded isn't the joint taken out.
const JOINT: &str = r#"fresh(30)
  local pipe = put('pipe', 5.5, 5.5) rec.built[pipe.unit_number] = pipe
  local at = pipe.position
  local new = upgrade(pipe, 'aie-test-pipe')
  local goal, b = {}, {piped = {laid = true, item = 'pipe', run = {at}}}
  local why = mod('piped_column').refused(e, goal, b)
  fresh(30)
  assert(not why and not goal.no_join, tostring(why))"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, body) in [
        ("row1_to_bus", [COLUMN, TO_BUS].concat()),
        ("row2_to_site", [COLUMN, TO_SITE].concat()),
        ("row4_handover", [COLUMN, HANDOVER].concat()),
        ("row6_mall_bar", [COLUMN, MALL_BAR].concat()),
        ("row13_unrecorded", UNRECORDED.into()),
        ("own_chest_upgraded", OWN_CHEST.into()),
    ] {
        case(server, name, &[RUN, HAND, &body].concat()).await?;
    }
    // (A second burner drill and pipe of the same size: the fixture mod's, loaded with Space Age.)
    for (name, body) in [
        ("row3_one_drill", ONE_DRILL),
        ("row10_joint", JOINT),
        ("fluid_quality", FLUID_QUALITY),
    ] {
        if wanted(name) && space_age(server, name).await? {
            case(server, name, &[RUN, HAND, body].concat()).await?;
        }
    }
    Ok(())
}

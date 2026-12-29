-- GROUND's working-out from made-up facts, a row a case: the no, the first thing that stays, and how many things are cleared, pass,
-- move and stay; after them the cells job/ground itself reads, a spot each. No ticks. (Run by the case `groundrows`.)
local D = mod('ground_decide')
local out = {}
-- A thing on the spot; `x`: its other facts. It has a unit number unless `x.unit` is false.
local function a(type, x)
  local t = {type = type, name = type, unit = true}
  for k, v in pairs(x or {}) do t[k] = v end
  return t
end
local function is(name, row, facts, want)
  local r = D.decide(facts, row)
  local got = (r.no or 'ok') .. ' ' .. (r.by and r.by.name or '-') .. ' ' .. #r.cleared .. '/' .. #r.passes .. '/' .. #r.moves .. '/' .. #r.stays
  if got ~= want then out[#out + 1] = name .. ': ' .. got .. ', not ' .. want end
end
local function on(...) return {refused = true, things = {...}} end
local ours = {ours = true}

is('words: nothing named', 'blueprint', on(), 'refused - 0/0/0/0')
is('words: water', 'blueprint', {refused = true, water = true}, 'water - 0/0/0/0')
is('words: a car is named', 'blueprint', on(a('car')), 'taken car 0/0/0/1')
is('goal: a wall', 'goal', on(a('wall')), 'taken wall 0/0/0/1')
is('goal: a cliff', 'goal', on(a('cliff', {unit = false})), 'taken cliff 0/0/0/1')
is('goal: its own chest', 'goal', on(a('container', ours)), 'taken container 0/0/0/1')
is('goal: a car', 'goal', on(a('car')), 'refused - 0/1/0/0')
is('goal: a biter and a wall', 'goal', on(a('unit'), a('wall')), 'taken wall 0/1/0/1')
is('goal: a plant', 'goal', on(a('plant')), 'refused - 1/0/0/0')
is('goal: a crop of its farm', 'goal', on(a('plant', {crop = true})), 'taken plant 0/0/0/1')
is('works: a car', 'works', on(a('car')), 'refused - 0/1/0/0')
is('works: its own pole', 'works', on(a('electric-pole', ours)), 'moves - 0/0/1/0')
is('works: its own pole and a wall', 'works', on(a('electric-pole', ours), a('wall')), 'taken wall 0/0/1/1')
is('works: touched by a player', 'works', on(a('electric-pole', {ours = true, touched = true})), 'taken electric-pole 0/0/0/1')
is('works: what the base runs on', 'works', on(a('transport-belt', {ours = true, base = true})), 'taken transport-belt 0/0/0/1')
is('works: a goal\'s part', 'works', on(a('container', {ours = true, goal = true})), 'taken container 0/0/0/1')
is('works: a chest that is kept', 'works', on(a('container', {ours = true, kept = true})), 'taken container 0/0/0/1')
is('works: a plant', 'works', on(a('plant')), 'refused - 1/0/0/0')
is('works: a crop of its farm', 'works', on(a('plant', {crop = true})), 'taken plant 0/0/0/1')
is('works: what has no number', 'works', on(a('cliff', {unit = false})), 'refused - 0/0/0/1')
is('works: the game says yes', 'works', {}, 'ok - 0/0/0/0')
is('order: a goal\'s ground, nothing of it still goes there', 'order', {goal = {}}, 'ok - 0/0/0/0')
is('order: a part still goes there', 'order', {goal = {ahead = true}}, 'goal - 0/0/0/0')
is('order: ore aside, whoever stands there', 'order', on(a('character')), 'taken character 0/0/0/1')
is('ghosts: free', 'ghosts', {}, 'ok - 0/0/0/0')
is('ghosts: the mods before a goal', 'ghosts', {mod = 'x', goal = {why = 'y'}}, 'mod - 0/0/0/0')
is('ghosts: a goal before a tower', 'ghosts', {goal = {why = 'x'}, tower = true}, 'goal - 0/0/0/0')
is('ghosts: a planting area', 'ghosts', {tower = true}, 'tower - 0/0/0/0')
if not D.movable{ours = true} or D.movable{ours = true, touched = true} or D.movable{} then out[#out + 1] = 'movable' end

-- What drives, walks or flies, each type by name: none is in a building's way.
for _, type in ipairs({'character', 'unit', 'spider-unit', 'segmented-unit', 'segment', 'car', 'spider-vehicle', 'combat-robot',
    'construction-robot', 'logistic-robot'}) do
  is('goal: passes, ' .. type, 'goal', on(a(type)), 'refused - 0/1/0/0')
end

-- What GROUND gathers and ROWS only says to gather: asked of job/ground in the game, a spot a cell. Turn a cell off and its row is red.
local ground = mod('job.ground')
clean_scene()
local function at(name, row, x, y, item, want)
  local r = ground.at(rec, {name = item, position = {x = x, y = y}, direction = 0}, row)
  local got = (r.no or 'ok') .. ' ' .. (r.by and r.by.name or '-')
  if got ~= want then out[#out + 1] = name .. ': ' .. got .. ', not ' .. want end
end
put('stone-wall', 6.5, 0.5)
at('goal.find', 'goal', 6.5, 0.5, 'wooden-chest', 'taken stone-wall')
at('works.find', 'works', 6.5, 0.5, 'wooden-chest', 'taken stone-wall')
at('blueprint.find', 'blueprint', 6.5, 0.5, 'wooden-chest', 'taken stone-wall')
at('goal.gate', 'goal', 10.5, 0.5, 'wooden-chest', 'ok -')
at('works.gate', 'works', 10.5, 0.5, 'wooden-chest', 'ok -')
put('chemical-plant', 15.5, 0.5)
at('goal.upgrade', 'goal', 15.5, 0.5, 'assembling-machine-1', 'refused -')
local chest = put('wooden-chest', 20.5, 0.5)
rec.built[chest.unit_number] = chest
local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
goal.status = 'PAUSED'
mod('parts').bind(rec.id, goal, chest)
at('works.keeps', 'works', 20.5, 0.5, 'transport-belt', 'taken wooden-chest')
storage.goals = {}
s.set_tiles({{name = 'water', position = {25, 0}}})
at('blueprint.water', 'blueprint', 25.5, 0.5, 'wooden-chest', 'water -')
-- The row `order` asks the game first: a free spot has no no (with its gate off this row is red), and a refused one is named.
local function said(name, row, x, y, item, want)
  local got = ground.said(ground.at(rec, {name = item, position = {x = x, y = y}, direction = 0}, row)) or '-'
  if not string.find(got, want, 1, true) then out[#out + 1] = name .. ': ' .. got .. ', not ' .. want end
end
at('order.free', 'order', 34.5, 0.5, 'wooden-chest', 'ok -')
put('tree-01', 38.5, 0.5)
at('order.tree', 'order', 38.5, 0.5, 'wooden-chest', 'taken tree-01')
at('order.water', 'order', 25.5, 0.5, 'wooden-chest', 'refused -')
put('stone-furnace', 42, 1)
at('order.kind', 'order', 42, 1, 'stone-furnace', 'taken stone-furnace')
e.teleport({46.5, 0.5})
at('order.engineer', 'order', 46.5, 0.5, 'wooden-chest', 'taken character')
said('order.you', 'order', 46.5, 0.5, 'wooden-chest', 'you (the engineer is standing there)')
e.teleport({0, 0})
s.spill_item_stack{position = {50.5, 0.5}, stack = {name = 'iron-plate', count = 1}}
local lying = s.find_entities_filtered{type = 'item-entity', position = {50.5, 0.5}, radius = 2}[1]
local words = ground.said({no = 'taken', engineer = e, things = {{entity = lying, name = lying.name, box = lying.bounding_box}}}) or '-'
if not string.find(words, 'items on the ground', 1, true) then out[#out + 1] = 'said.items: ' .. words end
-- A tile's ghost under the part.
s.create_entity{name = 'tile-ghost', inner_name = 'landfill', position = {25.5, 0.5}, force = f}
if not ground.at(rec, {name = 'wooden-chest', position = {x = 25.5, y = 0.5}, direction = 0}, 'blueprint').laying then out[#out + 1] = 'blueprint.laying' end
-- (Stood in for, one at a time: whether the row asks at all.)
local function asked(name, where, field, fake, want)
  local was = where[field]
  where[field] = fake
  at(name, 'ghosts', 30.5, 0.5, 'wooden-chest', want)
  where[field] = was
end
asked('ghosts.mod', mod('core.util'), 'kept_out', function() return 'x' end, 'mod -')
asked('ghosts.goal', mod('goals'), 'reservation', function() return {why = 'x'} end, 'goal -')
asked('ghosts.tower', mod('knowledge.site'), 'tower_refusal', function() return 'x' end, 'tower -')

-- One box for a building: what the base's parts take is geometry.footprint's, unshrunk, turned too (the offshore pump's isn't centred).
for d = 0, 3 do
  local mine = mod('autopilot_footprint').footprint('offshore-pump', {x = 0.5, y = 0.5}, d)
  local its = mod('core.geometry').footprint(prototypes.entity['offshore-pump'], {x = 0.5, y = 0.5}, d, 0)
  local same = math.abs(mine[1][1] - its.left_top.x) + math.abs(mine[1][2] - its.left_top.y)
    + math.abs(mine[2][1] - its.right_bottom.x) + math.abs(mine[2][2] - its.right_bottom.y) < 0.001
  if not same then out[#out + 1] = 'box, facing ' .. d end
end

rcon.print(#out == 0 and 'ok' or table.concat(out, '; '))

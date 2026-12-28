-- GROUND's working-out from made-up facts, a row a case: the no, the first thing that stays, and how many things are cleared, pass,
-- move and stay. No scene, no ticks. (Run by the case `groundrows`.)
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

rcon.print(#out == 0 and 'ok' or table.concat(out, '; '))

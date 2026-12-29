-- The ore lines' planner lists what may be moved out of their way: the engineer's own pole and drill, never a goal's, which stays.
-- No ticks. (Run by the case `linesmay`.)
local P = mod('parts')
clean_scene()
for x = -14, -10 do for y = -2, 2 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 500} end end
local function mine(name, p) local x = s.create_entity{name = name, position = p, force = f} assert(x, name) rec.built[x.unit_number] = x return x end
local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') goal.status = 'PAUSED'
local pole, held = mine('small-electric-pole', {4.5, 0.5}), mine('small-electric-pole', {6.5, 0.5})
local drill, kept = mine('burner-mining-drill', {4, 4}), mine('burner-mining-drill', {8, 4})
local furnace = mine('stone-furnace', {4, 8})
P.bind(rec.id, goal, held) P.bind(rec.id, goal, kept)
local auto = rec.auto
rec.auto = {home = {x = 0, y = 0}}
local work = mod('autopilot').lines_plan(rec, {first = {['pair:iron-ore'] = {position = {x = 20, y = 0}}, ['pair:copper-ore'] = {position = {x = 0, y = 20}}},
  poles = {pole, held}, burner_pairs = {{drill = drill, furnace = furnace, ore = 'iron-ore'}, {drill = kept, ore = 'iron-ore', furnace = furnace}},
  electric_pairs = {}, count = {}, loop_drills = {}})
rec.auto, storage.goals = auto, {}
assert(work.removable, tostring(work.why))
local out = {}
for name, x in pairs({pole = pole, drill = drill, furnace = furnace}) do if not work.removable[x.unit_number] then out[#out + 1] = 'own ' .. name .. ' not listed' end end
for name, x in pairs({pole = held, drill = kept}) do if work.removable[x.unit_number] then out[#out + 1] = "goal's " .. name .. ' listed' end end
table.sort(out)
rcon.print(#out == 0 and 'own alone' or table.concat(out, '; '))

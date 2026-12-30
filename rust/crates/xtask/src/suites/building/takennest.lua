-- A goal blocked because something stands on its part's spot says that, with an enemy nest in reach too: the nest isn't what holds it. The same
-- block without that mark does blame the nest, so the nest is in reach. No ticks. (Run by the case `takennest`.)
local core = mod('autopilot_core')
clean_scene() storage.goals, rec.auto = {}, nil
core.state(rec).home = {x = 0, y = 0}
-- (A peaceful map's nests hold no ground: core.enemies attackers.)
local peaceful = s.peaceful_mode s.peaceful_mode = false
local nest = s.create_entity{name = 'biter-spawner', position = {30.5, 0.5}, force = 'enemy'}
assert(nest, 'no nest')
mod('core.enemies').forget_ground() -- (what was kept of the ground from before the nest)
-- (A goal of an ore is held by a nest on that ore only.)
for x = 27, 34 do for n, ore in pairs({'iron-ore', 'copper-ore'}) do s.create_entity{name = ore, position = {x + 0.5, 3.5 + n}, amount = 100} end end
local function said(goal) return tostring(goal.reason):find('enemy', 1, true) and 'nest' or 'ground' end
local marked = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
G.ground_taken(rec, marked, {label = 'line', more = 0, {thing = 'stone-wall', x = 1, y = 1, item = 'transport-belt'}})
local plain = G.add(rec, 'copper-cable', 30, 'PLAYER')
G.block(rec, plain, 'NO_PLACEMENT', 'there is no room')
local out = 'taken: ' .. said(marked) .. '; no room: ' .. said(plain)
nest.destroy() s.peaceful_mode = peaceful storage.goals, rec.auto = {}, nil
rcon.print(out)

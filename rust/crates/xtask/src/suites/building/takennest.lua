-- A goal blocked because something stands on its part's spot says that, with an enemy nest in reach too: the nest isn't what holds it. The same
-- block without that mark does blame the nest, so the nest is in reach. No ticks. (Run by the case `takennest`.)
local core = mod('autopilot_core')
clean_scene() storage.goals, rec.auto = {}, nil
core.state(rec).home = {x = 0, y = 0}
local nest = s.create_entity{name = 'biter-spawner', position = {30.5, 0.5}, force = 'enemy'}
assert(nest, 'no nest')
local function said(goal) return tostring(goal.reason):find('enemy', 1, true) and 'nest' or 'ground' end
local marked = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
G.ground_taken(rec, marked, 'a stone-wall at (1, 1) stands where the line\'s transport-belt goes')
local plain = G.add(rec, 'copper-cable', 30, 'PLAYER')
G.block(rec, plain, 'NO_PLACEMENT', 'there is no room')
local out = 'taken: ' .. said(marked) .. '; no room: ' .. said(plain)
nest.destroy() storage.goals, rec.auto = {}, nil
rcon.print(out)

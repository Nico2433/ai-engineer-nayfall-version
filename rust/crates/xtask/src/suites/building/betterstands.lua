-- A part of the works died and a better one of its kind stands on its spot, put there by a script (the engineer's own build by order is one):
-- it is the part from then on; no job is started for it, and the next lost part has its turn. No ticks. (Run by the case `betterstands`.)
local parts, R, core = mod('parts'), mod('autopilot_rebuild'), mod('autopilot_core')
clean_scene() e.clear_items_inside() storage.goals, storage.parts, rec.auto = {}, nil, nil
local st = core.state(rec)
st.home, st.works = {x = 0, y = 0}, {works = true, status = 'BUILT', owner = rec.id, surface = s.name, parts = {}}
e.insert{name = 'wooden-chest', count = 5}
local m = s.create_entity{name = 'wooden-chest', position = {8.5, 0.5}, force = f} rec.built[m.unit_number] = m
parts.bind(rec.id, st.works, m) parts.died(m) m.destroy()
s.create_entity{name = 'steel-chest', position = {8.5, 0.5}, force = f, raise_built = true}
storage.keep_busy = {[rec.id] = true}
local a = R.rebuild(rec, {})
storage.keep_busy = {}
local left = #parts.lost(st.works)
rec.auto = nil
rcon.print((a and a.kind .. ' of ' .. #a.args.steps or 'no job') .. ', ' .. left .. ' lost')

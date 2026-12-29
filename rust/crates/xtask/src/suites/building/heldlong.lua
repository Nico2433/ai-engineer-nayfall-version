-- A part down that can't be had, of the works, of a column and of a block: the turrets' rounds wait for it, no longer once five minutes
-- have gone by with nothing lost or put back, and again as soon as another goes down. The same for a side the cloud nears that no turret
-- has come to (no room for one, or none to be made). No ticks. (Run by the case `heldlong`.)
local parts, U, core = mod('parts'), mod('autopilot_upkeep'), mod('autopilot_core')
local out = {}
local function ask() storage.keep_busy = {[rec.id] = true} local a = U.ammo_waits(rec) storage.keep_busy = {} return (a == 'something destroyed is to be put back' or a == 'a guard turret is missing') and 'waits' or 'rounds' end
local function arm(holder, x) local m = s.create_entity{name = 'inserter', position = {x, 0.5}, force = f} parts.bind(rec.id, holder, m) return m end
local function kill(m) parts.died(m) m.destroy() end
for _, whose in ipairs({'works', 'column', 'block'}) do
  clean_scene() e.clear_items_inside() storage.goals, storage.blocks, storage.parts, rec.auto = {}, nil, nil, nil
  local st, holder = core.state(rec), nil
  st.works = {works = true, status = 'BUILT', owner = rec.id, surface = s.name, parts = {}}
  if whose == 'works' then holder = st.works
  else
    holder = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
    if whose == 'column' then holder.block = {placed = true} else
      holder.hung = {block = 1}
      storage.blocks = {next = 2, list = {{id = 1, engineer = rec.id, goal_id = holder.id, goal = 'iron-gear-wheel', phase = 'done', todo = {}}}}
    end
  end
  local one, two = arm(holder, 8.5), arm(holder, 12.5)
  kill(one)
  local said = {ask()}
  if holder.lost_at then holder.lost_at = holder.lost_at - 5 * 3600 - 1 end
  said[2] = ask() kill(two) said[3] = ask()
  out[#out + 1] = whose .. ' ' .. table.concat(said, ' ')
end
do
  clean_scene() e.clear_items_inside() storage.goals, storage.blocks, storage.parts, rec.auto = {}, nil, nil, nil
  local st, places = core.state(rec), mod('guard_places')
  st.home, st.opened = {x = 0, y = 0}, true
  places.cloud(s.index, f.index, 999, {{x = 40.5, y = 0.5, near = true}}, {}) -- (999: the cloud as another engineer read it, which `ask` leaves)
  local p = places.at(s.index, f.index, {x = 40.5, y = 0.5})
  p.answer = 'no_room'
  local said = {ask()}
  if p.held_since then p.held_since = p.held_since - 5 * 3600 - 1 end
  said[2] = ask() p.lost_at = game.tick said[3] = ask()
  places.drop(p)
  out[#out + 1] = 'guard ' .. table.concat(said, ' ')
end
storage.goals, storage.blocks, rec.auto = {}, nil, nil
rcon.print(table.concat(out, '; '))

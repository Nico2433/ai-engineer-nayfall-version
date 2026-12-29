-- A finished block loses a part: with one in the pack the turrets' rounds wait for it; with none to be had they wait only until the
-- block has said it gave up. The block is made by hand, its own mend says when. No ticks. (Run by the case `gaveup`.)
local P, parts, U = mod('block_parts'), mod('parts'), mod('autopilot_upkeep')
clean_scene()
local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
local arm = s.create_entity{name = 'inserter', position = {8.5, 0.5}, force = f}
local at = arm.position
parts.bind(rec.id, goal, arm) parts.died(arm) arm.destroy()
goal.lost, goal.hung = true, {block = 1}
local b = {id = 1, engineer = rec.id, goal_id = goal.id, goal = 'iron-gear-wheel', phase = 'done', todo = {{name = 'inserter', position = at, dir = 0}}}
storage.blocks = {next = 2, list = {b}}
local function ask() return U.ammo_waits(rec) == 'something destroyed is to be put back' and 'waits' or 'rounds' end
e.clear_items_inside() e.insert{name = 'inserter', count = 1}
local had = ask()
e.clear_items_inside()
for _ = 1, 10 do
  if b.mend and b.mend.told then break end
  if b.mend then b.mend.at = -100000 end
  P.mend(b, rec, goal) J.stop(rec)
end
local after = b.mend and b.mend.told and ask() or 'never told'
storage.goals, storage.blocks = {}, nil
rcon.print(had .. ', then ' .. after)

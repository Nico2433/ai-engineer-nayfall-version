-- The coal mine's plan is kept and a chest of the player's goes down where a pole of its line was to go: the mine is planned beside it.
-- No ticks. (Run by the case `minetaken`.)
clean_scene() storage.goals, rec.auto = {}, {fails = {}, skip = {}, skipped = {}}
for x = -2, 2 do for y = -2, 2 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 10000} end end
f.technologies['electric-mining-drill'].researched = true
mod('built').add(rec, put('boiler', 10, 10)) -- (its own: coal drills are for those)
put('small-electric-pole', 0.5, -12.5) put('electric-energy-interface', -1, -13)
rec.auto.mine_anchor = {x = 0.5, y = 0.5}
for _, n in ipairs({'electric-mining-drill', 'wooden-chest', 'small-electric-pole'}) do e.insert{name = n, count = 20} end
local function mine() return mod('autopilot_steam').coal_mine(rec, {engine = true, count = {}, poles = {}}) end
assert(mine(), 'no mine planned')
local at = assert(rec.auto.mine_plan.line[1], 'no line to the drill')
local chest = put('wooden-chest', at.x, at.y)
local job, why = mine()
if not job then job = mine() end
local out = 'no job: ' .. tostring(why)
if job then
  out = 'beside it'
  for _, st in ipairs(job.args.steps) do
    if st.action == 'place' and math.abs(st.x - at.x) < 0.9 and math.abs(st.y - at.y) < 0.9 then out = 'a ' .. st.item .. ' on the chest' end
  end
end
chest.destroy() storage.goals, rec.auto = {}, nil e.clear_items_inside()
rcon.print(out)

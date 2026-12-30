-- A wait for a farm's harvest holds other goals' plates back only while the farm gives: ten minutes without a harvest and the wait says no
-- more that plates are coming. No ticks (the wait's start is put back). (Run by the case `harvestgone`.)
clean_scene() storage.goals, rec.auto = {}, {fails = {}, skip = {}, skipped = {}}
local farm = {id = 'g1', kind = 'farm', item = 'iron-ore', status = 'ACTIVE', surface = s.name, trace = {}, tasks = {}, units = {},
  farm = {product = 'iron-ore', harvested = 0, units = {}}}
storage.goals[rec.id] = {next = 2, replan_at = 1e12, list = {farm}}
local ap = mod('autopilot')
local recipe = ap.smelt_recipe(rec, 'iron-plate', 0, true)
local function coming() local _, why, code = ap.hand_smelt(rec, {}, 'iron-plate', 5, recipe) why = why and mod('words.init').say(why) assert(tostring(why):find('harvest chest', 1, true), tostring(why)) return code and 'held' or 'let go' end
local first = coming()
for _, w in pairs(rec.auto.waits or {}) do w.since = game.tick - 36001 end
local out = first .. ', then ' .. coming()
storage.goals, rec.auto = {}, nil
rcon.print(out)

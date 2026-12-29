-- FEED: what a machine of ours takes by hand.
-- Reads the game and hands the facts to job/feed_decide.lua, which works the answer out. It tells nobody, starts no job, fetches
-- nothing and writes nothing of its own: whoever wants to put something into a machine asks here and does the rest.
local fuel = require("scripts.knowledge.fuel")
local reach = require("scripts.knowledge.reach")
local D = require("scripts.job.feed_decide")

local M = {}

-- True when `item` may go into `machine` by hand, else {no = code, ...} (job/feed_decide).
function M.may(rec, machine, item)
  local f = {type = machine.type, item = item}
  if f.type == "mining-drill" and prototypes.item[item].fuel_value > 0 then
    f.fuel, f.world = true, fuel.fuel_item(machine.surface, machine.force)
    local burner = reach.burner(machine.prototype)
    f.other = burner and burner.fuel_categories and not reach.burns(burner, f.world)
    if f.other then
      f.own = reach.fuel_for(machine.prototype, machine.surface, machine.force)
      f.burns = reach.burns(burner, item)
    end
  end
  return D.may(f)
end

return M

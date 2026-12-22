-- Job part, job kind craft (hand-crafting).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local crafts = require("scripts.job.crafts")

local P = {}

-- Hand-crafting inside a steps job (give's making): ordered, then done once its order is.
local kind_craft = {
  start = function(rec, args)
    local e = rec.entity
    -- Collecting may have come up short (the base ran dry): as many as it can, and the give says how many.
    local count = math.min(args.count, handcraft.count(e, args.recipe))
    if count == 0 then
      util.fail("Can't hand-craft " .. args.count .. " " .. args.recipe .. " from what's in the inventory")
    end
    local order = crafts.order(rec, {recipe = args.recipe, count = count, by = "request", quiet = true})
    return {order = order, item = args.recipe, count = count, describe = "crafting " .. count .. " " .. args.recipe}
  end,
  tick = function(rec, job)
    -- (Its own order only; a job saved before orders waits for the whole queue.)
    if job.order then
      if crafts.waiting(rec, job.order) then return nil end
    elseif crafts.busy(rec) then return nil end
    return {crafted = job.count, item = job.item}
  end,
}

P.kind_craft = kind_craft

return P

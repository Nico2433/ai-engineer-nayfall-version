-- Job part, job kind craft (hand-crafting).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local triggers = require("scripts.job.triggers")
local crafts = require("scripts.job.crafts")

local P = {}

-- Hand-crafting inside a steps job (give's making): queued, then done once the queue is empty.
local kind_craft = {
  start = function(rec, args)
    local e = rec.entity
    -- Collecting may have come up short (the base ran dry): as many as it can, and the give says how many.
    local count = math.min(args.count, handcraft.count(e, args.recipe))
    if count == 0 then
      util.fail("Can't hand-craft " .. args.count .. " " .. args.recipe .. " from what's in the inventory")
    end
    triggers.update(rec)
    crafts.start(rec, args.recipe, count, "request")
    triggers.update(rec)
    return {item = args.recipe, count = count, describe = "crafting " .. count .. " " .. args.recipe}
  end,
  tick = function(rec, job)
    if rec.entity.crafting_queue_size > 0 then return nil end
    return {crafted = job.count, item = job.item}
  end,
}

P.kind_craft = kind_craft

return P

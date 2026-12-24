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
    crafts.unslot(e, args.recipe, args.count)
    local count = math.min(args.count, handcraft.count(e, args.recipe))
    if count == 0 then
      util.fail("Can't hand-craft " .. args.count .. " " .. args.recipe .. " from what's in the inventory")
    end
    local note
    if count < args.count then
      local out = {}
      for _, i in ipairs(handcraft.named(e, args.recipe).ingredients) do
        if i.type == "item" and e.get_item_count(i.name) < i.amount * args.count then out[#out + 1] = i.name end
      end
      note = "only had ingredients for " .. count .. " of " .. args.count .. (#out > 0 and (": short of " .. table.concat(out, ", ")) or "")
    end
    local order = crafts.order(rec, {recipe = args.recipe, count = count, by = "request", quiet = true})
    local seconds = handcraft.seconds(e, handcraft.named(e, args.recipe), count)
    return {order = order, item = args.recipe, count = count, note = note,
      describe = "crafting " .. count .. " " .. args.recipe .. (seconds > 60 and (", " .. handcraft.about(seconds)) or "")}
  end,
  tick = function(rec, job)
    -- (Its own order only; a job saved before orders waits for the whole queue.)
    local waiting
    if job.order then waiting = crafts.waiting(rec, job.order) else waiting = crafts.busy(rec) end
    if waiting then
      if job.order and game.tick % 60 == 0 then
        local left, seconds = crafts.left(rec, job.order, job.item)
        if seconds then
          job.describe = "crafting " .. job.count .. " " .. job.item .. ": " .. math.max(0, job.count - left) .. " done, " ..
            handcraft.about(seconds) .. " left"
        end
      end
      return nil
    end
    return {crafted = job.count, item = job.item, note = job.note}
  end,
}

P.kind_craft = kind_craft

return P

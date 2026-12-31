-- Job part, job kind craft (hand-crafting).
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local crafts = require("scripts.crew.crafts")
local gear = require("scripts.crew.gear_swap")

local P = {}

-- Hand-crafting inside a steps job (give's making): ordered, then done once its order is.
local kind_craft = {
  start = function(rec, args)
    local e = rec.entity
    -- Collecting may have come up short (the base ran dry): as many as it can, and the give says how many.
    crafts.unslot(e, args.recipe, args.count)
    local count = handcraft.count(e, args.recipe)
    -- (What it wears counts when it may come off for this: crew/gear_swap.lua.)
    local worn = gear.ask(rec, args.recipe, args.count, args.worn)
    if worn then count = math.max(count, worn.n) end
    count = math.min(args.count, count)
    if count == 0 then
      util.fail("Can't hand-craft " .. args.count .. " " .. args.recipe .. " from what's in the inventory" ..
        (worn and (": " .. gear.said(worn)) or ""))
    end
    local note
    if count < args.count then
      local out = {}
      for _, i in ipairs(handcraft.named(e, args.recipe).ingredients) do
        if i.type == "item" and e.get_item_count(i.name) < i.amount * args.count then out[#out + 1] = i.name end
      end
      note = "only had ingredients for " .. count .. " of " .. args.count .. (#out > 0 and (": short of " .. table.concat(out, ", ")) or "")
    end
    if args.worn == true and worn and worn.why then
      note = (note and (note .. "; ") or "") .. "not from what it wears: " .. gear.said(worn)
    end
    local order = crafts.order(rec, {recipe = args.recipe, count = count, by = "request", quiet = true, worn = args.worn})
    if not order then util.fail("Couldn't start crafting " .. count .. " " .. args.recipe) end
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
    -- (An order that is gone isn't one that is made.)
    local short = job.order and crafts.shortfall(rec, job.order)
    if not short then return {crafted = job.count, item = job.item, note = job.note} end
    local why = words.say(short.why)
    if short.count >= job.count then util.fail("Couldn't craft " .. short.count .. " " .. job.item .. ": " .. why) end
    return {crafted = job.count - short.count, item = job.item, note = "only " .. (job.count - short.count) .. " of " .. job.count .. ": " .. why}
  end,
}

P.kind_craft = kind_craft

return P

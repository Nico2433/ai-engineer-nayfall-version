-- Job kind fetch_craft: a `craft` request short of materials while the base round the engineer isn't looked through yet
-- (a view is for the spot it stands on, so the first ask after moving finds it so). It stands until the view is there,
-- then goes on as a steps job: the takes and the craft, or what it can craft, saying what no source has.
-- `jobs.plan_fetch` (craft_gather.plan) is set by tools_recipes.lua, which starts this job: craft_gather requires jobs back.
local shared = require("scripts.job.jobs_shared")
local kinds = shared.kinds
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local engineer = require("scripts.crew.engineer")
local base_supply = require("scripts.production.base_supply")
local jobs_supply = require("scripts.job.jobs_supply")

local P = {}

local kind_fetch_craft = {
  start = function(_, args)
    return {recipe = args.recipe, wanted = args.count, started = game.tick,
      describe = "looking through the base for what " .. args.recipe .. " lacks"}
  end,
  tick = function(rec, job)
    engineer.halt(rec)
    if base_supply.on() and not base_supply.ready(rec) and game.tick - job.started <= jobs_supply.SUPPLY_SCAN_TICKS then return nil end
    local recipe = rec.entity.force.recipes[job.recipe]
    local steps, short, scanning = shared.facade.plan_fetch(rec, recipe, job.wanted)
    local count, note = job.wanted, nil
    if short then
      local missing = {}
      for _, item in ipairs(sorted.keys(short)) do missing[#missing + 1] = short[item] .. " " .. item end
      local why = "short " .. table.concat(missing, ", ") .. ": " ..
        (next(scanning) and "the base was still being looked through"
          -- (A far chest counts only when it alone holds enough: base_supply.far.)
          or base_supply.on() and "nothing near has more, and no single chest farther off has that much"
          or "neither the pack nor the chests I may use have more")
      count = math.min(count, handcraft.count(rec.entity, job.recipe))
      if count == 0 then util.fail("Can't craft " .. job.recipe .. ", " .. why) end
      note = "Crafted " .. count .. " of " .. job.wanted .. ", " .. why
    end
    local run = kinds.steps.start(rec, {steps = steps or {{action = "craft", recipe = job.recipe, count = count}},
      describe = "fetching what " .. job.recipe .. " needs, then crafting " .. count})
    for k, v in pairs(run) do job[k] = v end
    job.kind, job.note = "steps", note
    return nil
  end,
}

P.kind_fetch_craft = kind_fetch_craft

return P

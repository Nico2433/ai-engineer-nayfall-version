-- Job kind fetch_craft: a `craft` request short of materials while the base round the engineer isn't looked through yet
-- (a view is for the spot it stands on, so the first ask after moving finds it so), or while it is crafting by hand something the craft
-- lacks. It stands until the view is there and that has come, then goes on as a steps job: the takes and the craft, or what it can craft,
-- saying what no source has. `jobs.plan_fetch` and `jobs.craft_coming` (craft_gather's) are set by tools_recipes.lua, which starts this
-- job: craft_gather requires jobs back.
local shared = require("scripts.job.jobs_shared")
local kinds = shared.kinds
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local engineer = require("scripts.crew.engineer")
local crafts = require("scripts.crew.crafts")
local gear = require("scripts.crew.gear_swap")
local base_supply = require("scripts.job.base_supply")
local supply = require("scripts.job.supply")

local P = {}

local kind_fetch_craft = {
  start = function(_, args)
    return {recipe = args.recipe, wanted = args.count, ordered = args.ordered, worn = args.worn, started = game.tick,
      describe = "looking through the base for what " .. args.recipe .. " lacks"}
  end,
  tick = function(rec, job)
    engineer.halt(rec)
    local recipe = rec.entity.force.recipes[job.recipe]
    if game.tick % 10 ~= 0 then return nil end -- (what is coming is a walk down the recipes)
    local coming = shared.facade.craft_coming(rec, recipe, job.wanted)
    if coming and crafts.awaits(rec, job, coming) then
      job.describe = crafts.wait_text(rec, coming)
      return nil
    end
    if not supply.look_over(rec) then return nil end
    local steps, short, scanning, told = gear.lending(rec, job.recipe, job.wanted, job.worn, function()
      return shared.facade.plan_fetch(rec, recipe, job.wanted, nil, job.ordered, true, true)
    end)
    local count, note = job.wanted, told
    if short then
      local missing = {}
      for _, item in ipairs(sorted.keys(short)) do missing[#missing + 1] = short[item] .. " " .. item end
      local why = "short " .. table.concat(missing, ", ") .. ": " ..
        (next(scanning) and "the base was still being looked through"
          or base_supply.on() and "nothing near has more, nor do a few chests farther off"
          or "neither the pack nor the chests I may use have more") .. (told and (". " .. told) or "")
      count = math.min(count, handcraft.count(rec.entity, job.recipe))
      if count == 0 then util.fail("Can't craft " .. job.recipe .. ", " .. why) end
      note = "Crafted " .. count .. " of " .. job.wanted .. ", " .. why
    end
    for _, step in ipairs(steps or {}) do
      if step.action == "craft" and step.recipe == recipe.name then step.worn = job.worn end
    end
    local run = kinds.steps.start(rec, {steps = steps or {{action = "craft", recipe = job.recipe, count = count, worn = job.worn}},
      describe = "fetching what " .. job.recipe .. " needs, then crafting " .. count})
    for k, v in pairs(run) do job[k] = v end
    job.kind, job.note = "steps", note
    return nil
  end,
}

P.kind_fetch_craft = kind_fetch_craft

return P

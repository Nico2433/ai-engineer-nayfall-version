-- Farms: goals.lua's farm goals (goal.farm), built and kept here. An agricultural tower the force can use is
-- placed where most of its cells can be planted (the plant's planting tiles, free of buildings and plants,
-- out of other goals' and towers' areas), warm where machines freeze (a heat source, or a compat pack that
-- heats our builds there), with an inserter taking its harvest into a chest beside it (logistics, allowed in
-- its area) and, for an electric tower, a pole line from the network. Then the tower is kept fuelled and
-- seeded: from the engineer, starter chests near home (taken from, as the owner asked for the farm), seeds the
-- plant gives back into the chest, or made. Seeds that don't come back run out: that's said once ("no more
-- <seed>: <how to get more>"), never a self-running line. The harvest stays in the chest (the build order's
-- gathering takes from it). Status is read from the world (evaluate), like goals.lua's.
--
-- Prototypes and the map only; every list is sorted or scanned in a fixed order, so every peer chooses alike.

local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
local words = require("scripts.words.init")
local util = require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.containers")
require("scripts.core.layout")
require("scripts.production.goals")
require("scripts.knowledge.reach")
require("scripts.knowledge.site")
require("scripts.compat.loader")
local goal_kinds = require("scripts.knowledge.goal_kinds")

require("scripts.production.farm_layout").init(M, shared)
require("scripts.production.farm_loop").init(M, shared)
require("scripts.production.farm_site").init(M, shared)
require("scripts.production.farm_run").init(M, shared)

goal_kinds.add("farm", {
  unsupplied = true, tells_fed = true, keeps_output = true, measures_itself = true, not_again = true,
  drop = function(goal) goal.farm.search = nil end,
  release = M.release,
  boxes = function(goal, out) out[#out + 1] = goal.farm.area end,
  -- (Its seed loop's fuel chests, and its assembler: the seeds there are the tower's.)
  fuel_at = function(goal, p, assembler)
    local loop = goal.farm.loop
    for _, part in ipairs(loop and loop.parts or {}) do
      if (part.role == "assembler" or (not assembler and part.fuel))
          and math.abs(part.position.x - p.x) < 0.1 and math.abs(part.position.y - p.y) < 0.1 then return true end
    end
  end,
  -- (Its harvest chest too.)
  reserves = function(goal, area, spot)
    area(goal.farm.area)
    spot(goal.farm.site and goal.farm.site.chest)
  end,
  holds = function() return true end,
  decide = M.decide,
  places = function(rec, goal) return goal.farm.site and M.places(goal.farm) or nil end,
  again = function(rec, goal, goals) return goals.blocked_by(goal, "NO_SEED") and not M.farm_dead(rec, goal) end,
  measure = M.evaluate,
  -- (Planted by its tower; its seeds either come back from the plant or run out.)
  view = function(goal, d)
    local F = goal.farm
    local at = F.site and F.site.tower
    d.fed = "planted by a tower (" .. F.tower .. (at and (" at " .. serpent.line(util.pos(at))) or ", not placed yet") .. "); seeds: " ..
      (F.self_seeding and "self-seeding" or (F.seed_goal and ("made by goal " .. F.seed_goal .. ", carried to the tower by hand") or ("finite (" .. (F.seeds_left or 0) .. " " .. F.seed .. " left, about as many harvests)")))
    d.harvested = F.harvested > 0 and F.harvested or nil
    d.chest = F.chest_full and words.say(F.chest_full)
    -- (What the engineer carried from its chest to machines of other goals, by hand.)
    d.carried = F.carried and F.carried > 0 and F.carried or nil
    d.growing = F.growing and F.growing > 0 and F.growing or nil
    d.seeds = F.out_of_seeds and words.say(F.out_of_seeds)
    -- A seed loop, stage by stage: only a returned seed closes it.
    local L = F.loop
    if L then
      d.fed = d.fed:gsub("; seeds: .*$", "; seeds: made from its own " .. L.input .. (L.returned > 0 and "" or " (not proven yet)"))
      d.seed_loop = {planned = true, built = L.built == true, harvested = F.harvested, seed_crafted = L.crafted,
        seed_returned = L.returned, wood_exported = math.max(F.chest_max or 0, 0),
        fuel = L.source and ("drill:" .. L.source.x .. "," .. L.source.y) or "hand"}
    elseif F.no_loop then
      d.seed_loop = {planned = false, why = words.say(F.no_loop)}
    end
  end,
  task = function(t)
    if t.kind == "BUILD" then
      return "place a " .. tostring(t.machine) .. " planting " .. t.item .. ", an inserter and a chest for the harvest" ..
        (t.built and t.built > 0 and ", placed" or "")
    end
    return "check " .. t.target .. " reaches the farm's chest" .. (t.loop and " and a seed made from it returns to the tower" or "") ..
      (t.measured and (", " .. t.measured .. " so far") or "")
  end,
})

return M

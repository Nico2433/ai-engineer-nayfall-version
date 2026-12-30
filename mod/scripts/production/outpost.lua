-- Mining outposts: the `mine_patch` tool's goals (goal.outpost). Drills on
-- the connected patch at a position, sized from prototypes for a rate (items/s), a number of drills or the whole
-- patch, in one row of drill slots on one side of a belt, or two shifted rows (one each side) sharing the belt when
-- one row can't fit, the belt ending at an outlet: an inserter (two, with the belt bent, when one can't carry it)
-- into one new chest. Only the drills asked for are placed, on tiles of the selected patch, never where a drill's
-- mining area would reach another resource or another patch: the rest of the patch is left free.
-- Power and fuel are acceptance checks: electric drills (poles ranked by the drills they cover and by wire reach,
-- linked to a powered network with cells.pole_line) when a powered network is reachable, else burner drills each
-- fed fuel off a lane by a burner inserter, the lane's head chest the engineer keeps filled; the ore belt carries
-- ore only, so the chest does. Every blocker (NO_PATCH, NO_POWER_OR_FUEL, NO_ROOM, RATE_LIMIT) is said before
-- anything is built.
--
-- The site search is stepped like belt_line.lua's (goal.outpost.search, in storage): a bounded share a call,
-- no call over about 15 ms (test:outposts times each). Prototypes and the map only; every list is sorted, so every
-- peer chooses alike.

local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.where")
require("scripts.core.frame")
require("scripts.core.layout")
local goals = require("scripts.production.goals")
require("scripts.knowledge.reach")
require("scripts.production.lines")
require("scripts.knowledge.sources")
require("scripts.knowledge.plan")
require("scripts.production.fluid_line")
require("scripts.knowledge.imports")
require("scripts.job.jobs")
local goal_kinds = require("scripts.knowledge.goal_kinds")

require("scripts.production.outpost_search").init(M, shared)
require("scripts.production.outpost_site").init(M, shared)
require("scripts.production.outpost_run").init(M, shared)
-- (Goals can't require outposts, which require them.)
goals.patch_way = M.way

-- (It reserves nothing, on purpose: its chest is a source like any other.)
goal_kinds.add("outpost", {
  resource = function(goal) return goal.outpost.resource, goal.outpost.seed_from end,
  stays = true, unsupplied = true, tells_fed = true, measures_itself = true, not_again = true,
  places = function(rec, goal) return goal.outpost.places end,
  drop = function(goal)
    local O = goal.outpost
    O.search, O.slist, O.sj, O.sbest, O.sd = nil, nil, nil, nil, nil
  end,
  -- (Its parts' box, and each pole of its connecting line on its own.)
  boxes = function(goal, out)
    for _, box in ipairs(goal.outpost.boxes or {}) do out[#out + 1] = box end
  end,
  -- (Its burner lanes' chests.)
  fuel_at = function(goal, p, assembler)
    for _, c in ipairs(not assembler and goal.outpost.fuel_chests or {}) do
      if math.abs(c.x - p.x) < 0.1 and math.abs(c.y - p.y) < 0.1 then return true end
    end
  end,
  holds = function() return true end,
  decide = M.decide,
  measure = M.evaluate,
  -- (Its rate is items a second: the panel shows it so.)
  view = function(goal, d)
    local O = goal.outpost
    d.per_second = math.floor(goal.rate / 60 * 100 + 0.5) / 100
    d.fed = M.describe(goal)
    d.measured_per_second = O.measured and math.floor(O.measured * 100 + 0.5) / 100 or nil
    d.operating = O.operating
  end,
  task = function(t)
    if t.kind == "BUILD" then
      return "build the " .. t.target .. " outpost: drills, a belt and a chest" .. (t.built and t.built > 0 and (", " .. t.built .. " drills built") or "")
    end
    return "measure " .. t.target .. " delivered into the outpost's chest over a game minute" .. (t.measured and (", now " .. t.measured .. "/s") or "")
  end,
})

return M

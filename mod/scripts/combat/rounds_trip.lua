-- Stopped by its owner, bitten and out of rounds: it may go to its own or a given chest near by for them, once a Stop, and stands
-- still again. What else the Stop holds stays held; a new Stop or an order given on the way wins.
local jobs = require("scripts.job.jobs")
local jobs_supply = require("scripts.job.jobs_supply")
local arms = require("scripts.knowledge.arms")
local gunproto = require("scripts.core.gun_proto")
local how_near = require("scripts.knowledge.calm")
local stopped = require("scripts.crew.stopped")
local defense = require("scripts.combat.defense")
local kit = require("scripts.combat.kit")
local util = require("scripts.core.util")
local M = {}

-- Its own and its given chests (the gear chests among them), near by.
local function chests(rec, e)
  local out, seen = {}, {}
  for _, list in ipairs({kit.chests_near(rec), defense.h.owned(rec, {container = true})}) do
    for _, c in ipairs(list) do
      if not seen[c.unit_number] and util.distance(c.position, e.position) <= jobs_supply.SUPPLY_RADIUS then
        seen[c.unit_number] = true
        out[#out + 1] = c
      end
    end
  end
  return out
end

-- The takes that bring rounds for a gun it wears, out of what arming would take from those chests, or nil: none, or the way there is
-- sure death.
local function takes(rec, e)
  local guns, cats = e.get_inventory(defines.inventory.character_guns), {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      for cat in pairs(arms.categories(gunproto.attack(guns[i].prototype))) do cats[cat] = true end
    end
  end
  local from = next(cats) and chests(rec, e) or {}
  if not from[1] then return nil end
  local steps = {}
  for _, w in ipairs(kit.fetch_plan(rec, nil, nil, from)) do
    local item = prototypes.item[w.item]
    if item.type == "ammo" and cats[item.ammo_category.name] then
      if not how_near.may(e, w, "trip", {asked = true}).go then return nil end
      steps[#steps + 1] = {action = "take", item = w.item, count = w.count, x = w.x, y = w.y, expect_unit = w.unit, tag = "kit"}
    end
  end
  return steps[1] and steps or nil
end

-- Whether it set out. `bare`: the engineer has no rounds at all (defense's say).
function M.go(rec, bare)
  local e = rec.entity
  if not (stopped.may_trip(rec) and bare(rec) and jobs.may_break(rec, "rounds")) then return false end
  local steps = takes(rec, e)
  if not steps then
    stopped.none_found(rec)
    return false
  end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "rounds", describe = "going to my chest for rounds, once"})
  rec.job.rounds_trip = true
  stopped.went(rec)
  return true
end

return M
